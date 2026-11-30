//! The `nudges` extension through the loop, with a scripted model.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use corduroy_harness::core::{Message, Role, TOOLS, ToolSpec, Tools, plugin_fn, tool_fn};
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::{Harness, HarnessError, Outcome, Status};
use corduroy_std::nudges::{Config, EMPTY_ANSWER, REPEATED, nudges};
use corduroy_std::{Asked, Extensions, NUDGES, Places};
use serde_json::json;

/// A harness, the model it asks, and how often its one tool ran.
type Fixture = (Harness, Arc<ScriptedProvider>, Arc<AtomicUsize>);

/// A harness whose model says `replies`, with the nudges of `config` and one tool, `look`,
/// which finds nothing every time and counts how often it ran.
fn harness(
    config: Config,
    replies: impl IntoIterator<Item = Message>,
) -> Result<Fixture, HarnessError> {
    let model = Arc::new(ScriptedProvider::new(replies));
    let provider: Arc<ScriptedProvider> = Arc::clone(&model);
    let harness = Harness::new(provider)?;
    let ran = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&ran);
    harness.plugin(plugin_fn("looker", &[TOOLS], move |ctx| {
        let counted = Arc::clone(&counted);
        let spec = ToolSpec::new("look", "Look somewhere.", r#"{"type":"object"}"#);
        let look = tool_fn(spec, move |_input| {
            counted.fetch_add(1, Ordering::Relaxed);
            Ok("nothing here".to_owned())
        });
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "look", Arc::new(look))?;
        Ok(())
    }));
    harness.plugin(nudges("nudges", config));
    Ok((harness, model, ran))
}

/// What each tool call of the run was answered with, in order.
fn results(outcome: &Outcome) -> Vec<(bool, String)> {
    outcome
        .session
        .conversation()
        .iter()
        .flat_map(Message::tool_results)
        .map(|result| (result.ok, result.output.to_text()))
        .collect()
}

/// How many times the model was asked for the answer its reply did not hold.
fn asked_again(outcome: &Outcome) -> usize {
    outcome
        .session
        .conversation()
        .iter()
        .filter(|message| message.role == Role::User && message.text_content() == EMPTY_ANSWER)
        .count()
}

#[tokio::test]
async fn a_call_made_three_times_with_one_result_is_not_run_a_fourth() {
    let here = json!({"at": "here", "deep": true});
    let script = [
        call("1", "look", &here),
        call("2", "look", &here),
        call("3", "look", &here),
        call("4", "look", &here),
        // Asking yet again is the same repetition, though the last answer was the refusal,
        // and so is the same input with its keys the other way round.
        call("5", "look", &json!({"deep": true, "at": "here"})),
        // Another call ends it, and the first may be made again.
        call("6", "look", &json!({"at": "there"})),
        call("7", "look", &here),
        say("nothing anywhere"),
    ];
    let (harness, _model, ran) = harness(Config::new(), script).unwrap();

    let outcome = harness.run("look around").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "nothing anywhere".into()
        }
    );
    assert_eq!(ran.load(Ordering::Relaxed), 5);
    let results = results(&outcome);
    let refused: Vec<bool> = results
        .iter()
        .map(|(ok, output)| !ok && output.starts_with(REPEATED))
        .collect();
    assert_eq!(refused, [false, false, false, true, true, false, false]);
    assert_eq!(
        results[3].1,
        "not run: this exact call was made 3 times in a row and returned the same result each \
         time, so it was not run again. Do something different, or say what is stopping you."
    );
}

#[tokio::test]
async fn how_often_a_call_may_be_repeated_is_the_entry_s_to_say() {
    let here = json!({"at": "here"});
    let script = || {
        [
            call("1", "look", &here),
            call("2", "look", &here),
            call("3", "look", &here),
            say("done"),
        ]
    };
    let (twice, _model, ran_twice) = harness(Config::new().repeats(2), script()).unwrap();
    let (unbounded, _model, ran_all) = harness(Config::new().repeats(0), script()).unwrap();

    twice.run("look").await.unwrap();
    unbounded.run("look").await.unwrap();

    assert_eq!(ran_twice.load(Ordering::Relaxed), 2);
    assert_eq!(ran_all.load(Ordering::Relaxed), 3);
}

#[tokio::test]
async fn an_empty_answer_is_asked_for_once_more() {
    let script = [call("1", "look", &json!({})), say(""), say("nothing here")];
    let (harness, model, _ran) = harness(Config::new(), script).unwrap();

    let outcome = harness.run("look").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "nothing here".into()
        }
    );
    assert_eq!(asked_again(&outcome), 1);
    assert_eq!(model.requests().len(), 3);
}

#[tokio::test]
async fn a_second_empty_answer_ends_the_run_and_one_turned_off_is_left_alone() {
    let (asking, model, _ran) = harness(Config::new(), [say("  "), say("")]).unwrap();
    let (quiet, unasked, _ran) = harness(Config::new().empty_answer(false), [say("")]).unwrap();

    let outcome = asking.run("look").await.unwrap();
    let left = quiet.run("look").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: String::new()
        }
    );
    assert_eq!(asked_again(&outcome), 1);
    assert_eq!(model.requests().len(), 2);
    assert_eq!(asked_again(&left), 0);
    assert_eq!(unasked.requests().len(), 1);
}

#[test]
fn the_kind_takes_its_two_settings_and_refuses_others() {
    let places = Places::new(corduroy_test_support::scratch("std-nudges"), None);
    let build = |config: serde_json::Value| {
        let asked = Asked {
            name: "nudges",
            config: &config,
            places: &places,
        };
        Extensions::builtin()
            .build(NUDGES, &asked)
            .unwrap()
            .map(|_| ())
    };

    assert_eq!(build(json!({})), Ok(()));
    assert_eq!(build(json!({"empty_answer": false, "repeats": 5})), Ok(()));
    assert_eq!(
        build(json!({"repeats": "many"})),
        Err(
            "`repeats` is how many times in a row a call may be made with the same result: a \
             whole number, 0 for no limit"
                .to_owned()
        )
    );
    assert_eq!(
        build(json!({"repeat": 2})),
        Err("`repeat` is not a setting of this kind (it has: empty_answer, repeats)".to_owned())
    );
}
