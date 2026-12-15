//! The methods of the control connection.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use goober_protocol::message::{ErrorBody, ErrorCode, Outcome};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::connection::AppOrigin;

type BoxedCall = Pin<Box<dyn Future<Output = Outcome> + Send>>;
type Handler = Arc<dyn Fn(AppOrigin, Value) -> BoxedCall + Send + Sync>;

/// Every method the app can call.
///
/// A handler takes an [`AppOrigin`] as its first argument, and one that does
/// not cannot be registered: it does not compile. Only a connection that
/// completed the app's handshake can make an `AppOrigin`, so there is no other
/// way to reach a handler.
#[derive(Default)]
pub struct Registry {
    methods: BTreeMap<&'static str, Handler>,
}

/// One method, as `--print-protocol` lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MethodInfo {
    pub name: &'static str,
    /// Who may call it.
    pub origin: &'static str,
}

impl Registry {
    /// Register `service.verb`.
    ///
    /// Requests on one connection reach their handlers in the order they were
    /// sent, and everything a handler does before it first waits is done before
    /// the next request is looked at. After that, handlers run side by side.
    ///
    /// # Panics
    ///
    /// On a name without a service, or one that is taken. Both are mistakes in
    /// the engine, and every start runs into them.
    pub fn method<P, R, F, Fut>(&mut self, name: &'static str, handler: F)
    where
        P: DeserializeOwned + Send + 'static,
        R: Serialize,
        F: Fn(AppOrigin, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, ErrorBody>> + Send + 'static,
    {
        assert!(name.contains('.'), "{name} must be service.verb");
        let handler = Arc::new(handler);
        let boxed = move |origin: AppOrigin, params: Value| -> BoxedCall {
            let handler = Arc::clone(&handler);
            Box::pin(async move {
                let params = match params {
                    Value::Null => Value::Object(Default::default()),
                    params => params,
                };
                // What is wrong with them is not repeated: the parser quotes
                // values, and a value can be a secret.
                let Ok(params) = serde_json::from_value(params) else {
                    let message = "the parameters do not fit the method";
                    return Outcome::Error(ErrorBody::new(ErrorCode::BadParams, message));
                };
                match handler(origin, params).await {
                    Ok(result) => serde_json::to_value(result)
                        .map_or_else(|_| internal_error(), Outcome::Result),
                    Err(err) => Outcome::Error(err),
                }
            })
        };
        match self.methods.entry(name) {
            Entry::Vacant(free) => free.insert(Arc::new(boxed)),
            Entry::Occupied(_) => panic!("{name} is registered twice"),
        };
    }

    /// All methods, sorted by name.
    pub fn methods(&self) -> Vec<MethodInfo> {
        let names = self.methods.keys();
        names
            .map(|name| MethodInfo {
                name,
                origin: AppOrigin::NAME,
            })
            .collect()
    }

    /// The part of each method name before the dot, sorted.
    pub(crate) fn services(&self) -> Vec<String> {
        let names = self.methods.keys();
        let mut services: Vec<_> = names
            .filter_map(|name| name.split_once('.'))
            .map(|(service, _)| service.to_owned())
            .collect();
        services.dedup();
        services
    }

    /// Prepare a call, with the method's registered name. `None` when there is
    /// no such method.
    pub(crate) fn call(
        &self,
        method: &str,
        origin: AppOrigin,
        params: Value,
    ) -> Option<(&'static str, Call)> {
        let (name, handler) = self.methods.get_key_value(method)?;
        Some((name, Call(handler(origin, params))))
    }
}

/// A running handler. A panic in it becomes an `internal` error and goes no
/// further.
pub(crate) struct Call(BoxedCall);

impl Future for Call {
    type Output = Outcome;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Outcome> {
        catch_unwind(AssertUnwindSafe(|| self.0.as_mut().poll(cx)))
            .unwrap_or_else(|_| Poll::Ready(internal_error()))
    }
}

pub(crate) fn internal_error() -> Outcome {
    Outcome::Error(ErrorBody::new(
        ErrorCode::Internal,
        "the engine failed to handle this; its log says more",
    ))
}

/// What the compiler must refuse. Each example differs from this one, which
/// compiles, in the one thing it is about:
///
/// ```
/// use goober_engine::{AppOrigin, Registry};
/// use goober_protocol::message::{Empty, ErrorBody};
///
/// let mut registry = Registry::default();
/// registry.method("demo.run", |_: AppOrigin, _: Empty| async {
///     Ok::<_, ErrorBody>(Empty {})
/// });
/// ```
///
/// A method without an origin:
///
/// ```compile_fail
/// use goober_engine::{AppOrigin, Registry};
/// use goober_protocol::message::{Empty, ErrorBody};
///
/// let mut registry = Registry::default();
/// registry.method("demo.run", |_: Empty| async {
///     Ok::<_, ErrorBody>(Empty {})
/// });
/// ```
///
/// A method that asks for something else in its place:
///
/// ```compile_fail
/// use goober_engine::{AppOrigin, Registry};
/// use goober_protocol::message::{Empty, ErrorBody};
///
/// let mut registry = Registry::default();
/// registry.method("demo.run", |_: Option<AppOrigin>, _: Empty| async {
///     Ok::<_, ErrorBody>(Empty {})
/// });
/// ```
///
/// Making an origin outside the connection module:
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
///
/// let origin = AppOrigin::new(1, 1);
/// ```
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
///
/// let origin = AppOrigin { connection: 1, request: 1 };
/// ```
///
/// Keeping one by copying it:
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
///
/// fn keep(origin: &AppOrigin) -> AppOrigin {
///     AppOrigin::clone(origin)
/// }
/// ```
///
/// Following the event log, which works like this:
///
/// ```
/// use goober_engine::{AppOrigin, Subscriptions};
///
/// async fn follow(all: &Subscriptions, origin: &AppOrigin) {
///     let _ = all.subscribe(origin, 0).await;
/// }
/// ```
///
/// and not without an origin, or with the number of somebody's connection:
///
/// ```compile_fail
/// use goober_engine::{AppOrigin, Subscriptions};
///
/// async fn follow(all: &Subscriptions, origin: &AppOrigin) {
///     let _ = all.subscribe(0).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::{AppOrigin, Subscriptions};
///
/// async fn follow(all: &Subscriptions, origin: &AppOrigin) {
///     let _ = all.subscribe(origin.connection(), 0).await;
/// }
/// ```
#[cfg(doctest)]
pub mod origin_enforced {}

#[cfg(test)]
mod tests {
    use goober_protocol::message::Empty;

    use super::*;

    async fn nothing(_: AppOrigin, _: Empty) -> Result<Empty, ErrorBody> {
        Ok(Empty {})
    }

    #[test]
    fn methods_and_services_are_listed() {
        let mut registry = Registry::default();
        registry.method("b.two", nothing);
        registry.method("a.one", nothing);
        registry.method("b.one", nothing);
        let names: Vec<_> = registry.methods().iter().map(|it| it.name).collect();
        assert_eq!(names, ["a.one", "b.one", "b.two"]);
        assert_eq!(registry.services(), ["a", "b"]);
    }

    #[test]
    #[should_panic(expected = "registered twice")]
    fn a_name_can_be_taken_once() {
        let mut registry = Registry::default();
        registry.method("a.one", nothing);
        registry.method("a.one", nothing);
    }

    #[test]
    #[should_panic(expected = "must be service.verb")]
    fn a_name_needs_a_service() {
        Registry::default().method("one", nothing);
    }
}
