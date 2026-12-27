//! The host side of each capability: what actually happens when an add-on calls an import.
//!
//! Every function here follows the same shape: work out which resource the add-on is asking
//! for, check it against the add-on's grants, then do the work. A refusal is reported to the
//! add-on as `denied` and recorded on the event stream as `capability/denied`.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use corduroy_add_on::ADD_ON_LOAD;
use corduroy_add_on::{
    self as contract, AddOnHost, CAPABILITY_DENIED, Load, REQUESTED, STATE_REMOVE, STATE_SET,
    bounded, narrowed,
};
use corduroy_backends::{HttpClients, HttpRequest, KernelError, Kernels, Secrets};
use corduroy_core::{
    Asked, CallError as CoreCallError, Content, Draft, Event, EventId, EventStream, Failure,
    FiberId, Gates, Grants, Message, ModelError, ModelRequest, Models, Query, Requests, Returned,
    SERVICE_CALL, Scope, Services, SessionId, Source, TOOL_CALL, ToolError as CoreToolError,
    ToolOutput, Tools, Verdict, json,
};
use serde_json::{Value, json};
use wasmtime::StoreLimits;
use wasmtime::component::Resource;

use super::bindings::Credential;
use super::bindings::corduroy::add_on::types::{Ask, CallError, HostError, ToolError, ToolSpec};
use super::bindings::corduroy::add_on::{
    add_ons, clock, events, fs_read, fs_write, http, kernel, llm, log, log_read, names, random,
    returned, secret, service, session, state, tools, types,
};
use super::paths;

/// Largest file `fs-read` will hand to an add-on, in bytes.
const MAX_FILE: u64 = 8 << 20;

/// Longest message `log` records, in bytes. Longer ones are cut short.
const MAX_LOG: usize = 16 << 10;

/// Most bytes `random` hands out per call.
const MAX_RANDOM: u32 = 64 << 10;

/// Longest key `state` stores, in bytes.
const MAX_KEY: usize = 256;

/// Longest value `state` stores, in bytes.
const MAX_VALUE: usize = 64 << 10;

/// Header names and values, in order.
type Headers = Vec<(String, String)>;

/// Largest response body `http` hands to an add-on, in bytes.
const MAX_BODY: usize = 8 << 20;

/// Most credentials one instance may hold open at once.
const MAX_CREDENTIALS: usize = 256;

/// The event recording that a secret was not written into a request, because it names the
/// host names it may go to and the request's was not one.
const SECRET_REFUSED: &str = "secret/refused";

/// Most events one `log-read` call returns.
const MAX_EVENTS: u32 = 1000;

/// What the host lends an add-on's instances: the registries its capabilities reach, and the
/// add-on's `state` store. Shared by every instance of one application of the add-on.
#[derive(Clone, Default)]
pub(super) struct Lent {
    pub(super) kernels: Option<Arc<Kernels>>,
    pub(super) tools: Option<Arc<Tools>>,
    pub(super) gates: Option<Arc<Gates>>,
    pub(super) services: Option<Arc<Services>>,
    pub(super) models: Option<Arc<Models>>,
    pub(super) secrets: Option<Arc<Secrets>>,
    pub(super) http: Option<Arc<HttpClients>>,
    /// For `log-read`.
    pub(super) events: Option<Arc<EventStream>>,
    /// The `state` store as of the last call that returned.
    pub(super) state: Arc<Mutex<BTreeMap<String, String>>>,
    /// For `add-ons`: where loaded add-ons are compiled, how they are queued for the plugin
    /// tree, the loader's own place in it, and what it has loaded, by name.
    pub(super) loader: Option<Loader>,
}

/// What the `add-ons` capability needs from the host.
#[derive(Clone)]
pub(super) struct Loader {
    /// The add-on host a load goes to: the one this add-on was loaded by, since a request
    /// from the add-on world names no other (yet).
    pub(super) host: Arc<dyn AddOnHost>,
    pub(super) requests: Requests,
    pub(super) fiber: FiberId,
    pub(super) children: Arc<Mutex<BTreeMap<String, FiberId>>>,
    /// What an add-on it loads may guard, where guards are held: what this one may
    /// (a prototype: X39).
    pub(super) guards: Option<Vec<String>>,
    /// The loads that led to this add-on, and this add-on last, each as `plugin:<name>`
    /// (a prototype: X39).
    pub(super) loaders: Vec<String>,
}

impl Loader {
    fn children(&self) -> MutexGuard<'_, BTreeMap<String, FiberId>> {
        self.children.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Lent {
    pub(super) fn state(&self) -> MutexGuard<'_, BTreeMap<String, String>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Everything the add-on host knows about one add-on instance. Lives in the instance's store.
pub(super) struct HostState {
    /// Name used as the source of the add-on's events.
    pub(super) add_on: String,
    pub(super) grants: Grants,
    /// Directory relative paths are resolved against.
    pub(super) root: PathBuf,
    /// Paths no grant reaches: the host's own files.
    pub(super) protected: Vec<PathBuf>,
    pub(super) lent: Lent,
    /// Events raised during the current call, delivered once it returns. Delivering them at
    /// once could re-enter the instance that is still running.
    pub(super) outbox: Vec<Draft>,
    /// `state` writes of the current call, by key (`None` deletes). Applied to the store and
    /// recorded only if the call returns.
    pub(super) pending: BTreeMap<String, Option<String>>,
    /// The `state/set` and `state/remove` events recording `pending`.
    pub(super) writes: Vec<Draft>,
    /// Tool calls this instance has made, for their ids.
    pub(super) calls: u64,
    pub(super) limits: StoreLimits,
    /// When the instance was made: the zero of its monotonic clock.
    pub(super) started: Instant,
    /// How long `llm` and `http` wait for an answer.
    pub(super) wait: Duration,
    /// The names of the credentials `secret` handed out, by handle; `None` once dropped.
    pub(super) credentials: Vec<Option<String>>,
    /// What `names` answers.
    pub(super) tools: ToolNames,
    /// What the work of the tool call being served came to, as `returned` was last told it
    /// during the call; taken when `call-tool` returns.
    pub(super) returned: Option<Returned>,
}

/// The names an add-on's tools go by: `<add-on>__<tool>`, but for those the agent file
/// gives a bare name. What the `names` interface answers.
#[derive(Debug, Clone)]
pub(super) struct ToolNames {
    add_on: String,
    bare: BTreeMap<String, String>,
}

impl ToolNames {
    pub(super) const fn new(add_on: String, bare: BTreeMap<String, String>) -> Self {
        Self { add_on, bare }
    }

    /// The name the add-on's tool `tool` goes by.
    pub(super) fn of(&self, tool: &str) -> String {
        self.bare
            .get(tool)
            .cloned()
            .unwrap_or_else(|| self.full(tool))
    }

    /// The add-on's tool `tool` by its full name, `<add-on>__<tool>`, whatever it goes by.
    pub(super) fn full(&self, tool: &str) -> String {
        contract::full_name(&self.add_on, tool)
    }
}

impl HostState {
    /// Whether `resource` is within the add-on's grant of `capability`, and within what the
    /// session it is called for was started with: both must allow. Every check goes through
    /// here or [`reaches_part`](Self::reaches_part).
    fn reaches(&self, capability: &str, resource: &str) -> Result<(), String> {
        self.grants
            .check(capability, resource)
            .map_err(|denied| denied.to_string())?;
        corduroy_core::call::permits(capability, resource).map_err(|denied| held(&denied))
    }

    /// As [`reaches`](Self::reaches), for `part` of `whole`: a method of a service.
    fn reaches_part(&self, capability: &str, whole: &str, part: &str) -> Result<(), String> {
        self.grants
            .check_part(capability, whole, part)
            .map_err(|denied| denied.to_string())?;
        corduroy_core::call::grants().map_or(Ok(()), |session| {
            session
                .check_part(capability, whole, part)
                .map_err(|denied| held(&denied))
        })
    }

    fn check(&mut self, capability: &str, resource: &str) -> Result<(), HostError> {
        self.reaches(capability, resource).map_err(|why| {
            self.refused(capability, resource);
            HostError::Denied(why)
        })
    }

    /// Record that `capability` was refused for `resource`, and for which tool call of a
    /// session, where the add-on was serving one.
    fn refused(&mut self, capability: &str, resource: &str) {
        let call = corduroy_core::call::current()
            .and_then(|serving| serving.call)
            .map(|call| format!(",\"call\":{}", json::string(&call)))
            .unwrap_or_default();
        let payload = format!(
            "{{\"add-on\":{},\"capability\":{},\"resource\":{}{call}}}",
            json::string(&self.add_on),
            json::string(capability),
            json::string(resource)
        );
        self.outbox
            .push(Draft::new(Source::Harness, CAPABILITY_DENIED).payload(payload));
    }

    /// Resolve a path named by the add-on and check it against `capability` and the add-on host's
    /// protected paths.
    fn path(&mut self, capability: &str, path: &str) -> Result<PathBuf, HostError> {
        let resolved = paths::resolve(&self.root, path);
        let key = paths::scope_key(&resolved);
        if contract::protects(&self.protected, &resolved) {
            self.refused(capability, &key);
            return Err(HostError::Denied(format!(
                "`{key}` is protected by the host and out of reach of every add-on"
            )));
        }
        // A refusal says where paths start from, as a person refusing would: the usual
        // cause is an absolute path a model made up, and the plain message gives it
        // nowhere to go but another tool. It says nothing of what the grant covers, but
        // for a file the add-on may reach anyway: one whose path ends as this one does,
        // or, for a file to be written, the place under the root such a file would go.
        self.check(capability, &key).map_err(|error| match error {
            HostError::Denied(why) => {
                HostError::Denied(if let Some(meant) = self.meant(capability, path) {
                    format!(
                        "{why}: paths are relative to the working directory, where `{meant}` \
                         exists; use that path"
                    )
                } else if let Some(fresh) = self.fresh(capability, path) {
                    format!(
                        "{why}: paths are relative to the working directory, and `{fresh}` \
                         would make the file there; use that path"
                    )
                } else {
                    format!(
                        "{why}: paths are relative to `{}`, and a relative path is the usual \
                         case",
                        paths::scope_key(&self.root)
                    )
                })
            }
            other => other,
        })?;
        Ok(resolved)
    }

    /// The relative path the add-on most likely meant by `path`, which it could not have:
    /// a file or directory that exists where relative paths start, whose path ends as
    /// `path` does, and which `capability` covers. A model that invents a directory in
    /// front of a real name (`/workspace/notes.txt`) is told the name that works.
    fn meant(&self, capability: &str, path: &str) -> Option<String> {
        paths::nearby(&self.root, path).filter(|meant| self.reachable(capability, meant))
    }

    /// Where a file the add-on tried to write at the absolute `path` would go under the
    /// root, for `fs-write` alone and where `capability` covers it (see [`paths::fresh`]).
    fn fresh(&self, capability: &str, path: &str) -> Option<String> {
        (capability == "fs-write")
            .then(|| paths::fresh(&self.root, path))
            .flatten()
            .filter(|fresh| self.reachable(capability, fresh))
    }

    /// Whether the relative path `relative` is covered by `capability` and out of the
    /// protected paths.
    fn reachable(&self, capability: &str, relative: &str) -> bool {
        let resolved = paths::resolve(&self.root, relative);
        !self
            .protected
            .iter()
            .any(|protected| resolved.starts_with(protected))
            && self
                .reaches(capability, &paths::scope_key(&resolved))
                .is_ok()
    }

    /// What to tell the add-on when the system refused `path`, which `capability` let it
    /// ask for. A path that is not there is answered with the one likely meant, where
    /// there is one.
    fn failed(&self, capability: &str, path: &str, error: &std::io::Error) -> HostError {
        let meant = (error.kind() == std::io::ErrorKind::NotFound)
            .then(|| self.meant(capability, path))
            .flatten();
        let said = meant.map_or_else(
            || format!("{path}: {error}"),
            |meant| format!("{path}: {error}; `{meant}` exists, if that is the path meant"),
        );
        match error.kind() {
            std::io::ErrorKind::NotFound => HostError::NotFound(said),
            std::io::ErrorKind::AlreadyExists => HostError::Exists(said),
            std::io::ErrorKind::InvalidData => HostError::Invalid(said),
            _ => HostError::Failed(said),
        }
    }
}

impl types::Host for HostState {}

impl HostState {
    /// The name of the credential behind `handle`.
    fn credential(&self, handle: &Resource<Credential>) -> Option<&str> {
        let index = usize::try_from(handle.rep()).ok()?;
        self.credentials.get(index)?.as_deref()
    }
}

impl types::HostCredential for HostState {
    fn name(&mut self, self_: Resource<Credential>) -> String {
        self.credential(&self_).unwrap_or_default().to_owned()
    }

    fn drop(&mut self, rep: Resource<Credential>) -> wasmtime::Result<()> {
        if let Some(slot) = usize::try_from(rep.rep())
            .ok()
            .and_then(|index| self.credentials.get_mut(index))
        {
            *slot = None;
        }
        Ok(())
    }
}

impl fs_read::Host for HostState {
    fn read(&mut self, path: String) -> Result<String, HostError> {
        let resolved = self.path("fs-read", &path)?;
        let size = fs::metadata(&resolved)
            .map_err(|error| self.failed("fs-read", &path, &error))?
            .len();
        if size > MAX_FILE {
            return Err(HostError::Limit(format!(
                "{path}: {size} bytes is over the {MAX_FILE} byte limit"
            )));
        }
        fs::read_to_string(&resolved).map_err(|error| self.failed("fs-read", &path, &error))
    }

    fn list(&mut self, path: String) -> Result<Vec<String>, HostError> {
        let resolved = self.path("fs-read", &path)?;
        let mut names = Vec::new();
        for entry in
            fs::read_dir(&resolved).map_err(|error| self.failed("fs-read", &path, &error))?
        {
            let entry = entry.map_err(|error| self.failed("fs-read", &path, &error))?;
            let mut name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir() {
                name.push('/');
            }
            names.push(name);
        }
        names.sort();
        Ok(names)
    }
}

impl fs_write::Host for HostState {
    fn write(&mut self, path: String, contents: String) -> Result<(), HostError> {
        let resolved = self.path("fs-write", &path)?;
        if let Some(parent) = resolved.parent() {
            fs::create_dir_all(parent).map_err(|error| self.failed("fs-write", &path, &error))?;
        }
        fs::write(&resolved, contents).map_err(|error| self.failed("fs-write", &path, &error))
    }

    fn remove(&mut self, path: String) -> Result<(), HostError> {
        let resolved = self.path("fs-write", &path)?;
        fs::remove_file(&resolved).map_err(|error| self.failed("fs-write", &path, &error))
    }
}

impl kernel::Host for HostState {
    fn exec(
        &mut self,
        kernel: String,
        code: String,
        timeout_ms: u32,
    ) -> Result<kernel::Cell, HostError> {
        self.check("kernel", &kernel)?;
        let kernels = self
            .lent
            .kernels
            .as_ref()
            .ok_or_else(|| HostError::Unavailable(unlent("kernels")))?;
        let timeout = Duration::from_millis(u64::from(timeout_ms));
        kernels
            .exec(&kernel, &code, timeout)
            .map(|cell| kernel::Cell {
                output: cell.output,
                status: cell.status,
                truncated: cell.truncated,
            })
            .map_err(|error| match error {
                KernelError::Unknown(_) | KernelError::Unavailable(_) => {
                    HostError::Unavailable(error.to_string())
                }
                KernelError::TimedOut(_) => HostError::TimedOut(error.to_string()),
                KernelError::Stopped { .. } => HostError::Stopped(error.to_string()),
                KernelError::Refused(_) => HostError::Denied(error.to_string()),
                _ => HostError::Failed(error.to_string()),
            })
    }
}

impl events::Host for HostState {
    fn emit(&mut self, topic: String, payload: String) -> Result<(), HostError> {
        self.check("events", &topic)?;
        if let Some(why) = contract::kept_topic(&topic) {
            return Err(HostError::Denied(why.to_owned()));
        }
        let source = Source::Plugin(self.add_on.clone());
        self.outbox.push(Draft::new(source, topic).payload(payload));
        Ok(())
    }
}

impl log::Host for HostState {
    fn write(&mut self, level: log::Level, mut message: String) -> Result<(), HostError> {
        let level = match level {
            log::Level::Debug => "debug",
            log::Level::Info => "info",
            log::Level::Warn => "warn",
            log::Level::Error => "error",
        };
        self.check("log", level)?;
        let truncated = message.len() > MAX_LOG;
        if truncated {
            message.truncate(message.floor_char_boundary(MAX_LOG));
        }
        let payload = format!(
            "{{\"level\":{},\"message\":{},\"truncated\":{truncated}}}",
            json::string(level),
            json::string(&message)
        );
        let source = Source::Plugin(self.add_on.clone());
        self.outbox
            .push(Draft::new(source, "plugin/log").payload(payload));
        Ok(())
    }
}

impl clock::Host for HostState {
    fn now(&mut self) -> Result<clock::Datetime, HostError> {
        self.check("clock", "wall")?;
        let since = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(|error| HostError::Failed(format!("the clock is before 1970: {error}")))?;
        Ok(clock::Datetime {
            seconds: since.as_secs(),
            nanoseconds: since.subsec_nanos(),
        })
    }

    fn monotonic(&mut self) -> Result<u64, HostError> {
        self.check("clock", "monotonic")?;
        // Saturates after some 584 years of one instance.
        Ok(u64::try_from(self.started.elapsed().as_nanos()).unwrap_or(u64::MAX))
    }
}

impl names::Host for HostState {
    fn tool(&mut self, tool: String) -> String {
        self.tools.of(&tool)
    }
}

impl returned::Host for HostState {
    fn report(&mut self, code: Option<i64>, success: Option<bool>) {
        // Only a tool call has a result for it to describe.
        if corduroy_core::call::current().is_none_or(|current| current.call.is_none()) {
            return;
        }
        let mut said = Returned::new();
        if let Some(code) = code {
            said = said.with_code(code);
        }
        if let Some(success) = success {
            said = said.with_success(success);
        }
        self.returned = Some(said);
    }
}

impl session::Host for HostState {
    fn current(&mut self) -> Result<Option<String>, HostError> {
        let Some(scope) = corduroy_core::call::current() else {
            return Ok(None);
        };
        self.check("session", scope.session.as_str())?;
        Ok(Some(scope.session.as_str().to_owned()))
    }

    fn call(&mut self) -> Result<Option<String>, HostError> {
        let Some(scope) = corduroy_core::call::current() else {
            return Ok(None);
        };
        self.check("session", scope.session.as_str())?;
        Ok(scope.call)
    }

    fn stopping(&mut self) -> bool {
        corduroy_core::call::stopping()
    }

    fn result_budget(&mut self) -> Option<u32> {
        corduroy_core::call::budget()
    }
}

/// The name under which a tool says how many tokens one result should take at most.
pub(super) const RESULT_TOKENS: &str = "result-tokens";
/// The name under which a tool says which part of a longer result is kept.
pub(super) const RESULT_KEEP: &str = "result-keep";

/// What the core's `spec` says beyond the record's own fields, as the world's named values.
fn more(spec: &corduroy_core::ToolSpec) -> Vec<types::NamedValue> {
    let Some(result) = spec.result else {
        return Vec::new();
    };
    vec![
        types::NamedValue {
            name: RESULT_TOKENS.to_owned(),
            value: result.tokens.to_string(),
        },
        types::NamedValue {
            name: RESULT_KEEP.to_owned(),
            value: result.keep.as_str().to_owned(),
        },
    ]
}

impl random::Host for HostState {
    fn get_bytes(&mut self, len: u32) -> Result<Vec<u8>, HostError> {
        self.check("random", "secure")?;
        if len > MAX_RANDOM {
            return Err(HostError::Limit(format!(
                "{len} bytes is over the {MAX_RANDOM} byte limit"
            )));
        }
        let mut bytes = vec![0; usize::try_from(len).unwrap_or(0)];
        getrandom::fill(&mut bytes)
            .map_err(|error| HostError::Failed(format!("no random bytes: {error}")))?;
        Ok(bytes)
    }
}

/// What `error` says, in words: the text every case carries.
pub(super) fn said(error: &HostError) -> String {
    match error {
        HostError::Asked(ask) => ask.why.clone(),
        HostError::Denied(text)
        | HostError::NotFound(text)
        | HostError::Exists(text)
        | HostError::Invalid(text)
        | HostError::TimedOut(text)
        | HostError::Unavailable(text)
        | HostError::Limit(text)
        | HostError::Stopped(text)
        | HostError::Failed(text) => text.clone(),
    }
}

/// Why a session's own limits refused what the add-on's grant allowed.
fn held(denied: &corduroy_core::Denied) -> String {
    format!(
        "this session was not given that: its `{}` does not reach `{}`",
        denied.capability, denied.resource
    )
}

/// A registry the host was to lend and did not: a host misconfiguration, not the add-on's.
fn unlent(what: &str) -> String {
    format!("the host provides no {what}")
}

/// A block of a tool's result, as an add-on returned it.
pub(super) fn content_from(block: types::Content) -> Content {
    match block {
        types::Content::Text(text) => Content::Text(text),
        types::Content::Image(image) => Content::image(image.mime_type, image.data),
    }
}

/// A block of a tool's result, as an add-on receives it. A kind of block the add-on world has
/// no case for goes as the text that stands for it.
fn content_for(block: Content) -> types::Content {
    match block {
        Content::Text(text) => types::Content::Text(text),
        Content::Image { mime_type, data } => {
            types::Content::Image(types::Image { mime_type, data })
        }
        other => types::Content::Text(other.to_string()),
    }
}

/// The payload of the `tool/result` event for the call `id`, in the one shape the core writes
/// for every call, the harness's own included ([`corduroy_core::tool::result_payload`]).
fn result_payload(id: &str, tool: &str, failure: Option<Failure>, output: &ToolOutput) -> Value {
    serde_json::from_str(&corduroy_core::tool::result_payload(
        id, tool, failure, output,
    ))
    .unwrap_or(Value::Null)
}

impl HostState {
    /// An event from this add-on.
    fn draft(&self, topic: &str, payload: &Value) -> Draft {
        Draft::new(Source::Plugin(self.add_on.clone()), topic).payload(payload.to_string())
    }

    /// Ask the gates about this add-on's call `id` to `tool`, recording their decision. Returns
    /// why the call may not run, if it may not.
    fn gate(&mut self, id: &str, tool: &str, input: &Value, read_only: bool) -> Option<String> {
        let caller = Source::Plugin(self.add_on.clone()).to_string();
        // The session the add-on is serving, where it serves one, as the loop's own calls
        // name theirs, so that a gate that decides by session can.
        let session = corduroy_core::call::current().map(|scope| scope.session.as_str().to_owned());
        let request = json!({
            "session": session, "id": id, "tool": tool, "input": input,
            "read-only": read_only, "caller": caller,
        });
        let decision = self
            .lent
            .gates
            .as_ref()?
            .decide(TOOL_CALL, &request.to_string())?;
        let recorded = json!({
            "point": TOOL_CALL, "id": id, "tool": tool, "verdict": decision.verdict.kind(),
            "reason": decision.verdict.reason(), "gate": decision.gate, "caller": caller,
        });
        self.outbox
            .push(Draft::new(Source::Harness, "gate/decision").payload(recorded.to_string()));
        match decision.verdict {
            Verdict::Allow => None,
            Verdict::Deny(reason) => Some(format!("denied by gate `{}`: {reason}", decision.gate)),
            Verdict::Ask(reason) => Some(format!(
                "gate `{}` asked for a person's approval, which an add-on's call cannot wait \
                 for: {reason}",
                decision.gate
            )),
        }
    }
}

impl tools::Host for HostState {
    fn list(&mut self) -> Vec<ToolSpec> {
        let Some(registry) = self.lent.tools.as_ref() else {
            return Vec::new();
        };
        registry
            .specs()
            .into_iter()
            .filter(|spec| self.reaches("tools", &spec.name).is_ok())
            .map(|spec| ToolSpec {
                more: more(&spec),
                name: spec.name,
                description: spec.description,
                input_schema: spec.input_schema,
                replay_safe: spec.replay_safe,
                read_only: spec.read_only,
            })
            .collect()
    }

    fn call(&mut self, name: String, input: String) -> Result<Vec<types::Content>, ToolError> {
        self.check("tools", &name)
            .map_err(|refused| ToolError::Denied(said(&refused)))?;
        let registry = self
            .lent
            .tools
            .clone()
            .ok_or_else(|| ToolError::Failed(unlent("tools")))?;
        let tool = registry
            .get(&name)
            .ok_or_else(|| ToolError::UnknownTool(name.clone()))?;
        let arguments: Value = serde_json::from_str(&input)
            .map_err(|error| ToolError::InvalidInput(error.to_string()))?;
        self.calls = self.calls.saturating_add(1);
        let id = format!("plugin:{}:{}", self.add_on, self.calls);
        let call = self.draft(
            "tool/call",
            &json!({"id": id, "tool": name, "input": arguments}),
        );
        self.outbox.push(call);
        if let Some(refusal) = self.gate(&id, &name, &arguments, tool.spec().read_only) {
            let said = ToolOutput::text(&*refusal);
            let result = result_payload(&id, &name, Some(Failure::Refused), &said);
            self.outbox.push(self.draft("tool/result", &result));
            return Err(ToolError::Denied(refusal));
        }
        // A call made inside the one the add-on serves: it cannot make that call wait.
        let outcome = corduroy_core::call::nested(|| tool.call(&input));
        let result = match &outcome {
            Ok(output) => result_payload(&id, &name, None, output),
            Err(error) => result_payload(
                &id,
                &name,
                Some(error.failure()),
                &ToolOutput::text(error.to_string()),
            ),
        };
        self.outbox.push(self.draft("tool/result", &result));
        let blocks = outcome.map(|output| output.into_content().into_iter().map(content_for));
        blocks.map(Iterator::collect).map_err(|error| match error {
            CoreToolError::UnknownTool(name) => ToolError::UnknownTool(name),
            CoreToolError::InvalidInput(reason) => ToolError::InvalidInput(reason),
            CoreToolError::Failed(reason) => ToolError::Failed(reason),
            CoreToolError::Denied(reason) => ToolError::Denied(reason),
        })
    }
}

impl state::Host for HostState {
    fn get(&mut self, key: String) -> Result<Option<String>, HostError> {
        self.check("state", &key)?;
        if let Some(pending) = self.pending.get(&key) {
            return Ok(pending.clone());
        }
        Ok(self.lent.state().get(&key).cloned())
    }

    fn set(&mut self, key: String, value: String) -> Result<(), HostError> {
        self.check("state", &key)?;
        if key.len() > MAX_KEY || value.len() > MAX_VALUE {
            return Err(HostError::Limit(format!(
                "keys are at most {MAX_KEY} bytes and values at most {MAX_VALUE}"
            )));
        }
        let write = self.draft(STATE_SET, &json!({"key": key, "value": value}));
        self.writes.push(write);
        self.pending.insert(key, Some(value));
        Ok(())
    }

    fn remove(&mut self, key: String) -> Result<(), HostError> {
        self.check("state", &key)?;
        let write = self.draft(STATE_REMOVE, &json!({"key": key}));
        self.writes.push(write);
        self.pending.insert(key, None);
        Ok(())
    }

    fn keys(&mut self) -> Result<Vec<String>, HostError> {
        let mut keys: Vec<String> = self.lent.state().keys().cloned().collect();
        for (key, value) in &self.pending {
            match value {
                Some(_) if !keys.contains(key) => keys.push(key.clone()),
                None => keys.retain(|kept| kept != key),
                Some(_) => {}
            }
        }
        keys.retain(|key| self.reaches("state", key).is_ok());
        keys.sort();
        Ok(keys)
    }
}

impl service::Host for HostState {
    fn call(
        &mut self,
        service: String,
        method: String,
        payload: String,
    ) -> Result<String, CallError> {
        let name = service;
        // The grant names `service:method`, and a bare service name every method.
        if let Err(why) = self.reaches_part("service", &name, &method) {
            self.refused("service", &format!("{name}:{method}"));
            return Err(CallError::Denied(why));
        }
        let services = self
            .lent
            .services
            .clone()
            .ok_or_else(|| CallError::Failed(unlent("services")))?;
        let answer = services.call(&self.add_on, &name, &method, &payload);
        // The call is recorded, not what it carried: authority travels here, since the
        // provider acts with its own grants.
        let mut recorded = json!({"service": name, "method": method, "ok": answer.is_ok()});
        if let (Err(error), Some(fields)) = (&answer, recorded.as_object_mut()) {
            fields.insert("error".to_owned(), json!(error.to_string()));
        }
        self.outbox.push(self.draft(SERVICE_CALL, &recorded));
        answer.map_err(|error| match error {
            CoreCallError::Unknown(what) => CallError::Unknown(what),
            CoreCallError::InvalidInput(reason) => CallError::InvalidInput(reason),
            CoreCallError::Failed(reason) => CallError::Failed(reason),
            CoreCallError::Denied(reason) => CallError::Denied(reason),
        })
    }
}

impl HostState {
    /// Ask the gates whether `request` may be loaded, recording their decision. Returns why
    /// not, if not: refused, or put to a person who has not answered.
    fn gate_load(&mut self, request: &Value) -> Option<HostError> {
        let gates = self.lent.gates.clone()?;
        let asking = request.to_string();
        let decision = gates.decide(ADD_ON_LOAD, &asking)?;
        // An ask is put to a person where the host takes their answers: it is recorded
        // there, and found answered when the same load is asked for again.
        let asked = matches!(decision.verdict, Verdict::Ask(_))
            .then(|| gates.settle(ADD_ON_LOAD, &asking, &decision))
            .flatten();
        match asked {
            Some(Asked::Allowed) => return None,
            Some(Asked::Refused(reason)) => {
                return Some(HostError::Denied(format!(
                    "a person declined this: {reason}"
                )));
            }
            Some(Asked::Waiting(id)) => {
                let why = format!(
                    "gate `{}` asked a person whether this may be loaded (ask {id}): {}. It \
                     has not been answered, so nothing was loaded. Go on with something \
                     else, and ask for it again once a person has answered",
                    decision.gate,
                    decision.verdict.reason()
                );
                return Some(HostError::Asked(Ask { id, why }));
            }
            Some(_) | None => {}
        }
        let mut recorded = request.clone();
        if let Some(fields) = recorded.as_object_mut() {
            fields.insert("point".to_owned(), json!(ADD_ON_LOAD));
            fields.insert("verdict".to_owned(), json!(decision.verdict.kind()));
            fields.insert("reason".to_owned(), json!(decision.verdict.reason()));
            fields.insert("gate".to_owned(), json!(decision.gate));
        }
        self.outbox
            .push(Draft::new(Source::Harness, "gate/decision").payload(recorded.to_string()));
        match decision.verdict {
            Verdict::Allow => None,
            Verdict::Deny(reason) => Some(HostError::Denied(format!(
                "denied by gate `{}`: {reason}",
                decision.gate
            ))),
            Verdict::Ask(reason) => Some(HostError::Denied(format!(
                "gate `{}` asked for a person's approval, which an add-on's call cannot wait \
                 for: {reason}",
                decision.gate
            ))),
        }
    }
}

impl HostState {
    /// The grants an add-on loaded by this one gets for `requested`, each narrowed to this
    /// add-on's own, and the request as JSON for the gates and the log.
    fn passed_on(&self, requested: Vec<add_ons::Grant>) -> Result<(Grants, Value), HostError> {
        let mut grants = Grants::none();
        let mut asked = serde_json::Map::new();
        for grant in requested {
            asked.insert(
                grant.capability.clone(),
                json!({"allow": grant.allow, "deny": grant.deny}),
            );
            let scope = grant.allow.into_iter().fold(Scope::none(), Scope::allow);
            let scope = grant.deny.into_iter().fold(scope, Scope::deny);
            let scope =
                narrowed(&grant.capability, scope, &self.grants).map_err(HostError::Denied)?;
            // Nor more than the session it is loaded for holds: what is loaded outlives the
            // call, and serves every session.
            let scope = match corduroy_core::call::grants()
                .and_then(|session| session.scope(&grant.capability).cloned())
            {
                Some(session) => scope.within(&session),
                None => scope,
            };
            grants = grants.grant(grant.capability, scope);
        }
        if let Some(why) = grants.flaw() {
            return Err(HostError::Invalid(why));
        }
        Ok((grants, Value::Object(asked)))
    }
}

impl add_ons::Host for HostState {
    fn load(&mut self, request: add_ons::LoadRequest) -> Result<String, HostError> {
        self.check("add-ons", &request.name)?;
        let loader = self
            .lent
            .loader
            .clone()
            .ok_or_else(|| HostError::Unavailable(unlent("add-on loader")))?;
        if loader.children().contains_key(&request.name) {
            return Err(HostError::Exists(format!(
                "an add-on called `{}` is already loaded",
                request.name
            )));
        }
        let path = self.path("fs-read", &request.path)?;
        let (grants, asked) = self.passed_on(request.grants)?;
        let mut load = Load::new(request.name.clone(), path)
            .config(request.config)
            .grants(grants.clone())
            .loaders(loader.loaders.clone());
        if let Some(guards) = loader.guards.clone() {
            load = load.guards(guards);
        }
        let add_on = loader.host.load(load).map_err(HostError::Failed)?;
        let missing = contract::missing(&add_on.requires, &grants);
        if !missing.is_empty() {
            return Err(HostError::Invalid(format!(
                "`{}` imports {}, which the request does not grant",
                request.name,
                missing.join(", ")
            )));
        }

        let hash = add_on.hash.clone();
        let mut described = json!({
            "loader": Source::Plugin(self.add_on.clone()).to_string(),
            "loaders": loader.loaders,
            "name": request.name,
            "hash": hash,
            "requires": add_on.requires,
            "grants": asked,
        });
        // What it may guard, where guards are held (a prototype: X39).
        if let (Some(guards), Some(fields)) = (&loader.guards, described.as_object_mut()) {
            fields.insert("guards".to_owned(), json!(guards));
        }
        if let Some(refusal) = self.gate_load(&described) {
            return Err(refusal);
        }
        let id = loader.requests.load(Some(loader.fiber), add_on.plugin);
        loader.children().insert(request.name, id);
        self.outbox
            .push(Draft::new(Source::Harness, REQUESTED).payload(described.to_string()));
        Ok(hash)
    }

    fn unload(&mut self, name: String) -> Result<(), HostError> {
        self.check("add-ons", &name)?;
        let loader = self
            .lent
            .loader
            .clone()
            .ok_or_else(|| HostError::Unavailable(unlent("add-on loader")))?;
        let id = loader
            .children()
            .remove(&name)
            .ok_or_else(|| HostError::NotFound(format!("this add-on did not load `{name}`")))?;
        loader.requests.dispose(id);
        Ok(())
    }

    fn loaded(&mut self) -> Vec<String> {
        self.lent
            .loader
            .as_ref()
            .map(|loader| loader.children().keys().cloned().collect())
            .unwrap_or_default()
    }
}

impl llm::Host for HostState {
    fn complete(&mut self, model: String, request: llm::Completion) -> Result<String, HostError> {
        self.check("llm", &model)?;
        let models = self
            .lent
            .models
            .clone()
            .ok_or_else(|| HostError::Unavailable(unlent("models")))?;
        let mut recorded = Vec::with_capacity(request.messages.len());
        let mut messages = Vec::with_capacity(request.messages.len());
        for turn in request.messages {
            let (role, message) = match turn.role {
                llm::Role::User => ("user", Message::user()),
                llm::Role::Assistant => ("assistant", Message::assistant()),
            };
            recorded.push(json!({"role": role, "text": turn.text}));
            messages.push(message.text(turn.text));
        }
        let asked = json!({"model": model, "system": request.system, "messages": recorded});
        self.outbox.push(self.draft("llm/request", &asked));
        // The one request the loop fills in too, with no tools: a model an add-on asks
        // cannot act.
        let mut asking = ModelRequest::new(model.clone(), request.system, messages);
        asking.session = corduroy_core::call::current().map(|current| current.session);
        let wait = self.wait;
        let answer = bounded(wait, move || models.complete(asking, wait))
            .unwrap_or(Err(ModelError::TimedOut(wait)));
        let mut answered = serde_json::Map::new();
        answered.insert("model".to_owned(), json!(model));
        answered.insert("ok".to_owned(), json!(answer.is_ok()));
        let output = match &answer {
            Ok(reply) => {
                // What the call cost and why the model stopped, as far as its provider
                // says, so the record shows what an add-on's own model calls spend.
                let counts = reply.usage.counts();
                answered.extend(counts.map(|(key, count)| (key.to_owned(), json!(count))));
                if let Some(stop) = reply.stop {
                    answered.insert("stop".to_owned(), json!(stop.as_str()));
                }
                reply.message.text_content()
            }
            Err(error) => error.to_string(),
        };
        answered.insert("output".to_owned(), json!(output));
        self.outbox
            .push(self.draft("llm/response", &Value::Object(answered)));
        answer.map(|_| output).map_err(|error| match error {
            ModelError::Unknown(_) => HostError::Unavailable(error.to_string()),
            ModelError::TimedOut(_) => HostError::TimedOut(error.to_string()),
            _ => HostError::Failed(error.to_string()),
        })
    }
}

impl secret::Host for HostState {
    fn get(&mut self, name: String) -> Result<Resource<Credential>, HostError> {
        self.check("secret", &name)?;
        let secrets = self
            .lent
            .secrets
            .as_ref()
            .ok_or_else(|| HostError::Unavailable(unlent("secrets")))?;
        if secrets.get(&name).is_none() {
            return Err(HostError::NotFound(format!(
                "no secret is registered as `{name}`"
            )));
        }
        let slot = if let Some(free) = self.credentials.iter().position(Option::is_none) {
            free
        } else if self.credentials.len() < MAX_CREDENTIALS {
            self.credentials.push(None);
            self.credentials.len() - 1
        } else {
            return Err(HostError::Limit(format!(
                "{MAX_CREDENTIALS} credentials are open: drop some first"
            )));
        };
        let handle = u32::try_from(slot)
            .map_err(|_| HostError::Limit("too many credentials are open".to_owned()))?;
        if let Some(free) = self.credentials.get_mut(slot) {
            *free = Some(name);
        }
        Ok(Resource::new_own(handle))
    }
}

/// The scheme and host name of an absolute `http` or `https` URL, both in lowercase. URLs with a
/// user name or password are refused, since they make the host name easy to misread.
fn authority(url: &str) -> Result<(String, String), String> {
    // URL parsers ignore tabs and newlines and read `\\` as `/`, so the host name they find could
    // differ from the one checked here. Such URLs are refused rather than second-guessed.
    if url
        .chars()
        .any(|c| c == '\\' || c.is_whitespace() || c.is_control())
    {
        return Err(format!(
            "`{}` contains a backslash, whitespace or a control character",
            url.escape_debug()
        ));
    }
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| format!("`{url}` is not an absolute URL"))?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(format!("`{url}` is not an http or https URL"));
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = rest.get(..end).unwrap_or_default();
    if authority.contains('@') {
        return Err(format!("`{url}` carries a user name or password"));
    }
    // An IPv6 address is bracketed: `[::1]:8080`.
    let host = authority
        .strip_prefix('[')
        .map_or_else(
            || authority.split(':').next(),
            |bracketed| bracketed.split_once(']').map(|(host, _)| host),
        )
        .unwrap_or_default();
    if host.is_empty() {
        return Err(format!("`{url}` has no host name"));
    }
    Ok((scheme, host.to_ascii_lowercase()))
}

impl HostState {
    /// The name of the secret behind `credential`, and its value.
    fn reveal(&self, credential: &Resource<Credential>) -> Result<(String, String), HostError> {
        let name = self
            .credential(credential)
            .ok_or_else(|| HostError::Invalid("the credential was dropped".to_owned()))?;
        let value = self
            .lent
            .secrets
            .as_ref()
            .ok_or_else(|| HostError::Unavailable(unlent("secrets")))?
            .reveal(name)
            .map_err(HostError::Failed)?;
        Ok((name.to_owned(), value))
    }

    /// Refuse `credential` for a request to `url`, whose host name is `host`, if its secret may
    /// not go there ([`Secrets::may_go`](corduroy_backends::Secrets::may_go)). The refusal is
    /// recorded, with why and the tool call it was for.
    fn bound_for(
        &mut self,
        credential: &Resource<Credential>,
        url: &str,
        host: &str,
    ) -> Result<(), HostError> {
        let Some(name) = self.credential(credential).map(str::to_owned) else {
            return Ok(());
        };
        let Some(secrets) = self.lent.secrets.as_ref() else {
            return Ok(());
        };
        secrets.may_go(&name, url).map_err(|why| {
            let mut refused =
                json!({"add-on": self.add_on, "secret": name, "host": host, "reason": why});
            let call = corduroy_core::call::current().and_then(|serving| serving.call);
            if let (Some(call), Some(fields)) = (call, refused.as_object_mut()) {
                fields.insert("call".to_owned(), json!(call));
            }
            self.outbox
                .push(Draft::new(Source::Harness, SECRET_REFUSED).payload(refused.to_string()));
            HostError::Denied(why)
        })
    }

    /// `headers` of a request to `url`, whose host name is `host`, with each credential's value written in, and how
    /// to record them: by name, and for a credential the secret's name, never its value.
    fn headers(
        &mut self,
        headers: Vec<http::Header>,
        url: &str,
        host: &str,
    ) -> Result<(Headers, Vec<Value>), HostError> {
        let mut written = Vec::new();
        let mut recorded = Vec::new();
        for header in headers {
            let value = match header.value {
                http::HeaderValue::Text(text) => {
                    recorded.push(json!({"name": header.name}));
                    text
                }
                http::HeaderValue::Secret(credential) => {
                    // The value is had first, so that a secret that cannot be read says
                    // why itself.
                    let (name, value) = self.reveal(&credential)?;
                    self.bound_for(&credential, url, host)?;
                    recorded.push(json!({"name": header.name, "secret": name}));
                    value
                }
            };
            written.push((header.name, value));
        }
        Ok((written, recorded))
    }
}

impl http::Host for HostState {
    fn send(&mut self, request: http::Request) -> Result<http::Response, HostError> {
        let (scheme, host) = authority(&request.url).map_err(HostError::Invalid)?;
        self.check("http", &host)?;
        let clients = self
            .lent
            .http
            .clone()
            .ok_or_else(|| HostError::Unavailable(unlent("HTTP clients")))?;
        let client = clients.get(&scheme).ok_or_else(|| {
            HostError::Unavailable(format!("the host has no HTTP client for `{scheme}`"))
        })?;
        let (headers, recorded) = self.headers(request.headers, &request.url, &host)?;
        let body_bytes = request.body.as_ref().map_or(0, Vec::len);
        let asked = json!({
            "method": request.method, "url": request.url, "headers": recorded,
            "body": body_bytes,
        });
        self.outbox.push(self.draft("http/request", &asked));
        let sent = HttpRequest {
            method: request.method,
            url: request.url,
            headers,
            body: request.body,
        };
        let url = sent.url.clone();
        let wait = self.wait;
        let outcome = bounded(wait, move || {
            client.send(&sent, wait).map_err(HostError::Failed)
        })
        .unwrap_or_else(|| {
            Err(HostError::TimedOut(format!(
                "no response within {}ms",
                wait.as_millis()
            )))
        })
        .and_then(|response| {
            if response.body.len() > MAX_BODY {
                Err(HostError::Limit(format!(
                    "the response body is over the {MAX_BODY} byte limit"
                )))
            } else {
                Ok(response)
            }
        });
        let answered = match &outcome {
            Ok(response) => json!({
                "url": url, "status": response.status, "body": response.body.len(),
            }),
            Err(error) => json!({"url": url, "error": said(error)}),
        };
        self.outbox.push(self.draft("http/response", &answered));
        let response = outcome?;
        Ok(http::Response {
            status: response.status,
            headers: response.headers,
            body: response.body,
        })
    }
}

/// A session id as it appears in a `log-read` resource: `%` and `:` percent-encoded, so that
/// the `:` before the topic is the first one and `a:*` cannot reach session `a:b`.
pub(super) fn escaped(session: &str) -> String {
    session.replace('%', "%25").replace(':', "%3A")
}

/// An event as the add-on sees it.
pub(super) fn event_of(event: &Event) -> types::Event {
    types::Event {
        id: event.id.get(),
        time: event.time,
        session: event
            .session
            .as_ref()
            .map(|session| session.as_str().to_owned()),
        source: event.source.to_string(),
        cause: event.cause.map(EventId::get),
        topic: event.topic.clone(),
        payload: event.payload.clone(),
    }
}

impl log_read::Host for HostState {
    fn read(
        &mut self,
        session: Option<String>,
        topic: String,
        after: u64,
        limit: u32,
    ) -> Result<Vec<types::Event>, HostError> {
        let events = self
            .lent
            .events
            .clone()
            .ok_or_else(|| HostError::Unavailable(unlent("event stream")))?;
        let limit = usize::try_from(limit.min(MAX_EVENTS)).unwrap_or_default();
        let mut query = Query::first(limit).after(EventId::new(after)).topics(topic);
        if let Some(session) = session {
            query = query.session(SessionId::new(session));
        }
        let found = events
            .read_where(&query, |event| {
                let in_session = event.session.as_ref().map(SessionId::as_str);
                let reached = format!(
                    "{}:{}",
                    escaped(in_session.unwrap_or_default()),
                    event.topic
                );
                self.reaches("log-read", &reached).is_ok()
            })
            .map_err(|error| HostError::Failed(error.to_string()))?;
        Ok(found.iter().map(event_of).collect())
    }
}
