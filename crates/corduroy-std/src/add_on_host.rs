//! The add-on hosts of the standard set, by kind: what an `[[add-ons]]` entry's `runtime`
//! names.
//!
//! An add-on host is an extension that loads add-ons and holds them to the contract
//! `corduroy_core::add_on` writes down. The standard set ships one, [`WASM`]: `corduroy-wasm`
//! on wasmtime, the reference add-on host. A command of one's own swaps it or adds another
//! with [`Standard::with_add_on_host`](crate::Standard::with_add_on_host).

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use corduroy_harness::core::add_on::AddOnHost;
use corduroy_harness::wasm::WasmRuntime;

/// The kind of the reference add-on host, and the `runtime` of an entry that names none.
pub const WASM: &str = "wasm";

/// An add-on host made for one agent, or why it could not be.
pub type Made = Result<Arc<dyn AddOnHost>, String>;

/// Makes an add-on host of one kind for one agent, from where that agent's add-ons run.
pub type MakeHost = dyn Fn(&Setup) -> Made + Send + Sync;

/// What an add-on host is made with for one agent: where relative paths start, what no
/// add-on may reach, and where compiled code may be kept.
#[derive(Clone)]
#[non_exhaustive]
pub struct Setup {
    /// Where an add-on's relative paths start: the workspace.
    pub root: PathBuf,
    /// Paths out of reach of every add-on, whatever its grant says: the log, the agent file,
    /// what is the person's own.
    pub protected: Vec<PathBuf>,
    /// Where an add-on host may keep what it compiled, for later processes.
    pub cache: Option<PathBuf>,
}

impl fmt::Debug for Setup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Setup")
            .field("root", &self.root)
            .field("protected", &self.protected)
            .field("cache", &self.cache)
            .finish()
    }
}

impl Setup {
    /// Add-ons whose relative paths start at `root`, with nothing protected and no cache.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            protected: Vec::new(),
            cache: None,
        }
    }

    /// With `path` out of every add-on's reach.
    #[must_use]
    pub fn protect(mut self, path: impl Into<PathBuf>) -> Self {
        self.protected.push(path.into());
        self
    }

    /// Keeping compiled code in `dir`.
    #[must_use]
    pub fn cache(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cache = Some(dir.into());
        self
    }
}

/// The reference add-on host made as `setup` says.
///
/// # Errors
///
/// Why the engine could not be started, or its cache opened.
pub fn wasm_runtime(setup: &Setup) -> Result<WasmRuntime, String> {
    let runtime = setup
        .cache
        .as_ref()
        .map_or_else(WasmRuntime::new, |cache| WasmRuntime::cached(cache.clone()))
        .map_err(|error| error.to_string())?
        .with_root(&setup.root);
    Ok(setup.protected.iter().fold(runtime, WasmRuntime::protect))
}

/// [`wasm_runtime`], as an add-on host of the kind [`WASM`].
///
/// # Errors
///
/// As [`wasm_runtime`].
pub fn wasm_host(setup: &Setup) -> Made {
    Ok(Arc::new(wasm_runtime(setup)?))
}
