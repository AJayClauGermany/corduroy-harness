//! A prototype (G28 in `docs/open-questions.md`; X34 in `docs/prototypes.md`): the loop
//! `x-ask-again`, which looks at the model's answer before it is recorded and asks again
//! where the answer calls a tool it was not offered, built from its extension kind as the
//! `[experimental]` table builds it, with a scripted model. No network and no LLM.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;

use corduroy_experimental::ASK_AGAIN;
use corduroy_experimental::ask_again::ASK_AGAIN as LOOP;
use corduroy_harness::core::{
    LogError, Message, ModelReply, ModelRequest, Query, Role, TOOLS, ToolCall, ToolSpec, Tools,
    Usage, plugin_fn, tool_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::{Harness, Provider, ProviderError, Status};
use corduroy_std::{Asked, Extensions, Places};
use serde_json::{Value, json};

type Failure = Box<dyn std::error::Error>;

/// A harness whose model says `replies`, with one tool, `look`, asking again `times`
/// times at most in a step.
fn agent(
    replies: impl IntoIterator<Item = Message>,
    times: usize,
) -> Result<(Harness, Arc<ScriptedProvider>), Failure> {
    let model = Arc::new(ScriptedProvider::new(replies));
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model))?;
    harness.plugin(plugin_fn("desk", &[TOOLS], |ctx| {
        let spec = ToolSpec::new("look", "Look.", r#"{"type":"object"}"#);
        let tool = tool_fn(spec, |_input| Ok("seen"));
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "look", Arc::new(tool))?;
        Ok(())
    }));
    let places = Places::new(std::env::temp_dir(), None);
    let config = json!({"times": times});
    let asked = Asked {
        name: LOOP,
        config: &config,
        places: &places,
    };
    let plugin = corduroy_experimental::kinds(Extensions::builtin())
        .build(ASK_AGAIN, &asked)
        .ok_or("no kind")??;
    harness.plugin(plugin);
    Ok((harness.with_loop(LOOP), model))
}

/// The payload of each event of `topic`.
fn recorded(harness: &Harness, topic: &str) -> Result<Vec<Value>, LogError> {
    Ok(harness
        .events()
        .read(&Query::all().topics(topic))?
        .iter()
        .filter_map(|event| serde_json::from_str(&event.payload).ok())
        .collect())
}

/// The tools the model's answers in `conversation` called, in order.
fn called(conversation: &[Message]) -> Vec<String> {
    conversation
        .iter()
        .filter(|message| message.role == Role::Assistant)
        .flat_map(|message| message.tool_calls().map(|call| call.name.clone()))
        .collect()
}

#[tokio::test]
async fn an_answer_calling_a_tool_not_offered_is_set_aside_and_asked_for_again() {
    let (harness, model) = agent(
        [
            call("c1", "peek", &json!({})),
            call("c2", "look", &json!({})),
            say("Seen."),
        ],
        1,
    )
    .unwrap();

    let outcome = harness.run("look around").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "Seen.".to_owned()
        }
    );
    // The conversation holds only the answer that was kept: the bad call never reached it.
    let conversation = outcome.session.conversation();
    assert_eq!(called(conversation), ["look"]);
    assert_eq!(conversation.len(), 4);
    // The answer set aside is in the log, outside the conversation, with why.
    let aside = recorded(&harness, "model/aside").unwrap();
    assert_eq!(aside.len(), 1);
    assert!(aside[0].to_string().contains("peek"), "{aside:?}");
    assert!(
        aside[0]["why"].as_str().unwrap().contains("`peek`"),
        "{aside:?}"
    );
    // Every request is recorded, and what each answer cost: three requests, three costs.
    assert_eq!(recorded(&harness, "model/request").unwrap().len(), 3);
    assert_eq!(recorded(&harness, "usage").unwrap().len(), 3);
    // The request made again carried the note after the conversation, shaped by the loop.
    let requests = model.requests();
    let again = &requests[1];
    assert_eq!(again.messages, requests[0].messages + 1);
    let note = format!("{:?}", again.conversation.last().unwrap());
    assert!(
        note.contains("not one of your tools") && note.contains("look"),
        "{note}"
    );
    let shaped = recorded(&harness, "model/request").unwrap();
    assert_eq!(shaped[1]["shaped"], json!(["ask-again"]));
    // The request after the kept answer is the conversation alone again.
    assert_eq!(shaped[2].get("shaped"), None);
}

#[tokio::test]
async fn the_last_answer_it_may_ask_for_is_kept_whatever_it_holds() {
    let (harness, _model) = agent(
        [
            call("c1", "peek", &json!({})),
            call("c2", "poke", &json!({})),
            call("c3", "look", &json!({})),
            say("Seen."),
        ],
        1,
    )
    .unwrap();

    let outcome = harness.run("look around").await.unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    // Asked again once: the second bad answer is kept, and its error result tells the
    // model, as the standard loop would.
    let conversation = outcome.session.conversation();
    assert_eq!(called(conversation), ["poke", "look"]);
    assert_eq!(recorded(&harness, "model/aside").unwrap().len(), 1);
    let results = recorded(&harness, "tool/result").unwrap();
    assert_eq!(results[0]["ok"], json!(false));
}

#[tokio::test]
async fn an_input_that_is_not_an_object_is_asked_for_again_and_a_good_answer_is_kept_as_is() {
    let bad = Message::assistant().call(ToolCall::new("c1", "look", "[1]"));
    let (harness, model) = agent([bad, call("c2", "look", &json!({})), say("Seen.")], 2).unwrap();

    let outcome = harness.run("look around").await.unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    let aside = recorded(&harness, "model/aside").unwrap();
    assert_eq!(aside.len(), 1);
    assert!(
        aside[0]["why"]
            .as_str()
            .unwrap()
            .contains("not a JSON object")
    );
    // A good answer is asked for once, as the standard loop asks.
    assert_eq!(model.requests().len(), 3);
}

/// A model that always calls a tool nobody offered, at a cost of ten tokens written.
#[derive(Default)]
struct Costly {
    asked: AtomicUsize,
}

#[async_trait]
impl Provider for Costly {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelReply, ProviderError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let message = Message::assistant().call(ToolCall::new("c1", "peek", "{}"));
        Ok(ModelReply::new(message, Usage::new(Some(10), Some(10))))
    }
}

#[tokio::test]
async fn what_an_answer_set_aside_wrote_counts_toward_what_the_model_may_write() {
    let model = Arc::new(Costly::default());
    let harness = Harness::new(Arc::<Costly>::clone(&model))
        .unwrap()
        .with_output_limit(15);
    let places = Places::new(std::env::temp_dir(), None);
    let config = json!({"times": 5});
    let asked = Asked {
        name: LOOP,
        config: &config,
        places: &places,
    };
    harness.plugin(
        corduroy_experimental::kinds(Extensions::builtin())
            .build(ASK_AGAIN, &asked)
            .unwrap()
            .unwrap(),
    );
    let harness = harness.with_loop(LOOP);

    let outcome = harness.run("look around").await.unwrap();

    // Two answers set aside wrote twenty tokens, past the fifteen the run may write: the
    // run ends there, and the model is not asked a third time.
    assert_eq!(outcome.status, Status::OutputLimitReached);
    assert_eq!(recorded(&harness, "model/aside").unwrap().len(), 2);
    assert_eq!(model.asked.load(Ordering::SeqCst), 2);
    assert_eq!(outcome.session.conversation().len(), 1);
}
