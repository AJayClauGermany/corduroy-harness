//! `x-ask-again`: a loop that looks at the model's answer before it is recorded, and asks
//! again, once or a few times, where the answer calls a tool it was not offered.
//!
//! **A prototype** of one answer to G28 in `docs/open-questions.md` (can a loop ask the
//! model and look before the answer is recorded?); X34 in `docs/prototypes.md` says what it
//! found. It is the [`StandardLoop`] but where a step asks the model: the answer comes
//! back unrecorded ([`Run::ask_aside`]). An answer whose every call is to a tool the
//! request offered, with an input that is a JSON object, is kept ([`Run::keep`]) as the
//! standard loop would have recorded it. Any other is set aside ([`Run::set_aside`]): in
//! the log as `model/aside`, outside the conversation, its cost counted. The model is then
//! asked again, the same request with a note after the conversation that says what was
//! wrong. The last time it may be asked, its answer is kept whatever it holds, so the run
//! goes on as it would have and the tool's error result tells the model.
//!
//! What it trades against the standard loop: a bad call never reaches the conversation, so
//! the model is not shown it and its error result at every later request; and a request is
//! made again, whole, for each answer set aside.

use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use corduroy_harness::core::{Message, ModelReply, Plugin, plugin_fn};
use corduroy_harness::{HarnessError, LOOPS, Loop, Loops, Run, Shaped, StandardLoop, Step};
use serde_json::Value;

/// The name the loop is registered under, unless the entry is named otherwise.
pub const ASK_AGAIN: &str = "ask-again";

/// How many times a step asks again, unless the entry says.
pub const TIMES: usize = 1;

/// The extension, as the plugin `name`: the loop, registered in [`Loops`] under `name`,
/// which asks again `times` times at most in one step.
#[must_use]
pub fn ask_again(name: impl Into<String>, times: usize) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[LOOPS], move |ctx| {
        let asks = AskAgain {
            name: name.clone(),
            times,
        };
        ctx.injected::<Loops>(LOOPS)?
            .register(ctx, name.clone(), Arc::new(asks))?;
        Ok(())
    })
}

/// The loop.
#[derive(Debug, Clone)]
pub struct AskAgain {
    /// What a request it changed is recorded as shaped by.
    name: String,
    /// How many times a step asks again at most.
    times: usize,
}

#[async_trait]
impl Loop for AskAgain {
    async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError> {
        let session = run.session();
        // Everything but asking the model is the standard loop's: if a step of it does
        // something other than ask, that is the step. The standard loop asks only once
        // nothing else applies, so only then is it this loop's turn.
        if let Some(step) = run.operate(&session, run.operations()).await? {
            return Ok(step);
        }
        if !asks(run, &session) {
            return StandardLoop.step(run).await;
        }
        let mut shaped = run.shape(&session, run.request(&session));
        let mut times = 0;
        loop {
            let reply = match run.ask_aside(&shaped).await? {
                Ok(reply) => reply,
                Err(ended) => return Ok(ended),
            };
            let Some(wrong) = wrong(&shaped, &reply) else {
                return run.keep(reply);
            };
            if times == self.times {
                return run.keep(reply);
            }
            times += 1;
            run.set_aside(reply, &wrong)?;
            shaped = noted(shaped, &self.name, &wrong);
        }
    }
}

/// Whether the standard loop's step for `session` is to ask the model: no call to make,
/// nothing waited for, no answer that ends the run and no turn limit reached.
fn asks(run: &Run<'_>, session: &corduroy_harness::Session) -> bool {
    let answered = session
        .conversation()
        .last()
        .is_none_or(|last| last.role == corduroy_harness::core::Role::Assistant);
    let limit = usize::try_from(run.harness().max_turns()).unwrap_or(usize::MAX);
    session.pending_calls().is_empty()
        && run.journal().awaiting().is_empty()
        && !answered
        && session.model_turns() < limit
}

/// What is wrong with `reply` to `shaped`, if anything: a call to a tool the request did
/// not offer, or one whose input is not a JSON object.
fn wrong(shaped: &Shaped, reply: &ModelReply) -> Option<String> {
    let offered: BTreeSet<&str> = shaped
        .request
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect();
    reply.message.tool_calls().find_map(|call| {
        if !offered.contains(call.name.as_str()) {
            let tools = offered.iter().copied().collect::<Vec<_>>().join(", ");
            return Some(format!(
                "Your last answer called `{}`, which is not one of your tools. Your tools are: \
                 {tools}. Answer again, calling only those.",
                call.name
            ));
        }
        let object =
            serde_json::from_str::<Value>(&call.input).is_ok_and(|input| input.is_object());
        (!object).then(|| {
            format!(
                "Your last answer called `{}` with an input that is not a JSON object. Answer \
                 again, with the input as one JSON object.",
                call.name
            )
        })
    })
}

/// `shaped` with `note` after the conversation, as `by` shaped it.
fn noted(mut shaped: Shaped, by: &str, note: &str) -> Shaped {
    let messages = &mut shaped.request.messages;
    // A note asked for again replaces the one before, so the request grows by one at most.
    if shaped.by.last().is_some_and(|last| last == by) {
        messages.pop();
    } else {
        shaped.by.push(by.to_owned());
    }
    messages.push(Message::user().text(note));
    shaped
}
