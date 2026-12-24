//! The add-on host, and the add-ons it loads.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use corduroy_add_on::{
    self as contract, AddOnHost, CAPABILITIES, CAPABILITY_DENIED, Load, Loaded, RESTARTED, STOPPED,
    TRAPPED, protects, resolve, scope_key,
};
use corduroy_core::{
    Context, Draft, EventStream, GATES, Gates, Grants, Plugin, PluginError, Source, TOOLS, Tool,
    ToolError, ToolOutput, ToolSpec, Tools, call, json,
};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

mod engine;

use engine::{Answer, Engine};

/// The capabilities this add-on host has built: an add-on that asks for any other is
/// refused when it is loaded.
pub const BUILT: [&str; 1] = ["fs-read"];

/// Largest file `fs-read` hands to an add-on, in bytes.
const MAX_FILE: u64 = 8 << 20;

/// What every add-on of a [`JsHost`] runs under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// How long one call into an add-on may run: `QuickJS`'s interrupt, where the reference
    /// add-on host counts fuel.
    pub call: Duration,
    /// Most memory an instance may hold, in bytes.
    pub memory_bytes: usize,
    /// How many times an add-on is started again after a call traps.
    pub restarts: u32,
}

impl Limits {
    /// Calls of at most `call`, instances of at most `memory_bytes`, started again at most
    /// `restarts` times.
    #[must_use]
    pub const fn new(call: Duration, memory_bytes: usize, restarts: u32) -> Self {
        Self {
            call,
            memory_bytes,
            restarts,
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            call: Duration::from_secs(10),
            memory_bytes: 64 << 20,
            restarts: 3,
        }
    }
}

/// The add-on host: where relative paths start, and what no add-on reaches.
#[derive(Debug, Clone)]
pub struct JsHost {
    root: PathBuf,
    protected: Arc<[PathBuf]>,
    limits: Limits,
}

impl JsHost {
    /// Add-ons whose relative paths start at `root`, with nothing protected.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            protected: Arc::from([]),
            limits: Limits::default(),
        }
    }

    /// With `path` out of every add-on's reach, whatever its grant says.
    #[must_use]
    pub fn protect(mut self, path: impl Into<PathBuf>) -> Self {
        let mut protected = self.protected.to_vec();
        protected.push(path.into());
        self.protected = Arc::from(protected);
        self
    }

    /// With `limits` in place of the defaults.
    #[must_use]
    pub const fn limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }
}

impl AddOnHost for JsHost {
    fn load(&self, load: Load) -> Result<Loaded, String> {
        let script = fs::read_to_string(&load.path)
            .map_err(|error| format!("cannot read `{}`: {error}", load.path.display()))?;
        let requires = engine::declared(&script, self.limits)?;
        if let Some(unknown) = requires
            .iter()
            .find(|capability| !CAPABILITIES.contains(&capability.as_str()))
        {
            return Err(format!("it asks for `{unknown}`, which no capability is"));
        }
        if let Some(unbuilt) = requires
            .iter()
            .find(|capability| !BUILT.contains(&capability.as_str()))
        {
            return Err(format!(
                "it asks for `{unbuilt}`, which this add-on host (a prototype) does not have; \
                 it has {}",
                BUILT.join(", ")
            ));
        }
        let hash = hash(script.as_bytes());
        let add_on = JsAddOn {
            name: load.name,
            script: Arc::from(script),
            requires: requires.clone(),
            grants: load.grants,
            config: load.config,
            bare: load.bare,
            host: self.clone(),
        };
        Ok(Loaded::new(Box::new(add_on), requires, hash))
    }
}

/// The SHA-256 of `bytes`, in lowercase hex.
fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            // Writing to a `String` cannot fail.
            write!(hex, "{byte:02x}").unwrap_or_default();
            hex
        })
}

/// A JavaScript add-on, loaded and not yet started.
struct JsAddOn {
    name: String,
    script: Arc<str>,
    requires: Vec<String>,
    grants: Grants,
    config: String,
    bare: BTreeMap<String, String>,
    host: JsHost,
}

impl fmt::Debug for JsAddOn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JsAddOn")
            .field("name", &self.name)
            .field("requires", &self.requires)
            .field("grants", &self.grants)
            .finish_non_exhaustive()
    }
}

impl Plugin for JsAddOn {
    fn name(&self) -> &str {
        &self.name
    }

    fn inject(&self) -> Vec<String> {
        vec![TOOLS.to_owned(), GATES.to_owned()]
    }

    fn apply(&mut self, ctx: &mut Context<'_>) -> Result<(), PluginError> {
        contract::share_points(ctx, &*ctx.injected::<Gates>(GATES)?)?;
        let missing = contract::missing(&self.requires, &self.grants);
        if !missing.is_empty() {
            return Err(PluginError::new(format!(
                "add-on `{}` was not granted: {}",
                self.name,
                missing.join(", ")
            )));
        }
        if let Some(why) = self.grants.flaw() {
            return Err(PluginError::new(format!("add-on `{}`: {why}", self.name)));
        }
        let setup = engine::Setup {
            name: self.name.clone(),
            script: Arc::clone(&self.script),
            config: self.config.clone(),
            access: Access {
                add_on: self.name.clone(),
                grants: self.grants.clone(),
                root: self.host.root.clone(),
                protected: Arc::clone(&self.host.protected),
            },
            limits: self.host.limits,
        };
        let (instance, tools) = Instance::start(setup, ctx.events()).map_err(|reason| {
            PluginError::new(format!("add-on `{}` refused to start: {reason}", self.name))
        })?;
        let instance = Arc::new(instance);
        let registry = ctx.injected::<Tools>(TOOLS)?;
        let mut own = Vec::new();
        for spec in tools {
            let registered = contract::tool_name(
                &self.name,
                &spec.name,
                self.bare.get(&spec.name).map(String::as_str),
            )
            .map_err(PluginError::new)?;
            let tool = JsTool {
                instance: Arc::clone(&instance),
                spec: ToolSpec::new(registered.clone(), spec.description, spec.input_schema),
                own: spec.name.clone(),
            };
            own.push(spec.name);
            registry.register(ctx, registered, Arc::new(tool))?;
        }
        if let Some(missing) = self.bare.keys().find(|name| !own.contains(name)) {
            return Err(PluginError::new(format!(
                "add-on `{}` is to give its tool `{missing}` a bare name, and offers no tool of \
                 that name",
                self.name
            )));
        }
        // Unloading ends the instance's thread: it hears no more calls.
        ctx.effect(move || drop(instance));
        Ok(())
    }
}

/// What an add-on may reach through `host`, and how each reach is checked.
#[derive(Clone)]
struct Access {
    add_on: String,
    grants: Grants,
    root: PathBuf,
    protected: Arc<[PathBuf]>,
}

impl Access {
    /// Whether the add-on holds `capability`: only those it holds are in `host`.
    fn holds(&self, capability: &str) -> bool {
        self.grants.has(capability)
    }

    /// The text of the file at `path`, as `fs-read` reads it, or why not; a refusal is put
    /// in `outbox` to be recorded.
    fn read(&self, path: &str, outbox: &mut Vec<Draft>) -> Result<String, String> {
        let resolved = resolve(&self.root, path);
        let key = scope_key(&resolved);
        if protects(&self.protected, &resolved) {
            outbox.push(self.refused("fs-read", &key));
            return Err(format!(
                "denied: `{key}` is protected by the host and out of reach of every add-on"
            ));
        }
        let permitted = self
            .grants
            .check("fs-read", &key)
            .and_then(|()| call::permits("fs-read", &key));
        if let Err(denied) = permitted {
            outbox.push(self.refused("fs-read", &key));
            return Err(format!("denied: {denied}"));
        }
        let size = fs::metadata(&resolved)
            .map_err(|error| format!("cannot read `{key}`: {error}"))?
            .len();
        if size > MAX_FILE {
            return Err(format!(
                "`{key}` is {size} bytes, over the {MAX_FILE} byte limit"
            ));
        }
        fs::read_to_string(&resolved).map_err(|error| format!("cannot read `{key}`: {error}"))
    }

    /// What records that `capability` was refused for `resource`.
    fn refused(&self, capability: &str, resource: &str) -> Draft {
        let payload = format!(
            "{{\"add-on\":{},\"capability\":{},\"resource\":{}}}",
            json::string(&self.add_on),
            json::string(capability),
            json::string(resource)
        );
        Draft::new(Source::Harness, CAPABILITY_DENIED).payload(payload)
    }
}

/// A tool an add-on said it offers.
struct Offered {
    name: String,
    description: String,
    input_schema: String,
}

/// One call for an instance's thread, and where its answer goes.
struct Job {
    tool: String,
    input: String,
    /// The call the caller's thread serves, for the engine's thread to serve too: its
    /// session, and the stop it is to look for.
    serving: Option<call::Carried>,
    answer: Sender<Answer>,
}

/// A running add-on: the thread that owns its engine, taking one call at a time.
struct Instance {
    name: String,
    jobs: Mutex<Option<Sender<Job>>>,
    events: Arc<EventStream>,
}

impl Instance {
    /// Start the add-on `setup` describes on a thread of its own, and return it with the
    /// tools it offers.
    fn start(
        setup: engine::Setup,
        events: Arc<EventStream>,
    ) -> Result<(Self, Vec<Offered>), String> {
        let name = setup.name.clone();
        let (jobs, taken) = mpsc::channel();
        let (started, offered) = mpsc::channel();
        thread::Builder::new()
            .name(format!("add-on {name}"))
            .spawn(move || serve(&setup, &started, &taken))
            .map_err(|error| format!("no thread for it: {error}"))?;
        let tools = offered
            .recv()
            .map_err(|_| "it ended while it started".to_owned())??;
        Ok((
            Self {
                name,
                jobs: Mutex::new(Some(jobs)),
                events,
            },
            tools,
        ))
    }

    /// Call the add-on's tool `tool` with `input`, and record what the call raised once it
    /// has returned.
    fn call(&self, tool: &str, input: &str) -> Result<String, ToolError> {
        let (answer, answered) = mpsc::channel();
        let job = Job {
            tool: tool.to_owned(),
            input: input.to_owned(),
            serving: call::carry(),
            answer,
        };
        // One call at a time: the lock is held until the answer is back.
        let jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        let sent = jobs.as_ref().map(|jobs| jobs.send(job));
        let answer = match sent {
            Some(Ok(())) => answered
                .recv()
                .unwrap_or_else(|_| Answer::stopped("its thread ended")),
            _ => Answer::stopped("it is not running"),
        };
        drop(jobs);
        // What an add-on raises while serving a tool call belongs to that call's session.
        let session = call::current().map(|current| current.session);
        let raised: Vec<Draft> = answer
            .outbox
            .into_iter()
            .chain(answer.trap.into_iter().flat_map(|trap| self.trapped(&trap)))
            .map(|draft| match &session {
                Some(session) => draft.session(session.clone()),
                None => draft,
            })
            .collect();
        if !raised.is_empty() {
            // The call's own answer goes back whatever the record says; a refused commit
            // closes the stream, which the next commit of the run reports.
            drop(self.events.commit(raised));
        }
        answer.result.map_err(|error| {
            error.strip_prefix("denied: ").map_or_else(
                || ToolError::Failed(error.clone()),
                |why| ToolError::Denied(why.to_owned()),
            )
        })
    }

    /// The events of a trap.
    fn trapped(&self, trap: &engine::Trap) -> Vec<Draft> {
        let event = |topic: &str, more: String| {
            let payload = format!("{{\"add-on\":{}{more}}}", json::string(&self.name));
            Draft::new(Source::Harness, topic).payload(payload)
        };
        let mut raised = vec![event(
            TRAPPED,
            format!(",\"reason\":{}", json::string(&trap.reason)),
        )];
        if trap.stopped {
            raised.push(event(STOPPED, format!(",\"traps\":{}", trap.traps)));
        } else {
            raised.push(event(RESTARTED, format!(",\"attempt\":{}", trap.traps)));
        }
        raised
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // Dropping the sender ends the thread once it has finished its call.
        self.jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

/// The instance's thread: start the engine, say what it offers, then take calls until the
/// add-on is unloaded.
fn serve(
    setup: &engine::Setup,
    started: &Sender<Result<Vec<Offered>, String>>,
    jobs: &Receiver<Job>,
) {
    let mut engine = match Engine::start(setup) {
        Ok((engine, offered)) => {
            if started.send(Ok(offered)).is_err() {
                return;
            }
            engine
        }
        Err(reason) => {
            drop(started.send(Err(reason)));
            return;
        }
    };
    for job in jobs {
        let answer = match &job.serving {
            Some(serving) => {
                serving
                    .enter(|| engine.call(setup, &job.tool, &job.input))
                    .0
            }
            None => engine.call(setup, &job.tool, &job.input),
        };
        drop(job.answer.send(answer));
    }
}

/// A tool of a JavaScript add-on.
struct JsTool {
    instance: Arc<Instance>,
    spec: ToolSpec,
    own: String,
}

impl Tool for JsTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn call(&self, input: &str) -> Result<ToolOutput, ToolError> {
        self.instance.call(&self.own, input).map(Into::into)
    }
}

/// `value` as JSON text, or `{}` where it is none.
fn text_of(value: Option<&Value>) -> String {
    value.map_or_else(|| "{}".to_owned(), Value::to_string)
}
