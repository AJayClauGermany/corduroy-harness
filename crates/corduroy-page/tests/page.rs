//! The page served: who is let in, what the page loads, and an answer given on it reaching
//! the run. A scripted model, a gate that asks, and a browser that is a socket; no network
//! beyond the loopback interface, no LLM.

use std::error::Error;
use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use corduroy_harness::core::{
    EventStream, GATES, Gate, Gates, LogError, Message, Plugin, Query, SessionId, TOOL_CALL, TOOLS,
    ToolSpec, Tools, Verdict, plugin_fn, tool_fn,
};
use corduroy_harness::provider::Piece;
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::{Harness, MAIN, Queueing, Status};
use corduroy_page::{Config, page};
use serde_json::{Value, json};

/// `poke`, which changes things and counts the times it ran, behind a gate that asks.
fn asked_about(runs: &Arc<AtomicUsize>) -> impl Plugin + 'static {
    let runs = Arc::clone(runs);
    plugin_fn("asked-about", &[TOOLS, GATES], move |ctx| {
        let runs = Arc::clone(&runs);
        let spec = ToolSpec::new("poke", "", r#"{"type":"object"}"#);
        let tool = tool_fn(spec, move |_| {
            runs.fetch_add(1, Ordering::SeqCst);
            Ok("poked".to_owned())
        });
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "poke", Arc::new(tool))?;
        let gate: Arc<dyn Gate> = Arc::new(|point: &str, _: &str| {
            (point == TOOL_CALL).then(|| Verdict::Ask("poke changes things".into()))
        });
        ctx.injected::<Gates>(GATES)?
            .register(ctx, "careful", gate)?;
        Ok(())
    })
}

/// A page being served, and the harness it is the page of.
struct Open {
    harness: Harness,
    /// `127.0.0.1:<port>`.
    host: String,
    /// The token its address holds.
    token: String,
    /// How many times `poke` ran.
    runs: Arc<AtomicUsize>,
}

/// A harness whose model gives `replies`, with the page loaded and opened.
fn open(replies: impl IntoIterator<Item = Message>) -> Result<Open, Box<dyn Error>> {
    open_on(ScriptedProvider::new(replies), Config::new())
}

/// As [`open`], with the page serving what it reads as JSON as well.
fn open_json(replies: impl IntoIterator<Item = Message>) -> Result<Open, Box<dyn Error>> {
    open_on(ScriptedProvider::new(replies), Config::new().json(true))
}

/// A harness whose model is `model`, with the page set up as `config`, loaded and opened.
fn open_on(model: ScriptedProvider, config: Config) -> Result<Open, Box<dyn Error>> {
    let runs = Arc::new(AtomicUsize::new(0));
    let model = Arc::new(model);
    let harness = Harness::resume(model, Arc::new(EventStream::new()))?;
    harness.plugin(corduroy_backends::Backends::new());
    harness.plugin(asked_about(&runs));
    harness.plugin(page("page", config));
    let front = harness
        .fronts()
        .get("page")
        .ok_or("no front was registered")?;
    let line = front.open()?;
    // `… http://127.0.0.1:<port>/<token>/ …`
    let address = line
        .split_whitespace()
        .find_map(|word| word.strip_prefix("http://"))
        .ok_or("the line holds no address")?;
    let mut parts = address.split('/');
    let (host, token) = (parts.next(), parts.next());
    Ok(Open {
        harness,
        host: host.ok_or("no host")?.to_owned(),
        token: token.ok_or("no token")?.to_owned(),
        runs,
    })
}

/// What came back: the status, the head as it was sent, and the body.
struct Got {
    status: u16,
    head: String,
    body: String,
}

impl Open {
    /// Send `request`, as written, and read the answer.
    fn send(&self, request: &str) -> Result<Got, Box<dyn Error>> {
        let mut stream = TcpStream::connect(&self.host)?;
        stream.write_all(request.as_bytes())?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        let (head, body) = answer.split_once("\r\n\r\n").ok_or("no head")?;
        let status = head.split(' ').nth(1).ok_or("no status")?.parse()?;
        Ok(Got {
            status,
            head: head.to_owned(),
            body: body.to_owned(),
        })
    }

    /// Fetch `path` as a browser at the page's address would.
    fn get(&self, path: &str) -> Result<Got, Box<dyn Error>> {
        self.send(&format!(
            "GET {path} HTTP/1.1\r\nHost: {}\r\n\r\n",
            self.host
        ))
    }

    /// Fetch `file` of the page.
    fn file(&self, file: &str) -> Result<Got, Box<dyn Error>> {
        self.get(&format!("/{}/{file}", self.token))
    }

    /// Post `body` as an answer, saying it comes from the page at `origin`.
    fn answer(&self, origin: Option<&str>, body: &Value) -> Result<Got, Box<dyn Error>> {
        self.post("answer", origin, body)
    }

    /// Post `body` to `what` of the page, saying it comes from the page at `origin`.
    fn post(&self, what: &str, origin: Option<&str>, body: &Value) -> Result<Got, Box<dyn Error>> {
        let body = body.to_string();
        let origin = origin.map_or_else(String::new, |origin| format!("Origin: {origin}\r\n"));
        self.send(&format!(
            "POST /{}/{what} HTTP/1.1\r\nHost: {}\r\n{origin}Content-Type: application/json\r\n\
             Content-Length: {}\r\n\r\n{body}",
            self.token,
            self.host,
            body.len()
        ))
    }

    /// The page's own origin.
    fn origin(&self) -> String {
        format!("http://{}", self.host)
    }

    fn recorded(&self, topic: &str) -> Result<Vec<Value>, LogError> {
        Ok(self
            .harness
            .events()
            .read(&Query::all().topics(topic))?
            .iter()
            .filter_map(|event| serde_json::from_str(&event.payload).ok())
            .collect())
    }
}

/// `GET /<token>/<file>` of the page at `host`, as a program that is not a browser sends
/// it, and the body as JSON. For a thread of its own, so its errors are words.
fn fetch_json(host: &str, token: &str, file: &str) -> Result<Value, String> {
    let mut stream = TcpStream::connect(host).map_err(|error| error.to_string())?;
    let request = format!("GET /{token}/{file} HTTP/1.1\r\nHost: {host}\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .map_err(|error| error.to_string())?;
    let mut answer = String::new();
    stream
        .read_to_string(&mut answer)
        .map_err(|error| error.to_string())?;
    let (_, body) = answer.split_once("\r\n\r\n").ok_or("no head")?;
    serde_json::from_str(body).map_err(|error| format!("{error}: {body}"))
}

/// `live.json` of the page at `host`, read until the model of `session` has written `text`,
/// for at most a few seconds.
fn written(host: &str, token: &str, session: &str, text: &str) -> Result<Value, String> {
    for _ in 0..200 {
        let live = fetch_json(host, token, "live.json")?;
        if live.pointer(&format!("/sessions/{session}/text")) == Some(&json!(text)) {
            return Ok(live);
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    Err(format!("`{text}` never showed"))
}

/// The JSON a script of the page hands to `function`.
fn handed(script: &str, function: &str) -> Result<Value, Box<dyn Error>> {
    let json = script
        .trim()
        .strip_prefix(function)
        .and_then(|rest| rest.strip_prefix('('))
        .and_then(|rest| rest.strip_suffix(");"))
        .ok_or("not that script")?;
    Ok(serde_json::from_str(&format!("[{json}]"))?)
}

#[test]
fn the_page_is_served_to_whoever_has_its_address_and_to_nobody_else() {
    let open = open([]).unwrap();
    assert_eq!(open.token.len(), 32);

    let page = open.file("").unwrap();
    assert_eq!(page.status, 200);
    assert!(
        page.body.contains("<title>corduroy</title>"),
        "{}",
        page.body
    );
    // It may send an answer back, and reach nothing else.
    assert!(page.head.contains("connect-src 'self'"), "{}", page.head);
    assert!(page.body.contains("connect-src 'self'") && !page.body.contains("file:"));
    assert!(
        page.head.contains("Cache-Control: no-store"),
        "{}",
        page.head
    );
    for (file, kind) in [("app.js", "text/javascript"), ("style.css", "text/css")] {
        let got = open.file(file).unwrap();
        assert_eq!(got.status, 200, "{file}");
        assert!(got.head.contains(kind), "{}", got.head);
    }

    // Without the token, or with one that is nearly it, nothing says which was wrong.
    // All of the token but its last character, which is another one.
    let other = if open.token.ends_with('0') { '1' } else { '0' };
    let start: String = open.token.chars().take(31).collect();
    let nearly = format!("/{start}{other}/");
    for path in ["/", "/index.html", "/app.js", nearly.as_str(), "/../"] {
        let got = open.get(path).unwrap();
        assert_eq!(got.status, 403, "{path}");
        assert!(!got.body.contains(&open.token));
    }
    // A name that merely points here is not this machine's own address.
    let elsewhere = format!(
        "GET /{}/ HTTP/1.1\r\nHost: evil.example\r\n\r\n",
        open.token
    );
    assert_eq!(open.send(&elsewhere).unwrap().status, 403);
    let unnamed = format!("GET /{}/ HTTP/1.1\r\n\r\n", open.token);
    assert_eq!(open.send(&unnamed).unwrap().status, 403);

    let door = open.get(&format!("/{}", open.token)).unwrap();
    assert_eq!(door.status, 301);
    assert!(door.head.contains(&format!("Location: /{}/", open.token)));
    assert_eq!(open.file("secrets.txt").unwrap().status, 404);
    assert_eq!(open.file("answer").unwrap().status, 405);
    assert_eq!(open.send("nonsense\r\n\r\n").unwrap().status, 400);
}

#[test]
fn opening_twice_says_the_same_and_unloading_stops_the_page() {
    let open = open([]).unwrap();
    let front = open.harness.fronts().get("page").unwrap();
    let again = front.open().unwrap();
    assert!(again.contains(&format!("http://{}/{}/", open.host, open.token)));
    assert_eq!(open.file("").unwrap().status, 200);

    let loaded = open
        .harness
        .app()
        .fibers()
        .into_iter()
        .find(|fiber| fiber.name == "page")
        .unwrap();
    open.harness.app().dispose(loaded.id).unwrap();

    assert!(open.harness.fronts().get("page").is_none());
    // Nothing listens there any more, or what does is not the page.
    assert!(open.file("").map_or(true, |got| got.status != 200));
}

#[tokio::test]
async fn the_events_are_served_as_the_scripts_the_page_loads() {
    let open = open([say("hello")]).unwrap();
    open.harness.run("say hello").await.unwrap();

    let index = &handed(&open.file("index.js?t=1").unwrap().body, "corduroyIndex").unwrap()[0];
    let stream = open.harness.events().read(&Query::all()).unwrap();
    assert_eq!(index["format"], json!(1));
    assert_eq!(index["chunks"], json!(1));
    assert_eq!(index["events"], json!(stream.len()));
    assert_eq!(index["last"], json!(stream.last().unwrap().id.get()));

    let chunk = handed(
        &open.file("events-000000.js").unwrap().body,
        "corduroyChunk",
    )
    .unwrap();
    assert_eq!(chunk[0], json!(0));
    let events = chunk[1].as_array().unwrap();
    let ids: Vec<u64> = events
        .iter()
        .filter_map(|event| event["id"].as_u64())
        .collect();
    assert_eq!(
        ids,
        stream
            .iter()
            .map(|event| event.id.get())
            .collect::<Vec<_>>()
    );
    let prompt = events
        .iter()
        .find(|event| event["topic"] == "message" && event["source"] == "user")
        .unwrap();
    assert_eq!(prompt["payload"]["parts"][0]["text"], json!("say hello"));
    assert_eq!(prompt["session"], json!(MAIN));
    // A chunk past the end is empty, not an error.
    let past = handed(
        &open.file("events-000007.js").unwrap().body,
        "corduroyChunk",
    )
    .unwrap();
    assert_eq!(past[1], json!([]));
}

#[tokio::test]
async fn an_answer_given_on_the_page_is_recorded_and_the_host_takes_the_run_on() {
    let open = open([call("c1", "poke", &json!({})), say("poked")]).unwrap();
    let main = SessionId::new(MAIN);
    let waiting = open.harness.run("poke it").await.unwrap();
    assert!(matches!(waiting.status, Status::Waiting { .. }));
    let allow = json!({"session": MAIN, "call": "c1", "allow": true});

    // Only the page itself may answer: the browser says where a request comes from.
    for origin in [
        None,
        Some("http://evil.example"),
        Some("http://127.0.0.1:1"),
    ] {
        assert_eq!(
            open.answer(origin, &allow).unwrap().status,
            403,
            "{origin:?}"
        );
    }
    let origin = open.origin();
    let vague = open.answer(Some(&origin), &json!({"call": "c1"})).unwrap();
    assert_eq!(vague.status, 400);
    let nowhere = json!({"session": "nowhere", "call": "c1", "allow": true});
    assert_eq!(open.answer(Some(&origin), &nowhere).unwrap().status, 404);
    assert_eq!(open.recorded("gate/answer").unwrap(), Vec::<Value>::new());

    let answered = open.answer(Some(&origin), &allow).unwrap();

    assert_eq!(
        (answered.status, answered.body.as_str()),
        (200, r#"{"ok":true}"#)
    );
    // Recorded as the person's, through the page, and nothing run by the page.
    let recorded = &open.recorded("gate/answer").unwrap()[0];
    assert_eq!(recorded["allow"], json!(true));
    assert_eq!(recorded["via"], json!("page"));
    assert_eq!(open.runs.load(Ordering::SeqCst), 0);
    // Answered once: the same again finds nothing waiting.
    let again = open.answer(Some(&origin), &allow).unwrap();
    assert_eq!(again.status, 409);
    assert!(again.body.contains("answered already"), "{}", again.body);

    let outcome = open.harness.take_on(&main).await.unwrap();
    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "poked".into()
        }
    );
    assert_eq!(open.runs.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_message_typed_on_the_page_begins_a_run_once_the_host_takes_them() {
    let open = open([say("hello")]).unwrap();
    let (main, origin) = (SessionId::new(MAIN), open.origin());
    let hello = json!({"session": MAIN, "text": "say hello"});
    let post = |what: &str, origin: Option<&str>, body: &Value| open.post(what, origin, body);

    // A host that runs one prompt and leaves: the page says so, and takes no message.
    let index = &handed(&open.file("index.js").unwrap().body, "corduroyIndex").unwrap()[0];
    assert_eq!(index["heard"], json!(false));
    let unheard = post("say", Some(&origin), &hello).unwrap();
    assert_eq!(unheard.status, 409);
    assert!(unheard.body.contains("nobody is here"), "{}", unheard.body);
    open.harness.takes_messages(true);
    let index = &handed(&open.file("index.js").unwrap().body, "corduroyIndex").unwrap()[0];
    assert_eq!(index["heard"], json!(true));
    // A prototype: the page is told whether a message for a working session is kept, so
    // that it knows whether to take one while the agent works.
    assert_eq!(index["queue"], Value::Null);
    open.harness.queues_messages(Queueing::NextRequest);
    let index = &handed(&open.file("index.js").unwrap().body, "corduroyIndex").unwrap()[0];
    assert_eq!(index["queue"], json!("steer"));
    open.harness.queues_messages(Queueing::Refused);
    assert_eq!(post("say", None, &hello).unwrap().status, 403);
    assert_eq!(
        post("say", Some(&origin), &json!({"text": "hi"}))
            .unwrap()
            .status,
        400
    );

    assert_eq!(post("say", Some(&origin), &hello).unwrap().status, 200);

    let said = &open.recorded("message").unwrap()[0];
    assert_eq!(said["parts"][0]["text"], json!("say hello"));
    assert_eq!(said["via"], json!("page"));
    // The run it began is the host's to take on; until it ends, the session is busy.
    assert_eq!(post("say", Some(&origin), &hello).unwrap().status, 409);
    let outcome = open.harness.take_on(&main).await.unwrap();
    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "hello".into()
        }
    );
}

#[tokio::test]
async fn a_stop_asked_on_the_page_ends_a_run_that_waits() {
    let open = open([call("c1", "poke", &json!({})), say("never said")]).unwrap();
    let (main, origin) = (SessionId::new(MAIN), open.origin());
    let stop = json!({"session": MAIN});
    // Nothing to stop yet.
    assert_eq!(open.post("stop", Some(&origin), &stop).unwrap().status, 409);
    open.harness.run("poke it").await.unwrap();
    assert_eq!(open.post("stop", None, &stop).unwrap().status, 403);

    assert_eq!(open.post("stop", Some(&origin), &stop).unwrap().status, 200);

    assert_eq!(open.recorded("run/stop").unwrap()[0]["via"], json!("page"));
    assert_eq!(
        open.recorded("run/end").unwrap()[0]["status"],
        json!("stopped")
    );
    assert_eq!(open.runs.load(Ordering::SeqCst), 0);
    let outcome = open.harness.take_on(&main).await.unwrap();
    assert_eq!(outcome.status, Status::Stopped);
    let nowhere = json!({"session": "nowhere"});
    assert_eq!(
        open.post("stop", Some(&origin), &nowhere).unwrap().status,
        404
    );
}

#[tokio::test]
async fn a_refusal_on_the_page_carries_its_reason_to_the_model() {
    let open = open([
        call("c1", "poke", &json!({})),
        say("left alone"),
        call("c2", "poke", &json!({})),
        say("left alone again"),
    ])
    .unwrap();
    let (main, origin) = (SessionId::new(MAIN), open.origin());

    open.harness.run("poke it").await.unwrap();
    let refuse = json!({"session": MAIN, "call": "c1", "allow": false, "reason": " not now "});
    assert_eq!(open.answer(Some(&origin), &refuse).unwrap().status, 200);
    open.harness.take_on(&main).await.unwrap();
    open.harness.run("poke it again").await.unwrap();
    let silent = json!({"session": MAIN, "call": "c2", "allow": false});
    assert_eq!(open.answer(Some(&origin), &silent).unwrap().status, 200);
    open.harness.take_on(&main).await.unwrap();

    let recorded = open.recorded("gate/answer").unwrap();
    assert_eq!(recorded[0]["reason"], json!("not now"));
    assert_eq!(recorded[1]["reason"], json!("the user declined"));
    assert_eq!(open.runs.load(Ordering::SeqCst), 0);
    let results = open.recorded("tool/result").unwrap();
    assert!(results[0]["output"].as_str().unwrap().contains("not now"));
}

#[tokio::test]
async fn a_front_end_that_is_not_a_browser_reads_the_log_as_json() {
    let open = open_json([say("hello")]).unwrap();
    open.harness.run("say hello").await.unwrap();
    let json = |file: &str| -> Value {
        let got = open.file(file).unwrap();
        assert_eq!(got.status, 200, "{file}: {}", got.body);
        assert!(
            got.head.contains("Content-Type: application/json"),
            "{}",
            got.head
        );
        serde_json::from_str(&got.body).unwrap()
    };

    // The index, as the script has it.
    let stream = open.harness.events().read(&Query::all()).unwrap();
    let index = json("index.json");
    assert_eq!(index["last"], json!(stream.last().unwrap().id.get()));
    assert_eq!(index["heard"], json!(false));

    // The log in pages, each beginning where the last one reached.
    let mut ids = Vec::new();
    let mut after = 0;
    loop {
        let page = json(&format!("events.json?after={after}&limit=2"));
        let events = page["events"].as_array().unwrap();
        assert!(events.len() <= 2);
        ids.extend(events.iter().filter_map(|event| event["id"].as_u64()));
        after = page["reached"].as_u64().unwrap();
        if page["more"] == json!(false) {
            break;
        }
    }
    let expected: Vec<u64> = stream.iter().map(|event| event.id.get()).collect();
    assert_eq!(ids, expected);
    let all = json("events.json");
    assert_eq!(all["events"].as_array().unwrap().len(), stream.len());
    assert_eq!(all["more"], json!(false));
}

#[tokio::test]
async fn what_the_agent_has_is_served_as_its_registries_hold_it() {
    let open = open_json([say("hello")]).unwrap();
    open.harness.run("say hello").await.unwrap();
    let json = |file: &str| -> Value {
        let got = open.file(file).unwrap();
        assert_eq!(got.status, 200, "{file}: {}", got.body);
        serde_json::from_str(&got.body).unwrap()
    };

    let agent = json("agent.json");
    let poke = agent["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "poke")
        .unwrap();
    assert_eq!(poke["input_schema"], json!({"type": "object"}));
    assert_eq!(poke["read_only"], json!(false));
    assert_eq!(agent["gates"], json!(["careful"]));
    assert!(
        agent["points"]
            .as_array()
            .unwrap()
            .iter()
            .any(|point| point["name"] == "tool/call" && point["description"].is_string()),
        "{agent}"
    );
    assert_eq!(agent["fronts"], json!(["page"]));
    assert!(agent["models"].as_array().unwrap().len() == 1, "{agent}");

    // Nothing is being written, and nobody is asked.
    assert_eq!(json("live.json"), json!({"sessions": {}}));
    assert_eq!(json("asks.json"), json!({"asks": []}));
    // Read only: none of these takes a post.
    for file in [
        "index.json",
        "events.json",
        "agent.json",
        "asks.json",
        "live.json",
    ] {
        let posted = open.post(file, Some(&open.origin()), &json!({})).unwrap();
        assert_eq!(posted.status, 405, "{file}");
    }
}

#[tokio::test]
async fn a_question_is_served_as_json_and_answered_by_a_program_that_names_the_page() {
    let open = open_json([call("c1", "poke", &json!({"hard": true})), say("poked")]).unwrap();
    let main = SessionId::new(MAIN);
    let waiting = open.harness.run("poke it").await.unwrap();
    assert!(matches!(waiting.status, Status::Waiting { .. }));

    let asks: Value = serde_json::from_str(&open.file("asks.json").unwrap().body).unwrap();
    assert_eq!(
        asks,
        json!({"asks": [{
            "session": MAIN, "call": "c1", "tool": "poke", "input": {"hard": true},
            "reason": "poke changes things", "gate": "careful",
        }]})
    );
    // A program that is not a browser says it is the page, as a browser at the page would:
    // the check keeps other pages out, not other programs, which the token does.
    let ask = &asks["asks"][0];
    let allow = json!({"session": ask["session"], "call": ask["call"], "allow": true});
    let answered = open.answer(Some(&open.origin()), &allow).unwrap();
    assert_eq!(answered.status, 200, "{}", answered.body);
    let asks: Value = serde_json::from_str(&open.file("asks.json").unwrap().body).unwrap();
    assert_eq!(asks, json!({"asks": []}));

    let outcome = open.harness.take_on(&main).await.unwrap();
    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "poked".into()
        }
    );
}

#[tokio::test]
async fn what_the_model_is_writing_is_served_while_it_writes_and_a_stop_ends_it() {
    let model = ScriptedProvider::new([]).hanging([
        Piece::Thinking("let me see. ".to_owned()),
        Piece::Text("The answer is ".to_owned()),
    ]);
    let open = open_on(model, Config::new().json(true)).unwrap();
    let (host, token, origin) = (open.host.clone(), open.token.clone(), open.origin());

    // What a front end on a thread of its own does: read until the text shows, then stop.
    let watching =
        tokio::task::spawn_blocking(move || written(&host, &token, MAIN, "The answer is "));
    let run = open.harness.run("what is it?");
    let stop = async {
        let live = watching.await.unwrap().unwrap();
        let stopped = open
            .post("stop", Some(&origin), &json!({"session": MAIN}))
            .unwrap();
        (live, stopped.status)
    };
    let (outcome, (live, stopped)) = tokio::join!(run, stop);

    assert_eq!(stopped, 200);
    assert_eq!(outcome.unwrap().status, Status::Stopped);
    let writing = &live["sessions"][MAIN];
    assert_eq!(writing["thinking"], json!("let me see. "));
    assert_eq!(writing["missed"], json!(false));
    // It names the request it answers, so a page can tell it from an answer before.
    let request = open
        .harness
        .events()
        .read(&Query::all().topics("model/request"))
        .unwrap()
        .last()
        .map(|event| event.id.get());
    assert_eq!(writing["request"].as_u64(), request);
    // A preview: nothing of it was recorded but what a stop keeps of every request.
    assert_eq!(open.recorded("model/partial").unwrap().len(), 1);
}

#[tokio::test]
async fn without_json_the_page_reads_what_it_shows_as_scripts_and_nothing_else_is_served() {
    let open = open([say("hello")]).unwrap();
    open.harness.run("say hello").await.unwrap();

    // What the agent has, and what is being written, as the page loads them.
    let agent = handed(&open.file("agent.js").unwrap().body, "corduroyAgent").unwrap();
    assert_eq!(agent[0]["gates"], json!(["careful"]));
    let live = handed(&open.file("live.js").unwrap().body, "corduroyLive").unwrap();
    assert_eq!(live[0], json!({"sessions": {}}));
    // The same as JSON, for another front end, is a prototype that is off.
    for file in [
        "index.json",
        "events.json",
        "agent.json",
        "asks.json",
        "live.json",
    ] {
        assert_eq!(open.file(file).unwrap().status, 404, "{file}");
        let posted = open.post(file, Some(&open.origin()), &json!({})).unwrap();
        assert_eq!(posted.status, 404, "{file}");
    }
}
