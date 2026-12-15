//! Looks at the modes of files while something else creates and changes them.
//! The engine's tests use this file too.

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

/// Every mode that was seen for each path, relative to the directory watched.
pub type Seen = BTreeMap<String, BTreeSet<u32>>;

/// Looks again and again, as fast as it can, until it is finished.
pub struct Watch {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<Seen>>,
}

impl Watch {
    /// Watch `dir`, which need not exist yet, and everything in it.
    ///
    /// Each list in `closely` gets a thread that looks at nothing but those
    /// paths. That is for files whose mode could be wrong only for a moment:
    /// looking at one path takes a few microseconds, and at a whole directory
    /// far longer.
    pub fn start(dir: &Path, closely: &[&[&str]]) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        let mut watch = |look: Box<dyn Fn(&mut Seen) + Send>| {
            let stop = Arc::clone(&stop);
            threads.push(thread::spawn(move || {
                let mut seen = Seen::new();
                while !stop.load(Ordering::Relaxed) {
                    look(&mut seen);
                }
                look(&mut seen);
                seen
            }));
        };
        for names in closely {
            let paths: Vec<(String, PathBuf)> = names
                .iter()
                .map(|name| ((*name).to_owned(), dir.join(name)))
                .collect();
            watch(Box::new(move |seen| {
                for (name, path) in &paths {
                    note(seen, name, path);
                }
            }));
        }
        let dir = dir.to_owned();
        watch(Box::new(move |seen| look_through(seen, "", &dir)));
        Self { stop, threads }
    }

    /// Stop looking, and check that group and others had no permission on
    /// anything at any time. Returns what there was.
    pub fn assert_private(self) -> Seen {
        self.stop.store(true, Ordering::Relaxed);
        let mut all = Seen::new();
        for thread in self.threads {
            for (name, modes) in thread.join().expect("watches") {
                all.entry(name).or_default().extend(modes);
            }
        }
        for (name, modes) in &all {
            for mode in modes {
                assert_eq!(mode & 0o077, 0, "{name:?} had mode {mode:03o}");
            }
        }
        all
    }
}

/// `name` is the path in the directory watched, and empty for itself.
fn look_through(seen: &mut Seen, name: &str, path: &Path) {
    note(seen, name, path);
    // Fails for a file, and for what has gone meanwhile.
    for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
        let below = entry.file_name().to_string_lossy().into_owned();
        let below = if name.is_empty() {
            below
        } else {
            format!("{name}/{below}")
        };
        look_through(seen, &below, &entry.path());
    }
}

fn note(seen: &mut Seen, name: &str, path: &Path) {
    let Ok(found) = std::fs::symlink_metadata(path) else {
        return;
    };
    let mode = found.permissions().mode() & 0o777;
    if !seen.get(name).is_some_and(|modes| modes.contains(&mode)) {
        seen.entry(name.to_owned()).or_default().insert(mode);
    }
}
