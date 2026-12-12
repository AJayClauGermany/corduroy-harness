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
//!   makes another call. So is a call that comes round again in a short cycle of calls
//!   (two or three, [`CYCLE`] at most) made `repeats` times over, every call of it with the
//!   same input and the same result each time: a model that alternates between two calls
//!   that change nothing is as lost as one that repeats one.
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

/// The most calls a cycle that is caught as a repetition may have.
pub const CYCLE: usize = 3;

/// What the extension does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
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
        let operations = ctx.injected::<Operations>(OPERATIONS)?;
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
    // A message a step records as the person's carries the run's turn on, so the nudge
    // may be anywhere in it.
    let asked = session
        .turn()
        .iter()
        .any(|said| said.role == Role::User && said.text_content() == EMPTY_ANSWER);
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
            .filter_map(|call| Some((repeated(&made, &call, self.limit)?, call)))
            .fold(Message::user(), |message, (cycle, call)| {
                message.result(ToolResult::failed(call.id, refusal(self.limit, cycle)))
            });
        Ok(if refused.is_empty() {
            Next::Pass
        } else {
            Next::Continue(vec![Effect::from(refused)])
        })
    }
}

/// What a call that is not run again is answered with, when it was repeated in a cycle of
/// `cycle` calls.
fn refusal(limit: usize, cycle: usize) -> String {
    let others = cycle.saturating_sub(1);
    if others == 0 {
        format!(
            "{REPEATED} {limit} times in a row and returned the same result each time, so it \
             was not run again. Do something different, or say what is stopping you."
        )
    } else {
        let calls = if others == 1 { "call" } else { "calls" };
        format!(
            "{REPEATED} {limit} times, each time with the same {others} other {calls} in \
             between, and each of them returned the same result every time, so it was not run \
             again: going round them once more would change nothing. Do something different, \
             or say what is stopping you."
        )
    }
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

/// The length of the cycle `call` would repeat for the `limit`th time and more: 1 where the
/// last `limit` calls of `made` were all `call`, each with the same result; 2 or 3 where the
/// last `limit` rounds of that many calls were each the same calls with the same results,
/// the first of them `call`. `None` where `call` repeats nothing.
fn repeated(made: &[Made], call: &ToolCall, limit: usize) -> Option<usize> {
    let asked = input(&call.input);
    (1..=CYCLE).find(|&cycle| {
        let Some(last) = cycle
            .checked_mul(limit)
            .and_then(|span| made.len().checked_sub(span))
            .and_then(|from| made.get(from..))
        else {
            return false;
        };
        let mut rounds = last.chunks(cycle);
        let Some(first) = rounds.next() else {
            return false;
        };
        first.first().is_some_and(|start| {
            start.name == call.name
                && start.input == asked
                && rounds.all(|round| round.iter().zip(first).all(|(made, was)| made.same(was)))
                // A round that is one call over and over is the cycle of one, said as such.
                && (cycle == 1 || first.iter().any(|made| !made.same(start)))
        })
    })
}

impl Made {
    /// Whether `other` was the same call, with the same result.
    fn same(&self, other: &Self) -> bool {
        self.name == other.name
            && self.input == other.input
            && self.ok == other.ok
            && self.output == other.output
    }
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

        assert_eq!(repeated(&[same(), same()], &call, 3), None);
        assert_eq!(repeated(&[same(), same(), same()], &call, 3), Some(1));
        // Another result, another input or another call in between breaks the run.
        let changed = once("bash", r#"{"command":"ls","timeout":5}"#, "a.txt b.txt");
        assert_eq!(repeated(&[same(), changed, same()], &call, 3), None);
        let other = once("bash", r#"{"command":"pwd"}"#, "a.txt");
        assert_eq!(repeated(&[same(), same(), other], &call, 3), None);
        assert_eq!(
            repeated(&[other_first(), same(), same(), same()], &call, 3),
            Some(1)
        );
    }

    #[test]
    fn a_call_is_repeated_once_a_short_cycle_has_come_round_the_same_each_time() {
        let call = ToolCall::new("c", "write", r#"{"path":"result.txt","content":"89"}"#);
        let write = || {
            once(
                "write",
                r#"{"path":"result.txt","content":"89"}"#,
                "Wrote 2 bytes",
            )
        };
        let bash = || {
            once(
                "bash",
                r#"{"command":"echo 89 > /tmp/final"}"#,
                "not permitted",
            )
        };
        let read = || once("read", r#"{"path":"result.txt"}"#, "89");

        // Write, run, write, run, write, run: the next write would be the fourth round.
        let two = [write(), bash(), write(), bash(), write(), bash()];
        assert_eq!(repeated(&two, &call, 3), Some(2));
        // Two rounds are not yet three.
        assert_eq!(repeated(two.get(2..).unwrap(), &call, 3), None);
        // The call asked for has to be the one the cycle begins with.
        let run = ToolCall::new("d", "bash", r#"{"command":"echo 89 > /tmp/final"}"#);
        assert_eq!(repeated(&two, &run, 3), None);
        // A cycle of three.
        let three = [
            write(),
            bash(),
            read(),
            write(),
            bash(),
            read(),
            write(),
            bash(),
            read(),
        ];
        assert_eq!(repeated(&three, &call, 3), Some(3));
        // One result that differs, as after an edit that changed something, breaks it.
        let changed = [
            write(),
            bash(),
            write(),
            once("bash", r#"{"command":"echo 89 > /tmp/final"}"#, "done"),
            write(),
            bash(),
        ];
        assert_eq!(repeated(&changed, &call, 3), None);
    }

    #[test]
    fn a_refusal_says_whether_other_calls_were_in_between() {
        assert!(refusal(3, 1).starts_with(REPEATED));
        assert!(refusal(3, 1).contains("in a row"));
        assert!(refusal(3, 2).starts_with(REPEATED));
        assert!(refusal(3, 2).contains("the same 1 other call in between"));
        assert!(refusal(3, 3).contains("the same 2 other calls in between"));
    }

    fn other_first() -> Made {
        once("read", r#"{"path":"a.txt"}"#, "text")
    }
}
