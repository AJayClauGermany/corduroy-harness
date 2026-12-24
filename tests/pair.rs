//! The test-driven pair, end to end: two agents with different loops, tools and views finish
//! one task. The proof the freeze waits on (`docs/design.md`, "What the freeze waits on").
//!
//! The add-on `pair` starts both and answers for both loops; the files are read and written
//! by the real `pi-tools`; the tests are run by an extension of the host's, since a session
//! that sees half the workspace is given no shell. The models are scripted, so what is
//! proved is that the surface can say it, and not that a model does it well. Build the
//! add-ons first with `cargo add-ons`. No network or LLM.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use corduroy_backends::Backends;
use corduroy_harness::core::{
    Event, EventStream, Message, Query, Returned, Scope, SessionId, Source, TOOLS, ToolOutput,
    ToolSpec, Tools, plugin_fn, tool_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::wasm::{WasmAddOn, WasmRuntime};
use corduroy_harness::{Harness, MAIN, Status};
use corduroy_test_support::{add_on, bare_names, scratch};
use serde_json::{Value, json};

/// The task's tests, as the one who writes them does, and code that fails and passes them.
const TESTS: &str = "add(2, 3) == 5";
const WRONG: &str = "fn add(a, b) { a - b }";
const RIGHT: &str = "fn add(a, b) { a + b }";

/// "Run" the tests in `work`: they pass where there are tests and the code adds.
fn run_tests(work: &Path) -> ToolOutput {
    let read = |path: &str| fs::read_to_string(work.join(path)).unwrap_or_default();
    let (tests, code) = (read("tests/add"), read("src/add"));
    let (said, failed) = if tests.is_empty() {
        ("no tests".to_owned(), 0)
    } else if code.contains("a + b") {
        ("1 passed".to_owned(), 0)
    } else if code.is_empty() {
        (format!("{tests}: there is no `add`"), 1)
    } else {
        (format!("{tests}: got -1"), 1)
    };
    ToolOutput::text(said).with_returned(Returned::new().with_code(failed))
}

fn load(work: &Path, name: &str) -> Result<WasmAddOn, Box<dyn Error>> {
    Ok(WasmRuntime::new()?
        .with_root(work)
        .load(add_on(name))?
        .bare(bare_names(name)))
}

fn workspace(name: &str) -> Result<PathBuf, Box<dyn Error>> {
    let work = scratch(name);
    fs::create_dir_all(work.join("tests"))?;
    fs::create_dir_all(work.join("src"))?;
    Ok(work)
}

/// The agent the person talks to, over `events`: file tools, the tests' runner, the pair.
fn agent(
    work: &Path,
    model: &Arc<ScriptedProvider>,
    events: Arc<EventStream>,
) -> Result<Harness, Box<dyn Error>> {
    let harness = Harness::resume(Arc::<ScriptedProvider>::clone(model), events)?;
    harness.plugin(Backends::new());
    let mut files = load(work, "pi-tools")?;
    for capability in files.requires().to_vec() {
        files = files.grant(capability, Scope::any());
    }
    harness.plugin(files);
    let root = work.to_path_buf();
    harness.plugin(plugin_fn("runner", &[TOOLS], move |ctx| {
        let root = root.clone();
        let spec = ToolSpec::new("run_tests", "Run the tests.", r#"{"type":"object"}"#);
        let run = tool_fn(spec, move |_| Ok(run_tests(&root)));
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "run_tests", Arc::new(run))?;
        Ok(())
    }));
    let under = |what: &str| format!("{}/{what}/**", work.to_string_lossy());
    let config = json!({
        "tests": [under("tests")],
        "code": [under("src")],
        "tools": ["read", "write"],
        "check": "run_tests",
        "turns": 20,
    });
    harness.plugin(
        load(work, "pair")?
            .config(config.to_string())
            .grant("service", Scope::none().allow("sessions:start")),
    );
    Ok(harness)
}

/// What the models of the three sessions say, in the order they are asked.
fn script() -> Vec<Message> {
    let task = json!({"task": "`add` adds two numbers."});
    let write = |id: &str, path: &str, text: &str| {
        call(id, "write", &json!({"path": path, "content": text}))
    };
    vec![
        call("m1", "pair__write_tests", &task),
        // The one who writes the tests tries to see the code, and to start with no test.
        call("t1", "read", &json!({"path": "src/add"})),
        say("I have nothing to add."),
        write("t2", "tests/add", TESTS),
        say("It checks that 2 and 3 make 5."),
        call("m2", "pair__write_code", &task),
        // The one who writes the code gets it wrong, then tries to see the tests.
        write("c1", "src/add", WRONG),
        say("Done."),
        call("c2", "read", &json!({"path": "tests/add"})),
        write("c3", "src/add", RIGHT),
        say("It adds now."),
        say("`add` is written and tested."),
    ]
}

fn events_of(harness: &Harness, session: &str) -> Vec<Event> {
    harness
        .events()
        .read(&Query::all().session(SessionId::new(session)))
        .unwrap_or_default()
}

fn payload(event: &Event) -> Value {
    serde_json::from_str(&event.payload).unwrap_or(Value::Null)
}

/// What the loop told the model in `session`: messages under the add-on's own source.
fn told(harness: &Harness, session: &str) -> Vec<String> {
    events_of(harness, session)
        .iter()
        .filter(|event| event.topic == "message" && event.source == Source::Plugin("pair".into()))
        .map(|event| event.payload.clone())
        .collect()
}

/// Each call of `session` and whether it was a success: the model's, and the loop's own.
fn calls(harness: &Harness, session: &str) -> Vec<(String, String, bool)> {
    events_of(harness, session)
        .iter()
        .filter(|event| event.topic == "tool/result")
        .map(payload)
        .map(|result| {
            let text = |name: &str| result[name].as_str().unwrap_or_default().to_owned();
            let whose = text("id").split(':').next().unwrap_or_default().to_owned();
            (whose, text("tool"), result["ok"] == true)
        })
        .collect()
}

#[tokio::test]
async fn two_agents_that_differ_in_loop_tools_and_view_finish_one_task() {
    let work = workspace("pair").unwrap();
    let model = Arc::new(ScriptedProvider::new(script()));
    let harness = agent(&work, &model, Arc::new(EventStream::new())).unwrap();

    let outcome = harness.run("I need `add`.").await.unwrap();

    let answer = "`add` is written and tested.".to_owned();
    assert_eq!(outcome.status, Status::Finished { answer });
    assert_eq!(fs::read_to_string(work.join("src/add")).unwrap(), RIGHT);

    // Neither saw the other's files, and no text of them reached its model but what the
    // tests said when they were run.
    let own = |tool: &str, ok| ("loop".to_owned(), tool.to_owned(), ok);
    let asked = |id: &str, tool: &str, ok| (id.to_owned(), tool.to_owned(), ok);
    assert_eq!(
        calls(&harness, "main/1"),
        [
            asked("t1", "read", false),
            own("run_tests", true),
            asked("t2", "write", true),
            own("run_tests", true),
        ]
    );
    assert_eq!(
        calls(&harness, "main/2"),
        [
            asked("c1", "write", true),
            own("run_tests", true),
            asked("c2", "read", false),
            asked("c3", "write", true),
            own("run_tests", true),
        ]
    );

    // Refused for what the session is held to, and not for want of a file.
    for session in ["main/1", "main/2"] {
        let refused = events_of(&harness, session)
            .iter()
            .filter(|event| event.topic == "tool/result")
            .map(payload)
            .filter(|result| result["ok"] == false)
            .map(|result| result["output"].as_str().unwrap_or_default().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(
            refused[0].contains("this session was not given that"),
            "{refused:?}"
        );
    }

    // Each was held to its work until the tests said so, by a loop and not a person.
    let (red, green) = (told(&harness, "main/1"), told(&harness, "main/2"));
    assert_eq!((red.len(), green.len()), (1, 1));
    assert!(red[0].contains("show nothing that is missing"), "{red:?}");
    assert!(green[0].contains("got -1"), "{green:?}");

    // What each ran as is in the log.
    let started = |session: &str| payload(&events_of(&harness, session)[0])["with"].clone();
    assert_eq!(started("main/1")["loop"], "pair/red");
    assert_eq!(started("main/2")["loop"], "pair/green");
    assert_eq!(started(MAIN), Value::Null);
    let requests = model.requests();
    assert_eq!(requests[1].tools, ["read", "run_tests", "write"]);
    assert!(requests[1].system.starts_with("You write tests"));
    assert!(requests[6].system.starts_with("You write code"));
    assert!(requests[0].tools.contains(&"bash".to_owned()));
}

#[tokio::test]
async fn the_pair_goes_on_from_its_log_wherever_its_process_ended() {
    // Once through, for how many commits it takes and what they are.
    let work = workspace("pair-whole").unwrap();
    let model = Arc::new(ScriptedProvider::new(script()));
    let harness = agent(&work, &model, Arc::new(EventStream::new())).unwrap();
    harness.run("I need `add`.").await.unwrap();
    let whole = harness.events().read(&Query::all()).unwrap();
    let asked = |events: &[Event]| {
        let answered = |event: &&Event| event.topic == "message" && event.source == Source::Agent;
        events.iter().filter(answered).count()
    };

    // Ended while the loop's own call of the tests ran, in the session that writes code.
    let cut = whole
        .iter()
        .position(|event| {
            event.session == Some(SessionId::new("main/2"))
                && event.topic == "tool/call"
                && matches!(event.source, Source::Plugin(_))
        })
        .unwrap();
    let kept = whole[..=cut].to_vec();
    let rest = script().split_off(asked(&kept));
    let work = workspace("pair-again").unwrap();
    fs::write(work.join("tests/add"), TESTS).unwrap();
    fs::write(work.join("src/add"), WRONG).unwrap();
    // The paths each session is held to are in its start, and are this run's here.
    let moved = |event: Event| Event {
        payload: event.payload.replace("pair-whole", "pair-again"),
        ..event
    };
    let events = EventStream::load(kept.into_iter().map(moved));
    let model = Arc::new(ScriptedProvider::new(rest));
    let harness = agent(&work, &model, Arc::new(events)).unwrap();

    let outcome = harness.continue_run(&SessionId::new(MAIN)).await.unwrap();

    assert!(
        matches!(outcome.status, Status::Finished { .. }),
        "{:?}",
        outcome.status
    );
    assert_eq!(fs::read_to_string(work.join("src/add")).unwrap(), RIGHT);
    // The tests were run again, and no id was used twice.
    let own: Vec<String> = events_of(&harness, "main/2")
        .iter()
        .filter(|event| event.topic == "tool/call" && matches!(event.source, Source::Plugin(_)))
        .map(|event| payload(event)["id"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(own.len(), 3, "{own:?}");
    assert!(own[0] != own[1] && own[1] != own[2], "{own:?}");
}
