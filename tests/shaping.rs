//! Shaping a request: layers that change what the model is sent and leave the record alone.
//! No network or LLM.

use std::sync::Arc;

use corduroy_harness::core::{Message, Part, Query, plugin_fn};
use corduroy_harness::scripted::{ScriptedProvider, say};
use corduroy_harness::{
    End, Harness, HarnessError, LAYERS, Layer, Layers, Loop, MAIN, Run, Status, Step, shape_fn,
};
use serde_json::Value;

/// Sends the last `keep` messages only.
fn latest(keep: usize) -> impl Layer + 'static {
    shape_fn(move |_run, mut request| {
        let from = request.messages.len().saturating_sub(keep);
        request.messages = request.messages.split_off(from);
        request
    })
}

/// The text of each message, oldest first.
fn texts(messages: &[Message]) -> Vec<String> {
    messages.iter().map(Message::text_content).collect()
}

/// The payload of every `model/request` in the log of `harness`.
fn requests(harness: &Harness) -> Vec<Value> {
    harness
        .events()
        .read(&Query::all().topics("model/request"))
        .unwrap()
        .iter()
        .map(|event| serde_json::from_str(&event.payload).unwrap())
        .collect()
}

#[tokio::test]
async fn a_layer_changes_what_is_sent_and_the_record_stays_whole() {
    let model = Arc::new(ScriptedProvider::new([say("one"), say("two")]));
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model)).unwrap();
    harness
        .layers()
        .insert("latest", Arc::new(latest(1)))
        .unwrap();

    harness.run("first").await.unwrap();
    let outcome = harness.run("second").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "two".into()
        }
    );
    // The second request carried the last message only.
    let sent = model.requests();
    assert_eq!(texts(&sent[0].conversation), ["first"]);
    assert_eq!(texts(&sent[1].conversation), ["second"]);
    // The conversation in the log is as it would be without the layer.
    let session = harness.journal(&MAIN.into()).unwrap().session();
    assert_eq!(
        texts(session.conversation()),
        ["first", "one", "second", "two"]
    );
    assert_eq!(session.for_model().len(), 4);
    // A request the layer left as it was says nothing; one it changed names it, and what
    // the messages sent came to.
    let recorded = requests(&harness);
    assert_eq!(recorded[0].get("shaped"), None);
    assert_eq!(recorded[0].get("messages_hash"), None);
    assert_eq!(recorded[1]["shaped"], serde_json::json!(["latest"]));
    assert_eq!(recorded[1]["messages"], 1);
    assert_eq!(recorded[1]["messages_hash"].as_str().unwrap().len(), 16);
}

#[tokio::test]
async fn what_shapes_a_request_runs_in_name_order_and_changes_no_model() {
    let model = Arc::new(ScriptedProvider::new([say("done")]));
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model))
        .unwrap()
        .with_model("the-sessions-own");
    let remind = |text: &'static str| {
        shape_fn(move |_run, mut request| {
            request.system.push_str(text);
            request.model = "another".to_owned();
            request
        })
    };
    // Registered out of order, and one that passes.
    harness
        .layers()
        .insert("b", Arc::new(remind(" b")))
        .unwrap();
    harness
        .layers()
        .insert("a", Arc::new(remind(" a")))
        .unwrap();
    let pass = shape_fn(|_run, request| request);
    harness.layers().insert("c", Arc::new(pass)).unwrap();

    harness.run("go").await.unwrap();

    let sent = &model.requests()[0];
    assert_eq!(sent.system, " a b");
    assert_eq!(sent.model, "the-sessions-own");
    assert_eq!(
        requests(&harness)[0]["shaped"],
        serde_json::json!(["a", "b"])
    );
}

#[tokio::test]
async fn a_plugin_contributes_what_shapes_and_takes_it_away_when_unloaded() {
    let model = Arc::new(ScriptedProvider::new([say("one"), say("two")]));
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model)).unwrap();
    let id = harness.plugin(plugin_fn("trimmer", &[LAYERS], |ctx| {
        let layers = ctx.injected::<Layers>(LAYERS)?;
        layers.register(ctx, "latest", Arc::new(latest(1)))?;
        Ok(())
    }));

    harness.run("first").await.unwrap();
    harness.with_app(|app| app.dispose(id)).unwrap();
    harness.run("second").await.unwrap();

    // With the plugin gone, the whole conversation is sent again: nothing was lost.
    let sent = model.requests();
    assert_eq!(texts(&sent[1].conversation), ["first", "one", "second"]);
    assert!(sent[1].conversation.iter().all(|message| {
        message
            .parts
            .iter()
            .all(|part| matches!(part, Part::Text(_)))
    }));
    assert_eq!(requests(&harness)[1].get("shaped"), None);
}

/// A loop that asks the model once, with a request it makes itself.
struct Once;

#[async_trait::async_trait]
impl Loop for Once {
    async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError> {
        let session = run.session();
        if session.model_turns() > 0 {
            return Ok(Step::End(End::settled(&session)));
        }
        run.ask_model(&run.request(&session)).await
    }
}

/// Every request is shaped, whichever loop asks.
#[tokio::test]
async fn the_request_of_a_loop_of_ones_own_is_shaped_too() {
    let model = Arc::new(ScriptedProvider::new([say("one")]));
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model))
        .unwrap()
        .with_loop("once");
    harness.loops().insert("once", Arc::new(Once)).unwrap();
    let brief = shape_fn(|_run, mut request| {
        request.system.push_str("Be brief.");
        request
    });
    harness.layers().insert("brief", Arc::new(brief)).unwrap();

    harness.run("go").await.unwrap();

    assert_eq!(model.requests()[0].system, "Be brief.");
    assert_eq!(
        requests(&harness)[0]["shaped"],
        serde_json::json!(["brief"])
    );
}
