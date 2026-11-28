//! `nudges`: two things said to a model that has lost its way, as steps of the loop.
//!
//! A small model, and now and then a large one, ends a run with a reply that says nothing,
//! or makes the same tool call again and again though the result does not change. Neither
//! is a failure the harness can see as one: the run finishes, or goes on to its turn limit.
//! This extension says so to the model, in the conversation, where the log shows it:
//!
//! - **An empty answer.** A reply with no words and no tool call is answered once with a
//!   request for the answer ([`EMPTY_ANSWER`]). A second empty reply ends the run as it
//!   would have.
//! - **A repeated call.** A call made `repeats` times in a row with the same input and the
//!   same result is not run again: it is answered with why ([`REPEATED`]), until the model
//!   makes another call.
//!
//! It is opt-in (`[extensions.<name>] kind = "nudges"`), and an [`Operation`] like any
//! other: it reads the session and says what to record.

use std::sync::Arc;

use async_trait::async_trait;
use corduroy_harness::core::{Message, Plugin, Role, StopReason, ToolCall, ToolResult, plugin_fn};
use corduroy_harness::{Effect, Next, OPERATIONS, Operation, Operations, Session};
use serde_json::Value;

/// What a model is told once when its reply had no words in it and asked for nothing.
pub const EMPTY_ANSWER: &str = "Your last reply was empty. Answer the request now, in words: \
     say what you found or did, or what stopped you.";

/// How the result of a call that was not run again begins.
pub const REPEATED: &str = "not run: this exact call was made";

/// How many times in a row a call may be made with the same result, unless the entry says.
pub const REPEATS: usize = 3;

/// What the extension does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Config {
    /// Whether an empty answer is asked for again, once.
    pub empty_answer: bool,
    /// How many times in a row a call may be made with the same input and the same result
    /// before it is no longer run. 0 is no limit.
    pub repeats: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            empty_answer: true,
            repeats: REPEATS,
        }
    }
}

impl Config {
    /// Both nudges, a call repeated [`REPEATS`] times at most.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether an empty answer is asked for again.
    #[must_use]
    pub const fn empty_answer(mut self, on: bool) -> Self {
        self.empty_answer = on;
        self
    }

    /// How many times in a row a call may be made with the same result; 0 is no limit.
    #[must_use]
    pub const fn repeats(mut self, repeats: usize) -> Self {
        self.repeats = repeats;
        self
    }
}

/// The extension, as the plugin `name`. Its steps are `<name>/empty-answer` and
/// `<name>/repeats`, and leave the loop with it.
#[must_use]
pub fn nudges(name: impl Into<String>, config: Config) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[OPERATIONS], move |ctx| {
        let operations = ctx.service::<Operations>(OPERATIONS)?;
        if config.empty_answer {
            let step = format!("{name}/empty-answer");
            operations.register(ctx, step.clone(), Arc::new(EmptyAnswer { name: step }))?;
        }
        if config.repeats > 0 {
            let step = format!("{name}/repeats");
            let limit = config.repeats;
            operations.register(ctx, step.clone(), Arc::new(Repeats { name: step, limit }))?;
        }
        Ok(())
    })
}

/// Asks once for the answer a reply did not hold.
struct EmptyAnswer {
    name: String,
}

#[async_trait]
impl Operation for EmptyAnswer {
    fn name(&self) -> &str {
        &self.name
    }

    async fn run(&self, session: &Session) -> anyhow::Result<Next> {
        Ok(if said_nothing(session) {
            Next::Continue(vec![Effect::from(Message::user().text(EMPTY_ANSWER))])
        } else {
            Next::Pass
        })
    }
}

/// Whether `session` ends with a reply that says nothing and asks for nothing, which the
/// model has not been asked about yet. A reply cut off at the most the model may write is
/// left alone: asking again would be cut off the same way.
fn said_nothing(session: &Session) -> bool {
    let empty = session
        .answer()
        .is_some_and(|answer| answer.trim().is_empty());
    let asked = session
        .turn()
        .first()
        .is_some_and(|first| first.role == Role::User && first.text_content() == EMPTY_ANSWER);
    empty && !asked && session.stopped() != Some(StopReason::Limit)
}

/// Keeps a call from being made again once it has been made `limit` times in a row with
/// the same result.
struct Repeats {
    name: String,
    limit: usize,
}

#[async_trait]
impl Operation for Repeats {
    fn name(&self) -> &str {
        &self.name
    }

    async fn run(&self, session: &Session) -> anyhow::Result<Next> {
        let made = made(session);
        let refused = session
            .pending_calls()
            .into_iter()
            .filter(|call| repeated(&made, call, self.limit))
            .fold(Message::user(), |message, call| {
                message.result(ToolResult::failed(call.id, refusal(self.limit)))
            });
        Ok(if refused.is_empty() {
            Next::Pass
        } else {
            Next::Continue(vec![Effect::from(refused)])
        })
    }
}

/// What a call that is not run again is answered with.
fn refusal(limit: usize) -> String {
    format!(
        "{REPEATED} {limit} times in a row and returned the same result each time, so it \
         was not run again. Do something different, or say what is stopping you."
    )
}

/// One call of the current turn that has its result: the tool, its input and what came
/// back.
struct Made {
    name: String,
    input: Value,
    ok: bool,
    output: String,
}

/// The calls of the current turn that have a result, in the order the model asked for
/// them. A call this extension did not run is left out, so that asking for it once more
/// is still the same repetition.
fn made(session: &Session) -> Vec<Made> {
    let turn = session.turn();
    let result = |id: &str| {
        turn.iter()
            .flat_map(Message::tool_results)
            .find(|result| result.id == id)
    };
    turn.iter()
        .flat_map(Message::tool_calls)
        .filter_map(|call| {
            let result = result(&call.id)?;
            let output = result.output.to_text();
            (!output.starts_with(REPEATED)).then(|| Made {
                name: call.name.clone(),
                input: input(&call.input),
                ok: result.ok,
                output,
            })
        })
        .collect()
}

/// A call's input as JSON, so that spacing and the order of keys do not make two inputs
/// differ; text that is not JSON stands as itself.
fn input(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned()))
}

/// Whether the last `limit` calls of `made` were all `call`, each with the same result.
fn repeated(made: &[Made], call: &ToolCall, limit: usize) -> bool {
    let Some(last) = made
        .len()
        .checked_sub(limit)
        .and_then(|from| made.get(from..))
    else {
        return false;
    };
    let asked = input(&call.input);
    last.first().is_some_and(|first| {
        last.iter().all(|earlier| {
            earlier.name == call.name
                && earlier.input == asked
                && earlier.ok == first.ok
                && earlier.output == first.output
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn once(name: &str, input: &str, output: &str) -> Made {
        Made {
            name: name.to_owned(),
            input: super::input(input),
            ok: true,
            output: output.to_owned(),
        }
    }

    #[test]
    fn a_call_is_repeated_once_the_last_few_were_it_with_one_result() {
        let call = ToolCall::new("c", "bash", r#"{"command":"ls","timeout":5}"#);
        // Spacing and the order of keys aside, the same input.
        let same = || once("bash", r#"{ "timeout": 5, "command": "ls" }"#, "a.txt");

        assert!(!repeated(&[same(), same()], &call, 3));
        assert!(repeated(&[same(), same(), same()], &call, 3));
        // Another result, another input or another call in between breaks the run.
        let changed = once("bash", r#"{"command":"ls","timeout":5}"#, "a.txt b.txt");
        assert!(!repeated(&[same(), changed, same()], &call, 3));
        let other = once("bash", r#"{"command":"pwd"}"#, "a.txt");
        assert!(!repeated(&[same(), same(), other], &call, 3));
        assert!(repeated(&[other_first(), same(), same(), same()], &call, 3));
    }

    fn other_first() -> Made {
        once("read", r#"{"path":"a.txt"}"#, "text")
    }
}
