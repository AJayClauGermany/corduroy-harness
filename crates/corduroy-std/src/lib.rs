//! The standard extensions: what the shipped `corduroy` command carries over the core and the
//! loop, for an ordinary computer running macOS, Windows or Linux.
//!
//! The core (`corduroy-core`) and the loop (`corduroy-harness`) need no operating system;
//! this crate is everything that does, put together for the systems most people have:
//!
//! | Part | From | What it is |
//! | --- | --- | --- |
//! | The loop's executor | tokio, through the harness's `tokio` feature | tool calls on a thread pool |
//! | The event log | [`jsonl`] | a JSON Lines file in the workspace |
//! | Kernels | [`shell`] | a persistent shell: POSIX (`sh`, `bash`) or PowerShell (on every Windows) |
//! | Outbound HTTP | [`http`] | the client behind the `http` capability, which never follows redirects |
//! | Compaction | [`compaction`] | the layer that puts a summary in place of the start of a long conversation, where a plugin provides the `compaction` service |
//! | Models | [`providers`] | Anthropic, OpenAI-compatible, Ollama and others |
//! | MCP | [`mcp`] | MCP servers' tools, over standard input and output or HTTP |
//! | Secrets | [`extension::KEYRING_SECRET`], [`extension::ENV_SECRET`], [`extension::CHATGPT_SECRET`] | credentials kept in the system's keyring ([`keyring`], put there with a [`Keep`]), read from the environment, or a `ChatGPT` plan signed in to through the browser ([`chatgpt`], [`sign_in`]); never handed to a plugin |
//! | Add-ons | [`wasm`], by [`add_on_host`] | WebAssembly components plugged in as files, each holding only the capabilities it was granted: the reference add-on host, the kind `wasm` |
//!
//! [`Standard`] is that set as one value, made of parts that can each be swapped: the
//! extension kinds an agent file can ask for (kernels among them), the extensions every agent
//! gets, how the event log is stored, the keyring secrets are kept in, and the add-on hosts
//! add-ons are loaded by (none, and add-ons are not loaded at all). A command for
//! another kind of machine starts from [`Standard::new`] and changes the parts that do not fit,
//! or leaves this crate out and brings its own, over the same core and loop.
//!
//! ```
//! use corduroy_std::{Extensions, Standard};
//!
//! // The standard set, without add-ons and with a kernel kind of one's own.
//! let standard = Standard::new().without_add_ons().with_kinds(
//!     &Extensions::none().kind("sandbox-kernel", |_asked| Err("not built here".into())),
//! );
//! assert!(!standard.add_ons());
//! assert_eq!(
//!     standard.kinds().kernel_kinds(),
//!     ["confined", "powershell", "sandbox", "shell"]
//! );
//! ```

#![expect(
    clippy::multiple_crate_versions,
    reason = "the wasmtime and oi-kit dependency trees each pull several versions of shared crates"
)]

pub mod add_on_host;
pub mod compaction;
pub mod extension;
pub mod nudges;
pub mod places;
pub mod secrets;
pub mod sign_in;

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use add_on_host::MakeHost;
pub use corduroy_chatgpt as chatgpt;
use corduroy_harness::core::{Event, EventStream, LogError, SessionId};
pub use corduroy_harness::wasm;
pub use corduroy_http as http;
pub use corduroy_jsonl as jsonl;
pub use corduroy_keyring as keyring;
use corduroy_keyring::Keyring;
pub use corduroy_mcp as mcp;
pub use corduroy_page as page;
pub use corduroy_providers as providers;
pub use corduroy_shell as shell;
pub use extension::{
    Asked, Built, CHATGPT_SECRET, COMPACTION_LAYER, ENV_SECRET, Extensions, KEYRING_SECRET, MCP,
    NUDGES, OLD_KEYRING, PAGE, kernel_kind, secret_kind,
};
pub use places::{DATA_DIR, Places};
pub use secrets::{Keep, State};
pub use sign_in::SignIn;

/// Opens the event log kept at a path.
type OpenLog = dyn Fn(&Path) -> Result<EventStream, String> + Send + Sync;

/// Reads the events of the event log kept at a path, alongside whatever process writes it.
type ReadLog = dyn Fn(&Path) -> Result<Vec<Event>, String> + Send + Sync;

/// Removes a session, with the sessions it started, from the event log kept at a path.
type RemoveSession = dyn Fn(&Path, &SessionId) -> Result<Vec<SessionId>, String> + Send + Sync;

/// The standard extensions, as parts that can each be swapped. See the [crate documentation](crate).
#[derive(Clone)]
pub struct Standard {
    kinds: Extensions,
    defaults: Vec<String>,
    log: Arc<OpenLog>,
    read: Arc<ReadLog>,
    remove: Arc<RemoveSession>,
    sign_ins: BTreeMap<String, Arc<dyn SignIn>>,
    keeps: BTreeMap<String, Arc<dyn Keep>>,
    states: BTreeMap<String, Arc<secrets::Stand>>,
    keyring: Arc<dyn Keyring>,
    add_on_hosts: BTreeMap<String, Arc<MakeHost>>,
}

impl fmt::Debug for Standard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Standard")
            .field("kinds", &self.kinds)
            .field("defaults", &self.defaults)
            .field("keyring", &self.keyring.name())
            .field(
                "add_on_hosts",
                &self.add_on_hosts.keys().collect::<Vec<_>>(),
            )
            .finish_non_exhaustive()
    }
}

impl Default for Standard {
    fn default() -> Self {
        Self::new()
    }
}

impl Standard {
    /// The standard set: the [built-in kinds](Extensions::builtin), the HTTP client and the
    /// [compaction layer](compaction) for every agent, the event log in a JSON Lines file, the system's keyring, and add-ons by
    /// the reference add-on host ([`add_on_host::WASM`]).
    #[must_use]
    pub fn new() -> Self {
        let env: Arc<secrets::Stand> = Arc::new(secrets::env_state);
        let bare = Self {
            kinds: Extensions::none(),
            defaults: vec!["http-client".to_owned(), COMPACTION_LAYER.to_owned()],
            log: Arc::new(|path| jsonl::open(path).map_err(|error| error.to_string())),
            read: Arc::new(|path| jsonl::read(path).map_err(|error| error.to_string())),
            remove: Arc::new(|path, session| {
                let removed = jsonl::remove(path, |events| {
                    corduroy_harness::removal(events, session)
                        .map(|removal| (removal.sessions, removal.markers))
                        .map_err(|error| LogError::new(error.to_string()))
                });
                removed
                    .map(|sessions| sessions.into_iter().collect())
                    .map_err(|error| error.to_string())
            }),
            sign_ins: BTreeMap::new(),
            keeps: BTreeMap::new(),
            states: BTreeMap::from([(ENV_SECRET.to_owned(), env)]),
            keyring: Arc::new(keyring::Missing::new("none was named")),
            add_on_hosts: BTreeMap::new(),
        };
        bare.with_kinds(&Extensions::builtin())
            .with_keyring(keyring::Os::new())
            .with_add_on_host(add_on_host::WASM, add_on_host::wasm_host)
    }

    /// Keep secrets in `keyring`, not in the system's own: the values of
    /// [`KEYRING_SECRET`] entries, and the sign-ins of [`CHATGPT_SECRET`] entries that do not
    /// say `keep = "file"`. The kinds, how a value is put in, how a person signs in and how
    /// each stands all read it from then on, so name it after any kinds of one's own that
    /// go by those names.
    #[must_use]
    pub fn with_keyring(mut self, keyring: impl Keyring + 'static) -> Self {
        let keyring: Arc<dyn Keyring> = Arc::new(keyring);
        self.kinds = self.kinds.keeping_in(&keyring);
        let chatgpt = sign_in::ChatGptSignIn::new(Arc::clone(&keyring));
        self.sign_ins
            .insert(CHATGPT_SECRET.to_owned(), Arc::new(chatgpt));
        let keep = secrets::InKeyring::new(Arc::clone(&keyring));
        self.keeps.insert(KEYRING_SECRET.to_owned(), Arc::new(keep));
        let (items, sign_ins) = (Arc::clone(&keyring), Arc::clone(&keyring));
        let kept: Arc<secrets::Stand> =
            Arc::new(move |asked| secrets::keyring_state(asked, &*items));
        let signed: Arc<secrets::Stand> =
            Arc::new(move |asked| secrets::chatgpt_state(asked, &sign_ins));
        self.states.insert(KEYRING_SECRET.to_owned(), kept);
        self.states.insert(CHATGPT_SECRET.to_owned(), signed);
        self.keyring = keyring;
        self
    }

    /// The keyring secrets are kept in.
    #[must_use]
    pub fn keyring(&self) -> &Arc<dyn Keyring> {
        &self.keyring
    }

    /// Put in, and take out, the value of extensions of the kind `kind` with `keep`, in
    /// place of how it was done before, if it was.
    #[must_use]
    pub fn with_keep(mut self, kind: impl Into<String>, keep: impl Keep + 'static) -> Self {
        self.keeps.insert(kind.into(), Arc::new(keep));
        self
    }

    /// How a person puts in the value of extensions of the kind `kind`, if that kind's
    /// value is put in at all.
    #[must_use]
    pub fn keep(&self, kind: &str) -> Option<&Arc<dyn Keep>> {
        self.keeps.get(kind).filter(|_| self.kinds.has(kind))
    }

    /// Say how a secret of the kind `kind` stands with `stand`, in place of how it was said
    /// before, if it was.
    #[must_use]
    pub fn with_state(
        mut self,
        kind: impl Into<String>,
        stand: impl Fn(&Asked<'_>) -> State + Send + Sync + 'static,
    ) -> Self {
        self.states.insert(kind.into(), Arc::new(stand));
        self
    }

    /// How the secret of the entry `asked`, of the kind `kind`, stands: whether its value
    /// can be had, without the value. `None` if the kind does not say.
    #[must_use]
    pub fn state(&self, kind: &str, asked: &Asked<'_>) -> Option<State> {
        let stand = self.states.get(kind).filter(|_| self.kinds.has(kind))?;
        Some(stand(asked))
    }

    /// Sign in for extensions of the kind `kind` with `sign_in`, in place of how it was done
    /// before, if it was.
    #[must_use]
    pub fn with_sign_in(mut self, kind: impl Into<String>, sign_in: impl SignIn + 'static) -> Self {
        self.sign_ins.insert(kind.into(), Arc::new(sign_in));
        self
    }

    /// How a person signs in for extensions of the kind `kind`, if that kind needs it.
    #[must_use]
    pub fn sign_in(&self, kind: &str) -> Option<&Arc<dyn SignIn>> {
        self.sign_ins.get(kind).filter(|_| self.kinds.has(kind))
    }

    /// Add the kinds of `kinds`, replacing those of the same name.
    #[must_use]
    pub fn with_kinds(mut self, kinds: &Extensions) -> Self {
        self.kinds = self.kinds.merged(kinds);
        self
    }

    /// Without the kind `name`, nor loading it for every agent.
    #[must_use]
    pub fn without_kind(mut self, name: &str) -> Self {
        self.kinds = self.kinds.without(name);
        self.defaults.retain(|kind| kind != name);
        self
    }

    /// Load an extension of the kind `name`, with no configuration and named like the kind,
    /// for every agent, before what its agent file asks for.
    #[must_use]
    pub fn always(mut self, name: impl Into<String>) -> Self {
        let name = name.into();
        if !self.defaults.contains(&name) {
            self.defaults.push(name);
        }
        self
    }

    /// Keep the event log with `open`, which opens (or creates) the log at a path and returns
    /// the stream over it, rather than in a JSON Lines file. Such a log cannot have sessions
    /// removed from it unless [`with_removal`](Self::with_removal) says how, nor be read
    /// alongside its writer unless [`with_reading`](Self::with_reading) does.
    #[must_use]
    pub fn with_log(
        mut self,
        open: impl Fn(&Path) -> Result<EventStream, String> + Send + Sync + 'static,
    ) -> Self {
        self.log = Arc::new(open);
        self.read = Arc::new(|_| {
            Err("this event log cannot be read while another process has it open".to_owned())
        });
        self.remove = Arc::new(|_, _| Err("this event log cannot remove sessions".to_owned()));
        self
    }

    /// Read the event log with `read`, which returns the events of the log at a path without
    /// changing it, while another process may be writing it: every commit stored whole, in
    /// order.
    #[must_use]
    pub fn with_reading(
        mut self,
        read: impl Fn(&Path) -> Result<Vec<Event>, String> + Send + Sync + 'static,
    ) -> Self {
        self.read = Arc::new(read);
        self
    }

    /// Remove sessions from the event log with `remove`, which takes a session, and every
    /// session started from it, out of the log at a path, leaving a marker for each, and
    /// returns the sessions it removed. `corduroy_harness::removal` says which sessions and
    /// what the markers are, so that every store removes the same.
    #[must_use]
    pub fn with_removal(
        mut self,
        remove: impl Fn(&Path, &SessionId) -> Result<Vec<SessionId>, String> + Send + Sync + 'static,
    ) -> Self {
        self.remove = Arc::new(remove);
        self
    }

    /// Load no add-ons: no add-on host at all, so an agent file that lists an enabled
    /// `[[add-ons]]` entry is refused.
    #[must_use]
    pub fn without_add_ons(mut self) -> Self {
        self.add_on_hosts.clear();
        self
    }

    /// Load add-ons whose entry says `runtime = "<kind>"` with the add-on host `make` makes,
    /// in place of the one of that kind, if there was one. The kind [`add_on_host::WASM`] is
    /// what an entry with no `runtime` is loaded by.
    #[must_use]
    pub fn with_add_on_host(
        mut self,
        kind: impl Into<String>,
        make: impl Fn(&add_on_host::Setup) -> add_on_host::Made + Send + Sync + 'static,
    ) -> Self {
        self.add_on_hosts.insert(kind.into(), Arc::new(make));
        self
    }

    /// Without the add-on host of the kind `kind`.
    #[must_use]
    pub fn without_add_on_host(mut self, kind: &str) -> Self {
        self.add_on_hosts.remove(kind);
        self
    }

    /// The kinds of add-on host an entry's `runtime` may name, in order.
    #[must_use]
    pub fn add_on_hosts(&self) -> Vec<&str> {
        self.add_on_hosts.keys().map(String::as_str).collect()
    }

    /// Make the add-on host of the kind `kind`, as `setup` says. `None` if this set has no
    /// add-on host of that kind.
    ///
    /// # Errors
    ///
    /// Why the add-on host could not be made.
    #[must_use]
    pub fn add_on_host(&self, kind: &str, setup: &add_on_host::Setup) -> Option<add_on_host::Made> {
        self.add_on_hosts.get(kind).map(|make| make(setup))
    }

    /// The extension kinds an agent file can ask for.
    #[must_use]
    pub const fn kinds(&self) -> &Extensions {
        &self.kinds
    }

    /// The kinds loaded for every agent, in order.
    #[must_use]
    pub fn defaults(&self) -> &[String] {
        &self.defaults
    }

    /// Whether add-ons are loaded: whether there is an add-on host at all.
    #[must_use]
    pub fn add_ons(&self) -> bool {
        !self.add_on_hosts.is_empty()
    }

    /// Open the event log at `path`.
    ///
    /// # Errors
    ///
    /// Why the log could not be opened.
    pub fn open_log(&self, path: &Path) -> Result<EventStream, String> {
        (self.log)(path)
    }

    /// The events of the event log at `path`, read alongside the process that writes it, if
    /// one does, and changing nothing.
    ///
    /// # Errors
    ///
    /// Why the log could not be read: it is not there, or not a log, or this store cannot be
    /// read alongside its writer (on Windows the JSON Lines file cannot while it is open).
    pub fn read_log(&self, path: &Path) -> Result<Vec<Event>, String> {
        (self.read)(path)
    }

    /// Remove `session`, and every session started from it, from the event log at `path`,
    /// between runs. Returns the sessions removed.
    ///
    /// # Errors
    ///
    /// Why nothing was removed: the log has no such session, is open elsewhere, or cannot
    /// have sessions removed.
    pub fn remove_session(
        &self,
        path: &Path,
        session: &SessionId,
    ) -> Result<Vec<SessionId>, String> {
        (self.remove)(path, session)
    }
}
