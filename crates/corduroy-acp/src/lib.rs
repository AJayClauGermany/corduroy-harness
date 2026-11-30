//! corduroy speaking the [Agent Client Protocol](https://agentclientprotocol.com), both ways.
//!
//! **A prototype, promised to nobody.** The protocol is how another harness is to be
//! connected (decided: `docs/design.md`, "What the freeze waits on"), and nothing of how
//! is built into what ships. This crate is one form of each side, to be tried:
//!
//! | Side | What it is | Here |
//! | --- | --- | --- |
//! | The agent | corduroy driven by a program that speaks the protocol: an editor, another harness, a script. A front end like any other: it records what the client does through [`Outside`](corduroy_harness::Outside), and the host drives. | [`agent()`] |
//! | The client | Another harness connected as a plugin: an extension that starts an agent through a kernel, hands it a task from a tool call that waits for a signal, shows its progress as events, passes a stop on, and puts what it asks permission for to the gates here. | [`connected()`] |
//!
//! `docs/prototypes.md` says what each found (X20 and X21), and which open questions each
//! is for: what a program that drives the command reads (H16), how an extension emits
//! an event for a session (B16), and the second of the four proofs the freeze waits on.
//!
//! The protocol is JSON-RPC 2.0, a message to a line, over the standard input and output
//! of the agent's process. This crate writes and reads it by hand, with `serde_json`: it
//! is small, and the protocol's own library would bring an executor the front end does not
//! need. It speaks the protocol's first version, and of that the part a harness needs to
//! hand work over: sessions, a prompt and its end, progress, a stop, and a question.
//! What it leaves out is listed with each side.

#![expect(
    clippy::multiple_crate_versions,
    reason = "`corduroy-harness`'s wasmtime dependency tree pulls several versions of shared crates"
)]

mod protocol;

pub use protocol::{
    AgentPlugin, Connect, ConnectedPlugin, DEFAULT_TIMEOUT, END, PERMISSION, POINT, Permissions,
    START, UPDATE, agent, connected,
};

/// The version of the protocol both sides speak.
pub const PROTOCOL_VERSION: u64 = 1;
