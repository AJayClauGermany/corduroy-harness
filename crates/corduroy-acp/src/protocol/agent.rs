//! corduroy as the agent of the Agent Client Protocol: a front end.
//!
//! A program that speaks the protocol (an editor, another harness, a script) starts the
//! agent as a process and talks to it over its standard input and output. This is the
//! extension that answers. It is a [`Front`], so it starts nothing until the host opens
//! it, and it drives nothing: what the client does is recorded through [`Outside`] and
//! the host takes the run on.
//!
//! | The client | Here |
//! | --- | --- |
//! | `initialize` | The version (1) and what this agent can do |
//! | `session/new` | A session `acp-<n>` is started ([`Outside::start`]) |
//! | `session/load`, `session/resume` | A session the log holds is taken up; `load` tells what was said in it |
//! | `session/list` | The sessions a person started |
//! | `session/prompt` | Recorded as what the person says ([`Outside::say_message`]); answered when the run ends, with why |
//! | `session/cancel` | The run is asked to stop ([`Outside::stop`]) |
//!
//! | The record | The client is told |
//! | --- | --- |
//! | what the model writes, as it writes (the live channel) | `agent_message_chunk`, `agent_thought_chunk` |
//! | `tool/call`, `tool/start`, `tool/result` | `tool_call`, then `tool_call_update` |
//! | `gate/decision` that asks | `session/request_permission`; its answer is recorded ([`Outside::answer`]) |
//! | `run/end` | the response to `session/prompt` |
//!
//! Left out, each a finding in `docs/prototypes.md`: the client's files and terminals
//! (`fs/*`, `terminal/*`: the agent's tools use their own), MCP servers handed to a
//! session, modes, plans, and an answer that lasts ("always allow").

mod content;
mod serving;
mod updates;

use std::fmt;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use corduroy_harness::core::{
    Context, Emitter, EventStream, ListenerId, Pattern, Plugin, PluginError, TOOLS, Tools,
};
use corduroy_harness::{FRONTS, Front, Fronts, OUTSIDE, Outside};

use super::wire::{self, Sender};
use serving::{Parts, Serving};

/// What the host shows a person when the front end opens. Nothing in it lets anyone in:
/// whoever holds the process's pipes is already in.
const LINE: &str = "speaking the Agent Client Protocol on standard input and output (a prototype)";

/// What a client is read from and written to.
type Pipes = (Box<dyn Read + Send>, Box<dyn Write + Send>);

/// Where the client is.
enum Channel {
    /// On the process's standard input and output.
    Process,
    /// On pipes handed over, until they are taken.
    Given(Option<Pipes>),
}

/// The plugin that speaks the protocol as the agent. See [`agent`].
pub struct AgentPlugin {
    name: String,
    workspace: PathBuf,
    channel: Arc<Mutex<Channel>>,
}

impl fmt::Debug for AgentPlugin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentPlugin")
            .field("name", &self.name)
            .field("workspace", &self.workspace)
            .finish_non_exhaustive()
    }
}

/// A plugin named `name` that answers a client of the Agent Client Protocol.
///
/// It answers on the process's standard input and output, for the agent that works in
/// `workspace`, once the host opens it: it registers a [`Front`] in [`Fronts`] and waits.
/// A host that opens it must write nothing else to its standard output, which is the
/// protocol's from then on.
#[must_use]
pub fn agent(name: impl Into<String>, workspace: impl Into<PathBuf>) -> AgentPlugin {
    AgentPlugin {
        name: name.into(),
        workspace: workspace.into(),
        channel: Arc::new(Mutex::new(Channel::Process)),
    }
}

impl AgentPlugin {
    /// Answer a client on `read` and `write`, not on the process's own input and output:
    /// for a host that holds the connection itself, and for tests.
    #[must_use]
    pub fn over(
        mut self,
        read: impl Read + Send + 'static,
        write: impl Write + Send + 'static,
    ) -> Self {
        let pipes: Pipes = (Box::new(read), Box::new(write));
        self.channel = Arc::new(Mutex::new(Channel::Given(Some(pipes))));
        self
    }
}

/// A connection being served, and what tells it of events.
struct Open {
    serving: Arc<Serving>,
    listener: ListenerId,
}

/// The front end: closed until the host opens it.
struct Acp {
    name: String,
    workspace: PathBuf,
    events: Arc<EventStream>,
    outside: Arc<Outside>,
    tools: Arc<Tools>,
    emitter: Emitter,
    channel: Arc<Mutex<Channel>>,
    open: Mutex<Option<Open>>,
}

/// Start `work` on a thread named `name`.
fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> Result<(), String> {
    thread::Builder::new()
        .name(name.to_owned())
        .spawn(work)
        .map(drop)
        .map_err(|error| format!("the Agent Client Protocol is not spoken: {error}"))
}

impl Acp {
    /// The pipes to the client, taken once.
    fn pipes(&self) -> Result<Pipes, String> {
        let mut channel = self.channel.lock().unwrap_or_else(PoisonError::into_inner);
        match &mut *channel {
            Channel::Process => Ok((Box::new(io::stdin()), Box::new(io::stdout()))),
            Channel::Given(pipes) => pipes
                .take()
                .ok_or_else(|| format!("`{}` had one connection, which has ended", self.name)),
        }
    }

    /// Stop telling the client anything.
    fn close(&self) {
        let open = self
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(open) = open {
            open.serving.close();
            self.events.unsubscribe(open.listener);
        }
    }
}

impl Front for Acp {
    fn open(&self) -> Result<String, String> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if open.is_some() {
            return Ok(LINE.to_owned());
        }
        let (read, write) = self.pipes()?;
        let parts = Parts {
            name: self.name.clone(),
            workspace: self.workspace.clone(),
            events: Arc::clone(&self.events),
            outside: Arc::clone(&self.outside),
            tools: Arc::clone(&self.tools),
            emitter: self.emitter.clone(),
        };
        let sender = Sender::over(write, "corduroy-acp-writer")?;
        let serving = Arc::new(Serving::new(parts, sender));
        let heard = Arc::clone(&serving);
        let listener = self
            .events
            .subscribe(Pattern::any(), move |event| heard.heard(event));
        let (reading, following) = (Arc::clone(&serving), Arc::clone(&serving));
        let started = spawn("corduroy-acp-reader", move || {
            wire::read(read, |incoming| reading.take(incoming));
            reading.gone();
        })
        .and_then(|()| spawn("corduroy-acp-live", move || following.follow()));
        if let Err(error) = started {
            serving.close();
            self.events.unsubscribe(listener);
            return Err(error);
        }
        *open = Some(Open { serving, listener });
        drop(open);
        Ok(LINE.to_owned())
    }

    fn closed(&self) -> bool {
        self.open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|open| open.serving.is_closed())
    }
}

impl Plugin for AgentPlugin {
    fn name(&self) -> &str {
        &self.name
    }

    fn inject(&self) -> Vec<String> {
        vec![OUTSIDE.to_owned(), FRONTS.to_owned(), TOOLS.to_owned()]
    }

    fn apply(&mut self, ctx: &mut Context<'_>) -> Result<(), PluginError> {
        // The directory as the system names it, so that a client's own name for it is
        // told to be the same.
        let workspace = self
            .workspace
            .canonicalize()
            .unwrap_or_else(|_| self.workspace.clone());
        let acp = Arc::new(Acp {
            name: self.name.clone(),
            workspace,
            events: ctx.events(),
            outside: ctx.injected::<Outside>(OUTSIDE)?,
            tools: ctx.injected::<Tools>(TOOLS)?,
            emitter: ctx.emitter(),
            channel: Arc::clone(&self.channel),
            open: Mutex::new(None),
        });
        let front: Arc<dyn Front> = Arc::<Acp>::clone(&acp);
        ctx.injected::<Fronts>(FRONTS)?
            .register(ctx, self.name.clone(), front)?;
        ctx.effect(move || acp.close());
        Ok(())
    }
}
