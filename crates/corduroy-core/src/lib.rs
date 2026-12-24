//! The dependency-free core of the corduroy harness.
//!
//! The harness is plugin-first: this crate holds the few things that are *not* plugins. They
//! give plugins somewhere to live, a common language to work together in, and the guarantees
//! each may count on whatever else is plugged in. What some plugins share and no guarantee
//! depends on is in crates of its own: `corduroy-backends` (kernels, secrets, HTTP clients)
//! and `corduroy-add-on` (the contract every add-on host keeps).
//!
//! * [`context`]: the plugin tree. Everything a plugin sets up is an effect that is reverted
//!   when the plugin is unloaded, and plugins are activated and suspended as what they
//!   inject comes and goes. A plugin's name is its identity, and is its alone.
//! * [`capability`]: what an add-on may do. Add-ons start with no authority and are granted
//!   scoped capabilities.
//! * [`event`]: the append-only event stream that records a run and connects plugins. Events
//!   are committed in batches to a [`Log`] before anyone sees them, carry the time they were
//!   stored, and name the session they belong to. The core defines what a log is; stores live in other crates.
//! * [`registry`]: the one shape of every kind of contribution, a name to an implementation
//!   with one owner per name. Five kinds are the core's: [`tool`]s the model can call,
//!   [`prompt`] parts for the system prompt, [`gate`]s that decide whether something may
//!   happen, [`service`]s that other plugins call across the WebAssembly boundary, and the
//!   [`model`]s the loop asks, which only extensions contribute.
//! * [`message`]: what a conversation is made of: messages of text, images, thinking, tool
//!   calls and their results. corduroy's own shape, which providers convert to.
//! * [`call`]: the tool call a thread is serving, so that what it calls in turn knows the
//!   session, and can say the call waits for a signal.
//!
//! # Without the standard library
//!
//! The core is `no_std` and needs only an allocator (`alloc`), so it can be built for a
//! microcontroller. The `std` feature, on by default, adds what needs an operating system:
//! the standard library's locks, a current call per thread and the system clock. Built without it, the core takes its lock from the
//! `critical-section` feature, whose implementation the device provides; the [`call`] scope
//! is one for the whole program, which suits a single-threaded executor; and the stream reads
//! time only from a clock it is given ([`EventStream::with_clock`]). The target needs atomic
//! compare-and-swap, which `Arc` requires.
//!
//! Nothing here knows about WebAssembly or about any particular model. `corduroy-wasm`, the
//! reference add-on host, loads WebAssembly components as [`Plugin`]s, and
//! `corduroy-harness` assembles an agent loop.
//!
//! ```
//! use std::sync::Arc;
//! use corduroy_core::{App, FiberState, TOOLS, Tools, plugin_fn};
//!
//! let mut app = App::new();
//!
//! // This plugin injects `tools`, which nothing provides yet.
//! let greeter = app.plugin(plugin_fn("greeter", &[TOOLS], |ctx| {
//!     let _tools = ctx.injected::<Tools>(TOOLS)?;
//!     Ok(())
//! }));
//! assert_eq!(app.state(greeter), Some(&FiberState::Pending));
//!
//! // Providing it activates the plugin.
//! app.provide(TOOLS, Arc::new(Tools::new()))?;
//! assert_eq!(app.state(greeter), Some(&FiberState::Active));
//! # Ok::<(), corduroy_core::ContextError>(())
//! ```

#![no_std]

extern crate alloc;
#[cfg(any(feature = "std", test))]
extern crate std;

#[cfg(not(any(feature = "std", feature = "critical-section")))]
compile_error!(
    "corduroy-core needs a lock: enable the `std` feature, or `critical-section` without it"
);

pub mod call;
pub mod capability;
pub mod context;
pub mod event;
pub mod gate;
pub mod json;
pub mod message;
pub mod model;
pub mod pattern;
pub mod prompt;
pub mod registry;
pub mod service;
pub mod sync;
pub mod tool;

pub use capability::{Denied, Grants, Scope, SessionGrants};
pub use context::{
    App, Context, ContextError, Emitter, FiberId, FiberInfo, FiberState, FnPlugin, Plugin,
    PluginError, RESERVED_NAMES, Requests, plugin_fn,
};
pub use event::{
    Draft, Event, EventId, EventStream, ListenerId, Log, LogError, Query, SessionId, Source,
    listening,
};
pub use gate::{Asked, Asks, Decision, GATES, Gate, Gates, POINTS, TOOL_CALL, UNDECLARED, Verdict};
pub use message::{Message, Part, Role, ToolCall, ToolResult};
pub use model::{AUDIO, IMAGE, PDF, TEXT, VIDEO};
pub use model::{
    MODELS, Model, ModelError, ModelInfo, ModelReply, ModelRequest, Models, StopReason, Usage,
};
pub use pattern::Pattern;
pub use prompt::{PROMPTS, PromptPart, Prompts};
pub use registry::{Duplicate, Registry};
pub use service::{
    CallError, LOOP_SERVICE, SERVICE_CALL, SERVICES, Service, Services, is_service_name,
    may_provide,
};
pub use tool::{
    BYTES_PER_TOKEN, Content, Failure, FnTool, Keep, ResultBudget, Returned, TOOLS, Tool,
    ToolError, ToolOutput, ToolSpec, Tools, tool_fn,
};
