//! Another harness connected as a plugin: corduroy as the protocol's client.
//!
//! The second of the four proofs the freeze waits on (`docs/design.md`, "What the freeze
//! waits on"), as one form of it: an extension that starts an agent through
//! [`Kernels::spawn`], so that the other side runs under whatever the kernel does to what
//! it starts, and speaks the Agent Client Protocol to it. What the proof has to show, and
//! where each is here:
//!
//! | To show | Here |
//! | --- | --- |
//! | A task handed over, and its result received through a wait | The tool `<name>__prompt` says its result comes with a signal ([`call::wait_for`]) and returns. Once the wait is in the log the task is handed over (`session/new`, `session/prompt`), and the other side's answer is raised as that signal ([`Outside::signal`]). |
//! | The other side's progress seen here as events | Its `session/update`s are recorded as [`UPDATE`] events of the session the task is for, through the plugin's [`Emitter`](corduroy_harness::core::Emitter). |
//! | A stop here reaching the other side | The plugin hears `run/stop` and sends `session/cancel`. |
//! | A message the other side sends unasked getting in | Its `session/request_permission` is put to the gates here, at a decision point the extension declares ([`POINT`]). |
//!
//! One thread, the connection's own, does everything that takes time or records anything:
//! it is told what to do through a channel, by the tool call, by the listeners and by the
//! thread that reads what the other side sends. A listener only tells it, as a listener
//! must.
//!
//! **After a restart** the connection is gone, and with it the other side, which the
//! kernel started as a child of this process. A wait the log still holds for it is answered
//! when the host is next about to drive runs, with word that the other side was lost: the
//! model reads that as the call's result, and may hand the task over again.

mod worker;

use std::fmt;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use corduroy_backends::{KERNELS, Kernels, Spawn};
use corduroy_harness::core::call;
use corduroy_harness::core::{
    Context, Event, GATES, Gate, Gates, Plugin, PluginError, SessionId, TOOLS, Tool, ToolError,
    ToolOutput, ToolSpec, Tools, Verdict,
};
use corduroy_harness::{FRONTS, Front, Fronts, OUTSIDE, Outside};
use serde_json::{Value, json};

use worker::{Reach, Task, Work, Worker};

/// How long the other side has to start and say what it speaks, and to start a session,
/// by default. A prompt has no bound: the other side may work for as long as a run here
/// may wait.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

/// The decision point asked before a connected harness is given a permission it asked
/// for.
///
/// A prototype of its request, which is JSON text: `{"harness", "session", "id", "tool",
/// "kind", "input", "read-only", "remote_session"}`. `harness` is the name the harness is
/// connected under, `session` the session here its task is for, `id`, `tool`, `kind` and
/// `input` the tool call as the other side describes it (its id, its title, the protocol's
/// kind for it and its input), `read-only` whether that kind only reads, and
/// `remote_session` the other side's own session.
pub const POINT: &str = "connected/permission";

/// What is decided at [`POINT`], as [`Gates::describe`] says it.
const DECIDED: &str = "before a connected harness is given a permission it asked for";

/// Topic of the event that records a task handed to a connected harness:
/// `{"harness", "call", "remote_session"}`.
pub const START: &str = "connected/start";

/// Topic of the event that records what a connected harness did for a task.
///
/// Its payload is `{"harness", "call", "remote_session", "update"}`, where `update` is the
/// other side's `session/update` (a tool call, a change to one, a plan), or what it wrote
/// since the last one, joined into one piece.
pub const UPDATE: &str = "connected/update";

/// Topic of the event that records what was decided about a permission a connected
/// harness asked for.
///
/// Its payload is `{"harness", "call", "remote_session", "tool", "kind", "verdict", "gate",
/// "reason"}`.
pub const PERMISSION: &str = "connected/permission";

/// Topic of the event that records the end of a connected harness's work on a task.
///
/// Its payload is `{"harness", "call", "remote_session", "stop"}`, where `stop` is the
/// other side's reason for stopping, `failed` or `lost`.
pub const END: &str = "connected/end";

/// What a connected harness's requests for permission are answered with where no other
/// gate says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Permissions {
    /// Refused, unless a gate allows it. The other side asked for a person's word, and
    /// nothing here gives one without being told to.
    #[default]
    Gated,
    /// Allowed, unless a gate refuses or asks: the extension registers a gate of its own
    /// that says yes for this harness, which a stricter gate still overrules.
    Allowed,
}

/// How another harness is connected.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Connect {
    /// The kernel that starts it.
    pub kernel: String,
    /// The program, its arguments and the variables set for it.
    pub spawn: Spawn,
    /// The directory its sessions are started for.
    pub cwd: PathBuf,
    /// How long it has to start, and to start a session.
    pub timeout: Duration,
    /// What its requests for permission are answered with where no gate says.
    pub permissions: Permissions,
    /// What it is for, as the model is told.
    pub purpose: String,
}

impl Connect {
    /// The harness `spawn` starts through the kernel `kernel`, with sessions for `cwd`.
    #[must_use]
    pub fn new(kernel: impl Into<String>, spawn: Spawn, cwd: impl Into<PathBuf>) -> Self {
        Self {
            kernel: kernel.into(),
            spawn,
            cwd: cwd.into(),
            timeout: DEFAULT_TIMEOUT,
            permissions: Permissions::default(),
            purpose: String::new(),
        }
    }

    /// Give it `timeout` to start, and to start a session.
    #[must_use]
    pub const fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Answer its requests for permission as `permissions` says, where no gate says.
    #[must_use]
    pub const fn permissions(mut self, permissions: Permissions) -> Self {
        self.permissions = permissions;
        self
    }

    /// Tell the model it is for `purpose`.
    #[must_use]
    pub fn purpose(mut self, purpose: impl Into<String>) -> Self {
        self.purpose = purpose.into();
        self
    }
}

/// The plugin that connects another harness. See [`connected`].
#[derive(Debug)]
pub struct ConnectedPlugin {
    /// The name the harness is connected under, which its tool is prefixed with.
    harness: String,
    /// The plugin's own name, `harness-<name>`, which no add-on is given by chance.
    name: String,
    connect: Connect,
}

/// A plugin that connects the harness `connect` describes under `name`.
///
/// It offers the model one tool, `<name>__prompt`, which hands the other harness a task
/// and waits for its answer. The other harness is started when a task is first handed to
/// it. The plugin itself is called `harness-<name>`; unloading it stops the other side.
#[must_use]
pub fn connected(name: impl Into<String>, connect: Connect) -> ConnectedPlugin {
    let harness = name.into();
    ConnectedPlugin {
        name: format!("harness-{harness}"),
        harness,
        connect,
    }
}

/// The tool that hands the other harness a task.
struct Hand {
    plugin: String,
    spec: ToolSpec,
    work: mpsc::Sender<Work>,
}

impl Tool for Hand {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn call(&self, input: &str) -> Result<ToolOutput, ToolError> {
        let asked: Value = serde_json::from_str(input)
            .map_err(|error| ToolError::InvalidInput(error.to_string()))?;
        let text = |key: &str| asked.get(key).and_then(Value::as_str).unwrap_or_default();
        if text("prompt").trim().is_empty() {
            return Err(ToolError::InvalidInput(
                "`prompt` is required: the task, with everything the other agent has to know"
                    .to_owned(),
            ));
        }
        let serving = call::current().and_then(|scope| Some((scope.session, scope.call?)));
        let Some((session, id)) = serving else {
            return Err(ToolError::Failed(
                "a task is handed to another harness only from a tool call".to_owned(),
            ));
        };
        let signal = format!("{}/{id}", self.plugin);
        let remote = Some(text("session").to_owned()).filter(|remote| !remote.is_empty());
        let task = Task::new(session, id, text("prompt").to_owned(), remote);
        self.work
            .send(Work::Task(signal.clone(), task))
            .map_err(|_| ToolError::Failed("the connection to the harness has ended".to_owned()))?;
        // The task is handed over once this wait is in the log, and not before: what the
        // other side answers then always finds a call that waits for it.
        if !call::wait_for(&signal) {
            return Err(ToolError::Failed("the call cannot wait".to_owned()));
        }
        Ok(ToolOutput::text(""))
    }
}

/// What the tool that hands a task to the harness connected as `name` says of itself.
fn spec(name: &str, connect: &Connect) -> ToolSpec {
    let purpose = if connect.purpose.is_empty() {
        String::new()
    } else {
        format!(" {}", connect.purpose.trim())
    };
    let description = format!(
        "Hand a task to `{name}`, another agent connected to this one, and wait for its \
         answer.{purpose} It works by itself, with a model and tools of its own, in {}, and \
         knows nothing of this conversation: say everything it has to know. Its answer ends \
         with the session it answered in; give that as `session` to go on in the same \
         conversation with it.",
        connect.cwd.display()
    );
    let schema = json!({
        "type": "object",
        "properties": {
            "prompt": {
                "type": "string",
                "description": "The task, with everything the other agent has to know",
            },
            "session": {
                "type": "string",
                "description": "A session an earlier answer named, to go on in it",
            },
        },
        "required": ["prompt"],
    });
    ToolSpec::new(format!("{name}__prompt"), description, schema.to_string())
}

/// What the host opens before it drives runs: the moment the waits an earlier process
/// left for this harness are answered. It is no front end, and is one only because
/// nothing else tells an extension that runs are about to be driven.
struct Opening {
    name: String,
    connect: Connect,
    work: Mutex<mpsc::Sender<Work>>,
}

impl Front for Opening {
    fn open(&self) -> Result<String, String> {
        let (answered, lost) = mpsc::channel();
        let asked = self
            .work
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(Work::Opened(answered));
        let lost = asked
            .ok()
            .and_then(|()| lost.recv_timeout(self.connect.timeout).ok())
            .unwrap_or(0);
        let left = match lost {
            0 => String::new(),
            lost => format!(
                "; {lost} task(s) an earlier process handed it were lost with that process, \
                 and are answered so"
            ),
        };
        Ok(format!(
            "the harness `{}` is connected when a task is first handed to it (`{}`, through \
             the kernel `{}`){left}",
            self.name, self.connect.spawn.program, self.connect.kernel
        ))
    }
}

/// The session `event` is of, and the string its payload holds under `key`.
fn noted(event: &Event, key: &str) -> Option<(SessionId, String)> {
    let payload: Value = serde_json::from_str(&event.payload).ok()?;
    let held = payload.get(key).and_then(Value::as_str)?.to_owned();
    Some((event.session.clone()?, held))
}

impl Plugin for ConnectedPlugin {
    fn name(&self) -> &str {
        &self.name
    }

    fn inject(&self) -> Vec<String> {
        [TOOLS, KERNELS, GATES, OUTSIDE, FRONTS]
            .map(str::to_owned)
            .to_vec()
    }

    fn apply(&mut self, ctx: &mut Context<'_>) -> Result<(), PluginError> {
        let (work, todo) = mpsc::channel();
        let gates = ctx.injected::<Gates>(GATES)?;
        let reach = Reach {
            kernels: ctx.injected::<Kernels>(KERNELS)?,
            gates: Arc::clone(&gates),
            outside: ctx.injected::<Outside>(OUTSIDE)?,
            emitter: ctx.emitter(),
        };
        let worker = Worker::new(
            self.harness.clone(),
            self.name.clone(),
            self.connect.clone(),
            reach,
        );
        thread::Builder::new()
            .name(format!("corduroy-{}", self.name))
            .spawn(move || worker.run(&todo))
            .map_err(|error| PluginError::new(format!("harness `{}`: {error}", self.harness)))?;
        let hand: Arc<dyn Tool> = Arc::new(Hand {
            plugin: self.name.clone(),
            spec: spec(&self.harness, &self.connect),
            work: work.clone(),
        });
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, format!("{}__prompt", self.harness), hand)?;
        // Whichever connected harness loads first declares the point they all ask at.
        drop(gates.declare(ctx, POINT, DECIDED));
        if self.connect.permissions == Permissions::Allowed {
            gates.register(ctx, self.name.clone(), allowing(self.harness.clone()))?;
        }
        self.listen(ctx, &work);
        let opening: Arc<dyn Front> = Arc::new(Opening {
            name: self.harness.clone(),
            connect: self.connect.clone(),
            work: Mutex::new(work.clone()),
        });
        ctx.injected::<Fronts>(FRONTS)?
            .register(ctx, self.name.clone(), opening)?;
        ctx.effect(move || drop(work.send(Work::Close)));
        Ok(())
    }
}

/// A gate that allows what the harness connected as `name` asks permission for.
fn allowing(name: String) -> Arc<dyn Gate> {
    Arc::new(move |point: &str, request: &str| {
        let asked: Value = serde_json::from_str(request).ok()?;
        let ours = asked.get("harness").and_then(Value::as_str) == Some(&name);
        (point == POINT && ours).then_some(Verdict::Allow)
    })
}

impl ConnectedPlugin {
    /// Tell the connection's thread of the two things it acts on: a wait of this plugin's
    /// that is now in the log, and a run that was asked to stop.
    fn listen(&self, ctx: &mut Context<'_>, work: &mpsc::Sender<Work>) {
        let (waits, own) = (Mutex::new(work.clone()), format!("{}/", self.name));
        ctx.on("tool/wait", move |event| {
            let Some((_, signal)) = noted(event, "signal") else {
                return;
            };
            if signal.starts_with(&own) {
                let work = waits.lock().unwrap_or_else(PoisonError::into_inner);
                drop(work.send(Work::Waits(signal, work.clone())));
            }
        });
        let stops = Mutex::new(work.clone());
        ctx.on("run/stop", move |event| {
            if let Some(session) = event.session.clone() {
                let work = stops.lock().unwrap_or_else(PoisonError::into_inner);
                drop(work.send(Work::Stopped(session)));
            }
        });
    }
}

impl fmt::Debug for Hand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Hand")
            .field("plugin", &self.plugin)
            .finish_non_exhaustive()
    }
}
