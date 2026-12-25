//! The prototypes of `corduroy_experimental` through the loop, each built from its
//! extension kind as the `[experimental]` table builds it, with a scripted model. No
//! network and no LLM.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use corduroy_experimental::go_on::GO_ON as GO_ON_TEXT;
use corduroy_experimental::input::INVALID;
use corduroy_experimental::{FALLBACK, GO_ON, SHORT_TOOLS, TOOL_INPUT, TRIM_RESULTS};
use corduroy_harness::core::{
    Message, ModelInfo, ModelReply, ModelRequest, Query, Role, StopReason, TOOLS, ToolSpec, Tools,
    Usage, plugin_fn, tool_fn,
};
use corduroy_harness::{
    Harness, HarnessError, Outcome, Provider, ProviderError, ProviderErrorKind, Status, provider,
};
use corduroy_scripted::{ScriptedProvider, call, say};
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

/// A harness, the model it asks, and how often its one tool ran.
type Fixture = (Harness, Arc<ScriptedProvider>, Arc<AtomicUsize>);

/// A harness whose model says `replies`, with one tool, `refund`, which takes an order and
/// a whole number and counts how often it ran.
fn desk(replies: impl IntoIterator<Item = Message>) -> Result<Fixture, HarnessError> {
    let model = Arc::new(ScriptedProvider::new(replies));
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model))?;
    let ran = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&ran);
    harness.plugin(plugin_fn("desk", &[TOOLS], move |ctx| {
        let counted = Arc::clone(&counted);
        let schema = json!({
            "type": "object",
            "properties": {"order": {"type": "string"}, "amount": {"type": "integer"}},
            "required": ["order", "amount"],
        });
        let spec = ToolSpec::new(
            "refund",
            "Refund an order. The amount is in cents.\n\nNever refund twice.",
            schema.to_string(),
        );
        let refund = tool_fn(spec, move |input| {
            counted.fetch_add(1, Ordering::Relaxed);
            Ok(format!("refunded {input}\n{}", "x".repeat(600)))
        });
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "refund", Arc::new(refund))?;
        Ok(())
    }));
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

// B25: a tool's input held to its schema by a step of the loop.
#[tokio::test]
async fn a_call_whose_input_does_not_fit_is_refused_before_the_tool_runs() {
    let script = [
        call("c1", "refund", &json!({"order": "A7", "amount": "a lot"})),
        call("c2", "refund", &json!({"order": "A7", "amount": 500})),
        say("Refunded."),
    ];
    let (harness, _model, ran) = desk(script).unwrap();
    load(&harness, "tool-input", TOOL_INPUT, &json!({})).unwrap();

    let outcome = harness.run("refund a lot").await.unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    // The first call never reached the tool, and the model was told which parameter.
    assert_eq!(ran.load(Ordering::Relaxed), 1);
    let results = results(&outcome);
    let (ok, said) = results.first().unwrap();
    assert!(!ok && said.starts_with(INVALID), "{said}");
    assert!(
        said.contains(r#"`amount` must be integer, and is the text "a lot""#),
        "{said}"
    );
    assert!(results[1].0);
    // The refused call left no `tool/start`: the harness answered before the tools step.
    let started = harness
        .events()
        .read(&Query::all())
        .unwrap()
        .into_iter()
        .filter(|event| event.topic == "tool/start")
        .count();
    assert_eq!(started, 1);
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

// G19: two shapers a person can turn on.
#[tokio::test]
async fn old_results_are_sent_as_stubs_and_the_record_keeps_them_whole() {
    let refund = |id: &str| call(id, "refund", &json!({"order": id, "amount": 1}));
    let script = [
        refund("c1"),
        refund("c2"),
        refund("c3"),
        refund("c4"),
        say("All done."),
    ];
    let (harness, model, _ran) = desk(script).unwrap();
    load(&harness, "trim-results", TRIM_RESULTS, &json!({"keep": 2})).unwrap();

    let outcome = harness.run("refund four orders").await.unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    // The last request carried four results: the two oldest as stubs, the two newest whole.
    let requests = model.requests();
    let last = requests.last().unwrap();
    let sent: Vec<String> = last
        .conversation
        .iter()
        .flat_map(Message::tool_results)
        .map(|result| result.output.to_text())
        .collect();
    let stubs: Vec<bool> = sent
        .iter()
        .map(|text| text.contains("were left out"))
        .collect();
    assert_eq!(stubs, [true, true, false, false], "{sent:?}");
    assert!(sent[0].starts_with("refunded "), "{}", sent[0]);
    // The conversation in the log holds every result as its tool returned it.
    assert!(results(&outcome).iter().all(|(_, text)| text.len() > 600));
    // And the request's record names the shaper that changed it.
    let shaped = harness
        .events()
        .read(&Query::all())
        .unwrap()
        .into_iter()
        .filter(|event| event.topic == "model/request")
        .filter(|event| event.payload.contains(r#""shaped":["trim-results"]"#))
        .count();
    assert_eq!(shaped, 1);
}

#[tokio::test]
async fn tools_are_described_in_a_sentence() {
    let (harness, _model, _ran) = desk([say("Hello.")]).unwrap();
    load(&harness, "short-tools", SHORT_TOOLS, &json!({})).unwrap();

    harness.run("hello").await.unwrap();

    // What the model was shown is in the log, by hash: the description is its first
    // sentence, and the schema is as the tool gave it.
    let shown: Vec<String> = harness
        .events()
        .read(&Query::all())
        .unwrap()
        .into_iter()
        .filter(|event| event.topic == "model/shown" && event.payload.contains("refund"))
        .map(|event| event.payload)
        .collect();
    let [shown] = shown.as_slice() else {
        panic!("expected one set of tool declarations, found {shown:?}");
    };
    assert!(
        shown.contains(r#""description":"Refund an order.""#),
        "{shown}"
    );
    assert!(
        shown.contains(r#""required":["order","amount"]"#),
        "{shown}"
    );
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

    assert!(wrong(TRIM_RESULTS, json!({"keep": 0})).contains("1 or more"));
    assert!(wrong(GO_ON, json!({"time": 2})).contains("`time` is not a setting"));
    assert!(wrong(FALLBACK, json!({"first": "a"})).contains("`second` is required"));
    assert!(wrong(TOOL_INPUT, json!({"strict": true})).contains("not a setting"));
}
