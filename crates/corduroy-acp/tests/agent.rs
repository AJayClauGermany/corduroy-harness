//! corduroy as the agent of the Agent Client Protocol: a client on a pipe, a scripted
//! model, and the test as the host that drives. No network, no LLM.

use std::error::Error;
use std::io::{self, BufRead as _, BufReader, PipeReader, PipeWriter, Write as _};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use corduroy_acp::agent;
use corduroy_harness::core::{
    EventStream, GATES, Gate, Gates, Plugin, Query, SessionId, TOOL_CALL, TOOLS, ToolSpec, Tools,
    Verdict, plugin_fn, tool_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::{Front, Harness, MAIN, Piece};
use serde_json::{Value, json};

/// What goes wrong in a helper, for the test to unwrap.
type Failed = Box<dyn Error + Send + Sync>;

/// Where the agent of these tests works: a directory that is there.
const WORKSPACE: &str = env!("CARGO_MANIFEST_DIR");

/// What `value` holds at `pointer` (`/result/sessionId`), or null.
fn at<'a>(value: &'a Value, pointer: &str) -> &'a Value {
    value.pointer(pointer).unwrap_or(&Value::Null)
}

/// `poke`, which counts the times it ran, behind a gate that asks about it if `asking`.
fn poke(runs: &Arc<AtomicUsize>, asking: bool) -> impl Plugin + 'static {
    let runs = Arc::clone(runs);
    plugin_fn("poke", &[TOOLS, GATES], move |ctx| {
        let runs = Arc::clone(&runs);
        let spec = ToolSpec::new("poke", "", r#"{"type":"object"}"#);
        let tool = tool_fn(spec, move |_| {
            runs.fetch_add(1, Ordering::SeqCst);
            Ok("poked".to_owned())
        });
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "poke", Arc::new(tool))?;
        let gate: Arc<dyn Gate> = Arc::new(move |point: &str, _: &str| {
            (asking && point == TOOL_CALL).then(|| Verdict::Ask("poke changes things".into()))
        });
        ctx.injected::<Gates>(GATES)?
            .register(ctx, "careful", gate)?;
        Ok(())
    })
}

/// The client's end of a connection to the agent.
struct Client {
    write: PipeWriter,
    read: BufReader<PipeReader>,
    asked: u64,
}

impl Client {
    /// Send `message`, on a line of its own.
    fn send(&mut self, message: &Value) -> Result<(), Failed> {
        writeln!(self.write, "{message}")?;
        Ok(())
    }

    /// Ask for `method`, and return the request's id.
    fn ask(&mut self, method: &str, params: &Value) -> Result<u64, Failed> {
        self.asked += 1;
        let id = self.asked;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        Ok(id)
    }

    /// The next message the agent sends.
    fn next(&mut self) -> Result<Value, Failed> {
        let mut line = String::new();
        if self.read.read_line(&mut line)? == 0 {
            return Err("the agent closed the connection".into());
        }
        Ok(serde_json::from_str(&line)?)
    }

    /// Read until `wanted` says a message is the one, and return it with everything sent
    /// before it.
    fn until(&mut self, wanted: impl Fn(&Value) -> bool) -> Result<(Value, Vec<Value>), Failed> {
        let mut before = Vec::new();
        loop {
            let message = self.next()?;
            if wanted(&message) {
                return Ok((message, before));
            }
            before.push(message);
        }
    }

    /// The response to the request `id`, with everything sent before it.
    fn answer_to(&mut self, id: u64) -> Result<(Value, Vec<Value>), Failed> {
        self.until(|message| *at(message, "/id") == id && message.get("method").is_none())
    }

    /// Ask for `method` and return what it is answered with: its result, or its error.
    fn call(&mut self, method: &str, params: &Value) -> Result<Value, Failed> {
        let id = self.ask(method, params)?;
        Ok(self.answer_to(id)?.0)
    }

    /// Say hello and start a session, returning its id.
    fn begin(&mut self) -> Result<String, Failed> {
        self.call(
            "initialize",
            &json!({"protocolVersion": 1, "clientCapabilities": {}}),
        )?;
        let started = self.call("session/new", &json!({"cwd": WORKSPACE, "mcpServers": []}))?;
        Ok(at(&started, "/result/sessionId")
            .as_str()
            .ok_or("no session id")?
            .to_owned())
    }

    /// Prompt `session` with `text`, and return the request's id.
    fn prompt(&mut self, session: &str, text: &str) -> Result<u64, Failed> {
        let prompt = json!([{"type": "text", "text": text}]);
        self.ask(
            "session/prompt",
            &json!({"sessionId": session, "prompt": prompt}),
        )
    }
}

/// An agent a client is connected to, and the front end that answers it.
struct Connected {
    harness: Harness,
    front: Arc<dyn Front>,
    client: Client,
}

/// A harness around `model`, with `poke` and the protocol's front end loaded and opened.
fn connect(
    model: ScriptedProvider,
    runs: &Arc<AtomicUsize>,
    asking: bool,
) -> Result<Connected, Failed> {
    let harness = Harness::resume(Arc::new(model), Arc::new(EventStream::new()))?;
    harness.plugin(poke(runs, asking));
    let (agent_reads, client_writes) = io::pipe()?;
    let (client_reads, agent_writes) = io::pipe()?;
    harness.plugin(agent("acp", WORKSPACE).over(agent_reads, agent_writes));
    let front = harness
        .fronts()
        .get("acp")
        .ok_or("the front end did not register")?;
    front.open()?;
    let client = Client {
        write: client_writes,
        read: BufReader::new(client_reads),
        asked: 0,
    };
    Ok(Connected {
        harness,
        front,
        client,
    })
}

/// Be the host of `harness` while `client` talks to it on a thread of its own: take on
/// whatever is recorded from outside, until the client is done.
async fn hosting<T: Send + 'static>(
    harness: &Harness,
    client: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Failed> {
    let arrivals = harness.arrivals();
    harness.takes_messages(true);
    let (done, mut finished) = tokio::sync::oneshot::channel();
    thread::spawn(move || drop(done.send(client())));
    loop {
        tokio::select! {
            session = arrivals.next() => {
                harness.take_on(&session).await?;
            }
            result = &mut finished => return Ok(result?),
        }
    }
}

/// The updates among `messages`, each as the kind it is of and the update itself.
fn updates(messages: &[Value]) -> Vec<(&str, &Value)> {
    messages
        .iter()
        .filter(|message| at(message, "/method") == "session/update")
        .map(|message| {
            let update = at(message, "/params/update");
            let kind = at(update, "/sessionUpdate").as_str().unwrap_or_default();
            (kind, update)
        })
        .collect()
}

/// The text the chunks of `kind` among `messages` add up to.
fn written(messages: &[Value], kind: &str) -> String {
    updates(messages)
        .iter()
        .filter(|(told, _)| *told == kind)
        .map(|(_, update)| at(update, "/content/text").as_str().unwrap_or_default())
        .collect()
}

#[tokio::test]
async fn a_prompt_is_run_and_the_client_is_told_what_happened_and_how_it_ended() {
    let runs = Arc::new(AtomicUsize::new(0));
    let model = ScriptedProvider::new([call("c1", "poke", &json!({"at": 1})), say("done")]);
    let Connected {
        harness,
        mut client,
        ..
    } = connect(model, &runs, false).unwrap();

    let told = hosting(&harness, move || {
        let hello = client.call("initialize", &json!({"protocolVersion": 1}))?;
        let started = client.call("session/new", &json!({"cwd": WORKSPACE, "mcpServers": []}))?;
        let session = started["result"]["sessionId"]
            .as_str()
            .ok_or("no id")?
            .to_owned();
        let id = client.prompt(&session, "poke it")?;
        let (answer, before) = client.answer_to(id)?;
        Ok::<_, Failed>((hello, session, answer, before))
    })
    .await
    .unwrap();
    let (hello, session, answer, before) = told.unwrap();

    // The agent says which version it speaks and what it can do.
    assert_eq!(hello["result"]["protocolVersion"], 1);
    assert_eq!(hello["result"]["agentCapabilities"]["loadSession"], true);
    assert_eq!(hello["result"]["agentInfo"]["name"], "corduroy");
    // The session is the harness's own, started through the front end.
    assert_eq!(session, "acp-1");
    let started = harness
        .events()
        .read(&Query::all().session(SessionId::new("acp-1")))
        .unwrap();
    assert_eq!(started[0].topic, "session/start");
    assert_eq!(started[0].payload, r#"{"via":"acp"}"#);
    // The tool call is told as asked for, running and done, and then the answer.
    let kinds: Vec<&str> = updates(&before).iter().map(|(kind, _)| *kind).collect();
    assert_eq!(
        kinds,
        [
            "tool_call",
            "tool_call_update",
            "tool_call_update",
            "agent_message_chunk"
        ]
    );
    let told = updates(&before);
    assert_eq!(told[0].1["toolCallId"], "c1");
    assert_eq!(told[0].1["status"], "pending");
    assert_eq!(told[0].1["title"], r#"poke {"at":1}"#);
    assert_eq!(told[1].1["status"], "in_progress");
    assert_eq!(told[2].1["status"], "completed");
    assert_eq!(told[2].1["content"][0]["content"]["text"], "poked");
    assert_eq!(written(&before, "agent_message_chunk"), "done");
    assert_eq!(answer["result"]["stopReason"], "end_turn");
    assert_eq!(answer["result"]["_meta"]["corduroy"]["status"], "finished");
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    // What the client said is the person's, given through the front end.
    let said = &harness.journal(&SessionId::new("acp-1")).unwrap().session();
    assert_eq!(said.conversation()[0].text_content(), "poke it");
}

/// What came of a prompt whose `poke` a gate asked about.
struct Asked {
    /// The question the client was put.
    question: Value,
    /// What the prompt was answered with.
    answer: Value,
    /// Everything the client was told on the way.
    told: Vec<Value>,
    /// How many times `poke` ran.
    runs: usize,
}

/// Prompt a session whose `poke` a gate asks about, and answer the question with `option`.
async fn asked(option: &'static str) -> Result<Asked, Failed> {
    let runs = Arc::new(AtomicUsize::new(0));
    let model = ScriptedProvider::new([call("c1", "poke", &json!({})), say("done")]);
    let Connected {
        harness,
        mut client,
        ..
    } = connect(model, &runs, true)?;
    let (question, answer, told) = hosting(&harness, move || {
        let session = client.begin()?;
        let id = client.prompt(&session, "poke it")?;
        let (question, mut before) =
            client.until(|message| at(message, "/method") == "session/request_permission")?;
        let chosen = json!({"outcome": {"outcome": "selected", "optionId": option}});
        let reply = json!({"jsonrpc": "2.0", "id": at(&question, "/id"), "result": chosen});
        client.send(&reply)?;
        let (answer, after) = client.answer_to(id)?;
        before.extend(after);
        Ok::<_, Failed>((question, answer, before))
    })
    .await??;
    Ok(Asked {
        question,
        answer,
        told,
        runs: runs.load(Ordering::SeqCst),
    })
}

#[tokio::test]
async fn a_gates_question_is_put_to_the_client_and_a_yes_lets_the_call_run() {
    let Asked {
        question,
        answer,
        told,
        runs,
    } = asked("allow").await.unwrap();

    let asked = &question["params"];
    assert_eq!(asked["sessionId"], "acp-1");
    assert_eq!(asked["toolCall"]["toolCallId"], "c1");
    assert_eq!(asked["toolCall"]["title"], "poke {}");
    assert_eq!(
        asked["toolCall"]["content"][0]["content"]["text"],
        "careful asks: poke changes things"
    );
    let offered: Vec<&str> = asked["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|option| option["kind"].as_str().unwrap())
        .collect();
    assert_eq!(offered, ["allow_once", "reject_once"]);
    assert_eq!(runs, 1);
    assert_eq!(answer["result"]["stopReason"], "end_turn");
    let last = updates(&told)
        .into_iter()
        .rfind(|(kind, _)| *kind == "tool_call_update");
    assert_eq!(last.unwrap().1["status"], "completed");
}

#[tokio::test]
async fn a_no_to_a_gates_question_refuses_the_call_and_the_run_goes_on() {
    let Asked {
        answer, told, runs, ..
    } = asked("reject").await.unwrap();

    assert_eq!(runs, 0);
    assert_eq!(answer["result"]["stopReason"], "end_turn");
    let last = updates(&told)
        .into_iter()
        .rfind(|(kind, _)| *kind == "tool_call_update");
    let refused = last.unwrap().1;
    assert_eq!(refused["status"], "failed");
    let why = refused["content"][0]["content"]["text"].as_str().unwrap();
    assert!(why.contains("declined this call"), "{why}");
}

#[tokio::test]
async fn what_the_model_writes_is_told_as_it_writes_and_not_again() {
    let runs = Arc::new(AtomicUsize::new(0));
    let model = ScriptedProvider::new([say("one two three four")]).piecewise(4);
    let Connected {
        harness,
        mut client,
        ..
    } = connect(model, &runs, false).unwrap();

    let told = hosting(&harness, move || {
        let session = client.begin()?;
        let id = client.prompt(&session, "count")?;
        client.answer_to(id)
    })
    .await
    .unwrap();
    let (answer, before) = told.unwrap();

    assert_eq!(answer["result"]["stopReason"], "end_turn");
    // Every piece once, in order, as parts of one message: what was told as it was
    // written is not told again when the answer is whole. How many pieces it came in is
    // the reader's pace against the model's, and nothing to count on.
    assert_eq!(
        written(&before, "agent_message_chunk"),
        "one two three four"
    );
    let chunks = updates(&before);
    assert!(chunks.iter().all(|(_, chunk)| chunk["messageId"] == "m0"));
}

#[tokio::test]
async fn a_cancel_stops_the_run_and_the_prompt_is_answered_as_cancelled() {
    let runs = Arc::new(AtomicUsize::new(0));
    let model = ScriptedProvider::new([]).hanging([Piece::Text("so far".to_owned())]);
    let Connected {
        harness,
        mut client,
        ..
    } = connect(model, &runs, false).unwrap();

    let told = hosting(&harness, move || {
        let session = client.begin()?;
        let id = client.prompt(&session, "go")?;
        // The model is writing: now the person has seen enough.
        let (wrote, _) = client.until(|message| message["method"] == "session/update")?;
        client.send(&json!({
            "jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session},
        }))?;
        let (answer, _) = client.answer_to(id)?;
        Ok::<_, Failed>((wrote, answer))
    })
    .await
    .unwrap();
    let (wrote, answer) = told.unwrap();

    assert_eq!(wrote["params"]["update"]["content"]["text"], "so far");
    assert_eq!(answer["result"]["stopReason"], "cancelled");
    let stop = harness
        .events()
        .read(&Query::all().session(SessionId::new("acp-1")))
        .unwrap()
        .into_iter()
        .find(|event| event.topic == "run/stop")
        .unwrap();
    assert_eq!(stop.payload, r#"{"via":"acp"}"#);
}

#[tokio::test]
async fn a_session_the_log_holds_is_taken_up_and_what_was_said_in_it_told() {
    let runs = Arc::new(AtomicUsize::new(0));
    let model = ScriptedProvider::new([
        call("c1", "poke", &json!({})),
        say("poked it"),
        say("and again"),
    ]);
    let Connected {
        harness,
        mut client,
        ..
    } = connect(model, &runs, false).unwrap();
    // A run of an earlier day, at the terminal.
    harness.run("poke it").await.unwrap();

    let told = hosting(&harness, move || {
        client.call("initialize", &json!({"protocolVersion": 1}))?;
        let listed = client.call("session/list", &json!({}))?;
        let load = json!({"sessionId": MAIN, "cwd": WORKSPACE, "mcpServers": []});
        let id = client.ask("session/load", &load)?;
        let (loaded, replayed) = client.answer_to(id)?;
        let id = client.prompt(MAIN, "once more")?;
        let (answer, after) = client.answer_to(id)?;
        Ok::<_, Failed>((listed, loaded, replayed, answer, after))
    })
    .await
    .unwrap();
    let (listed, loaded, replayed, answer, after) = told.unwrap();

    let sessions = listed["result"]["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["sessionId"], MAIN);
    assert_eq!(loaded["result"], json!({}));
    // What was said, by whom, in order: the person, the call and its result, the answer.
    let kinds: Vec<&str> = updates(&replayed).iter().map(|(kind, _)| *kind).collect();
    assert_eq!(
        kinds,
        [
            "user_message_chunk",
            "tool_call",
            "tool_call_update",
            "tool_call_update",
            "agent_message_chunk"
        ]
    );
    assert_eq!(written(&replayed, "user_message_chunk"), "poke it");
    assert_eq!(written(&replayed, "agent_message_chunk"), "poked it");
    // And the conversation goes on from there.
    assert_eq!(answer["result"]["stopReason"], "end_turn");
    assert_eq!(written(&after, "agent_message_chunk"), "and again");
}

#[tokio::test]
async fn what_the_agent_cannot_do_is_refused_with_a_code_and_why() {
    let runs = Arc::new(AtomicUsize::new(0));
    let Connected {
        harness,
        mut client,
        ..
    } = connect(ScriptedProvider::new([]), &runs, false).unwrap();
    let elsewhere = std::env::temp_dir();

    let told = hosting(&harness, move || {
        let away = json!({"cwd": elsewhere, "mcpServers": []});
        let refused = [
            client.call("session/new", &away)?,
            client.call("session/new", &json!({"mcpServers": []}))?,
            client.call(
                "session/load",
                &json!({"sessionId": "nope", "cwd": WORKSPACE}),
            )?,
            client.call(
                "session/prompt",
                &json!({"sessionId": "main", "prompt": []}),
            )?,
            client.call("terminal/create", &json!({}))?,
        ];
        client.send(&json!("not a message"))?;
        let (stray, _) = client.until(|message| message["id"].is_null())?;
        let servers = json!([{"name": "files", "command": "/bin/files", "args": [], "env": []}]);
        let with = client.call(
            "session/new",
            &json!({"cwd": WORKSPACE, "mcpServers": servers}),
        )?;
        Ok::<_, Failed>((refused, stray, with))
    })
    .await
    .unwrap();
    let (refused, stray, with) = told.unwrap();

    let codes: Vec<i64> = refused
        .iter()
        .map(|answer| answer["error"]["code"].as_i64().unwrap_or(0))
        .collect();
    assert_eq!(codes, [-32602, -32602, -32002, -32002, -32601]);
    // A session works where the agent does, and the refusal says where that is.
    let here = Path::new(WORKSPACE).canonicalize().unwrap();
    assert_eq!(
        refused[0]["error"]["data"]["corduroy"]["workspace"],
        here.display().to_string()
    );
    let why = refused[0]["error"]["message"].as_str().unwrap();
    assert!(why.contains("--workspace"), "{why}");
    assert_eq!(stray["error"]["code"], -32600);
    // Servers a client hands a session are not connected, and the session says so.
    assert_eq!(with["result"]["sessionId"], "acp-1");
    let note = with["result"]["_meta"]["corduroy"]["mcpServers"]
        .as_str()
        .unwrap();
    assert!(note.starts_with("not connected: files"), "{note}");
    let log = harness.events();
    let noted = log.read(&Query::all().topics("plugin/log")).unwrap();
    assert!(
        noted
            .iter()
            .any(|event| event.payload.contains("not connected: files"))
    );
}

#[tokio::test]
async fn a_client_that_leaves_stops_the_run_it_waited_for_and_the_host_can_tell() {
    let runs = Arc::new(AtomicUsize::new(0));
    let model = ScriptedProvider::new([]).hanging([Piece::Text("so far".to_owned())]);
    let Connected {
        harness,
        front,
        mut client,
    } = connect(model, &runs, false).unwrap();
    assert!(!front.closed());

    hosting(&harness, move || {
        let session = client.begin()?;
        client.prompt(&session, "go")?;
        client.until(|message| message["method"] == "session/update")?;
        // The client goes, its prompt unanswered.
        drop(client);
        Ok::<_, Failed>(())
    })
    .await
    .unwrap()
    .unwrap();

    // The front end says so, having read the end of its input.
    let waited = Instant::now();
    while !front.closed() && waited.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(front.closed());
    // The run it began was stopped, not left to write to nobody.
    let session = SessionId::new("acp-1");
    let ended = harness
        .events()
        .read(&Query::all().session(session.clone()))
        .unwrap()
        .into_iter()
        .rfind(|event| event.topic == "run/end")
        .unwrap();
    assert!(ended.payload.contains(r#""status":"stopped""#), "{ended}");
    assert!(!harness.journal(&session).unwrap().unfinished());
}

#[tokio::test]
async fn a_client_that_leaves_a_question_unanswered_leaves_the_run_waiting_for_it() {
    let runs = Arc::new(AtomicUsize::new(0));
    let model = ScriptedProvider::new([call("c1", "poke", &json!({})), say("done")]);
    let Connected {
        harness,
        front,
        mut client,
    } = connect(model, &runs, true).unwrap();

    hosting(&harness, move || {
        let session = client.begin()?;
        client.prompt(&session, "poke it")?;
        client.until(|message| at(message, "/method") == "session/request_permission")?;
        // The person closes the program with the question still open.
        drop(client);
        Ok::<_, Failed>(())
    })
    .await
    .unwrap()
    .unwrap();
    let waited = Instant::now();
    while !front.closed() && waited.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(front.closed());

    // The question waits in the log, for whoever takes the session up next: the run is
    // not stopped, and the call was not run.
    let journal = harness.journal(&SessionId::new("acp-1")).unwrap();
    assert_eq!(journal.waiting().len(), 1);
    assert!(journal.unfinished());
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    let stops = harness
        .events()
        .read(&Query::all().topics("run/stop"))
        .unwrap();
    assert_eq!(stops.len(), 0, "{stops:?}");
}
