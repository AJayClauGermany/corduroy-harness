//! `x-scheduler`: a tool call that waits for a time, the model's or an add-on's.
//!
//! **A prototype** of three open questions in `docs/open-questions.md`. I6 names a
//! scheduler as what the agent's own automations lack ("what it cannot do until there is a
//! scheduler is wake at a time") and decides it is an extension that raises signals. E6
//! asks what shape an add-on's tool call that waits for a signal takes, which the design
//! says is tried as a service before it is an interface of the world. G29 asks whether a
//! wait may outlast the process that recorded it. Nothing here is promised;
//! `docs/prototypes.md`, X27, says what it found.
//!
//! What it adds, under the plugin's name (`scheduler` below):
//!
//! | What | Name | Does |
//! | --- | --- | --- |
//! | tool | `scheduler__wait` | the model's call waits `seconds`, and its result says the wait is over |
//! | service | `scheduler`, method `wait` | the same for the tool call an add-on is serving: `{"seconds"}` in, `{"signal", "due"}` back |
//! | front | `scheduler` | when runs are about to be driven, the waits an earlier process left are armed again |
//!
//! A wait is the signal `scheduler/at/<due>/<call>`, `<due>` in milliseconds since 1970,
//! recorded in the log as any wait is. The time is in the name, so a later process reads it
//! back from the log and needs nothing kept of its own: a wait whose time passed while no
//! process ran is over as soon as one does. The signal is raised from a thread of the
//! plugin's own, once the wait is heard in the log, never from a listener.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use corduroy_harness::core::call;
use corduroy_harness::core::{
    CallError, Context, Plugin, PluginError, SERVICES, Service, Services, SessionId, TOOLS, Tool,
    ToolError, ToolOutput, ToolSpec, Tools,
};
use corduroy_harness::{FRONTS, Front, Fronts, OUTSIDE, Outside};
use serde_json::{Value, json};

/// The longest a call may wait, unless the entry says.
pub const MOST: Duration = Duration::from_secs(3600);

/// The extension, as the plugin `name`. A call waits `most` at the most.
#[must_use]
pub fn scheduler(name: impl Into<String>, most: Duration) -> SchedulerPlugin {
    SchedulerPlugin {
        name: name.into(),
        most,
    }
}

/// See [the module](self).
#[derive(Debug)]
pub struct SchedulerPlugin {
    name: String,
    most: Duration,
}

/// What the plugin's thread is told.
enum Work {
    /// A wait of this plugin is in the log: raise its signal when its time comes.
    Arm(SessionId, String),
    /// Runs are about to be driven: arm every wait the log holds, and say how many.
    Opened(Sender<usize>),
    /// The plugin is going.
    Close,
}

/// Milliseconds since 1970, now.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// When the wait `signal` of `plugin` is over, in milliseconds since 1970, if it is one.
fn due(plugin: &str, signal: &str) -> Option<u64> {
    let rest = signal.strip_prefix(plugin)?.strip_prefix("/at/")?;
    rest.split('/').next()?.parse().ok()
}

/// Make the tool call this thread serves wait `seconds`, as `plugin`'s, and return the
/// signal it waits for and when that comes.
fn wait(plugin: &str, most: Duration, input: &str) -> Result<(String, u64), String> {
    let input: Value = serde_json::from_str(input).map_err(|error| error.to_string())?;
    let seconds = input
        .get("seconds")
        .and_then(Value::as_u64)
        .filter(|seconds| *seconds > 0)
        .ok_or("`seconds` is a whole number, 1 or more")?;
    if seconds > most.as_secs() {
        return Err(format!(
            "a call waits {} seconds at the most; ask for less, and wait again if need be",
            most.as_secs()
        ));
    }
    let id = call::current()
        .and_then(|now| now.call)
        .ok_or("only a tool call can wait, and nothing is serving one")?;
    let due = now().saturating_add(seconds.saturating_mul(1000));
    let signal = format!("{plugin}/at/{due}/{id}");
    if !call::wait_for(&signal) {
        return Err("the call cannot wait".to_owned());
    }
    Ok((signal, due))
}

/// The model's tool.
struct Waiting {
    plugin: String,
    most: Duration,
}

impl fmt::Debug for Waiting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Waiting")
            .field("plugin", &self.plugin)
            .finish_non_exhaustive()
    }
}

impl Tool for Waiting {
    fn spec(&self) -> ToolSpec {
        let schema = json!({
            "type": "object",
            "properties": {
                "seconds": {
                    "type": "integer",
                    "description": format!("How long, 1 to {}", self.most.as_secs()),
                },
            },
            "required": ["seconds"],
        });
        ToolSpec::new(
            format!("{}__wait", self.plugin),
            "Wait a while before going on: for something to finish elsewhere (a build, a \
             deployment, a job you started), or until a time you were asked to act at. Your \
             run waits, and goes on when the time has come, even if this program was \
             restarted meanwhile.",
            schema.to_string(),
        )
        .replay_safe(true)
    }

    fn call(&self, input: &str) -> Result<ToolOutput, ToolError> {
        wait(&self.plugin, self.most, input).map_err(ToolError::InvalidInput)?;
        // What the call returns is the signal's, when it comes.
        Ok(ToolOutput::text(""))
    }
}

/// The service an add-on makes its own tool call wait through.
struct Scheduling {
    plugin: String,
    most: Duration,
}

impl fmt::Debug for Scheduling {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Scheduling")
            .field("plugin", &self.plugin)
            .finish_non_exhaustive()
    }
}

impl Service for Scheduling {
    fn call(&self, caller: &str, method: &str, payload: &str) -> Result<String, CallError> {
        if method != "wait" {
            return Err(CallError::Unknown(format!("method `{method}`")));
        }
        let (signal, due) = wait(&self.plugin, self.most, payload)
            .map_err(|error| CallError::InvalidInput(format!("`{caller}` cannot wait: {error}")))?;
        Ok(json!({ "signal": signal, "due": due }).to_string())
    }
}

/// Raises the signals of the waits it was told of when their time comes, on a thread of its
/// own.
struct Worker {
    plugin: String,
    outside: Arc<Outside>,
    /// What waits, by when it is over and its signal.
    timers: BTreeMap<(u64, String), SessionId>,
}

impl Worker {
    fn run(mut self, todo: &Receiver<Work>) {
        loop {
            let next = self.timers.keys().next().map(|(due, _)| *due);
            let asked = next.map_or_else(
                || todo.recv().map_err(|_| RecvTimeoutError::Disconnected),
                |due| todo.recv_timeout(Duration::from_millis(due.saturating_sub(now()))),
            );
            match asked {
                Ok(Work::Arm(session, signal)) => self.arm(session, signal),
                Ok(Work::Opened(answer)) => {
                    // What is over already is raised before the host hears back: it takes
                    // runs on once the fronts are open, and a signal recorded while it does
                    // reaches the model as the placeholder that stood in for it.
                    let armed = self.rearm();
                    self.raise_due();
                    // Whoever asked may have stopped waiting for the count.
                    answer.send(armed).unwrap_or_default();
                }
                Ok(Work::Close) | Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => self.raise_due(),
            }
        }
    }

    fn arm(&mut self, session: SessionId, signal: String) {
        if let Some(due) = due(&self.plugin, &signal) {
            self.timers.insert((due, signal), session);
        }
    }

    /// Arm every wait of this plugin the log holds; return how many.
    fn rearm(&mut self) -> usize {
        let own: Vec<_> = self
            .outside
            .waits()
            .into_iter()
            .filter(|wait| due(&self.plugin, &wait.signal).is_some())
            .collect();
        let count = own.len();
        for wait in own {
            self.arm(wait.session, wait.signal);
        }
        count
    }

    /// Raise the signal of every wait whose time has come. One that cannot be recorded is
    /// let go: the stream is closed, and whoever commits next is told.
    fn raise_due(&mut self) {
        let now = now();
        let due: Vec<(u64, String)> = self
            .timers
            .keys()
            .take_while(|(due, _)| *due <= now)
            .cloned()
            .collect();
        for key in due {
            let Some(session) = self.timers.remove(&key) else {
                continue;
            };
            let (_, signal) = key;
            let late = now.saturating_sub(key.0) / 1000;
            let said = if late > 1 {
                format!("The wait is over, {late} seconds after the time asked for.")
            } else {
                "The wait is over.".to_owned()
            };
            drop(self.outside.signal(&self.plugin, &session, &signal, &said));
        }
    }
}

/// What the host opens before it drives runs: the moment the waits an earlier process left
/// are armed again. It is no front end, and is one only because nothing else tells an
/// extension that runs are about to be driven.
struct Opening {
    plugin: String,
    work: Mutex<Sender<Work>>,
}

impl Front for Opening {
    fn open(&self) -> Result<String, String> {
        let (answer, armed) = mpsc::channel();
        self.work
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(Work::Opened(answer))
            .map_err(|_| format!("the {} has stopped", self.plugin))?;
        let armed = armed
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| format!("the {} did not answer", self.plugin))?;
        Ok(match armed {
            0 => format!("`{}__wait` makes a call wait for a time", self.plugin),
            armed => format!(
                "`{}__wait` makes a call wait for a time; {armed} wait(s) an earlier process \
                 left are armed again",
                self.plugin
            ),
        })
    }
}

impl Plugin for SchedulerPlugin {
    fn name(&self) -> &str {
        &self.name
    }

    fn inject(&self) -> Vec<String> {
        [TOOLS, SERVICES, OUTSIDE, FRONTS]
            .map(str::to_owned)
            .to_vec()
    }

    fn apply(&mut self, ctx: &mut Context<'_>) -> Result<(), PluginError> {
        let (work, todo) = mpsc::channel();
        let worker = Worker {
            plugin: self.name.clone(),
            outside: ctx.injected::<Outside>(OUTSIDE)?,
            timers: BTreeMap::new(),
        };
        thread::Builder::new()
            .name(format!("corduroy-{}", self.name))
            .spawn(move || worker.run(&todo))
            .map_err(|error| PluginError::new(format!("{}: {error}", self.name)))?;
        let tool: Arc<dyn Tool> = Arc::new(Waiting {
            plugin: self.name.clone(),
            most: self.most,
        });
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, format!("{}__wait", self.name), tool)?;
        let service: Arc<dyn Service> = Arc::new(Scheduling {
            plugin: self.name.clone(),
            most: self.most,
        });
        ctx.injected::<Services>(SERVICES)?
            .register(ctx, self.name.clone(), service)?;
        // A wait is armed once it is in the log, so that its signal always finds it there.
        let (heard, own) = (Mutex::new(work.clone()), format!("{}/", self.name));
        ctx.on("tool/wait", move |event| {
            let payload: Value = serde_json::from_str(&event.payload).unwrap_or(Value::Null);
            let signal = payload.get("signal").and_then(Value::as_str);
            if let (Some(signal), Some(session)) = (signal, event.session.clone())
                && signal.starts_with(&own)
            {
                let work = heard.lock().unwrap_or_else(PoisonError::into_inner);
                drop(work.send(Work::Arm(session, signal.to_owned())));
            }
        });
        let opening: Arc<dyn Front> = Arc::new(Opening {
            plugin: self.name.clone(),
            work: Mutex::new(work.clone()),
        });
        ctx.injected::<Fronts>(FRONTS)?
            .register(ctx, self.name.clone(), opening)?;
        ctx.effect(move || drop(work.send(Work::Close)));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_says_when_it_is_over_in_its_name() {
        assert_eq!(
            due("scheduler", "scheduler/at/1700000000000/call_1"),
            Some(1_700_000_000_000)
        );
        assert_eq!(due("scheduler", "scheduler/at/soon/call_1"), None);
        assert_eq!(due("scheduler", "other/at/1/call_1"), None);
        assert_eq!(due("scheduler", "schedulers/at/1/call_1"), None);
    }

    #[test]
    fn only_a_tool_call_waits_and_for_no_longer_than_the_most() {
        let most = Duration::from_secs(60);
        let refused = wait("scheduler", most, r#"{"seconds": 5}"#).unwrap_err();
        assert!(refused.contains("only a tool call"), "{refused}");
        let (((signal, due), now_then), waits) =
            call::within(SessionId::new("main"), "call_7".to_owned(), || {
                (wait("scheduler", most, r#"{"seconds": 5}"#).unwrap(), now())
            });
        assert_eq!(waits, std::slice::from_ref(&signal));
        assert!(signal.starts_with("scheduler/at/") && signal.ends_with("/call_7"));
        assert!((now_then + 4000..=now_then + 5000).contains(&due), "{due}");
        let (long, _) = call::within(SessionId::new("main"), "call_8".to_owned(), || {
            wait("scheduler", most, r#"{"seconds": 61}"#)
        });
        assert!(long.unwrap_err().contains("60 seconds at the most"));
    }
}
