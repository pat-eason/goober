//! How the tests about pull requests put a stand-in in place of `gh`, and tell
//! the engine what time it is.

use std::path::PathBuf;
use std::time::Duration;

use goober_engine::pr_status::{Clock, Limits, Now, Places};
use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::message::{Empty, ErrorBody};
use goober_protocol::pr_status::PrFolder;
use serde::Deserialize;

/// Without these, everything takes as long as it wants.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Setup {
    /// Whether the login shell is asked.
    login: bool,
    folders: Vec<PathBuf>,
    #[serde(default = "long")]
    call_ms: u64,
    #[serde(default = "long")]
    grace_ms: u64,
    #[serde(default = "long")]
    linger_ms: u64,
    output: Option<usize>,
}

fn long() -> u64 {
    3_600_000
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Time {
    ran: u64,
    wall: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fresh {
    seconds: u64,
}

pub fn add_methods(context: &Context, registry: &mut Registry) {
    let clock = Clock::told(Now { ran: 0, wall: 0 });
    let service = context.pr_statuses.clone();
    let told = clock.clone();
    registry.method("test.pr", move |_: AppOrigin, it: Setup| {
        let ms = Duration::from_millis;
        service.set_places(Places {
            login: it.login,
            folders: it.folders,
        });
        service.set_limits(Limits {
            call: ms(it.call_ms),
            grace: ms(it.grace_ms),
            linger: ms(it.linger_ms),
            output: it.output.unwrap_or(Limits::default().output),
            shell: ms(long()),
        });
        service.set_clock(told.clone());
        async { Ok::<_, ErrorBody>(Empty {}) }
    });
    registry.method("test.pr_time", move |_: AppOrigin, it: Time| {
        clock.set(Now {
            ran: it.ran,
            wall: it.wall,
        });
        async { Ok::<_, ErrorBody>(Empty {}) }
    });
    let service = context.pr_statuses.clone();
    registry.method("test.pr_watching", move |_: AppOrigin, _: Empty| {
        let watching = service.watching();
        async move { Ok::<_, ErrorBody>(watching) }
    });
    // As the assistant will ask for it.
    let service = context.pr_statuses.clone();
    registry.method("test.pr_words", move |_: AppOrigin, it: PrFolder| {
        let service = service.clone();
        async move { service.status_in_words(it).await.map_err(ErrorBody::from) }
    });
    // From now on a look at a folder counts for this long.
    let service = context.work_overviews.clone();
    registry.method("test.work_fresh", move |_: AppOrigin, it: Fresh| {
        service.set_fresh(Duration::from_secs(it.seconds));
        async { Ok::<_, ErrorBody>(Empty {}) }
    });
}
