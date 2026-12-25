//! The prototypes of `corduroy_experimental` through the loop, each built from its
//! extension kind as the `[experimental]` table builds it, with a scripted model. No
//! network and no LLM.

use std::sync::Arc;

use async_trait::async_trait;
use corduroy_experimental::go_on::GO_ON as GO_ON_TEXT;
use corduroy_experimental::{FALLBACK, GO_ON};
use corduroy_harness::core::{
    Message, ModelInfo, ModelReply, ModelRequest, Query, Role, StopReason, Usage,
};
use corduroy_harness::{
    Harness, Outcome, Provider, ProviderError, ProviderErrorKind, Status, provider,
};
use corduroy_scripted::{ScriptedProvider, say};
use corduroy_std::{Asked, Extensions, Places};
use serde_json::{Value, json};

type Failure = Box<dyn std::error::Error>;

/// Load into `harness` the extension `name` of `kind`, built from `config` as an agent
/// file's entry would be.
fn load(harness: &Harness, name: &str, kind: &str, config: &Value) -> Result<(), Failure> {
    let places = Places::new(std::env::temp_dir(), None);
    let asked = Asked {
        name,
        config,
        places: &places,
    };
    let plugin = corduroy_experimental::kinds(Extensions::builtin())
        .build(kind, &asked)
        .ok_or_else(|| format!("no kind `{kind}`"))??;
    harness.plugin(plugin);
    Ok(())
}

/// A model whose replies say why they stopped.
struct Stopping(std::sync::Mutex<Vec<ModelReply>>);

#[async_trait]
impl Provider for Stopping {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelReply, ProviderError> {
        let mut replies = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if replies.is_empty() {
            return Err(ProviderError::new("the script ran out"));
        }
        Ok(replies.remove(0))
    }
}

fn cut_off(text: &str) -> ModelReply {
    ModelReply::new(Message::assistant().text(text), Usage::default()).stopped(StopReason::Limit)
}

fn whole(text: &str) -> ModelReply {
    ModelReply::new(Message::assistant().text(text), Usage::default()).stopped(StopReason::Finished)
}

// G10: a cut-off answer asked to go on.
#[tokio::test]
async fn a_cut_off_answer_is_asked_to_go_on_and_only_so_often() {
    let model = Stopping(vec![cut_off("The plan is"), whole("to test first.")].into());
    let harness = Harness::new(Arc::new(model)).unwrap();
    load(&harness, "go-on", GO_ON, &json!({"times": 2})).unwrap();

    let outcome = harness.run("plan").await.unwrap();

    // The run went on past the cut and ended with the rest.
    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "to test first.".to_owned()
        }
    );
    let asked = |outcome: &Outcome| {
        outcome
            .session
            .conversation()
            .iter()
            .filter(|message| message.role == Role::User && message.text_content() == GO_ON_TEXT)
            .count()
    };
    assert_eq!(asked(&outcome), 1);

    // A model that is cut off every time is asked twice, and the run then ends as cut off.
    let model = Stopping(vec![cut_off("a"), cut_off("b"), cut_off("c"), cut_off("d")].into());
    let harness = Harness::new(Arc::new(model)).unwrap();
    load(&harness, "go-on", GO_ON, &json!({"times": 2})).unwrap();

    let outcome = harness.run("plan").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::CutOff {
            answer: "c".to_owned()
        }
    );
    assert_eq!(asked(&outcome), 2);
}

/// A model that never answers, failing so.
struct Failing(ProviderErrorKind);

#[async_trait]
impl Provider for Failing {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelReply, ProviderError> {
        Err(ProviderError::new("connection refused").of(self.0))
    }
}

/// A model that holds this many tokens and answers "Hello.".
struct Holding(u64);

#[async_trait]
impl Provider for Holding {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelReply, ProviderError> {
        Ok(ModelReply::new(say("Hello."), Usage::default()))
    }

    fn describe(&self, _model: &str) -> ModelInfo {
        ModelInfo::unknown().with_context(self.0)
    }
}

/// How a run of `prompt` ends where the first model fails as `kind` and the second holds
/// `tokens`.
async fn fallen_back(
    kind: ProviderErrorKind,
    tokens: u64,
    prompt: &str,
) -> Result<Status, Failure> {
    let harness = Harness::open(Arc::new(corduroy_harness::core::EventStream::new()))?
        .with_provider("main+fallback")
        .with_model("big");
    harness.plugin(provider("main", Arc::new(Failing(kind))));
    harness.plugin(provider("spare", Arc::new(Holding(tokens))));
    let config = json!({"first": "main", "second": "spare", "model": "small"});
    load(&harness, "main+fallback", FALLBACK, &config)?;
    Ok(harness.run(prompt).await?.status)
}

// What the second model cannot mend, or would hide, ends the run as it did without one.
#[tokio::test]
async fn a_refused_key_and_a_request_the_second_cannot_hold_are_not_passed_on() {
    let answered = Status::Finished {
        answer: "Hello.".to_owned(),
    };
    for kind in [
        ProviderErrorKind::Unreachable,
        ProviderErrorKind::RateLimit,
        ProviderErrorKind::Timeout,
        ProviderErrorKind::Other,
    ] {
        assert_eq!(fallen_back(kind, 1000, "hello").await.unwrap(), answered);
    }
    for kind in [ProviderErrorKind::Auth, ProviderErrorKind::ContextOverflow] {
        let ended = fallen_back(kind, 1000, "hello").await.unwrap();
        assert!(matches!(ended, Status::Failed { .. }), "{kind}: {ended:?}");
    }

    let long = "word ".repeat(1000);
    let ended = fallen_back(ProviderErrorKind::Unreachable, 1000, &long)
        .await
        .unwrap();
    let Status::Failed { reason } = ended else {
        panic!("{ended:?}");
    };
    assert!(reason.contains("connection refused"), "{reason}");
    assert!(
        reason.contains("`spare/small` was not asked in its place")
            && reason.contains("that model holds 1000"),
        "{reason}"
    );
}

// G21: a second provider's model answers when the first cannot.
#[tokio::test]
async fn another_providers_model_answers_and_the_record_names_it() {
    let second = Arc::new(ScriptedProvider::new([say("Hello from the second.")]));
    let harness = Harness::open(Arc::new(corduroy_harness::core::EventStream::new()))
        .unwrap()
        .with_provider("main+fallback")
        .with_model("big");
    let down = Failing(ProviderErrorKind::Unreachable);
    harness.plugin(provider("main", Arc::new(down)));
    harness.plugin(provider("spare", Arc::<ScriptedProvider>::clone(&second)));
    let config = json!({"first": "main", "second": "spare", "model": "small"});
    load(&harness, "main+fallback", FALLBACK, &config).unwrap();

    let outcome = harness.run("hello").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "Hello from the second.".to_owned()
        }
    );
    // The second was asked for its own model, not the loop's.
    assert_eq!(second.requests().first().unwrap().model, "small");
    let events = harness.events().read(&Query::all()).unwrap();
    let payload = |topic: &str| {
        events
            .iter()
            .find(|event| event.topic == topic)
            .map(|event| event.payload.clone())
            .unwrap_or_default()
    };
    // The failure of the first is in the record, with who turned to another model, and
    // the answer is put down to the model that wrote it.
    let retry = payload("model/retry");
    assert!(retry.contains(r#""by":"main+fallback""#), "{retry}");
    assert!(retry.contains("connection refused"), "{retry}");
    let usage = payload("usage");
    assert!(usage.contains(r#""model":"spare/small""#), "{usage}");
}

#[test]
fn an_entry_of_a_kind_says_what_is_wrong_with_it() {
    let places = Places::new(std::env::temp_dir(), None);
    let wrong = |kind: &str, config: Value| {
        let asked = Asked {
            name: "x",
            config: &config,
            places: &places,
        };
        match corduroy_experimental::kinds(Extensions::builtin()).build(kind, &asked) {
            Some(Err(reason)) => reason,
            _ => String::new(),
        }
    };

    assert!(wrong(GO_ON, json!({"times": 0})).contains("1 or more"));
    assert!(wrong(GO_ON, json!({"time": 2})).contains("`time` is not a setting"));
    assert!(wrong(FALLBACK, json!({"first": "a"})).contains("`second` is required"));
}
