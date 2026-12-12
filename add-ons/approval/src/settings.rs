//! Shared by the add-on and its schema generator (X46).

use serde::{Deserialize, Serialize};

/// How much the agent may do without asking, after Goose's permission modes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(not(target_arch = "wasm32"), derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// Every call runs.
    Auto,
    /// Every call waits for a person.
    Approve,
    /// Calls to read-only tools run; the rest wait for a person.
    #[default]
    Smart,
    /// No call runs: the agent only talks.
    Chat,
}

/// Add-on configuration, from the host.
#[derive(Debug, Default, Deserialize, Serialize)]
#[cfg_attr(not(target_arch = "wasm32"), derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    /// The mode for tools on neither list.
    pub mode: Mode,
    /// Tools that always run, whatever the mode.
    pub allow: Vec<String>,
    /// Tools that never run, whatever the mode or the allow list.
    pub deny: Vec<String>,
}
