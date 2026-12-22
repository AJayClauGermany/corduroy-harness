//! Another harness connected as a plugin: one corduroy hands a task to another over the
//! Agent Client Protocol. The other side is started through a kernel, as it must be: here
//! a kernel of the test's, which starts it in this process behind pipes. Scripted models
//! on both sides; no network, no LLM.

use std::error::Error;
use std::io::{self, BufRead as _, BufReader, PipeReader, PipeWriter, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use corduroy_acp::{Connect, END, PERMISSION, Permissions, START, UPDATE, agent, connected};
use corduroy_backends::{Cell, KERNELS, Kernel, KernelError, Kernels, Process, Spawn};
use corduroy_harness::core::{
    Event, EventStream, FiberId, GATES, Gate, Gates, LogError, Message, Plugin, Query, SessionId,
    TOOL_CALL, TOOLS, ToolSpec, Tools, Verdict, plugin_fn, tool_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::{Harness, MAIN, Outcome, Piece, Status};
use serde_json::{Value, json};

/// What goes wrong in a helper, for the test to unwrap.
type Failed = Box<dyn Error + Send + Sync>;

/// Where both sides of these tests work: a directory that is there.
const WORKSPACE: &str = env!("CARGO_MANIFEST_DIR");

/// What the other side is, behind the pipes the kernel hands out.
#[derive(Clone)]
enum Far {
    /// Another corduroy, whose model gives these replies and then, with `hangs`, writes
    /// without end; `asks` puts a gate that asks before its tool `poke`.
    Corduroy {
        replies: Vec<Message>,
        hangs: bool,
        asks: bool,
    },
    /// Something that says what it speaks, starts a session, and is gone when prompted.
    Leaves,
    /// Nothing: the kernel cannot start it.
    Missing,
}

/// The ends of a process's pipes, each handed out once.
struct Piped {
    stdin: Option<Box<dyn Write + Send>>,
    stdout: Option<Box<dyn Read + Send>>,
}

impl Process for Piped {
    fn stdin(&mut self) -> Option<Box<dyn Write + Send>> {
        self.stdin.take()
    }

    fn stdout(&mut self) -> Option<Box<dyn Read + Send>> {
        self.stdout.take()
    }

    fn running(&mut self) -> bool {
        true
    }

    // Whoever took the pipes closes them, and the other side ends when its input does.
    fn kill(&mut self) {}
}

/// A kernel that starts the other side in this process, and counts the times it did.
struct Starts {
    far: Far,
    started: Arc<AtomicUsize>,
    /// How each run of the other side's ended, as its `run/end` says.
    ended: Arc<Mutex<Vec<String>>>,
}

impl Kernel for Starts {
    fn exec(&mut self, _: &str, _: Duration) -> Result<Cell, KernelError> {
        Err(KernelError::Unavailable("it runs no cells".to_owned()))
    }

    fn reset(&mut self) {}

    fn spawn(&mut self, spawn: &Spawn) -> Result<Box<dyn Process>, KernelError> {
        let unavailable = |error: io::Error| KernelError::Unavailable(error.to_string());
        if matches!(self.far, Far::Missing) {
            let why = format!("cannot start `{}`: no such program", spawn.program);
            return Err(KernelError::Unavailable(why));
        }
        self.started.fetch_add(1, Ordering::SeqCst);
        let (far_reads, near_writes) = io::pipe().map_err(unavailable)?;
        let (near_reads, far_writes) = io::pipe().map_err(unavailable)?;
        let (far, ended) = (self.far.clone(), Arc::clone(&self.ended));
        thread::spawn(move || match far {
            Far::Corduroy {
                replies,
                hangs,
                asks,
            } => {
                let model = ScriptedProvider::new(replies);
                let model = if hangs {
                    model.hanging([Piece::Text("working on it".to_owned())])
                } else {
                    model
                };
                // What goes wrong over there shows here as an answer that never comes.
                drop(corduroy(model, asks, far_reads, far_writes, &ended));
            }
            Far::Leaves | Far::Missing => drop(leaves(far_reads, far_writes)),
        });
        Ok(Box::new(Piped {
            stdin: Some(Box::new(near_writes)),
            stdout: Some(Box::new(near_reads)),
        }))
    }
}

/// `poke`, behind a gate that asks about it if `asks`.
fn poke(asks: bool) -> impl Plugin + 'static {
    plugin_fn("poke", &[TOOLS, GATES], move |ctx| {
        let spec = ToolSpec::new("poke", "", r#"{"type":"object"}"#);
        let tool = tool_fn(spec, |_| Ok("poked".to_owned()));
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "poke", Arc::new(tool))?;
        let gate: Arc<dyn Gate> = Arc::new(move |point: &str, _: &str| {
            (asks && point == TOOL_CALL).then(|| Verdict::Ask("poke changes things".into()))
        });
        ctx.injected::<Gates>(GATES)?
            .register(ctx, "careful", gate)?;
        Ok(())
    })
}

/// Be another corduroy on `read` and `write`: a harness around `model`, answered through
/// the protocol's agent and driven here until its client leaves.
fn corduroy(
    model: ScriptedProvider,
    asks: bool,
    read: PipeReader,
    write: PipeWriter,
    ended: &Mutex<Vec<String>>,
) -> Result<(), Failed> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let harness = Harness::resume(Arc::new(model), Arc::new(EventStream::new()))?;
        harness.plugin(corduroy_backends::Backends::new());
        harness.plugin(poke(asks));
        harness.plugin(agent("acp", WORKSPACE).over(read, write));
        let front = harness.fronts().get("acp").ok_or("no front end")?;
        front.open()?;
        let arrivals = harness.arrivals();
        harness.takes_messages(true);
        while !front.closed() {
            tokio::select! {
                session = arrivals.next() => {
                    harness.take_on(&session).await?;
                }
                () = tokio::time::sleep(Duration::from_millis(10)) => {}
            }
        }
        let ends = harness.events().read(&Query::all().topics("run/end"))?;
        ended
            .lock()
            .map_err(|_| "poisoned")?
            .extend(ends.into_iter().map(|event| event.payload));
        Ok(())
    })
}

/// Be an agent that says what it speaks, starts a session, and is gone when prompted.
fn leaves(read: PipeReader, mut write: PipeWriter) -> Result<(), Failed> {
    for line in BufReader::new(read).lines() {
        let asked: Value = serde_json::from_str(&line?)?;
        let result = match asked.get("method").and_then(Value::as_str) {
            Some("initialize") => json!({"protocolVersion": 1, "agentCapabilities": {}}),
            Some("session/new") => json!({"sessionId": "gone-1"}),
            _ => return Ok(()),
        };
        let id = asked.get("id").unwrap_or(&Value::Null);
        writeln!(
            write,
            "{}",
            json!({"jsonrpc": "2.0", "id": id, "result": result})
        )?;
    }
    Ok(())
}

/// The near side: a harness the other one is connected to as `far`.
struct Near {
    harness: Harness,
    /// The plugin that connects the other side.
    plugin: FiberId,
    /// How many times the kernel started the other side.
    started: Arc<AtomicUsize>,
    /// How the other side's runs ended, once it is gone.
    ended: Arc<Mutex<Vec<String>>>,
}

/// A harness on `events` whose model gives `replies`, with `far` connected through a
/// kernel that starts it, its requests for permission answered as `permissions` says.
fn near(
    events: Arc<EventStream>,
    replies: Vec<Message>,
    far: Far,
    permissions: Permissions,
) -> Result<Near, Failed> {
    let harness = Harness::resume(Arc::new(ScriptedProvider::new(replies)), events)?;
    harness.plugin(corduroy_backends::Backends::new());
    let started = Arc::new(AtomicUsize::new(0));
    let ended = Arc::new(Mutex::new(Vec::new()));
    let (starts, ends) = (Arc::clone(&started), Arc::clone(&ended));
    harness.plugin(plugin_fn("kernel-far", &[KERNELS], move |ctx| {
        let kernel: Arc<Mutex<dyn Kernel>> = Arc::new(Mutex::new(Starts {
            far: far.clone(),
            started: Arc::clone(&starts),
            ended: Arc::clone(&ends),
        }));
        ctx.injected::<Kernels>(KERNELS)?
            .register(ctx, "far", kernel)?;
        Ok(())
    }));
    let spawn = Spawn {
        program: "corduroy".to_owned(),
        args: vec!["acp".to_owned()],
        env: Vec::new(),
    };
    let connect = Connect::new("far", spawn, WORKSPACE)
        .permissions(permissions)
        .timeout(Duration::from_secs(5));
    let plugin = harness.plugin(connected("far", connect));
    Ok(Near {
        harness,
        plugin,
        started,
        ended,
    })
}

/// Run `prompt` in the main session of `harness` as a host that stays for a signal does:
/// while the run waits, take on whatever arrives.
async fn run(harness: &Harness, prompt: &str) -> Result<Outcome, Failed> {
    let arrivals = harness.arrivals();
    let mut outcome = harness.run(prompt).await?;
    while matches!(outcome.status, Status::Waiting { .. }) {
        let session = arrivals.next().await;
        outcome = harness.take_on(&session).await?;
    }
    Ok(outcome)
}

/// The events of the main session on `topic`, each as its payload.
fn recorded(harness: &Harness, topic: &str) -> Result<Vec<Value>, LogError> {
    Ok(harness
        .events()
        .read(&Query::all().session(SessionId::new(MAIN)))?
        .into_iter()
        .filter(|event| event.topic == topic)
        .filter_map(|event| serde_json::from_str(&event.payload).ok())
        .collect())
}

/// What `value` holds at `pointer`, or null.
fn at<'a>(value: &'a Value, pointer: &str) -> &'a Value {
    value.pointer(pointer).unwrap_or(&Value::Null)
}

/// Wait, for a few seconds at most, until `done` says so.
async fn until(done: impl Fn() -> bool) -> bool {
    let waited = Instant::now();
    while !done() && waited.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    done()
}

/// A model that hands the other side `task` and then says `after`.
fn handing(task: &str, after: &str) -> Vec<Message> {
    vec![
        call("c1", "far__prompt", &json!({"prompt": task})),
        say(after),
    ]
}

#[tokio::test]
async fn a_task_is_handed_over_and_its_answer_comes_back_through_a_wait() {
    let far = Far::Corduroy {
        replies: vec![call("p1", "poke", &json!({})), say("poked, as asked")],
        hangs: false,
        asks: false,
    };
    let events = Arc::new(EventStream::new());
    let Near {
        harness, started, ..
    } = near(
        events,
        handing("poke it", "it is done"),
        far,
        Permissions::Gated,
    )
    .unwrap();
    assert_eq!(
        started.load(Ordering::SeqCst),
        0,
        "started before it was needed"
    );

    let outcome = run(&harness, "have it poked").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "it is done".to_owned()
        }
    );
    assert_eq!(started.load(Ordering::SeqCst), 1);
    // The call waited, in the log, for a signal under the plugin's own name.
    assert_eq!(
        recorded(&harness, "tool/wait").unwrap()[0]["signal"],
        "harness-far/c1"
    );
    // The other side's work is seen here as events of the session it was for.
    assert_eq!(
        recorded(&harness, START).unwrap()[0]["remote_session"],
        "acp-1"
    );
    let updates = recorded(&harness, UPDATE).unwrap();
    let kinds: Vec<&str> = updates
        .iter()
        .filter_map(|update| at(update, "/update/sessionUpdate").as_str())
        .collect();
    assert_eq!(
        kinds,
        [
            "tool_call",
            "tool_call_update",
            "tool_call_update",
            "agent_message_chunk"
        ]
    );
    assert_eq!(updates[0]["harness"], "far");
    assert_eq!(updates[0]["call"], "c1");
    assert_eq!(updates[3]["update"]["content"]["text"], "poked, as asked");
    assert_eq!(recorded(&harness, END).unwrap()[0]["stop"], "end_turn");
    // Its answer is the call's result, with the session it was given in.
    let result = &recorded(&harness, "tool/result").unwrap()[0];
    assert_eq!(result["signal"], "harness-far/c1");
    assert_eq!(
        result["output"],
        "poked, as asked\n\n[far, session `acp-1`: it finished]"
    );
}

/// Hand a task to another corduroy whose gate asks about its `poke`, with what it asks
/// permission for answered here as `permissions` says, and return what was decided here,
/// what the other side's tool call came to, and the result of the call that handed it over.
async fn permitted(permissions: Permissions) -> Result<(Value, Value, Value), Failed> {
    let far = Far::Corduroy {
        replies: vec![call("p1", "poke", &json!({})), say("that is that")],
        hangs: false,
        asks: true,
    };
    let events = Arc::new(EventStream::new());
    let Near { harness, .. } = near(events, handing("poke it", "done"), far, permissions)?;
    run(&harness, "have it poked").await?;
    let decided = recorded(&harness, PERMISSION)?.into_iter().next();
    let last = recorded(&harness, UPDATE)?
        .into_iter()
        .rfind(|update| at(update, "/update/sessionUpdate") == "tool_call_update");
    let result = recorded(&harness, "tool/result")?.into_iter().next();
    Ok((
        decided.ok_or("nothing was decided")?,
        last.ok_or("no update")?,
        result.ok_or("no result")?,
    ))
}

#[tokio::test]
async fn what_the_other_side_asks_permission_for_is_refused_unless_a_gate_here_allows() {
    let (decided, call, result) = permitted(Permissions::Gated).await.unwrap();

    assert_eq!(decided["verdict"], "deny");
    assert_eq!(decided["tool"], "poke {}");
    let why = decided["reason"].as_str().unwrap();
    assert!(why.starts_with("no gate here answers"), "{why}");
    assert_eq!(call["update"]["status"], "failed");
    // The model here is told, whatever the other side says of it.
    let told = result["output"].as_str().unwrap();
    let refused = "it finished; it was refused permission here for `poke {}` (no gate here";
    assert!(told.contains(refused), "{told}");
}

#[tokio::test]
async fn a_harness_connected_as_allowed_is_given_what_it_asks_for_by_a_gate_of_its_own() {
    let (decided, call, result) = permitted(Permissions::Allowed).await.unwrap();

    assert_eq!(decided["verdict"], "allow");
    assert_eq!(decided["gate"], "harness-far");
    assert_eq!(call["update"]["status"], "completed");
    let told = result["output"].as_str().unwrap();
    assert!(told.ends_with(": it finished]"), "{told}");
}

#[tokio::test]
async fn a_stop_here_reaches_the_other_side() {
    let far = Far::Corduroy {
        replies: Vec::new(),
        hangs: true,
        asks: false,
    };
    let events = Arc::new(EventStream::new());
    let Near {
        harness,
        plugin,
        ended,
        ..
    } = near(events, handing("think", "unused"), far, Permissions::Gated).unwrap();
    let main = SessionId::new(MAIN);

    let outcome = harness.run("have it think").await.unwrap();
    assert!(
        matches!(outcome.status, Status::Waiting { .. }),
        "{:?}",
        outcome.status
    );
    // The other side is working: its session is started.
    assert!(until(|| !recorded(&harness, START).unwrap().is_empty()).await);
    assert!(harness.stop(&main).unwrap());

    // The run here is over at once, and the other side's is stopped in its turn.
    assert!(!harness.journal(&main).unwrap().unfinished());
    assert!(until(|| !recorded(&harness, END).unwrap().is_empty()).await);
    assert_eq!(recorded(&harness, END).unwrap()[0]["stop"], "cancelled");
    // The plugin is unloaded, and the other side goes with it: it says how its run ended.
    harness.with_app(|app| app.dispose(plugin)).unwrap();
    let stopped = |ends: &Mutex<Vec<String>>| {
        let ends = ends.lock().unwrap();
        ends.iter().any(|end| end.contains(r#""status":"stopped""#))
    };
    assert!(
        until(|| stopped(&ended)).await,
        "{:?}",
        ended.lock().unwrap()
    );
}

#[tokio::test]
async fn another_side_that_goes_or_cannot_be_started_is_the_calls_result_and_the_run_goes_on() {
    for (far, why) in [
        (
            Far::Leaves,
            "was lost before it answered: its process ended",
        ),
        (Far::Missing, "it could not be started: this kernel"),
    ] {
        let events = Arc::new(EventStream::new());
        let Near { harness, .. } = near(
            events,
            handing("poke it", "it went"),
            far,
            Permissions::Gated,
        )
        .unwrap();

        let outcome = run(&harness, "have it poked").await.unwrap();

        // The model is told, as of any tool that did not do what it was asked, and goes on.
        assert!(
            matches!(outcome.status, Status::Finished { .. }),
            "{:?}",
            outcome.status
        );
        let result = &recorded(&harness, "tool/result").unwrap()[0];
        let output = result["output"].as_str().unwrap();
        let said = output.contains(why) || output.contains("cannot start `corduroy`");
        assert!(said, "{output}");
        // It is a failure, as the signal that brought it says.
        assert_eq!(result["ok"], false);
        assert_eq!(
            recorded(&harness, "signal").unwrap()[0]["brought"],
            "failed"
        );
        assert_eq!(recorded(&harness, END).unwrap()[0]["stop"], "lost");
    }
}

/// The events of `events`, as a stream a later process would load.
fn reloaded(events: &[Event]) -> Arc<EventStream> {
    Arc::new(EventStream::load(events.to_vec()))
}

#[tokio::test]
async fn a_wait_an_earlier_process_left_is_answered_as_lost_when_runs_are_next_driven() {
    let hanging = Far::Corduroy {
        replies: Vec::new(),
        hangs: true,
        asks: false,
    };
    let first = near(
        Arc::new(EventStream::new()),
        handing("think", "unused"),
        hanging.clone(),
        Permissions::Gated,
    )
    .unwrap();
    let outcome = first.harness.run("have it think").await.unwrap();
    assert!(matches!(outcome.status, Status::Waiting { .. }));
    assert!(until(|| !recorded(&first.harness, START).unwrap().is_empty()).await);
    // The process ends there: what the log holds is all a later one has.
    let kept = first.harness.events().read(&Query::all()).unwrap();
    drop(first);

    let later = near(
        reloaded(&kept),
        vec![say("it was lost, so I did it myself")],
        hanging,
        Permissions::Gated,
    )
    .unwrap();
    let main = SessionId::new(MAIN);
    // The wait survived, and names the plugin that is to answer it.
    let waits = later.harness.journal(&main).unwrap().awaiting();
    assert_eq!(waits[0].signal, "harness-far/c1");
    // A host about to drive runs opens what registered to be opened.
    let opened = later
        .harness
        .fronts()
        .get("harness-far")
        .unwrap()
        .open()
        .unwrap();
    assert!(
        opened.contains("1 task(s) an earlier process handed it were lost"),
        "{opened}"
    );

    let outcome = later.harness.continue_run(&main).await.unwrap();

    assert!(
        matches!(outcome.status, Status::Finished { .. }),
        "{:?}",
        outcome.status
    );
    let result = &recorded(&later.harness, "tool/result").unwrap()[0];
    let output = result["output"].as_str().unwrap();
    assert!(
        output.contains("the process that handed it the task ended"),
        "{output}"
    );
    assert_eq!(later.started.load(Ordering::SeqCst), 0);
}
