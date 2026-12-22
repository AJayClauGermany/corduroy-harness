//! The dependency-free core of the corduroy harness.
//!
//! The harness is plugin-first: this crate holds the few things that are *not* plugins, and
//! they exist to give plugins somewhere to live.
//!
//! * [`context`]: the plugin tree. Everything a plugin sets up is an effect that is reverted
//!   when the plugin is unloaded, and plugins are activated and suspended as what they
//!   inject comes and goes. A plugin's name is its identity, and is its alone.
//! * [`capability`]: what an add-on may do. Add-ons start with no authority and are granted
//!   scoped capabilities.
//! * [`add_on`]: what every add-on host keeps, whatever it loads add-ons with: the
//!   capabilities, how a grant is passed on, how tools are named, the add-on events, and
//!   (with `std`) protected paths, bounded waits and the [`AddOnHost`](add_on::AddOnHost)
//!   trait an add-on host implements.
//! * [`event`]: the append-only event stream that records a run and connects plugins. Events
//!   are committed in batches to a [`Log`] before anyone sees them, carry the time they were
//!   stored, and name the session they belong to. The core defines what a log is; stores live in other crates.
//! * [`registry`]: the one shape of every kind of contribution, a name to an implementation
//!   with one owner per name. The kinds come in two groups:
//!   * the **harness kinds**, which the loop consumes and add-ons can contribute:
//!     [`tool`]s the model can call, [`prompt`] parts for the system prompt, [`gate`]s that
//!     decide whether something may happen, and [`service`]s that other plugins call across
//!     the WebAssembly boundary;
//!   * the **capability backends**, which only extensions contribute and which are here
//!     because each is a choke point the add-on host's capabilities pass through:
//!     [`model`]s (which the loop asks too), [`kernel`]s that keep state between calls and
//!     start every process, and [`secret`]s plugins use without seeing.
//!
//!   The HTTP clients the `http` capability sends through are not a kind: they are part of
//!   the add-on contract ([`add_on::http`]), in the core for its no-redirect rule.
//! * [`message`]: what a conversation is made of: messages of text, images, thinking, tool
//!   calls and their results. corduroy's own shape, which providers convert to.
//! * [`call`]: the tool call a thread is serving, so that what it calls in turn knows the
//!   session, and can say the call waits for a signal.
//!
//! # Without the standard library
//!
//! The core is `no_std` and needs only an allocator (`alloc`), so it can be built for a
//! microcontroller. The `std` feature, on by default, adds what needs an operating system:
//! the standard library's locks, a current call per thread, the system clock, and [`kernel`]s
//! with the processes they start. Built without it, the core takes its lock from the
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

pub mod add_on;
pub mod call;
pub mod capability;
pub mod context;
pub mod event;
pub mod gate;
pub mod json;
#[cfg(feature = "std")]
pub mod kernel;
pub mod message;
pub mod model;
pub mod pattern;
pub mod prompt;
pub mod registry;
pub mod secret;
pub mod service;
pub mod sync;
pub mod tool;

pub use add_on::http::{HTTP, HttpClient, HttpClients, HttpRequest, HttpResponse};
pub use capability::{Denied, Grants, Scope};
pub use context::{
    App, Context, ContextError, Emitter, FiberId, FiberInfo, FiberState, FnPlugin, Plugin,
    PluginError, RESERVED_NAMES, Requests, plugin_fn,
};
pub use event::{
    Draft, Event, EventId, EventStream, ListenerId, Log, LogError, Query, SessionId, Source,
    listening,
};
pub use gate::{
    ADD_ON_LOAD, Asked, Asks, Decision, GATES, Gate, Gates, POINTS, TOOL_CALL, TOOL_NAME,
    UNDECLARED, Verdict,
};
#[cfg(feature = "std")]
pub use kernel::{Cell, KERNELS, Kernel, KernelError, Kernels, MAX_OUTPUT, Process, Spawn};
pub use message::{Message, Part, Role, ToolCall, ToolResult};
pub use model::{AUDIO, IMAGE, PDF, TEXT, VIDEO};
pub use model::{
    MODELS, Model, ModelError, ModelInfo, ModelReply, ModelRequest, Models, StopReason, Usage,
};
pub use pattern::Pattern;
pub use prompt::{PROMPTS, PromptPart, Prompts};
pub use registry::{Duplicate, Registry};
pub use secret::{SECRETS, Secret, Secrets};
pub use service::{CallError, SERVICE_CALL, SERVICES, Service, Services, is_service_name};
pub use tool::{
    BYTES_PER_TOKEN, Content, Failure, FnTool, Keep, ResultBudget, Returned, TOOLS, Tool,
    ToolError, ToolOutput, ToolSpec, Tools, tool_fn,
};
