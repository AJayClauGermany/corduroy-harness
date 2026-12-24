//! A loop an add-on defines: a service the harness asks what each step does.
//!
//! An add-on runs no loop of its own. It provides the service `loop/<name>`, and a session
//! whose [loop](crate::Setup::looping) is `<name>` has each step decided by it: the harness
//! calls its method `step` with the session's turn so far, and the answer says which *one*
//! thing to do next. The harness does it. So the add-on only reads and returns, and what
//! every run keeps is kept whatever it answers: the gates are asked before a call is made, a
//! call that waits makes the run wait, a stop and the limits hold.
//!
//! `<name>` is the providing plugin's own, or `<plugin>/<what>` where it has more than one
//! (`pair/red`), and what the loop does is recorded under that plugin.
//!
//! What `step` is given:
//!
//! ```json
//! {"session": "main/1", "turns": 2, "max_turns": 12,
//!  "pending": [{"id": "c2", "tool": "read", "input": {"path": "a.rs"}}],
//!  "turn": [
//!    {"message": {"role": "user", "parts": []}, "source": "user"},
//!    {"message": {"role": "assistant", "parts": []}, "source": "agent"},
//!    {"call": {"id": "loop:pair/red:41", "tool": "tests__run", "input": {}},
//!     "result": {"ok": true, "output": "1 failed", "returned": {"code": 1}}}]}
//! ```
//!
//! `turn` is all that was said since the turn began, and every call the loop made itself, in
//! order. `pending` is what the model asked for and nothing has answered. A call of the
//! loop's without a `result` was cut off with its process. The add-on is to keep nothing
//! between steps that this does not hold, so a step it did not answer is asked again, once.
//!
//! What it answers, one of a closed set:
//!
//! | Answer | What the harness does |
//! | --- | --- |
//! | `{"do": "ask"}` | asks the model; with `"tools"`, names of the offered tools to offer alone |
//! | `{"do": "calls"}` | makes the calls the model asked for |
//! | `{"do": "call", "tool", "input"}` | makes a call of the loop's own, with its whole trail |
//! | `{"do": "say", "text"}` | tells the model something, as the loop's words and nobody else's |
//! | `{"do": "end"}` | ends the run; with `"failed"`, as failed, and why |
//!
//! There is no answer for waiting: a run waits because one of its calls does, which the
//! harness sees for itself, and it asks nothing until what it waits for has come.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use anyhow::Context as _;
use async_trait::async_trait;
use corduroy_core::{CallError, Event, LOOP_SERVICE, Role, Services, Source, ToolCall};
use serde_json::{Value, json};

use crate::harness::HarnessError;
use crate::loops::{Loop, Run, Step};
use crate::session::{End, Session};

/// Who the harness calls the service as.
const CALLER: &str = "harness";

/// How many things a loop may do in a row without the model being asked, before the run is
/// ended as failed: a loop that is not a program's own is not to run for ever.
pub const MAX_IDLE: usize = 32;

/// The loop a service answers for. See [the module](self).
#[derive(Debug, Clone)]
pub struct ServiceLoop {
    name: String,
}

/// What a service said to do next.
#[derive(Debug)]
enum Next {
    /// Ask the model.
    Ask {
        /// The tools to offer, of those the session has; all of them where it is not said.
        tools: Option<Vec<String>>,
    },
    /// Make the calls the model asked for.
    Calls,
    /// Make a call of the loop's own.
    Call { tool: String, input: Value },
    /// Tell the model something.
    Say { text: String },
    /// End the run.
    End { failed: Option<String> },
}

impl Next {
    /// Read what a service answered. What it says beside what is known here is an error, so
    /// that nothing it asked for is passed over.
    fn read(answer: &Value) -> Result<Self, String> {
        let unread = || format!("it answered what is no step: `{answer}`");
        let text = |name: &str| answer.get(name).and_then(Value::as_str).map(str::to_owned);
        let (next, fields): (_, &[&str]) = match text("do").as_deref() {
            Some("ask") => {
                let tools = answer.get("tools").map(|tools| {
                    let names = tools.as_array().ok_or_else(unread)?.iter();
                    names
                        .map(|name| name.as_str().map(str::to_owned).ok_or_else(unread))
                        .collect::<Result<_, _>>()
                });
                let tools = tools.transpose()?;
                (Self::Ask { tools }, &["do", "tools"])
            }
            Some("calls") => (Self::Calls, &["do"]),
            Some("call") => {
                let tool = text("tool").ok_or_else(unread)?;
                let input = answer.get("input").cloned().unwrap_or_else(|| json!({}));
                (Self::Call { tool, input }, &["do", "tool", "input"])
            }
            Some("say") => {
                let text = text("text").ok_or_else(unread)?;
                (Self::Say { text }, &["do", "text"])
            }
            Some("end") => {
                let failed = answer
                    .get("failed")
                    .map(|_| text("failed").ok_or_else(unread));
                let failed = failed.transpose()?;
                (Self::End { failed }, &["do", "failed"])
            }
            _ => return Err(unread()),
        };
        let known = answer
            .as_object()
            .is_some_and(|said| said.keys().all(|key| fields.contains(&key.as_str())));
        known.then_some(next).ok_or_else(unread)
    }
}

impl ServiceLoop {
    /// The loop called `name`, if a service in `services` answers for one.
    #[must_use]
    pub fn find(services: &Services, name: &str) -> Option<Arc<dyn Loop>> {
        services.get(&service(name))?;
        Some(Arc::new(Self {
            name: name.to_owned(),
        }))
    }

    /// The plugin the loop is of: its name's first part.
    fn plugin(&self) -> &str {
        self.name.split('/').next().unwrap_or(&self.name)
    }

    /// Ask the service what to do next, given `trail`.
    async fn next(
        &self,
        run: &Run<'_>,
        session: &Session,
        trail: &[Value],
    ) -> Result<Next, String> {
        let pending: Vec<Value> = session
            .pending_calls()
            .into_iter()
            .map(|call| {
                let input = serde_json::from_str(&call.input).unwrap_or(Value::Null);
                json!({"id": call.id, "tool": call.name, "input": input})
            })
            .collect();
        let asked = json!({
            "session": session.id().as_str(),
            "turns": session.model_turns(),
            "max_turns": run.max_turns(),
            "pending": pending,
            "turn": trail,
        });
        let service = service(&self.name);
        let mut answer = run.call_service(CALLER, &service, "step", &asked).await;
        // A fault loses nothing: the step is asked of a fresh instance, with the same turn.
        if matches!(answer, Err(CallError::Failed(_))) {
            answer = run.call_service(CALLER, &service, "step", &asked).await;
        }
        let answer = answer.map_err(|error| error.to_string())?;
        Next::read(&answer)
    }

    /// Do `next`.
    async fn act(
        &self,
        run: &Run<'_>,
        session: &Session,
        next: Next,
        last: u64,
    ) -> Result<Step, HarnessError> {
        let pending = session.pending_calls();
        match next {
            // Between a call the model asked for and its result there is room for nothing
            // said: no provider takes a conversation with a call unanswered.
            Next::Ask { .. } | Next::Say { .. } if !pending.is_empty() => {
                Ok(self.failed("it went on with calls of the model's not made"))
            }
            Next::Ask { tools } => self.ask(run, session, tools).await,
            Next::Calls if pending.is_empty() => {
                Ok(self.failed("it asked for the model's calls, and there are none"))
            }
            Next::Calls => run.call_tools(pending).await,
            Next::Call { tool, input } => self.call(run, tool, &input, last).await,
            Next::Say { text } if text.trim().is_empty() => {
                Ok(self.failed("it told the model nothing"))
            }
            Next::Say { text } => {
                run.journal()
                    .say_as(self.plugin(), &text)
                    .map_err(|error| HarnessError::Run(error.to_string()))?;
                Ok(self.applied())
            }
            Next::End { failed: Some(why) } => Ok(Step::End(End::Failed(why))),
            Next::End { failed: None } => Ok(Step::End(End::settled(session))),
        }
    }

    /// Ask the model, offered the session's tools or those `offered` names of them.
    async fn ask(
        &self,
        run: &Run<'_>,
        session: &Session,
        offered: Option<Vec<String>>,
    ) -> Result<Step, HarnessError> {
        let last = session.conversation().last();
        if last.is_none_or(|last| last.role == Role::Assistant) {
            return Ok(self.failed("it asked the model again with nothing new said"));
        }
        if session.model_turns() >= usize::try_from(run.max_turns()).unwrap_or(usize::MAX) {
            return Ok(Step::End(End::TurnLimit));
        }
        let mut request = run.request(session);
        if let Some(offered) = offered {
            request.tools.retain(|tool| offered.contains(&tool.name));
        }
        run.ask_model(&request).await
    }

    /// Make a call of the loop's own.
    async fn call(
        &self,
        run: &Run<'_>,
        tool: String,
        input: &Value,
        last: u64,
    ) -> Result<Step, HarnessError> {
        let id = format!("{}{last}", own_calls(&self.name));
        let call = ToolCall::new(id, tool, input.to_string());
        // What it came to is in the turn the loop is asked with next.
        match run.call_as(self.plugin(), call).await? {
            Ok(()) => Ok(self.applied()),
            Err(why) => Ok(self.failed(&why)),
        }
    }

    fn applied(&self) -> Step {
        Step::Applied(self.name.clone())
    }

    /// The run ended because the loop could not be followed.
    fn failed(&self, why: &str) -> Step {
        Step::End(End::Failed(format!(
            "the loop `{}` failed: {why}",
            self.name
        )))
    }
}

#[async_trait]
impl Loop for ServiceLoop {
    async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError> {
        let session = run.session();
        // What the standard step does before anything else, and a loop has no say in.
        if let Some(step) = run.ask_gates(&session)? {
            return Ok(step);
        }
        if session.pending_calls().is_empty() && !run.journal().awaiting().is_empty() {
            return Ok(Step::Wait);
        }
        let (trail, last) = run
            .journal()
            .turn_trail(&own_calls(&self.name))
            .map_err(|error| HarnessError::Run(error.to_string()))?;
        if idle(&trail) >= MAX_IDLE {
            return Ok(self.failed("it did not ask the model for too long"));
        }
        match self.next(run, &session, &trail).await {
            Ok(next) => self.act(run, &session, next, last).await,
            Err(why) => Ok(self.failed(&why)),
        }
    }
}

/// The service that answers for the loop `name`.
fn service(name: &str) -> String {
    format!("{LOOP_SERVICE}{name}")
}

/// What the ids of the calls the loop `name` makes itself begin with: the rest is the event
/// the turn had come to, so an id is never used twice, whichever process makes the call.
fn own_calls(name: &str) -> String {
    format!("loop:{name}:")
}

/// How many entries the loop itself put at the end of `trail`, since the model spoke.
fn idle(trail: &[Value]) -> usize {
    trail
        .iter()
        .rev()
        .take_while(|entry| entry.get("source") != Some(&json!("agent")))
        .count()
}

/// One entry of a turn's `trail` for `event`, if it is one: something said, or a call the
/// loop made, whose id begins with `own`. A call's result joins the entry of the call.
pub(crate) fn note(trail: &mut Vec<Value>, event: &Event, own: &str) -> anyhow::Result<()> {
    let payload = || -> anyhow::Result<Value> {
        serde_json::from_str(&event.payload)
            .with_context(|| format!("event {} is not JSON", event.id))
    };
    // Only what a plugin's call leaves: the model's calls are in its messages.
    let of_plugin = matches!(event.source, Source::Plugin(_));
    let own = |payload: &Value| {
        let id = payload.get("id").and_then(Value::as_str);
        of_plugin && id.is_some_and(|id| id.starts_with(own))
    };
    match event.topic.as_str() {
        crate::session::MESSAGE => trail.push(json!({
            "message": payload()?,
            "source": event.source.to_string(),
        })),
        "tool/call" if of_plugin => {
            let call = payload()?;
            if own(&call) {
                trail.push(json!({ "call": call }));
            }
        }
        "tool/result" if of_plugin => {
            let mut result = payload()?;
            if own(&result) {
                let id = result.get("id").cloned();
                let made = trail
                    .iter_mut()
                    .rev()
                    .find(|entry| entry.pointer("/call/id") == id.as_ref())
                    .and_then(Value::as_object_mut);
                if let (Some(made), Some(fields)) = (made, result.as_object_mut()) {
                    fields.remove("id");
                    fields.remove("tool");
                    made.insert("result".to_owned(), result);
                }
            }
        }
        _ => {}
    }
    Ok(())
}
