//! Services: calls from one plugin to another, in JSON text.
//!
//! The plugin tree already lets extensions share typed values: one plugin provides a
//! value under a name and others inject it. That cannot cross the WebAssembly boundary. A
//! [`Service`] can: it is called by name, with a method and a payload that are text (JSON by
//! convention), and it is told which plugin is calling. Extensions and add-ons both
//! register services in the [`Services`] registry and both call them, so a plugin can offer
//! an extension point of its own (an MCP plugin accepting server definitions, say) without
//! the core knowing about it.
//!
//! **Authority does not travel.** A service acts with the grants of the plugin that provides
//! it, not the caller's. Providing a service is therefore a deliberate grant of some of the
//! provider's power to whoever may call it; the caller's own grant decides which services
//! it may call, and the provider is told the caller's name and may refuse.

use alloc::format;
use alloc::string::String;
use core::error::Error;
use core::fmt;

use crate::registry::Registry;

/// Name under which the host provides the [`Services`] registry.
pub const SERVICES: &str = "services";

/// The topic recording a service call a plugin made through a checked path.
///
/// The add-on host's `service` capability and the loop's `Reach` write it:
/// `{"service", "method", "ok"}`, and `"error"` when it failed. Neither the payload nor the answer is recorded, as an HTTP
/// request's body is not: either may carry what the log must not.
pub const SERVICE_CALL: &str = "service/call";

/// The registry of every service plugins provide, by name.
pub type Services = Registry<dyn Service>;

/// Why a call to a service failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallError {
    /// No plugin provides the service, or it has no such method.
    Unknown(String),
    /// The service rejected the payload.
    InvalidInput(String),
    /// The service accepted the call but could not complete it.
    Failed(String),
    /// The caller may not make this call.
    Denied(String),
}

impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(what) => write!(f, "unknown: {what}"),
            Self::InvalidInput(reason) => write!(f, "invalid input: {reason}"),
            Self::Failed(reason) => write!(f, "call failed: {reason}"),
            Self::Denied(reason) => write!(f, "permission denied: {reason}"),
        }
    }
}

impl Error for CallError {}

/// Something plugins can call by name.
pub trait Service: Send + Sync {
    /// Answer `method` with `payload` on behalf of the plugin named `caller`.
    ///
    /// # Errors
    ///
    /// Returns a [`CallError`] if the method is unknown, the payload is invalid, the caller
    /// is refused or the call cannot complete.
    fn call(&self, caller: &str, method: &str, payload: &str) -> Result<String, CallError>;
}

impl<F> Service for F
where
    F: Fn(&str, &str, &str) -> Result<String, CallError> + Send + Sync,
{
    fn call(&self, caller: &str, method: &str, payload: &str) -> Result<String, CallError> {
        self(caller, method, payload)
    }
}

/// What the name of a service that is a loop begins with: `loop/<name>`.
///
/// `<name>` is the providing plugin's own, or `<plugin>/<what>`. The harness asks the service
/// what each step of a session with that loop does, and records what it does as that
/// plugin's.
pub const LOOP_SERVICE: &str = "loop/";

/// Whether the plugin `plugin` may provide the service `name`: a loop only under its own
/// name, since what the loop says and does is recorded under the name it has.
#[must_use]
pub fn may_provide(plugin: &str, name: &str) -> bool {
    name.strip_prefix(LOOP_SERVICE).is_none_or(|of| {
        of.strip_prefix(plugin)
            .is_some_and(|rest| rest.is_empty() || (rest.starts_with('/') && rest.len() > 1))
    })
}

/// Whether `name` can name a service or a method of one.
///
/// A name holds no `:`, which divides the two where a grant names one method
/// (`service:method`): with it, a service `a:b` and the method `b` of a service `a` would be
/// one resource.
#[must_use]
pub fn is_service_name(name: &str) -> bool {
    !name.contains(':')
}

impl Registry<dyn Service> {
    /// Call `method` of the service `name` with `payload`, as `caller`.
    ///
    /// # Errors
    ///
    /// Returns [`CallError::Unknown`] if nothing provides `name` or either name holds a `:`
    /// ([`is_service_name`]), or whatever the service returns.
    pub fn call(
        &self,
        caller: &str,
        name: &str,
        method: &str,
        payload: &str,
    ) -> Result<String, CallError> {
        if let Some(refused) = [name, method].into_iter().find(|it| !is_service_name(it)) {
            return Err(CallError::Unknown(format!(
                "`{refused}` holds a `:`, which no service's or method's name may"
            )));
        }
        // The registry lock is released before the service runs.
        self.get(name)
            .ok_or_else(|| CallError::Unknown(format!("no plugin provides the service `{name}`")))?
            .call(caller, method, payload)
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned;
    use alloc::string::ToString;
    use alloc::sync::Arc;

    use super::*;

    #[test]
    fn a_loop_is_provided_only_under_its_plugins_name() {
        for (name, may) in [
            ("loop/pair", true),
            ("loop/pair/red", true),
            ("loop/pair/", false),
            ("loop/paired", false),
            ("loop/other/red", false),
            ("compaction", true),
        ] {
            assert_eq!(may_provide("pair", name), may, "{name}");
        }
    }

    #[test]
    fn calls_reach_the_provider_with_the_callers_name() {
        let services = Services::new();
        let greeter: Arc<dyn Service> =
            Arc::new(|caller: &str, method: &str, payload: &str| match method {
                "greet" => Ok(format!("hello {payload}, from a call by {caller}")),
                _ => Err(CallError::Unknown(format!("method `{method}`"))),
            });
        services.insert("greeter", greeter).unwrap();

        assert_eq!(
            services.call("p", "greeter", "greet", "you"),
            Ok("hello you, from a call by p".to_owned())
        );
        assert_eq!(
            services
                .call("p", "greeter", "wave", "")
                .unwrap_err()
                .to_string(),
            "unknown: method `wave`"
        );
        assert_eq!(
            services.call("p", "missing", "greet", ""),
            Err(CallError::Unknown(
                "no plugin provides the service `missing`".to_owned()
            ))
        );
        assert_eq!(
            CallError::Denied("no".into()).to_string(),
            "permission denied: no"
        );
    }

    #[test]
    fn a_colon_divides_a_service_from_its_method_and_is_in_neither_name() {
        let services = Services::new();
        let any: Arc<dyn Service> =
            Arc::new(|_: &str, method: &str, _: &str| Ok::<_, CallError>(method.to_owned()));
        services.insert("a", Arc::clone(&any)).unwrap();
        services.insert("a:b", any).unwrap();

        assert_eq!(services.call("p", "a", "b", ""), Ok("b".to_owned()));
        for (name, method) in [("a:b", "c"), ("a", "b:c")] {
            assert!(matches!(
                services.call("p", name, method, ""),
                Err(CallError::Unknown(why)) if why.contains("holds a `:`")
            ));
        }
    }
}
