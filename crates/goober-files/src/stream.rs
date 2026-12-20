//! The system's own news of what changes on a drive, which is FSEvents.
//!
//! This is the only file of the crate with unsafe code. All of it is about one
//! thing: the system calls [`receive`] with the address of a [`News`], and must
//! never do so once that is gone.
//!
//! - All calls come on one queue, which runs one thing at a time.
//! - [`Stream`] owns the `News` and ends the stream **on that queue** when it is
//!   dropped. So no call is running then, and the system makes none after.
//! - The `News` is dropped after that, because a value's own `drop` comes before
//!   those of its fields.
#![allow(unsafe_code)]

use std::ffi::{CStr, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::NonNull;
use std::slice;
use std::sync::Arc;
use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use objc2_core_foundation::{CFArray, CFString};
use objc2_core_services::{
    ConstFSEventStreamRef, FSEventStreamContext, FSEventStreamCreate, FSEventStreamEventFlags,
    FSEventStreamEventId, FSEventStreamInvalidate, FSEventStreamRef, FSEventStreamRelease,
    FSEventStreamSetDispatchQueue, FSEventStreamStart, FSEventStreamStop,
    kFSEventStreamCreateFlagWatchRoot, kFSEventStreamEventFlagKernelDropped,
    kFSEventStreamEventFlagMount, kFSEventStreamEventFlagMustScanSubDirs,
    kFSEventStreamEventFlagRootChanged, kFSEventStreamEventFlagUnmount,
    kFSEventStreamEventFlagUserDropped, kFSEventStreamEventIdSinceNow,
};

use crate::error::Refused;

/// What the system says about one directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Event<'a> {
    /// Something in this directory changed, but not in those inside of it.
    Changed(&'a str),
    /// Something changed, and the system cannot say what.
    Missed,
    /// One of the watched directories, or one around it, was moved or removed.
    Moved,
}

/// Where the events go. Called on a thread of the system's, so it must not wait.
pub(crate) trait News: Send + Sync + 'static {
    fn add(&self, events: &mut dyn Iterator<Item = Event<'_>>);
}

/// News of what changes in a few directories, at any depth, for as long as this
/// is not dropped. Nothing looks at them by itself, and no thread waits.
pub(crate) struct Stream<N: News> {
    stream: Handle,
    queue: DispatchRetained<DispatchQueue>,
    _news: Arc<N>,
}

/// A stream that was created and not released.
#[derive(Clone, Copy)]
struct Handle(FSEventStreamRef);

// SAFETY: A stream is not bound to a thread. What is done with one here is done
// by whoever has created it and by nobody else yet, or on its queue.
unsafe impl Send for Handle {}
// SAFETY: A shared `Handle` can only be copied, and nobody but `Stream::drop`
// uses the copy.
unsafe impl Sync for Handle {}

impl<N: News> Stream<N> {
    /// `paths` are absolute and as the system spells them. Changes in the first
    /// `every` after one are told together with it.
    pub(crate) fn start(paths: &[&str], every: Duration, news: Arc<N>) -> Result<Self, Refused> {
        let paths: Vec<_> = paths.iter().map(|it| CFString::from_str(it)).collect();
        let paths = CFArray::from_retained_objects(&paths);
        let mut context = FSEventStreamContext {
            version: 0,
            info: Arc::as_ptr(&news).cast_mut().cast(),
            retain: None,
            release: None,
            copyDescription: None,
        };
        let queue = DispatchQueue::new("app.goober.files", DispatchQueueAttr::SERIAL);
        // SAFETY: `receive` is written for this kind of stream, and `N` is the
        // type behind `info`. The context is copied and outlives the call. The
        // array has strings in it. `info` is valid until the stream has ended:
        // see the top of this file.
        let stream = unsafe {
            FSEventStreamCreate(
                None,
                Some(receive::<N>),
                &raw mut context,
                paths.as_opaque(),
                kFSEventStreamEventIdSinceNow,
                every.as_secs_f64(),
                kFSEventStreamCreateFlagWatchRoot,
            )
        };
        if stream.is_null() {
            return Err(Refused::Unwatchable);
        }
        // SAFETY: The stream was just created. The queue lives as long as it is
        // in use, because the stream retains it.
        unsafe { FSEventStreamSetDispatchQueue(stream, Some(&queue)) };
        // SAFETY: The stream has a queue, which it needs before it starts.
        if !unsafe { FSEventStreamStart(stream) } {
            // SAFETY: It did not start, so nothing calls `receive`. This is the
            // last use.
            unsafe {
                FSEventStreamInvalidate(stream);
                FSEventStreamRelease(stream);
            }
            return Err(Refused::Unwatchable);
        }
        Ok(Self {
            stream: Handle(stream),
            queue,
            _news: news,
        })
    }
}

impl<N: News> Drop for Stream<N> {
    fn drop(&mut self) {
        let stream = self.stream;
        self.queue.exec_sync(move || {
            // All of it, and not only the pointer inside, which cannot be sent.
            let Handle(stream) = { stream };
            // SAFETY: The stream was started and is ended only here. On its
            // queue, so that `receive` is not running.
            unsafe {
                FSEventStreamStop(stream);
                FSEventStreamInvalidate(stream);
                FSEventStreamRelease(stream);
            }
        });
    }
}

/// What the system calls.
///
/// # Safety
///
/// `info` is the address of an `N`. `paths`, `flags` and `ids` are arrays of
/// `count` elements, the paths being C strings. That is what the system gives
/// for a stream that was created without the flag for another kind of path.
unsafe extern "C-unwind" fn receive<N: News>(
    _stream: ConstFSEventStreamRef,
    info: *mut c_void,
    count: usize,
    paths: NonNull<c_void>,
    flags: NonNull<FSEventStreamEventFlags>,
    _ids: NonNull<FSEventStreamEventId>,
) {
    // SAFETY: See above. `News` can be shared between threads.
    let news = unsafe { &*info.cast_const().cast::<N>() };
    let paths = paths.cast::<*const c_char>().as_ptr().cast_const();
    // SAFETY: See above.
    let paths = unsafe { slice::from_raw_parts(paths, count) };
    // SAFETY: See above.
    let flags = unsafe { slice::from_raw_parts(flags.as_ptr().cast_const(), count) };
    let mut events = paths.iter().zip(flags).map(|(path, flags)| {
        // SAFETY: See above.
        let path = (!path.is_null()).then(|| unsafe { CStr::from_ptr(*path) });
        event(path, *flags)
    });
    // A panic must not go on into the system's own code. The next event comes
    // all the same.
    let _ = catch_unwind(AssertUnwindSafe(|| news.add(&mut events)));
}

fn event(path: Option<&CStr>, flags: FSEventStreamEventFlags) -> Event<'_> {
    if flags & kFSEventStreamEventFlagRootChanged != 0 {
        return Event::Moved;
    }
    // Another drive that appears in a directory or goes from it has everything
    // below that directory with it.
    let unknown = kFSEventStreamEventFlagMustScanSubDirs
        | kFSEventStreamEventFlagUserDropped
        | kFSEventStreamEventFlagKernelDropped
        | kFSEventStreamEventFlagMount
        | kFSEventStreamEventFlagUnmount;
    if flags & unknown != 0 {
        return Event::Missed;
    }
    // A path that is not text cannot be named, but there it happened.
    let path = path.and_then(|it| it.to_str().ok());
    path.map_or(Event::Missed, Event::Changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_system_says() {
        let path = c"/a/b/";
        assert_eq!(event(Some(path), 0), Event::Changed("/a/b/"));
        for flag in [
            kFSEventStreamEventFlagMustScanSubDirs,
            kFSEventStreamEventFlagMustScanSubDirs | kFSEventStreamEventFlagUserDropped,
            kFSEventStreamEventFlagMustScanSubDirs | kFSEventStreamEventFlagKernelDropped,
            kFSEventStreamEventFlagMount,
            kFSEventStreamEventFlagUnmount,
        ] {
            assert_eq!(event(Some(path), flag), Event::Missed);
        }
        let moved = kFSEventStreamEventFlagRootChanged;
        assert_eq!(event(Some(path), moved), Event::Moved);
        assert_eq!(event(Some(c"/a/\xff"), 0), Event::Missed);
        assert_eq!(event(None, 0), Event::Missed);
    }
}
