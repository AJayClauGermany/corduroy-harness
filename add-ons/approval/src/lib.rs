//! Permission modes for the model's tool calls, after Goose: a gate at `tool/call`.
//!
//! | Mode | Read-only tools | Other tools |
//! | --- | --- | --- |
//! | `auto` | run | run |
//! | `smart` (default) | run | wait for a person |
//! | `approve` | wait for a person | wait for a person |
//! | `chat` | refused | refused |
//!
//! Tools on the `allow` list always run and tools on the `deny` list never do, whatever the
//! mode; `deny` wins. Whether a tool only reads is what the tool itself declares, so `smart`
//! trusts every add-on's word for it: where an add-on's tools are not to be taken at their
//! word, use `approve`, or put those tools on the `deny` list.
//!
//! The add-on imports no capability: it holds no authority and only answers. Asking a person
//! is the harness's job; this add-on only says when to.
//!
//! A prototype (H21 in `docs/open-questions.md`; X47 in `docs/prototypes.md`): where the
//! agent file's switch `chat_commands` is on, the person may type `/mode` to see the mode and
//! `/mode <mode>` to change it. Only the person may: another plugin that asks is refused. The
//! change is kept in the instance's memory alone, so it lasts until corduroy ends or the
//! add-on starts again, and the mode is then the configured one.

mod policy;

use std::sync::{Mutex, MutexGuard, PoisonError};

use corduroy_guest::chat_commands::{self, Asked, CHAT_COMMANDS};
use corduroy_guest::{AddOn, AddOnInfo, CallError, ServiceCall, Verdict};
use policy::{Decision, Mode, Policy};
use serde::Deserialize;

/// The decision point this add-on guards.
const TOOL_CALL: &str = "tool/call";

/// The chat command that says the mode or changes it.
const MODE: &str = "mode";

static POLICY: Mutex<Option<Policy>> = Mutex::new(None);

fn policy() -> MutexGuard<'static, Option<Policy>> {
    POLICY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Say the mode, or change it to the one `rest` names.
fn mode(rest: &str) -> Result<String, CallError> {
    let mut policy = policy();
    let Some(policy) = policy.as_mut() else {
        return Err(CallError::Failed(
            "the approval gate was not activated".to_owned(),
        ));
    };
    if rest.is_empty() {
        return Ok(format!("{}: {}", policy.mode.name(), policy.mode.does()));
    }
    let Some(mode) = Mode::named(rest) else {
        let modes = Mode::ALL.map(Mode::name).join(", ");
        return Err(CallError::InvalidInput(format!("a mode is one of {modes}")));
    };
    policy.mode = mode;
    Ok(format!(
        "{}: {}, until corduroy ends or this add-on starts again",
        mode.name(),
        mode.does()
    ))
}

/// The part of a `tool/call` request this add-on reads.
#[derive(Deserialize)]
struct Call {
    tool: String,
    #[serde(rename = "read-only", default)]
    read_only: bool,
}

struct Approval;

impl AddOn for Approval {
    fn activate(config: String) -> Result<AddOnInfo, String> {
        let policy: Policy = corduroy_guest::config(&config)?;
        // A second activation of the same instance keeps the first policy.
        self::policy().get_or_insert(policy);
        Ok(AddOnInfo::new("approval", env!("CARGO_PKG_VERSION"))
            .guard(TOOL_CALL)
            .provide(CHAT_COMMANDS))
    }

    fn gate(point: String, request: String) -> Verdict {
        if point != TOOL_CALL {
            return Verdict::Allow;
        }
        // A request this add-on cannot read is one it cannot vouch for.
        let Ok(call) = serde_json::from_str::<Call>(&request) else {
            return Verdict::Deny("the approval gate could not read the call".to_owned());
        };
        let policy = policy();
        let Some(policy) = policy.as_ref() else {
            return Verdict::Deny("the approval gate was not activated".to_owned());
        };
        match policy.decide(&call.tool, call.read_only) {
            Decision::Allow => Verdict::Allow,
            Decision::Ask(reason) => Verdict::Ask(reason),
            Decision::Deny(reason) => Verdict::Deny(reason),
        }
    }

    fn handle_call(call: ServiceCall) -> Result<String, CallError> {
        match chat_commands::asked(&call)? {
            Asked::List => Ok(chat_commands::list([(
                MODE,
                Some("[auto|smart|approve|chat]"),
                "say which tool calls ask you, or change it",
            )])),
            Asked::Typed(typed) if typed.name == MODE => {
                mode(&typed.rest).map(|text| chat_commands::show(&text))
            }
            Asked::Typed(typed) => Err(CallError::Unknown(format!("command `{}`", typed.name))),
        }
    }
}

corduroy_guest::export!(Approval);
