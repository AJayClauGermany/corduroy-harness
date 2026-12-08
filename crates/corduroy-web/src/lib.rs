//! The core and the loop in a web page.
//!
//! **A prototype, promised to nobody** (P14 and G26 in `docs/open-questions.md`;
//! `docs/prototypes.md`, X40, says what it found). Built for `wasm32-unknown-unknown` and
//! bound to JavaScript by `wasm-bindgen`, it runs the harness's own loop inside a web page, with
//! everything the operating system gave on a desktop handed in by the web page instead:
//!
//! * **the model**, an object whose `complete` takes a request in the chat-completions
//!   shape and returns a promise of the reply ([`chat`]), so that a model running in the
//!   browser (`WebLLM`, transformers.js) or an endpoint the web page simulates plugs in alike;
//! * **the clock**, the web page's (`Date.now`): the harness is built without the standard
//!   library, whose clock and threads are not there in a browser;
//! * **the log**, an object whose `commit` keeps each commit before anyone sees it, and the
//!   events kept, to open the agent over again ([`record`]);
//! * **extensions** written in JavaScript: tools, prompt parts and gates ([`Agent::extension`]).
//!   A tool that answers with a promise waits for a signal, so the run waits in the log
//!   and goes on once the promise settles ([`bridge`]): nothing in the loop blocks the web page;
//! * **secrets**, whose values the web page keeps (in `sessionStorage`), held to their host
//!   names by the core's `Secrets` ([`Agent::secret_for`]).
//!
//! What is not here: the WebAssembly add-on host (wasmtime does not run in a browser), the
//! kernels (a shell is a tool of the web page's), and the standard set. `web/` in the repository
//! is the JavaScript side: a workspace in memory, just-bash as `bash`, the secrets in
//! `sessionStorage`, and an add-on host on the browser's own WebAssembly engine.

// The duplicates are wasmtime's: the root workspace resolves the loop with its add-on host,
// though this crate builds it without.
#![expect(
    clippy::multiple_crate_versions,
    reason = "duplicates in wasmtime's tree, resolved across the root workspace"
)]

pub mod agent;
pub mod bridge;
pub mod chat;
pub mod record;

pub use agent::Agent;
