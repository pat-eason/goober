//! The engine itself.

use goober_protocol::message::{Empty, ErrorBody};

use crate::connection::AppOrigin;
use crate::registry::Registry;

pub(super) fn register(registry: &mut Registry) {
    registry.method("engine.ping", ping);
}

/// Answers, which is all there is to it.
async fn ping(_origin: AppOrigin, _params: Empty) -> Result<Empty, ErrorBody> {
    Ok(Empty {})
}
