//! What a plugin reaches outside the harness through.
//!
//! A tool that runs a command, an MCP server that is started, a provider that needs a key:
//! each reaches something the harness knows nothing of, through a *backend* another plugin
//! registered. There are three, each a trait and the registry of what implements it:
//!
//! * [`kernel`]: interpreters that keep state between calls, and the one way to start a
//!   process (with `std`);
//! * [`secret`]: credentials plugins use without seeing, sent only where they say;
//! * [`http`]: clients that send a request and follow no redirect.
//!
//! They are not in the core, because no guarantee the core makes depends on them: the loop
//! asks for none of them, and an agent that reaches nothing outside has none. They are one
//! crate, because plugins written apart have to agree on them, and the rules that come with
//! them (an empty environment for a kernel, where a secret may go) are written once.
//!
//! **The registries come with a plugin,** [`Backends`]. The host plugs it in, and whatever
//! [injects](corduroy_core::Plugin::inject) [`KERNELS`], [`SECRETS`] or [`HTTP`] starts once
//! it is there.
//!
//! ```
//! use std::sync::Arc;
//! use corduroy_backends::{Backends, SECRETS, Secret, Secrets};
//! use corduroy_core::{App, plugin_fn};
//!
//! let mut app = App::new();
//! let backends = Backends::new();
//! app.plugin(backends.clone());
//!
//! app.plugin(plugin_fn("token", &[SECRETS], |ctx| {
//!     let token: Arc<dyn Secret> = Arc::new(|| Ok("s3cret".to_owned()));
//!     ctx.injected::<Secrets>(SECRETS)?.register(ctx, "token", token)?;
//!     Ok(())
//! }));
//! assert_eq!(backends.secrets().names(), ["token"]);
//! ```

#![no_std]

extern crate alloc;
#[cfg(any(feature = "std", test))]
extern crate std;

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use corduroy_core::{Context, Plugin, PluginError};

pub mod http;
#[cfg(feature = "std")]
pub mod kernel;
pub mod secret;

pub use http::{HTTP, HttpClient, HttpClients, HttpRequest, HttpResponse};
#[cfg(feature = "std")]
pub use kernel::{Cell, KERNELS, Kernel, KernelError, Kernels, MAX_OUTPUT, Process, Spawn};
pub use secret::{SECRETS, Secret, Secrets};

/// The plugin that provides the backends' registries, and the host's hold on them.
///
/// A clone holds the same registries, so a host plugs one in and keeps another to look at
/// what was registered.
#[derive(Debug, Clone, Default)]
pub struct Backends {
    #[cfg(feature = "std")]
    kernels: Arc<Kernels>,
    secrets: Arc<Secrets>,
    http: Arc<HttpClients>,
}

impl Backends {
    /// Three registries with nothing in them.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The kernels plugins have registered.
    #[cfg(feature = "std")]
    #[must_use]
    pub const fn kernels(&self) -> &Arc<Kernels> {
        &self.kernels
    }

    /// The secrets plugins may use without seeing.
    #[must_use]
    pub const fn secrets(&self) -> &Arc<Secrets> {
        &self.secrets
    }

    /// The HTTP clients requests are sent through, by URL scheme.
    #[must_use]
    pub const fn http(&self) -> &Arc<HttpClients> {
        &self.http
    }
}

impl Plugin for Backends {
    fn name(&self) -> &'static str {
        "corduroy-backends"
    }

    fn inject(&self) -> Vec<String> {
        Vec::new()
    }

    fn apply(&mut self, ctx: &mut Context<'_>) -> Result<(), PluginError> {
        #[cfg(feature = "std")]
        ctx.provide(KERNELS, Arc::clone(&self.kernels))?;
        ctx.provide(SECRETS, Arc::clone(&self.secrets))?;
        ctx.provide(HTTP, Arc::clone(&self.http))?;
        Ok(())
    }
}
