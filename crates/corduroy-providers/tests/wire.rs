//! What a built provider puts on the wire, and how long it waits, against a server on
//! loopback that speaks just enough of `OpenAI`'s chat completions. No network and no model.

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use corduroy_backends::{Secret, Secrets};
use corduroy_harness::core::{
    EventStream, Message, ModelInfo, ModelRequest, Query, SessionId, ToolCall, ToolResult,
};
use corduroy_harness::{
    Checkpoints, Harness, MAIN, Piece, ProviderErrorKind, Seen, Status, provider,
};
use corduroy_providers::{BY_CLIENT, ProviderSpec, build, build_with};
use serde_json::{Value, json};

/// A request as it came over the wire.
struct Request {
    /// Its `x-session` header, where it has one.
    session: Option<String>,
    /// Its JSON body.
    body: Value,
}

/// The request on `stream`.
fn request_of(stream: &TcpStream) -> io::Result<Request> {
    let mut reader = BufReader::new(stream);
    let (mut length, mut session) = (0, None);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').unwrap_or_default();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().unwrap_or(0),
            "x-session" => session = Some(value.trim().to_owned()),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok(Request {
        session,
        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
    })
}

/// The JSON body of the request on `stream`.
fn body_of(stream: &TcpStream) -> io::Result<Value> {
    Ok(request_of(stream)?.body)
}

/// A spec for the endpoint at `port`, asked without streaming unless `streaming`.
fn spec(port: u16, streaming: bool) -> ProviderSpec {
    ProviderSpec {
        base_url: Some(format!("http://127.0.0.1:{port}/v1/chat/completions")),
        streaming: Some(streaming),
        ..ProviderSpec::new("openai-compatible")
    }
}

/// An endpoint that refuses each request, and hands on those that carry a conversation. Its port, and the requests as
/// they come.
fn refusing() -> io::Result<(u16, Receiver<Request>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let (seen, requests) = mpsc::channel();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let Ok(request) = request_of(&stream) else {
                continue;
            };
            // Ollama is first asked what the model can do, which is no part of a session.
            if request.body.get("messages").is_some() {
                let _told = seen.send(request);
            }
            let _sent = stream.write_all(
                b"HTTP/1.1 401 Unauthorized\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}",
            );
        }
    });
    Ok((port, requests))
}

/// A request says the session it is made for in the header the entry names, and in none
/// where the entry names none, whichever protocol it speaks.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_says_its_session_only_in_the_header_the_entry_names() {
    let (port, requests) = refusing().unwrap();
    let wait = Duration::from_secs(5);
    for kind in ["openai-compatible", "anthropic-compatible", "ollama"] {
        for header in [Some("x-session"), None] {
            let entry = ProviderSpec {
                base_url: Some(format!("http://127.0.0.1:{port}")),
                session_header: header.map(str::to_owned),
                ..ProviderSpec::new(kind)
            };
            let built = build("local", &entry).unwrap();
            let harness = Harness::new(built).unwrap().with_model("local");
            let session = harness
                .start_session("20261227-035512-7f3a9c", None)
                .unwrap();
            let _refused = harness.run_in(&session, "hi").await.unwrap();
            assert_eq!(
                requests.recv_timeout(wait).unwrap().session.as_deref(),
                header.map(|_| "20261227-035512-7f3a9c"),
                "{kind}"
            );
        }
    }

    // Asked for no session, or for one of an old log whose name no header can carry: left out.
    let entry = ProviderSpec {
        session_header: Some("x-session".to_owned()),
        ..spec(port, false)
    };
    let model = build("local", &entry).unwrap();
    for request in [asking(), asking().in_session("Mein Gespräch".into())] {
        let _refused = model.complete(&request).await;
        assert_eq!(requests.recv_timeout(wait).unwrap().session, None);
    }
}

/// An endpoint that answers each request with one short message, and hands on each
/// request's body. Its port, and the bodies as they come.
fn answering() -> io::Result<(u16, Receiver<Value>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let (seen, bodies) = mpsc::channel();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let Ok(body) = body_of(&stream) else { continue };
            if seen.send(body).is_err() {
                return;
            }
            let answer = json!({
                "id": "1", "object": "chat.completion", "created": 0, "model": "local",
                "choices": [{
                    "index": 0, "finish_reason": "stop",
                    "message": {"role": "assistant", "content": "hello"},
                }],
                "usage": {"prompt_tokens": 3, "completion_tokens": 1, "total_tokens": 4},
            })
            .to_string();
            let _sent = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\
                 connection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    Ok((port, bodies))
}

/// An endpoint whose answer never ends: a piece of a stream every 50 ms for as long as
/// anyone is reading. Its port, and a word when a connection it was writing to has closed.
fn streaming_forever() -> io::Result<(u16, Receiver<()>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let (closed, hung_up) = mpsc::channel();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let closed = closed.clone();
            thread::spawn(move || {
                let _ended = sing(&mut stream);
                let _told = closed.send(());
            });
        }
    });
    Ok((port, hung_up))
}

/// Read the request on `stream` and answer it with a stream that goes on until nobody is
/// reading: the error that ends it.
fn sing(stream: &mut TcpStream) -> io::Error {
    let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
    if let Err(error) = body_of(stream).and_then(|_| stream.write_all(head.as_bytes())) {
        return error;
    }
    let piece = json!({
        "id": "1", "object": "chat.completion.chunk", "created": 0, "model": "local",
        "choices": [{"index": 0, "delta": {"role": "assistant", "content": "la "}}],
    });
    let line = format!("data: {piece}\n\n");
    loop {
        if let Err(error) = stream
            .write_all(line.as_bytes())
            .and_then(|()| stream.flush())
        {
            return error;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// An endpoint that refuses its first `refused` requests as coming too fast, to be tried
/// again at once, and answers the rest. Its port, and how many requests it has had.
fn refusing_first(refused: usize) -> io::Result<(u16, Arc<AtomicUsize>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&asked);
    thread::spawn(move || {
        for (count, mut stream) in listener.incoming().flatten().enumerate() {
            if body_of(&stream).is_err() {
                continue;
            }
            counted.fetch_add(1, Ordering::SeqCst);
            let (status, answer) = if count < refused {
                (
                    "429 Too Many Requests\r\nretry-after: 0",
                    json!({"error": {"message": "slow down", "type": "rate_limit_error"}}),
                )
            } else {
                (
                    "200 OK",
                    json!({
                        "id": "1", "object": "chat.completion", "created": 0, "model": "local",
                        "choices": [{
                            "index": 0, "finish_reason": "stop",
                            "message": {"role": "assistant", "content": "hello"},
                        }],
                        "usage": {"prompt_tokens": 3, "completion_tokens": 1, "total_tokens": 4},
                    }),
                )
            };
            let answer = answer.to_string();
            let _sent = write!(
                stream,
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\
                 connection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    Ok((port, asked))
}

fn asking() -> ModelRequest {
    ModelRequest::new("local", "be brief", vec![Message::user().text("hi")])
}

/// What a person says once a step's calls are answered reaches the model after the results,
/// as the last thing it reads: before them, it parts the call from its result, and the model
/// goes on as if nobody had spoken.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_said_after_a_tool_result_is_sent_after_it() {
    let (port, bodies) = answering().unwrap();
    let conversation = vec![
        Message::user().text("read a"),
        Message::assistant()
            .call(ToolCall::new("c1", "read", r#"{"path":"a"}"#))
            .call(ToolCall::new("c2", "read", r#"{"path":"b"}"#)),
        Message::user()
            .result(ToolResult::new("c1", true, "one"))
            .result(ToolResult::new("c2", true, "two"))
            .text("not that, stop"),
    ];
    let model = build("local", &spec(port, false)).unwrap();
    model
        .complete(&ModelRequest::new("local", "be brief", conversation))
        .await
        .unwrap();

    let body = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    let sent = body["messages"].as_array().unwrap();
    let roles: Vec<&str> = sent
        .iter()
        .filter_map(|said| said["role"].as_str())
        .collect();
    assert_eq!(
        roles,
        ["system", "user", "assistant", "tool", "tool", "user"]
    );
    assert_eq!(sent[3]["tool_call_id"], "c1");
    assert_eq!(sent[4]["tool_call_id"], "c2");
    assert!(sent[5]["content"].to_string().contains("not that, stop"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_model_nobody_describes_is_still_sent_a_limit() {
    let (port, bodies) = answering().unwrap();
    let wait = Duration::from_secs(5);

    // Unknown to the catalog and to the host: 4096.
    let plain = build("local", &spec(port, false)).unwrap();
    plain.complete(&asking()).await.unwrap();
    assert_eq!(bodies.recv_timeout(wait).unwrap()["max_tokens"], 4096);

    // A quarter of the context the host states.
    let mut info = ModelInfo::unknown();
    info.context_tokens = Some(32_768);
    let stated = ProviderSpec {
        models: BTreeMap::from([("local".to_owned(), info)]),
        ..spec(port, false)
    };
    let stated = build("local", &stated).unwrap();
    stated.complete(&asking()).await.unwrap();
    assert_eq!(bodies.recv_timeout(wait).unwrap()["max_tokens"], 8192);

    // What the entry sets is what is sent.
    let set = ProviderSpec {
        max_tokens: Some(500),
        ..spec(port, false)
    };
    let set = build("local", &set).unwrap();
    set.complete(&asking()).await.unwrap();
    assert_eq!(bodies.recv_timeout(wait).unwrap()["max_tokens"], 500);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_that_never_ends_is_ended_at_the_timeout() {
    let (port, hung_up) = streaming_forever().unwrap();
    let endless = ProviderSpec {
        timeout_seconds: Some(1),
        ..spec(port, true)
    };
    let built = build("local", &endless).unwrap();

    // The provider says which sort of failure it was.
    let began = Instant::now();
    let error = built.complete(&asking()).await.unwrap_err();
    let took = began.elapsed();
    assert_eq!(error.kind(), ProviderErrorKind::Timeout, "{error}");
    assert!(error.to_string().contains("timeout_seconds"), "{error}");
    assert!(
        took >= Duration::from_secs(1) && took < Duration::from_secs(5),
        "one attempt, ended at its bound: took {took:?}"
    );
    // Dropping the attempt closed its connection.
    hung_up.recv_timeout(Duration::from_secs(5)).unwrap();

    // And a run that asked ends as failed, with the kind recorded beside the reason.
    let events = Arc::new(EventStream::new());
    let harness = Harness::open(Arc::clone(&events))
        .unwrap()
        .with_model("local");
    harness.plugin(provider("default", built));
    let outcome = harness.run("sing").await.unwrap();
    assert!(
        matches!(outcome.status, Status::Failed { .. }),
        "{:?}",
        outcome.status
    );
    let ends = events.read(&Query::all().topics("run/end")).unwrap();
    let end: Value = serde_json::from_str(&ends.last().unwrap().payload).unwrap();
    assert_eq!(end["status"], "failed");
    assert_eq!(end["kind"], "timeout");
    // What the model had written by then is kept, once, and is no part of the conversation.
    let partials = events.read(&Query::all().topics("model/partial")).unwrap();
    assert_eq!(partials.len(), 1);
    let partial: Value = serde_json::from_str(&partials[0].payload).unwrap();
    assert_eq!(partial["why"], "failed");
    assert_eq!(partial["kind"], "timeout");
    assert!(
        partial["text"].as_str().unwrap().starts_with("la la "),
        "{partial}"
    );
    assert_eq!(partial["estimated"], true);
    let session = harness.journal(&SessionId::new(MAIN)).unwrap().session();
    let said = session.conversation();
    assert!(
        said.iter()
            .all(|message| !message.text_content().contains("la ")),
        "{said:?}"
    );
}

/// An endpoint that answers each request as a stream of `words`, one piece each, then the
/// usage and the end. Its port.
fn streaming(words: &'static [&'static str]) -> io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            if body_of(&stream).is_err() {
                continue;
            }
            let mut pieces: Vec<String> = words
                .iter()
                .map(|word| {
                    json!({
                        "id": "1", "object": "chat.completion.chunk", "created": 0,
                        "model": "local",
                        "choices": [{
                            "index": 0, "delta": {"role": "assistant", "content": word},
                        }],
                    })
                    .to_string()
                })
                .collect();
            let last = json!({
                "id": "1", "object": "chat.completion.chunk", "created": 0, "model": "local",
                "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": 3, "completion_tokens": 4, "total_tokens": 7},
            });
            pieces.extend([last.to_string(), "[DONE]".to_owned()]);
            let head =
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
            let _sent = stream.write_all(head.as_bytes()).and_then(|()| {
                pieces
                    .iter()
                    .try_for_each(|piece| write!(stream, "data: {piece}\n\n"))
            });
        }
    });
    Ok(port)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_streamed_answer_is_told_piece_by_piece_and_returned_whole() {
    let port = streaming(&["one ", "two ", "three"]).unwrap();
    let built = build("local", &spec(port, true)).unwrap();
    let events = Arc::new(EventStream::new());
    let harness = Harness::open(Arc::clone(&events))
        .unwrap()
        .with_model("local")
        .with_checkpoints(Checkpoints::Every(Duration::ZERO));
    harness.plugin(provider("default", built));
    let watch = harness.watch(None);

    let outcome = harness.run("count").await.unwrap();

    assert!(
        matches!(&outcome.status, Status::Finished { answer } if answer == "one two three"),
        "{:?}",
        outcome.status
    );
    // Whoever watched was shown the text in order: joined on the way, so all of it.
    let shown: String = watch
        .take()
        .into_iter()
        .filter_map(|shown| match shown.seen {
            Seen::Piece(Piece::Text(text)) => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(shown, "one two three");
    // With a checkpoint for every piece, the checkpoints hold the answer between them.
    let checkpoints = events.read(&Query::all().topics("model/progress")).unwrap();
    let kept: String = checkpoints
        .iter()
        .map(|event| serde_json::from_str::<Value>(&event.payload).unwrap())
        .filter_map(|payload| payload["text"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(kept, "one two three");
    assert_eq!(
        events.read(&Query::all().topics("model/partial")).unwrap(),
        []
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_made_again_is_recorded_with_who_retried() {
    // oi-kit's own client makes a refused request again, three times at most. Each time is
    // heard and told, as the client's.
    let (port, asked) = refusing_first(3).unwrap();
    let built = build("local", &spec(port, false)).unwrap();
    let events = Arc::new(EventStream::new());
    let harness = Harness::open(Arc::clone(&events))
        .unwrap()
        .with_model("local");
    harness.plugin(provider("default", built));

    let outcome = harness.run("hi").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "hello".to_owned()
        }
    );
    assert_eq!(asked.load(Ordering::SeqCst), 4);
    let retries: Vec<Value> = events
        .read(&Query::all().topics("model/retry"))
        .unwrap()
        .iter()
        .map(|event| serde_json::from_str(&event.payload).unwrap())
        .collect();
    assert_eq!(retries.len(), 3, "{retries:?}");
    for (retry, attempt) in retries.iter().zip(1..) {
        assert_eq!(retry["attempt"], attempt, "{retry}");
        assert_eq!(retry["kind"], "rate-limit");
        assert_eq!(retry["by"], BY_CLIENT);
        assert_eq!(retry["provider"], "default");
        assert_eq!(retry["model"], "local");
        // The wait the endpoint asked for, read from what the client said of the refusal.
        assert_eq!(retry["delay_ms"], 0, "{retry}");
        assert!(retry["reason"].is_string(), "{retry}");
    }
    // Between the request and its answer, in the session that asked.
    let stored = events.read(&Query::all()).unwrap();
    let topics: Vec<&str> = stored
        .iter()
        .map(|event| event.topic.as_str())
        .filter(|topic| topic.starts_with("model/") || *topic == "usage")
        .collect();
    assert_eq!(
        topics,
        [
            "model/request",
            "model/retry",
            "model/retry",
            "model/retry",
            "usage"
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_is_made_again_by_one_layer_only() {
    // An endpoint that never stops refusing is asked four times: once, and the three
    // retries of the one policy. What the client gave up on is not tried again above it.
    let (port, asked) = refusing_first(usize::MAX).unwrap();
    let built = build("local", &spec(port, false)).unwrap();
    let events = Arc::new(EventStream::new());
    let harness = Harness::open(Arc::clone(&events))
        .unwrap()
        .with_model("local");
    harness.plugin(provider("default", built));

    let outcome = harness.run("hi").await.unwrap();

    assert!(
        matches!(outcome.status, Status::Failed { .. }),
        "{:?}",
        outcome.status
    );
    assert_eq!(asked.load(Ordering::SeqCst), 4);
    assert_eq!(
        events
            .read(&Query::all().topics("model/retry"))
            .unwrap()
            .len(),
        3
    );
    let ends = events.read(&Query::all().topics("run/end")).unwrap();
    let end: Value = serde_json::from_str(&ends[0].payload).unwrap();
    assert_eq!(end["kind"], "rate-limit", "{end}");
}

/// What `spec` says when it is asked with the secret `key`, which says nothing of where it
/// goes.
async fn refused_with_a_key(spec: ProviderSpec) -> Result<String, Box<dyn std::error::Error>> {
    let secrets = Arc::new(Secrets::new());
    let key: Arc<dyn Secret> = Arc::new(|| Ok("s3cret".to_owned()));
    secrets.insert("key", key)?;
    let spec = ProviderSpec {
        secret: Some("key".to_owned()),
        ..spec
    };
    let provider = build_with("local", &spec, &secrets)?;
    let harness = Harness::new(provider)?;
    match harness.run("hello").await?.status {
        Status::Failed { reason } => Ok(reason),
        other => Err(format!("{other:?}").into()),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_secret_is_not_sent_in_the_clear_beyond_this_machine() {
    let reason = refused_with_a_key(ProviderSpec {
        // An address of a network that is nobody's: refused before anything is sent.
        base_url: Some("http://192.0.2.1:8080/v1/chat/completions".to_owned()),
        streaming: Some(false),
        ..ProviderSpec::new("openai-compatible")
    })
    .await
    .unwrap();

    assert!(reason.contains("goes over HTTPS alone"), "{reason}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_does_not_follow_a_redirect_to_another_address() {
    let elsewhere = TcpListener::bind("127.0.0.1:0").unwrap();
    elsewhere.set_nonblocking(true).unwrap();
    let to = elsewhere.local_addr().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (asked, requests) = mpsc::channel();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _read = body_of(&stream);
            let _sent = write!(
                stream,
                "HTTP/1.1 307 Temporary Redirect\r\nlocation: http://{to}/v1/messages\r\n\
                 content-length: 0\r\nconnection: close\r\n\r\n"
            );
            let _told = asked.send(());
        }
    });

    // Anthropic's `x-api-key` is a header a client does not know to take off by itself. A
    // redirect that is followed is followed at once, so the later tries are not waited for:
    let request = refused_with_a_key(ProviderSpec {
        base_url: Some(format!("http://127.0.0.1:{port}")),
        ..ProviderSpec::new("anthropic-compatible")
    });
    let asked_once = async {
        while requests.try_recv().is_err() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    };
    let asked = tokio::select! {
        _given_up = request => requests.try_recv().is_ok(),
        told = tokio::time::timeout(Duration::from_secs(10), asked_once) => told.is_ok(),
    };

    assert!(asked, "it was never asked");
    assert!(elsewhere.accept().is_err(), "the redirect was followed");
}
