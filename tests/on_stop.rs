//! A prototype (B19 in `docs/open-questions.md`; X32 in `docs/prototypes.md`): work that is
//! blocked, and so cannot look at `call::stopping`, is told of a stop through
//! `call::on_stop`, and the run ends as soon as it is asked to.

use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use corduroy_harness::core::{
    Query, SessionId, TOOLS, ToolError, ToolSpec, Tools, call, plugin_fn, tool_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, call as ask, say};
use corduroy_harness::{Harness, MAIN, Status};
use serde_json::{Value, json};

/// A tool that waits for an answer that never comes, on a read with no timeout: only a
/// stop it is told of ends the wait. `told` says whether it asks to be told.
fn waiting(told: bool) -> impl Fn(&str) -> Result<String, ToolError> + Send + Sync {
    move |_input| {
        let (wake, woken) = mpsc::channel::<&str>();
        let _kept = told
            .then(|| {
                let wake = wake.clone();
                call::on_stop(move || {
                    let _sent = wake.send("stopped");
                })
            })
            .flatten();
        // The answer this waits for would be sent here; it never is.
        let answer = woken.recv_timeout(Duration::from_secs(2));
        drop(wake);
        answer.map_or_else(
            |_| Ok("no answer came".to_owned()),
            |why| Err(ToolError::Failed(format!("{why} while waiting"))),
        )
    }
}

/// A harness whose model asks once for `wait` and would then answer.
fn agent(told: bool) -> Result<Arc<Harness>, Box<dyn std::error::Error>> {
    let model = Arc::new(ScriptedProvider::new([
        ask("1", "wait", &json!({})),
        say("done"),
    ]));
    let harness = Harness::new(model)?;
    harness.plugin(plugin_fn("waiter", &[TOOLS], move |ctx| {
        let spec = ToolSpec::new("wait", "Wait for an answer.", r#"{"type":"object"}"#);
        ctx.injected::<Tools>(TOOLS)?.register(
            ctx,
            "wait",
            Arc::new(tool_fn(spec, waiting(told))),
        )?;
        Ok(())
    }));
    Ok(Arc::new(harness))
}

/// Whether a tool call of `harness` has started.
fn started(harness: &Harness) -> bool {
    !harness
        .events()
        .read(&Query::all().topics("tool/start"))
        .unwrap()
        .is_empty()
}

/// The output of the call's `tool/result`.
fn output(harness: &Harness) -> Option<String> {
    let results = harness
        .events()
        .read(&Query::all().topics("tool/result"))
        .unwrap();
    let result: Value = serde_json::from_str(&results.first()?.payload).ok()?;
    Some(result.get("output")?.as_str()?.to_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn blocked_work_told_of_a_stop_ends_at_once() {
    for told in [true, false] {
        let harness = agent(told).unwrap();
        let running = Arc::clone(&harness);
        let run = tokio::spawn(async move { running.run("wait for it").await });
        while !started(&harness) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let asked = Instant::now();
        assert!(harness.stop(&SessionId::new(MAIN)).unwrap());
        let outcome = run.await.unwrap().unwrap();
        let took = asked.elapsed();

        assert_eq!(outcome.status, Status::Stopped);
        if told {
            assert!(took < Duration::from_secs(1), "{took:?}");
            assert_eq!(
                output(&harness).unwrap(),
                "tool failed: stopped while waiting"
            );
        } else {
            // Not told, the call waits out its read, and only then is the run's end seen.
            assert!(took >= Duration::from_millis(1500), "{took:?}");
            assert_eq!(output(&harness).unwrap(), "no answer came");
        }
    }
}
