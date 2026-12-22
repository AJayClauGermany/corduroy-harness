//! A prototype (E14 in `docs/open-questions.md`; X33 in `docs/prototypes.md`): a running
//! tool tells how far it has got through `call::progress`; the harness shows each report
//! to whoever watches the session and checkpoints them in the log as `tool/progress`, and
//! the model is shown the call's result and nothing else. The shipped `bash`, an add-on,
//! reports with no change to the add-on world: its command runs in the shell kernel through
//! a host call, inside the tool call the harness serves.

use std::sync::Arc;
use std::time::Duration;

use corduroy_harness::core::{
    Query, SessionId, TOOLS, ToolError, ToolSpec, Tools, call, plugin_fn, tool_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, call as ask, say};
use corduroy_harness::{Checkpoints, Harness, MAIN, Provider, Seen, Shown, Status};
use serde_json::{Value, json};

/// A tool that reports three steps, a little apart, and then returns.
fn counting(_input: &str) -> String {
    for step in ["one\n", "two\n", "three\n"] {
        call::progress(step);
        std::thread::sleep(Duration::from_millis(20));
    }
    "counted".to_owned()
}

/// A harness and the model it asks.
type Agent = (Harness, Arc<ScriptedProvider>);

/// A harness whose model asks once for `count`, then answers; with tool progress `on`.
fn agent(on: bool, checkpoints: Checkpoints) -> Result<Agent, Box<dyn std::error::Error>> {
    let model = Arc::new(ScriptedProvider::new([
        ask("c1", "count", &json!({})),
        say("done"),
    ]));
    let asked: Arc<dyn Provider> = Arc::<ScriptedProvider>::clone(&model);
    let harness = Harness::new(asked)?
        .with_checkpoints(checkpoints)
        .with_tool_progress(on);
    harness.plugin(plugin_fn("counter", &[TOOLS], move |ctx| {
        let spec = ToolSpec::new("count", "Count to three.", r#"{"type":"object"}"#);
        ctx.injected::<Tools>(TOOLS)?.register(
            ctx,
            "count",
            Arc::new(tool_fn(spec, |input: &str| {
                Ok::<_, ToolError>(counting(input))
            })),
        )?;
        Ok(())
    }));
    Ok((harness, model))
}

/// The progress among `shown`, as (call, text), joined as the channel joins it.
fn progress(shown: &[Shown]) -> Vec<(String, String)> {
    shown
        .iter()
        .filter_map(|shown| match &shown.seen {
            Seen::Progress { call, text } => Some((call.clone(), text.clone())),
            _ => None,
        })
        .collect()
}

/// The payload of each `tool/progress` of `harness`.
fn kept_of(harness: &Harness) -> Vec<Value> {
    harness
        .events()
        .read(&Query::all().topics("tool/progress"))
        .unwrap()
        .iter()
        .map(|event| serde_json::from_str(&event.payload).unwrap())
        .collect()
}

#[tokio::test]
async fn a_tools_reports_are_shown_and_checkpointed_but_not_told_to_the_model() {
    let (harness, model) = agent(true, Checkpoints::Every(Duration::ZERO)).unwrap();
    let watch = harness.watch(Some(&SessionId::new(MAIN)));

    let outcome = harness.run("count").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "done".to_owned()
        }
    );
    // Shown as told, the same call's reports joined while nobody read them.
    let shown = progress(&watch.take());
    let told: String = shown.iter().map(|(_, text)| text.as_str()).collect();
    assert!(shown.iter().all(|(call, _)| call == "c1"), "{shown:?}");
    assert_eq!(told, "one\ntwo\nthree\n");
    // With checkpoints at no interval, every report is kept, in order, under its call.
    let kept = kept_of(&harness);
    let texts: Vec<&str> = kept
        .iter()
        .filter_map(|kept| kept["text"].as_str())
        .collect();
    assert_eq!(texts, ["one\n", "two\n", "three\n"]);
    assert!(kept.iter().all(|kept| kept["id"] == "c1"));
    // The model is shown the result and nothing of the reports.
    let seen = format!("{:?}", model.requests().last().unwrap().conversation);
    assert!(seen.contains("counted"));
    assert!(!seen.contains("three"), "{seen}");
    assert_eq!(outcome.session.conversation().len(), 4);
}

#[tokio::test]
async fn checkpoints_take_what_was_reported_since_the_last() {
    let (harness, _model) = agent(true, Checkpoints::Every(Duration::from_millis(30))).unwrap();

    harness.run("count").await.unwrap();

    // The first report starts the clock; the next one 30ms on takes all since. What came
    // after the last checkpoint is shown, not kept: the result follows it.
    let kept = kept_of(&harness);
    let texts: Vec<&str> = kept
        .iter()
        .filter_map(|kept| kept["text"].as_str())
        .collect();
    assert!(!texts.is_empty() && texts.len() < 3, "{texts:?}");
    assert!(texts.concat().starts_with("one\ntwo\n"), "{texts:?}");
}

#[tokio::test]
async fn without_the_switch_a_report_goes_nowhere() {
    for checkpoints in [Checkpoints::Every(Duration::ZERO), Checkpoints::Off] {
        let (harness, _model) = agent(false, checkpoints).unwrap();
        let watch = harness.watch(Some(&SessionId::new(MAIN)));

        let outcome = harness.run("count").await.unwrap();

        assert_eq!(
            outcome.status,
            Status::Finished {
                answer: "done".to_owned()
            }
        );
        assert_eq!(progress(&watch.take()), []);
        assert_eq!(kept_of(&harness), Vec::<Value>::new());
    }
}

/// `pi-tools`' `bash` through a shell kernel in `work`, asked once to run `command`.
#[cfg(unix)]
fn shell_agent(
    work: &std::path::Path,
    command: &str,
) -> Result<Harness, Box<dyn std::error::Error>> {
    use corduroy_harness::core::Scope;
    use corduroy_harness::wasm::WasmRuntime;
    use corduroy_shell::shell_kernel;
    use corduroy_test_support::add_on;

    let model = Arc::new(ScriptedProvider::new([
        ask("b1", "pi-tools__bash", &json!({"command": command})),
        say("done"),
    ]));
    let harness = Harness::new(model)?
        .with_checkpoints(Checkpoints::Every(Duration::ZERO))
        .with_tool_progress(true);
    harness.plugin(corduroy_backends::Backends::new());
    harness.plugin(shell_kernel("shell", work));
    let runtime = WasmRuntime::new()?.with_root(work);
    let workspace = Scope::subtree(&work.to_string_lossy());
    harness.plugin(
        runtime
            .load(add_on("pi-tools"))?
            .named("pi-tools")
            .grant("fs-read", workspace.clone())
            .grant("fs-write", workspace)
            .grant("kernel", Scope::none().allow("shell")),
    );
    Ok(harness)
}

#[cfg(unix)]
#[tokio::test]
async fn the_shipped_bash_reports_each_line_of_a_command_as_it_comes() {
    let work = corduroy_test_support::scratch("tool-progress-bash");
    std::fs::create_dir_all(&work).unwrap();
    let harness = shell_agent(&work, "echo one; sleep 0.3; echo two").unwrap();

    let outcome = harness.run("run it").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "done".to_owned()
        }
    );
    let kept = kept_of(&harness);
    let texts: Vec<&str> = kept
        .iter()
        .filter_map(|kept| kept["text"].as_str())
        .collect();
    assert_eq!(texts, ["one\n", "two\n"]);
    assert!(kept.iter().all(|kept| kept["id"] == "b1"));
    // Each checkpoint is in the log after the call started and before its result.
    let topics: Vec<String> = harness
        .events()
        .read(&Query::all().topics("tool/*"))
        .unwrap()
        .iter()
        .map(|event| event.topic.clone())
        .filter(|topic| topic != "tool/call")
        .collect();
    assert_eq!(
        topics,
        [
            "tool/start",
            "tool/progress",
            "tool/progress",
            "tool/result"
        ]
    );
}
