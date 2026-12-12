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

mod policy;
mod settings;

use std::sync::OnceLock;

use corduroy_guest::{AddOn, AddOnInfo, Verdict};
use policy::Decision;
use serde::Deserialize;
use settings::Policy;

/// The decision point this add-on guards.
const TOOL_CALL: &str = "tool/call";

static POLICY: OnceLock<Policy> = OnceLock::new();

/// The part of a `tool/call` request this add-on reads.
#[derive(Deserialize)]
struct Call {
    tool: String,
    #[serde(rename = "read-only", default)]
    read_only: bool,
}

corduroy_guest::config_schema!();

struct Approval;

impl AddOn for Approval {
    fn activate(config: String) -> Result<AddOnInfo, String> {
        let policy: Policy = corduroy_guest::config(&config)?;
        // A second activation of the same instance keeps the first policy.
        let active = POLICY.get_or_init(|| policy);
        AddOnInfo::new("approval", env!("CARGO_PKG_VERSION"))
            .guard(TOOL_CALL)
            .effective_config(active)
    }

    fn gate(point: String, request: String) -> Verdict {
        if point != TOOL_CALL {
            return Verdict::Allow;
        }
        // A request this add-on cannot read is one it cannot vouch for.
        let Ok(call) = serde_json::from_str::<Call>(&request) else {
            return Verdict::Deny("the approval gate could not read the call".to_owned());
        };
        let Some(policy) = POLICY.get() else {
            return Verdict::Deny("the approval gate was not activated".to_owned());
        };
        match policy.decide(&call.tool, call.read_only) {
            Decision::Allow => Verdict::Allow,
            Decision::Ask(reason) => Verdict::Ask(reason),
            Decision::Deny(reason) => Verdict::Deny(reason),
        }
    }
}

corduroy_guest::export!(Approval);
