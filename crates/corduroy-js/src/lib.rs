//! An add-on host that is not WebAssembly: JavaScript add-ons, run on `QuickJS`.
//!
//! **A prototype, promised to nobody** (F7 in `docs/open-questions.md`, decided and not yet
//! built; `docs/prototypes.md`, X36, says what it found). It is the proof the order of work
//! asks for: an add-on host built from the contract in `corduroy_core::add_on` alone, with
//! nothing taken from `corduroy-wasm`. The agent file reaches it by the switch
//! `js_add_ons = true` of its `[experimental]` table, which adds it to the command's
//! `Standard` as the kind `x-js`, and an `[[add-ons]]` entry with `runtime = "x-js"`.
//!
//! An add-on is a script that sets a global `addOn`:
//!
//! ```js
//! var addOn = {
//!   requires: ["fs-read"],                 // the capabilities it asks for
//!   activate(config) {                     // its configuration, parsed
//!     return { tools: [{ name: "read", description: "…", inputSchema: { type: "object" } }] };
//!   },
//!   callTool(name, input) {                // the input, parsed; returns text
//!     return host.fsRead.read(input.path);
//!   },
//! };
//! ```
//!
//! What it is held to:
//!
//! * **Only what it was granted is there.** The global `host` holds an object for each
//!   capability the add-on asked for and was granted, and nothing else. `QuickJS`'s own
//!   intrinsics reach no file, process or network; the two that reach outside the script,
//!   the clock (`Date`) and randomness (`Math.random`), are taken away, since `clock` and
//!   `random` are capabilities.
//! * **Every call is checked**, against the grant's scope and the protected paths, by the
//!   core's rules (`resolve`, `protects`, `Grants::check`); a refusal is recorded as
//!   `capability/denied`.
//! * **A call is bounded**: a call past [`Limits::call`] or [`Limits::memory_bytes`] ends
//!   the instance (a trap, `add-on/trapped`); the next call starts it again (`add-on/restarted`), up
//!   to [`Limits::restarts`], and then it is stopped (`add-on/stopped`).
//! * **A stop ends a call.** The current call is carried to the instance's thread, so a
//!   run asked to stop ends the call under way (`call::stopping`), with no trap.
//! * **It is never called back into while it runs**: one thread owns each instance and
//!   takes one call at a time, and the events a call raises are recorded once it returns,
//!   for the session the call served.
//!
//! Only `fs-read` (`host.fsRead.read`) is built. An add-on that asks for another capability
//! is refused when it is loaded, as the reference add-on host refuses an import it does not
//! have.

pub mod host;

pub use host::{BUILT, JsHost, Limits};
