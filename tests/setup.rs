//! Sessions that differ: a session started with a loop, instructions, grants and limits of
//! its own, through the harness and through the `sessions` service, with the real `pi-tools`
//! and `testbed` add-ons. Build them first with `cargo add-ons`. No network or LLM.

use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use corduroy_backends::{Backends, Cell, KERNELS, Kernel, KernelError, Kernels};
use corduroy_harness::core::{
    EventStream, GATES, Gate, Gates, Message, Query, SERVICES, Scope, Services, SessionId, TOOLS,
    ToolError, ToolSpec, Tools, Verdict, plugin_fn, tool_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::wasm::{WasmAddOn, WasmRuntime};
use corduroy_harness::{
    End, Harness, HarnessError, LOOPS, Loop, Loops, MAIN, Run, SESSION_START, Setup, Status, Step,
};
use corduroy_test_support::{add_on, bare_names, scratch};
use serde_json::{Value, json};

const ANY: &str = r#"{"type":"object"}"#;

fn load(work: &Path, name: &str) -> Result<WasmAddOn, Box<dyn Error>> {
    let mut loaded = WasmRuntime::new()?
        .with_root(work)
        .load(add_on(name))?
        .bare(bare_names(name));
    for capability in loaded.requires().to_vec() {
        loaded = loaded.grant(capability, Scope::any());
    }
    Ok(loaded)
}

fn under(work: &Path, what: &str) -> String {
    format!("{}/{what}", work.to_string_lossy())
}

/// A workspace with a file of code and a file of tests.
fn workspace(name: &str) -> Result<std::path::PathBuf, Box<dyn Error>> {
    let work = scratch(name);
    for (path, text) in [("src/lib.rs", "the code"), ("tests/lib.rs", "the tests")] {
        let path = work.join(path);
        fs::create_dir_all(path.parent().ok_or("a path with no directory")?)?;
        fs::write(path, text)?;
    }
    Ok(work)
}

/// A harness over `events` with `pi-tools`, and `begin`, a tool that starts a child with the
/// payload it is given.
fn harness(
    work: &Path,
    model: &Arc<ScriptedProvider>,
    events: Arc<EventStream>,
) -> Result<Harness, Box<dyn Error>> {
    let harness = Harness::resume(Arc::<ScriptedProvider>::clone(model), events)?
        .with_system_prompt("You are the agent.");
    harness.plugin(Backends::new());
    harness.plugin(load(work, "pi-tools")?);
    harness.plugin(plugin_fn("starter", &[TOOLS, SERVICES], |ctx| {
        let services = ctx.injected::<Services>(SERVICES)?;
        let begin = tool_fn(ToolSpec::new("begin", "", ANY), move |input| {
            services
                .call("starter", "sessions", "start", input)
                .map_err(|error| ToolError::Failed(error.to_string()))
        });
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "begin", Arc::new(begin))?;
        Ok(())
    }));
    Ok(harness)
}

fn scripted(replies: impl IntoIterator<Item = Message>) -> Arc<ScriptedProvider> {
    Arc::new(ScriptedProvider::new(replies))
}

/// The payloads of the events on `topic` of `session`.
fn payloads(harness: &Harness, session: &str, topic: &str) -> Vec<Value> {
    harness
        .events()
        .read(&Query::all().session(SessionId::new(session)).topics(topic))
        .unwrap_or_default()
        .iter()
        .filter_map(|event| serde_json::from_str(&event.payload).ok())
        .collect()
}

/// What the tool calls of `session` came to: whether each was a success, and its output.
fn outputs(harness: &Harness, session: &str) -> Vec<(bool, String)> {
    payloads(harness, session, "tool/result")
        .iter()
        .map(|result| {
            (
                result["ok"] == true,
                result["output"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_child_reads_what_it_was_given_and_nothing_else() {
    let work = workspace("setup-child").unwrap();
    let with = json!({
        "instructions": "You write tests.",
        "grants": {
            "fs-read": [under(&work, "tests/**")],
            "tools": ["read", "write", "bash"],
        },
        "limits": {"turns": 9},
    });
    let model = scripted([
        call("b", "begin", &json!({"task": "Write one.", "with": with})),
        call("1", "read", &json!({"path": "tests/lib.rs"})),
        call("2", "read", &json!({"path": "src/lib.rs"})),
        call("3", "bash", &json!({"command": "cat src/lib.rs"})),
        call("4", "begin", &json!({"task": "Read it for me."})),
        say("Written."),
        call("5", "read", &json!({"path": "src/lib.rs"})),
        say("Done."),
    ]);
    let harness = harness(&work, &model, Arc::new(EventStream::new())).unwrap();

    let outcome = harness.run("Have a test written.").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "Done.".into()
        }
    );
    let child = outputs(&harness, "main/1");
    assert!(child[0].0 && child[0].1.contains("the tests"), "{child:?}");
    assert!(!child[1].0 && child[1].1.contains("this session was not given that"));
    // The shell would read what the session's own tools may not.
    assert!(!child[2].0, "{child:?}");
    assert!(!child[2].1.contains("the code"), "{child:?}");
    // Asked for by a model that was never offered it.
    assert!(!child[3].0 && child[3].1.contains("not one this session was given"));
    // The same add-on, for the session that started it, reads both.
    let main = outputs(&harness, MAIN);
    assert!(main.last().unwrap().1.contains("the code"), "{main:?}");

    let requests = model.requests();
    assert!(requests[0].system.starts_with("You are the agent."));
    assert!(requests[1].system.starts_with("You write tests."));
    assert!(!requests[1].system.contains("You are the agent."));
    assert_eq!(requests[1].tools, ["bash", "read", "write"]);

    let start = &payloads(&harness, "main/1", "session/start")[0];
    assert_eq!(start["with"]["limits"]["turns"], 9);
    assert_eq!(
        start["with"]["grants"]["fs-read"],
        json!([{"allow": [under(&work, "tests/**")], "deny": []}])
    );
}

#[tokio::test]
async fn a_session_is_held_as_it_was_when_its_log_is_opened_again_and_so_is_what_it_starts() {
    let work = workspace("setup-again").unwrap();
    let events = Arc::new(EventStream::new());
    let narrow = Setup::new().narrowed("fs-read", Scope::none().allow(under(&work, "tests/**")));
    let first = harness(&work, &scripted([]), Arc::clone(&events)).unwrap();
    let side = first.start_session_with("side", None, narrow).unwrap();
    drop(first);

    // The child asks for everything, and gets what its parent holds.
    let with = json!({"grants": {"fs-read": ["/**"]}});
    let model = scripted([
        call("1", "read", &json!({"path": "src/lib.rs"})),
        call("2", "begin", &json!({"task": "Read it.", "with": with})),
        call("3", "read", &json!({"path": "src/lib.rs"})),
        say("I cannot."),
        say("Nor can I."),
        say("Still here."),
    ]);
    let again = harness(&work, &model, events).unwrap();
    again.run_in(&side, "Read the code.").await.unwrap();

    assert!(!outputs(&again, "side")[0].0);
    assert!(!outputs(&again, "side/1")[0].0);
    let start = &payloads(&again, "side/1", "session/start")[0];
    let scopes = start["with"]["grants"]["fs-read"].as_array().unwrap();
    assert_eq!(scopes.len(), 2, "its own and its parent's: {scopes:?}");

    // A branch goes on from the same conversation, held to the same.
    let at = again
        .events()
        .read(&Query::all().session(side.clone()))
        .unwrap()
        .last()
        .unwrap()
        .id;
    let branch = again.branch_session("branch", &side, at).unwrap();
    assert_eq!(again.setup(&branch), again.setup(&side));
}

/// A loop that asks the model nothing.
struct Quiet;

#[async_trait]
impl Loop for Quiet {
    async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError> {
        if run.session().answer().is_some() {
            return Ok(Step::End(End::Finished));
        }
        let limit = run.max_turns();
        run.journal()
            .record(&Message::assistant().text(format!("{limit} turns")))
            .map_err(|error| HarnessError::Run(error.to_string()))?;
        Ok(Step::Applied("quiet".to_owned()))
    }
}

#[tokio::test]
async fn a_session_takes_its_steps_with_its_own_loop_and_limits() {
    let model = scripted([say("the model"), call("1", "none", &json!({}))]);
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model))
        .unwrap()
        .with_max_turns(5);
    harness.plugin(plugin_fn("quiet", &[LOOPS], |ctx| {
        ctx.injected::<Loops>(LOOPS)?
            .register(ctx, "quiet", Arc::new(Quiet))?;
        Ok(())
    }));
    let start = |id: &str, setup: Setup| harness.start_session_with(id, None, setup);

    let quiet = start("quiet", Setup::new().with_loop("quiet").with_turns(3)).unwrap();
    let wide = start("wide", Setup::new().with_loop("quiet").with_turns(50)).unwrap();
    let one = start("one", Setup::new().with_turns(1)).unwrap();

    let answer = |answer: &str| Status::Finished {
        answer: answer.into(),
    };
    let said = harness.run_in(&quiet, "hello").await.unwrap().status;
    assert_eq!(said, answer("3 turns"));
    // Never more than the harness allows.
    let said = harness.run_in(&wide, "hello").await.unwrap().status;
    assert_eq!(said, answer("5 turns"));
    let said = harness.run("hello").await.unwrap().status;
    assert_eq!(said, answer("the model"));
    let ended = harness.run_in(&one, "hello").await.unwrap().status;
    assert_eq!(ended, Status::TurnLimitReached);

    let unknown = start("lost", Setup::new().with_loop("none")).unwrap_err();
    assert!(
        unknown
            .to_string()
            .contains("no loop is registered as `none`")
    );
}

/// A gate that notes what it was asked and refuses a child that is given nothing less.
struct Narrower(Mutex<Vec<Value>>);

impl Gate for Narrower {
    fn check(&self, point: &str, request: &str) -> Option<Verdict> {
        if point != SESSION_START {
            return None;
        }
        let request: Value = serde_json::from_str(request).ok()?;
        let verdict = match request.get("with") {
            Some(_) => Verdict::Allow,
            None => Verdict::Deny("say what it may do".into()),
        };
        self.0.lock().ok()?.push(request);
        Some(verdict)
    }
}

#[tokio::test]
async fn a_start_is_judged_by_what_it_is_started_with_and_refused_where_that_cannot_be() {
    let work = workspace("setup-gate").unwrap();
    let gate = Arc::new(Narrower(Mutex::default()));
    let model = scripted([
        call("1", "begin", &json!({"task": "t"})),
        call(
            "2",
            "begin",
            &json!({"task": "t", "with": {"model": "a/b"}}),
        ),
        call(
            "3",
            "begin",
            &json!({"task": "t", "with": {"loop": "none"}}),
        ),
        call(
            "4",
            "begin",
            &json!({"task": "t", "with": {"grants": {"fs-read": ["tests/**"]}}}),
        ),
        call(
            "5",
            "begin",
            &json!({"task": "t", "with": {"grants": {"tools": []}}}),
        ),
        say("child"),
        say("done"),
    ]);
    let harness = harness(&work, &model, Arc::new(EventStream::new())).unwrap();
    let asked = Arc::clone(&gate);
    harness.plugin(plugin_fn("narrower", &[GATES], move |ctx| {
        let gate: Arc<dyn Gate> = Arc::<Narrower>::clone(&asked);
        ctx.injected::<Gates>(GATES)?
            .register(ctx, SESSION_START, gate)?;
        Ok(())
    }));

    harness.run("go").await.unwrap();

    let said = outputs(&harness, MAIN);
    for (at, why) in [
        "say what it may do",
        "not started with a `model`",
        "no loop is registered as `none`",
        "not a whole path",
        "child",
    ]
    .into_iter()
    .enumerate()
    {
        assert!(said[at].1.contains(why), "{at}: {}", said[at].1);
    }
    let asked = gate.0.lock().unwrap().clone();
    assert_eq!(asked.len(), 2);
    assert_eq!(
        asked[1]["with"],
        json!({"grants": {"tools": [{"allow": [], "deny": []}]}})
    );
    // Nothing was left behind by the starts that were refused.
    assert_eq!(harness.session_list().len(), 2);
}

/// A kernel that answers anything, and says whether it holds a session.
struct Willing(bool);

impl Kernel for Willing {
    fn exec(&mut self, _code: &str, _timeout: Duration) -> Result<Cell, KernelError> {
        Ok(Cell {
            output: "ran".into(),
            status: 0,
            truncated: false,
        })
    }

    fn reset(&mut self) {}

    fn holds_sessions(&self) -> bool {
        self.0
    }
}

/// What the kernel `name` made of a cell, or why it made nothing.
fn ran(kernels: &Kernels, name: &str) -> String {
    let cell = kernels.exec(name, "", Duration::from_secs(1));
    cell.map_or_else(|error| error.to_string(), |cell| cell.output)
}

#[tokio::test]
async fn a_kernel_serves_a_narrowed_session_only_if_it_can_hold_it() {
    let model =
        scripted((0..3).flat_map(|n| [call(&n.to_string(), "both", &json!({})), say("ok")]));
    let harness = Harness::new(model).unwrap();
    harness.plugin(Backends::new());
    harness.plugin(plugin_fn("kernels", &[KERNELS, TOOLS], |ctx| {
        let kernels = ctx.injected::<Kernels>(KERNELS)?;
        kernels.register(ctx, "holds", Arc::new(Mutex::new(Willing(true))))?;
        kernels.register(ctx, "does-not", Arc::new(Mutex::new(Willing(false))))?;
        let both = tool_fn(ToolSpec::new("both", "", ANY), move |_| {
            Ok(format!(
                "{} | {}",
                ran(&kernels, "holds"),
                ran(&kernels, "does-not")
            ))
        });
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "both", Arc::new(both))?;
        Ok(())
    }));
    let files = Setup::new().narrowed("fs-read", Scope::none().allow("/w/**"));
    let tools = Setup::new().narrowed("tools", Scope::none().allow("both"));
    let files = harness.start_session_with("files", None, files).unwrap();
    let tools = harness.start_session_with("tools", None, tools).unwrap();

    harness.run("go").await.unwrap();
    harness.run_in(&files, "go").await.unwrap();
    harness.run_in(&tools, "go").await.unwrap();

    assert_eq!(outputs(&harness, MAIN)[0].1, "ran | ran");
    let held = &outputs(&harness, "files")[0].1;
    assert!(
        held.starts_with("ran | this session was given less `fs-read`"),
        "{held}"
    );
    // Which tools it is offered says nothing of what a command reaches.
    assert_eq!(outputs(&harness, "tools")[0].1, "ran | ran");
}

#[tokio::test]
async fn an_add_on_that_hears_a_narrowed_session_is_held_to_it() {
    let work = scratch("setup-heard");
    let harness = Harness::new(scripted([say("one"), say("two")])).unwrap();
    let testbed = load(&work, "testbed")
        .unwrap()
        .config(json!({"echo": {"on": "run/end", "emit": "testbed/heard"}}).to_string());
    harness.plugin(Backends::new());
    harness.plugin(testbed);
    let held = Setup::new().narrowed("events", Scope::none());
    let held = harness.start_session_with("held", None, held).unwrap();

    harness.run("hello").await.unwrap();
    harness.run_in(&held, "hello").await.unwrap();

    assert_eq!(payloads(&harness, MAIN, "testbed/heard").len(), 1);
    assert_eq!(payloads(&harness, "held", "testbed/heard").len(), 0);
    assert_eq!(payloads(&harness, "held", "capability/denied").len(), 1);
}
