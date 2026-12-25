//! What keeps a conversation within what its model holds: a bound on each tool result and on
//! a step's results together, compaction inside a turn, and a session that can be used
//! again after a request was too much. No network or LLM.

use std::sync::{Arc, Mutex, PoisonError};

use corduroy_harness::core::{
    CallError, EventStream, Keep, Message, ModelInfo, ModelReply, ModelRequest, Part, Query,
    Service, SessionId, TOOLS, ToolCall, ToolSpec, Tools, Usage, plugin_fn, tool_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::{
    COMPACTION, Harness, MAIN, Provider, ProviderError, ProviderErrorKind, Status,
};
use corduroy_std::compaction::compaction;
use serde_json::{Value, json};

/// A model that holds `context` tokens of three bytes, counts what it is sent, and refuses a
/// request that is more than it holds.
struct Holding {
    script: ScriptedProvider,
    context: u64,
}

/// What a helper gives, or why it could not.
type Made<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// The bytes of text, tool calls and tool results in `messages`.
fn bytes(messages: &[Message]) -> usize {
    messages
        .iter()
        .flat_map(|message| &message.parts)
        .map(|part| match part {
            Part::Text(text) => text.len(),
            Part::ToolCall(call) => call.input.len(),
            Part::ToolResult(result) => result.output.to_text().len(),
            _ => 0,
        })
        .sum()
}

#[async_trait::async_trait]
impl Provider for Holding {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelReply, ProviderError> {
        let tokens = u64::try_from(bytes(&request.messages)).unwrap_or(u64::MAX) / 3;
        if tokens > self.context {
            return Err(ProviderError::new("Context length exceeded")
                .of(ProviderErrorKind::ContextOverflow));
        }
        let reply = self.script.complete(request).await?;
        Ok(ModelReply::new(
            reply.message,
            Usage::new(Some(tokens), Some(5)),
        ))
    }

    fn describe(&self, _model: &str) -> ModelInfo {
        ModelInfo::unknown().with_context(self.context)
    }
}

/// A harness on `events` whose model holds `context` tokens and gives `replies`, with a
/// `big` tool that returns as many bytes as it is asked for and says it keeps the start.
fn agent(
    context: u64,
    replies: Vec<Message>,
    events: Arc<EventStream>,
) -> Made<(Harness, Arc<Holding>)> {
    let model = Arc::new(Holding {
        script: ScriptedProvider::new(replies),
        context,
    });
    let harness = Harness::resume(Arc::<Holding>::clone(&model), events)?;
    harness.plugin(compaction("compaction-layer"));
    with_big(&harness);
    Ok((harness, model))
}

/// Give `harness` the `big` tool.
fn with_big(harness: &Harness) {
    harness.plugin(plugin_fn("big", &[TOOLS], |ctx| {
        let spec = ToolSpec::new("big", "", r#"{"type":"object"}"#)
            .replay_safe(true)
            .read_only(true)
            .result(16_384, Keep::Head);
        let tool = tool_fn(spec, |input| {
            let input: Value = serde_json::from_str(input).unwrap_or(Value::Null);
            let size = usize::try_from(input.get("bytes").and_then(Value::as_u64).unwrap_or(0))
                .unwrap_or(0);
            let line = format!(
                "{} line\n",
                input.get("name").and_then(Value::as_str).unwrap_or("a")
            );
            Ok(line.repeat(size / line.len()))
        });
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "big", Arc::new(tool))?;
        Ok(())
    }));
}

/// A compaction service that is due as `due` says of what it is asked, and keeps what it
/// was asked.
fn service(asked: &Arc<Mutex<Vec<Value>>>, due: fn(&Value) -> bool) -> Arc<dyn Service> {
    let asked = Arc::clone(asked);
    Arc::new(move |_caller: &str, method: &str, payload: &str| {
        let payload: Value = serde_json::from_str(payload).unwrap_or(Value::Null);
        let answer = match method {
            "due" => json!({"due": due(&payload)}),
            "summarize" => json!({"summary": "SUMMARY"}),
            other => return Err(CallError::Unknown(other.to_owned())),
        };
        asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(json!({"method": method, "payload": payload}));
        Ok(answer.to_string())
    })
}

fn payloads(events: &EventStream, topic: &str) -> Made<Vec<Value>> {
    let events = events.read(&Query::all().topics(topic))?;
    let read = events
        .iter()
        .map(|event| serde_json::from_str(&event.payload));
    Ok(read.collect::<Result<_, _>>()?)
}

#[tokio::test]
async fn eight_results_in_one_step_are_cut_to_what_the_model_has_room_for() {
    // Eight reads of 50 KB each, asked for in one message: 133 000 tokens of results for a
    // model that holds 16 384.
    let mut reads = Message::assistant();
    for read in 0..8 {
        let input = json!({"bytes": 50_000, "name": format!("file{read}")});
        reads = reads.call(ToolCall::new(read.to_string(), "big", input.to_string()));
    }
    let events = Arc::new(EventStream::new());
    let (harness, model) =
        agent(16_384, vec![reads, say("read them")], Arc::clone(&events)).unwrap();

    let outcome = harness.run("read the eight files").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "read them".into()
        }
    );
    // The model was shown a quarter of its context at most, shared between the results,
    // each from its start and each saying what was left out.
    let requests = model.script.requests();
    let shown: Vec<String> = requests[1].conversation[2]
        .tool_results()
        .map(|result| result.output.to_text())
        .collect();
    assert_eq!(shown.len(), 8);
    let total: usize = shown.iter().map(String::len).sum();
    assert!(total <= 16_384 / 4 * 3, "{total} bytes shown");
    for (read, text) in shown.iter().enumerate() {
        assert!(text.starts_with(&format!("file{read} line\n")), "{text}");
        assert!(text.contains("[cut: the first "), "{text}");
        assert!(text.contains("of 49995 bytes are shown"), "{text}");
    }
    // The log has what each tool returned, whole.
    let results = payloads(&events, "tool/result").unwrap();
    assert_eq!(results.len(), 8);
    assert!(
        results
            .iter()
            .all(|result| result["output"].as_str().unwrap().len() == 49_995)
    );
    // And a harness that reads the log back shows the model what this one did.
    let (reloaded, _) = harness_from(&events).unwrap();
    let main = SessionId::new(MAIN);
    assert_eq!(
        reloaded.journal(&main).unwrap().session().for_model(),
        harness.journal(&main).unwrap().session().for_model()
    );
}

fn harness_from(events: &EventStream) -> Made<(Harness, Arc<Holding>)> {
    agent(
        16_384,
        Vec::new(),
        Arc::new(EventStream::load(events.read(&Query::all())?)),
    )
}

#[tokio::test]
async fn one_result_is_held_to_its_tools_budget_where_the_model_says_nothing() {
    // The tool asks for 16 384 tokens at most, 49 152 bytes, and nothing is known of the
    // model: a result within that is left alone, a longer one is cut to it.
    let model = Arc::new(ScriptedProvider::new([
        call("1", "big", &json!({"bytes": 40_000})),
        call("2", "big", &json!({"bytes": 90_000})),
        say("done"),
    ]));
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model)).unwrap();
    with_big(&harness);

    harness.run("two reads").await.unwrap();

    let requests = model.requests();
    let last = &requests[2].conversation;
    let sizes: Vec<usize> = last
        .iter()
        .flat_map(Message::tool_results)
        .map(|result| result.output.to_text().len())
        .collect();
    assert_eq!(sizes[0], 39_998);
    assert!(sizes[1] <= 49_152 + 200 && sizes[1] > 40_000, "{sizes:?}");
}

/// What the compaction service was asked, in order.
fn calls(asked: &Mutex<Vec<Value>>) -> Vec<Value> {
    asked.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// A harness, its events and what its compaction service was asked.
type Overflowed = (Harness, Arc<EventStream>, Arc<Mutex<Vec<Value>>>);

/// A session on a model of 1200 tokens (3600 bytes) whose second prompt made a request the
/// model could not hold, with a compaction service that is due only for a session that
/// overflowed.
async fn overflowed(replies: Vec<Message>) -> Made<Overflowed> {
    let events = Arc::new(EventStream::new());
    let (harness, _) = agent(1200, replies, Arc::clone(&events))?;
    let asked = Arc::new(Mutex::new(Vec::new()));
    let due = service(&asked, |payload| {
        payload.get("overflowed") == Some(&Value::Bool(true))
    });
    harness.services().insert(COMPACTION, due)?;
    harness.run(&"a".repeat(3000)).await?;
    let failed = harness.run(&"b".repeat(3000)).await?;
    assert!(
        matches!(failed.status, Status::Failed { .. }),
        "{:?}",
        failed.status
    );
    Ok((harness, events, asked))
}

#[tokio::test]
async fn a_session_whose_request_was_too_much_can_be_used_again() {
    let (harness, events, asked) = overflowed(vec![say("first"), say("third"), say("fourth")])
        .await
        .unwrap();
    assert_eq!(
        payloads(&events, "run/end").unwrap()[1]["kind"],
        "context-overflow"
    );
    assert_eq!(payloads(&events, COMPACTION).unwrap().len(), 0);

    // The next run is told the session overflowed, summarises what came before, and the
    // model is asked something it can hold.
    let outcome = harness.run("and now?").await.unwrap();

    let answer = "third".into();
    assert_eq!(outcome.status, Status::Finished { answer });
    assert_eq!(payloads(&events, COMPACTION).unwrap().len(), 1);
    let first = calls(&asked);
    let due = first.iter().rev().find(|call| call["method"] == "due");
    let due = &due.unwrap()["payload"];
    assert_eq!(due["overflowed"], true);
    // What the next request would take counts what was added since the last answer.
    assert!(due["input_tokens"].as_u64() >= Some(2000), "{due}");
    assert_eq!(due["context_tokens"], 1200);
    let summarize = first.iter().find(|call| call["method"] == "summarize");
    assert_eq!(summarize.unwrap()["payload"]["context_tokens"], 1200);
    let main = SessionId::new(MAIN);
    let seen = harness.journal(&main).unwrap().session().for_model();
    assert!(seen[0].text_content().contains("SUMMARY"), "{seen:?}");
    // Once summarised and answered, the session is no longer said to have overflowed.
    harness
        .run("and then?")
        .await
        .unwrap_or_else(|error| panic!("{error}"));
    let asked = calls(&asked);
    let last = asked.iter().rev().find(|call| call["method"] == "due");
    assert_eq!(last.unwrap()["payload"]["overflowed"], Value::Null);
}

#[tokio::test]
async fn a_log_that_ends_in_an_overflow_is_read_back_as_one() {
    let (_, events, _) = overflowed(vec![say("first")]).await.unwrap();
    let (reloaded, _) = agent(
        1200,
        vec![say("again")],
        Arc::new(EventStream::load(events.read(&Query::all()).unwrap())),
    )
    .unwrap();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let due = service(&asked, |payload| payload["overflowed"] == true);
    reloaded.services().insert(COMPACTION, due).unwrap();

    let outcome = reloaded.run("and now?").await.unwrap();

    let answer = "again".into();
    assert_eq!(outcome.status, Status::Finished { answer });
    assert_eq!(payloads(reloaded.events(), COMPACTION).unwrap().len(), 1);
}

/// A harness, its model, its events and what its compaction service was asked.
type LongTurn = (Harness, Arc<Holding>, Arc<EventStream>, Vec<Value>);

/// A run of three steps on a model that holds plenty, with a compaction service that is
/// due once three messages would give way.
async fn long_turn() -> Made<LongTurn> {
    let events = Arc::new(EventStream::new());
    let replies = vec![
        call("1", "big", &json!({"bytes": 60})),
        call("2", "big", &json!({"bytes": 60})),
        call("3", "big", &json!({"bytes": 60})),
        say("done"),
    ];
    let (harness, model) = agent(16_384, replies, Arc::clone(&events))?;
    let asked = Arc::new(Mutex::new(Vec::new()));
    let due = service(&asked, |payload| {
        payload.get("messages").and_then(Value::as_u64) >= Some(3)
    });
    harness.services().insert(COMPACTION, due)?;
    let outcome = harness.run("count the lines").await?;
    let answer = "done".into();
    assert_eq!(outcome.status, Status::Finished { answer });
    let asked = calls(&asked);
    Ok((harness, model, events, asked))
}

#[tokio::test]
async fn one_long_turn_is_summarised_while_it_runs() {
    let (harness, model, events, asked) = long_turn().await.unwrap();

    // Once: after the second step, when the question and the first step could give way.
    let cuts = payloads(&events, COMPACTION).unwrap();
    assert_eq!(cuts.len(), 1);
    let messages = events.read(&Query::all().topics("message")).unwrap();
    // It keeps from the model's second message on: inside the turn, where a step begins.
    assert_eq!(cuts[0]["keep_from"].as_u64(), Some(messages[3].id.get()));
    // The person's request is kept in their words, since the model no longer sees it.
    let summary = cuts[0]["summary"].as_str().unwrap();
    assert!(summary.starts_with("SUMMARY"), "{summary}");
    assert!(
        summary.ends_with("in their words:\ncount the lines"),
        "{summary}"
    );
    // The third request held the summary, the second step's call and its result.
    let requests = model.script.requests();
    assert_eq!(requests.len(), 4);
    let third = &requests[2].conversation;
    assert_eq!(third.len(), 3, "{third:?}");
    assert!(third[0].text_content().contains("count the lines"));
    let called: Vec<&str> = third[1].tool_calls().map(|call| call.id.as_str()).collect();
    let answered: Vec<&str> = third[2]
        .tool_results()
        .map(|result| result.id.as_str())
        .collect();
    assert_eq!((called, answered), (vec!["2"], vec!["2"]));
    // The summariser was shown the question and the first step, and no more.
    let summarize = asked.iter().find(|call| call["method"] == "summarize");
    let transcript = summarize.unwrap()["payload"]["transcript"]
        .as_str()
        .unwrap();
    assert!(
        transcript.starts_with("user: count the lines\nassistant: called big"),
        "{transcript}"
    );
    assert_eq!(transcript.matches("called big").count(), 1, "{transcript}");
    // Nothing is lost to a person, and the log rebuilds what the model sees.
    let main = SessionId::new(MAIN);
    let session = harness.journal(&main).unwrap().session();
    assert_eq!(session.conversation()[0].text_content(), "count the lines");
    assert_eq!(session.conversation().len(), 8);
    let (reloaded, _) = harness_from(&events).unwrap();
    assert_eq!(
        reloaded.journal(&main).unwrap().session().for_model(),
        session.for_model()
    );
}

/// A run that goes on for long is summarised as often as it needs, not once: after the first
/// summary the person's own message is hidden, and the next has to find its place, and what
/// they asked for, without it.
#[tokio::test]
async fn a_long_run_is_summarised_again_when_it_grows_again() {
    let asked = Arc::default();
    let steps = (0..9).map(|step| {
        let input = json!({"bytes": 3000, "name": step.to_string()});
        call(&format!("c{step}"), "big", &input)
    });
    let replies: Vec<Message> = steps.chain([say("done")]).collect();
    let events = Arc::new(EventStream::new());
    let (harness, model) = agent(6_000, replies, Arc::clone(&events)).unwrap();
    let due = service(&asked, |asked| {
        asked.get("input_tokens").and_then(Value::as_u64) > Some(3_000)
    });
    harness.services().insert(COMPACTION, due).unwrap();

    let outcome = harness.run("read all nine").await.unwrap();

    assert!(
        matches!(outcome.status, Status::Finished { .. }),
        "{:?}",
        outcome.status
    );
    let summaries = payloads(&events, COMPACTION).unwrap();
    assert!(summaries.len() > 1, "{summaries:?}");
    for summary in summaries {
        let text = summary["summary"].as_str().unwrap();
        assert!(text.ends_with("read all nine"), "{text}");
    }
    let last = model.script.requests().pop().unwrap();
    assert!(
        last.conversation[0]
            .text_content()
            .contains("read all nine")
    );
}

/// A summary can take a model minutes. A person who stops the run does not wait for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_does_not_wait_for_a_summary() {
    let replies = vec![call("1", "big", &json!({"bytes": 60})), say("done")];
    let (harness, _) = agent(16_384, replies, Arc::new(EventStream::new())).unwrap();
    let (began, summarising) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let (began, released) = (Mutex::new(began), Mutex::new(released));
    let slow: Arc<dyn Service> = Arc::new(move |_caller: &str, method: &str, _payload: &str| {
        if method == "due" {
            return Ok(json!({"due": true}).to_string());
        }
        began
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(())
            .map_err(|error| CallError::Failed(error.to_string()))?;
        // Until the test has seen the run end.
        let _released = released
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recv_timeout(std::time::Duration::from_secs(10));
        Ok(json!({"summary": "too late"}).to_string())
    });
    harness.services().insert(COMPACTION, slow).unwrap();
    let harness = Arc::new(harness);
    let running = Arc::clone(&harness);
    let run = tokio::spawn(async move { running.run("count the lines").await });
    tokio::task::spawn_blocking(move || summarising.recv())
        .await
        .unwrap()
        .unwrap();

    harness.stop(&SessionId::new(MAIN)).unwrap();
    let within = std::time::Duration::from_secs(3);
    let outcome = tokio::time::timeout(within, run).await;
    release.send(()).unwrap();

    assert_eq!(outcome.unwrap().unwrap().unwrap().status, Status::Stopped);
    assert_eq!(payloads(harness.events(), COMPACTION).unwrap().len(), 0);
}
