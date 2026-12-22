//! What every add-on host keeps: the contract an add-on is held to, whatever loads it.
//!
//! An *add-on host* is an extension that loads code the person did not compile in (an
//! add-on), holds it to this contract, and sandboxes it however it can. `corduroy-wasm`, on
//! wasmtime, is the reference one; another engine, or a host that is not WebAssembly at all,
//! keeps the same rules by calling what is here. The add-on world (`wit/corduroy.wit`) is how
//! WebAssembly says the capabilities; what each one reaches and is scoped by is the contract,
//! and is the same for every add-on host.
//!
//! What is here:
//!
//! * the capabilities ([`CAPABILITIES`]), which registry each reaches ([`LENT`]), and which
//!   decision point decides its use ([`DECIDED_BY`], checked by [`gates_its_own`]);
//! * a grant passed on by a loader is within the loader's own ([`narrowed`]);
//! * a tool is `<add-on>__<tool>` until the agent file gives it a bare name ([`tool_name`]);
//! * where guards are held, an add-on answers only for the points it was declared to guard
//!   ([`undeclared`]; a prototype);
//! * an add-on's `state` is events it raises ([`STATE_SET`], [`STATE_REMOVE`]), which no
//!   other call may raise ([`is_state_topic`]), and a `message` is the harness's to write:
//!   what `events` refuses whatever its grant is one list ([`kept_topic`]);
//! * the events every add-on host raises ([`TRAPPED`], [`RESTARTED`], [`STOPPED`],
//!   [`MISSED`], [`CASCADE`], [`REQUESTED`], [`CAPABILITY_DENIED`]);
//! * with `std`: paths resolved before they are checked and kept from protected paths
//!   ([`resolve`], [`protects`]), waits on the outside world bounded ([`bounded`]), and the
//!   [`AddOnHost`] trait by which an add-on host is plugged in.
//!
//! A secret crosses to an add-on as a handle and is sent only where it says
//! ([`Secrets::may_go`](corduroy_backends::Secrets::may_go)); every load is asked of the
//! gates at [`ADD_ON_LOAD`], which each add-on [declares](share_points) as it is applied.
//!
//! It is a crate of its own because a harness with no add-on host never meets it, and
//! because the capabilities are what grows: a new one changes nothing in the core.

#![no_std]

extern crate alloc;
#[cfg(any(feature = "std", test))]
extern crate std;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use corduroy_core::{Context, Duplicate, Gates, Grants, Scope, TOOL_CALL};

#[cfg(feature = "std")]
mod hosts;
#[cfg(feature = "std")]
mod paths;

#[cfg(feature = "std")]
pub use hosts::{AddOnHost, Load, Loaded, bounded};
#[cfg(feature = "std")]
pub use paths::{protects, resolve, scope_key};

/// The capabilities, by the name each is granted under.
pub const CAPABILITIES: &[&str] = &[
    "fs-read", "fs-write", "kernel", "events", "log", "clock", "random", "tools", "state",
    "service", "add-ons", "llm", "secret", "http", "log-read", "session",
];

/// What an add-on may reach with no grant.
///
/// Each reaches nothing outside the add-on itself and the call it serves: `names`, what the
/// add-on's own tools go by, and `returned`, what the work of the tool call it serves came
/// to.
pub const UNGRANTED: &[&str] = &["names", "returned"];

/// The capabilities that reach a registry the host provides, and the name it is provided
/// under: an add-on that holds one needs that registry.
pub const LENT: &[(&str, &str)] = &[
    ("kernel", "kernels"),
    ("llm", corduroy_core::MODELS),
    ("secret", corduroy_backends::SECRETS),
    ("http", corduroy_backends::HTTP),
];

/// The decision point asked before an add-on loads another add-on.
///
/// Its request is JSON text: `{"loader", "name", "hash", "requires", "grants"}`, where
/// `hash` is the SHA-256 of the component's bytes in hex, `requires` the capabilities it
/// imports and `grants` maps each capability to `{"allow", "deny"}` as requested.
pub const ADD_ON_LOAD: &str = "add-on/load";

/// The decision point asked before a bare name goes to a tool that takes other input.
///
/// It is asked where the name goes to a tool other than the one that last held it, and the
/// new tool's input schema is not the same in shape as the one the model was shown under
/// the name. Its request is JSON text: `{"name", "tool", "was", "input_schema", "shown_schema"}`, the
/// name, the tool it would go to and the one that held it, and the two schemas. Unlike the
/// other points, the name does not move unless a gate allows it: with no gate's answer, it
/// is refused. Whatever moves the name asks here.
pub const TOOL_NAME: &str = "tool/name";

/// The decision points of the add-on contract, each with what is decided there.
pub const POINTS: [(&str, &str); 2] = [
    (ADD_ON_LOAD, "before an add-on loads another add-on"),
    (
        TOOL_NAME,
        "before a bare name goes to a tool whose input differs from the one that held it",
    ),
];

/// Declare the contract's decision points ([`POINTS`]) in `gates` on behalf of the add-on
/// behind `ctx`.
///
/// An add-on host calls it as it applies each add-on, before anything of the add-on's is
/// registered, so that an add-on may guard them and an agent with no add-on has neither.
///
/// # Errors
///
/// Returns [`Duplicate`] if a plugin that is no add-on declared one of them.
pub fn share_points(ctx: &mut Context<'_>, gates: &Gates) -> Result<(), Duplicate> {
    POINTS
        .iter()
        .try_for_each(|(point, description)| gates.share(ctx, *point, description))
}

/// For each decision point, the capability whose use is decided there. An add-on may not
/// gate a point and hold its capability: it would be asked about its own calls while
/// making them.
pub const DECIDED_BY: &[(&str, &str)] = &[(TOOL_CALL, "tools"), (ADD_ON_LOAD, "add-ons")];

/// The event recording that a capability was refused an add-on, by its grant or because
/// the path is protected.
pub const CAPABILITY_DENIED: &str = "capability/denied";

/// The event recording that an add-on asked for another to be loaded, once the gates
/// allowed it.
pub const REQUESTED: &str = "add-on/requested";

/// The event recording that a call into an add-on ended its instance.
pub const TRAPPED: &str = "add-on/trapped";

/// The event recording that an add-on was started again after a trap.
pub const RESTARTED: &str = "add-on/restarted";

/// The event recording that an add-on trapped too often and is stopped until reloaded.
pub const STOPPED: &str = "add-on/stopped";

/// The event recording that an event an add-on was to hear was dropped, its queue full.
pub const MISSED: &str = "add-on/missed";

/// The event recording that an add-on was not called for an event too far down a chain of
/// causes.
pub const CASCADE: &str = "add-on/cascade";

/// The event recording a write to an add-on's `state`.
pub const STATE_SET: &str = "state/set";

/// The event recording a key removed from an add-on's `state`.
pub const STATE_REMOVE: &str = "state/remove";

/// Whether `topic` is one only the `state` capability raises: an add-on's `state` is
/// rebuilt from these events, so `events` refuses them.
#[must_use]
pub fn is_state_topic(topic: &str) -> bool {
    topic.starts_with("state/")
}

/// The topic of what is said in a session, which only the harness writes.
pub const MESSAGE: &str = "message";

/// Why the `events` capability refuses `topic` whatever its grant says, if it does.
///
/// `state/*` is refused because an add-on's `state` is rebuilt from it, and [`MESSAGE`]
/// because a message's source is something the harness vouches for.
#[must_use]
pub fn kept_topic(topic: &str) -> Option<&'static str> {
    if is_state_topic(topic) {
        Some("`state/*` topics are raised by the `state` capability only")
    } else if topic == MESSAGE {
        Some("only the harness writes a `message`")
    } else {
        None
    }
}

/// What stands between an add-on's name and a tool's in the name the tool goes by.
///
/// It is what an MCP server's tools already have, and is made of characters every model API
/// takes in a tool's name.
pub const UNDER: &str = "__";

/// The longest name a tool may have: what the model APIs take.
pub const LONGEST: usize = 64;

/// Whether `name` is made of the characters a model API takes in a tool's name.
#[must_use]
pub fn plain(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// The add-on `add_on`'s tool `tool` by its full name, `<add-on>__<tool>`, whatever it goes
/// by.
#[must_use]
pub fn full_name(add_on: &str, tool: &str) -> String {
    format!("{add_on}{UNDER}{tool}")
}

/// The name the add-on `add_on`'s tool `tool` is registered under: `bare`, where the agent
/// file gives it one, or `<add-on>__<tool>`.
///
/// # Errors
///
/// Why the name could not be sent to a model, or could be read two ways, in words that
/// name the add-on.
pub fn tool_name(add_on: &str, tool: &str, bare: Option<&str>) -> Result<String, String> {
    if let Some(bare) = bare {
        if !plain(bare) || bare.len() > LONGEST {
            return Err(format!(
                "add-on `{add_on}`: its tool `{tool}` is to go by `{bare}`, and a model is sent \
                 a name of letters, digits, `-` and `_`, {LONGEST} at most"
            ));
        }
        return Ok(bare.into());
    }
    // A name the model could not be sent, or one that could be read two ways, is refused
    // here and not left for a provider to refuse at the first request.
    if !plain(add_on) || add_on.contains(UNDER) {
        return Err(format!(
            "add-on `{add_on}`: its tools are named `<add-on>{UNDER}<tool>`, so its own name \
             may hold letters, digits, `-` and single `_` only"
        ));
    }
    let name = full_name(add_on, tool);
    if name.len() > LONGEST {
        return Err(format!(
            "add-on `{add_on}`: its tool `{tool}` would be named `{name}`, which is longer \
             than the {LONGEST} characters a model is sent"
        ));
    }
    Ok(name)
}

/// The grant a loaded add-on gets for `capability`, asked for as `requested` by a loader
/// holding `held`: never more than the loader has.
///
/// # Errors
///
/// Why it cannot be granted: the loader does not hold `capability`, and the request is not
/// for an empty scope.
pub fn narrowed(capability: &str, requested: Scope, held: &Grants) -> Result<Scope, String> {
    match held.scope(capability) {
        Some(outer) => Ok(requested.within(outer)),
        None if requested.is_empty() => Ok(Scope::none()),
        None => Err(format!(
            "cannot grant `{capability}`: the loader does not hold it, so it can grant it only \
             with an empty scope"
        )),
    }
}

/// The first decision point among `points` whose capability the add-on also holds, as
/// `imports` says, with that capability: an add-on that gates it is refused.
#[must_use]
pub fn gates_its_own(
    points: &[String],
    imports: impl Fn(&str) -> bool,
) -> Option<(&'static str, &'static str)> {
    DECIDED_BY.iter().copied().find(|(point, capability)| {
        points.iter().any(|gated| gated == point) && imports(capability)
    })
}

/// The first of `points` an add-on answers for at activation that `declared` does not list:
/// one an add-on host that holds guards refuses it for.
///
/// **A prototype** of D13 and H19 in `docs/open-questions.md` (X39 in `docs/prototypes.md`):
/// a guard is known to be one before it starts, and one that answers for a point it was
/// not declared to guard does not start.
#[must_use]
pub fn undeclared<'a>(points: &'a [String], declared: &[String]) -> Option<&'a str> {
    points
        .iter()
        .map(String::as_str)
        .find(|point| !declared.iter().any(|listed| listed == point))
}

/// The capabilities among `requires` that `grants` does not hold.
#[must_use]
pub fn missing<'a>(requires: &'a [String], grants: &Grants) -> Vec<&'a str> {
    requires
        .iter()
        .map(String::as_str)
        .filter(|capability| !grants.has(capability))
        .collect()
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned;
    use alloc::vec;

    use super::*;

    #[test]
    fn a_tool_goes_by_its_bare_name_or_under_its_add_on() {
        assert_eq!(
            tool_name("pi-tools", "read", None).unwrap(),
            "pi-tools__read"
        );
        assert_eq!(tool_name("pi-tools", "read", Some("read")).unwrap(), "read");
        assert!(tool_name("pi__tools", "read", None).is_err());
        assert!(tool_name("pi-tools", "read", Some("a b")).is_err());
        assert!(tool_name("pi-tools", &"x".repeat(LONGEST), None).is_err());
    }

    #[test]
    fn a_grant_passed_on_is_within_the_loaders() {
        let held = Grants::none().grant("fs-read", Scope::subtree("/work"));
        let scope = narrowed("fs-read", Scope::any(), &held).unwrap();
        assert!(scope.permits("/work/a"));
        assert!(!scope.permits("/etc/passwd"));
        assert!(narrowed("kernel", Scope::any(), &held).is_err());
        assert!(narrowed("kernel", Scope::none(), &held).is_ok());
    }

    #[test]
    fn a_gate_may_not_hold_the_capability_it_decides() {
        let points = vec![TOOL_CALL.to_owned()];
        assert_eq!(
            gates_its_own(&points, |capability| capability == "tools"),
            Some((TOOL_CALL, "tools"))
        );
        assert_eq!(
            gates_its_own(&points, |capability| capability == "add-ons"),
            None
        );
    }

    #[test]
    fn a_guard_answers_only_for_the_points_it_was_declared_to_guard() {
        let points = vec![TOOL_CALL.to_owned(), ADD_ON_LOAD.to_owned()];
        assert_eq!(
            undeclared(&points, &[TOOL_CALL.to_owned()]),
            Some(ADD_ON_LOAD)
        );
        assert_eq!(undeclared(&points, &points), None);
        assert_eq!(undeclared(&[], &[]), None);
    }

    #[test]
    fn what_is_missing_is_what_is_required_and_not_granted() {
        let requires = vec!["fs-read".to_owned(), "kernel".to_owned()];
        let grants = Grants::none().grant("fs-read", Scope::any());
        assert_eq!(missing(&requires, &grants), ["kernel"]);
    }

    #[cfg(feature = "std")]
    #[test]
    fn the_lent_registries_are_the_ones_the_core_names() {
        assert!(LENT.contains(&("kernel", corduroy_backends::KERNELS)));
    }
}
