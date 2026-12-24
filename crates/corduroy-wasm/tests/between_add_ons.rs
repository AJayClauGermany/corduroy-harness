//! Add-ons calling each other: tools through the gates, services, and the `state` store. Uses
//! the `testbed` add-on from `add-ons/`; build it first with `cargo add-ons`.

use std::error::Error;
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use corduroy_backends::{HTTP, HttpClients, KERNELS, Kernels, SECRETS, Secrets};
use corduroy_core::{
    App, CallError, Content, Draft, EventStream, FiberState, GATES, Gate, Gates, LogError, MODELS,
    Models, PROMPTS, Prompts, Query, SERVICES, Scope, Service, Services, SessionId, Source, TOOLS,
    Tool, ToolSpec, Tools, Verdict, tool_fn,
};
use corduroy_test_support::{add_on, scratch};
use corduroy_wasm::{Limits, WasmAddOn, WasmRuntime};
use serde_json::{Value, json};

struct Host {
    app: App,
    tools: Arc<Tools>,
    gates: Arc<Gates>,
    services: Arc<Services>,
}

/// An app providing every registry, with two native tools: `peek`, which only reads, and
/// `poke`, which does not. Each returns its own name.
fn host(events: EventStream) -> Result<Host, Box<dyn Error>> {
    let tools = Arc::new(Tools::new());
    let gates = Arc::new(Gates::new());
    let services = Arc::new(Services::new());
    for (name, read_only) in [("peek", true), ("poke", false)] {
        let spec = ToolSpec::new(name, "", r#"{"type":"object"}"#)
            .replay_safe(true)
            .read_only(read_only);
        tools.insert(name, Arc::new(tool_fn(spec, move |_| Ok(name.to_owned()))))?;
    }
    let mut app = App::with_events(Arc::new(events));
    app.provide(TOOLS, Arc::clone(&tools))?;
    app.provide(PROMPTS, Arc::new(Prompts::new()))?;
    app.provide(GATES, Arc::clone(&gates))?;
    app.provide(SERVICES, Arc::clone(&services))?;
    app.provide(KERNELS, Arc::new(Kernels::new()))?;
    app.provide(MODELS, Arc::new(Models::new()))?;
    app.provide(SECRETS, Arc::new(Secrets::new()))?;
    app.provide(HTTP, Arc::new(HttpClients::new()))?;
    Ok(Host {
        app,
        tools,
        gates,
        services,
    })
}

/// The testbed, as `name`, with `config` and the three capabilities between add-ons scoped as
/// given. Everything else it imports is linked with an empty scope.
fn testbed(
    dir: &Path,
    name: &str,
    config: &Value,
    [tools, state, service]: [Scope; 3],
) -> Result<WasmAddOn, Box<dyn Error>> {
    Ok(WasmRuntime::new()?
        .with_root(dir)
        .load(add_on("testbed"))?
        .named(name)
        .config(config.to_string())
        .grant("log", Scope::none())
        .grant("clock", Scope::none())
        .grant("random", Scope::none())
        .grant("tools", tools)
        .grant("state", state)
        .grant("service", service)
        .grant("events", Scope::none())
        .grant("add-ons", Scope::none())
        .grant("llm", Scope::none())
        .grant("secret", Scope::none())
        .grant("http", Scope::none())
        .grant("log-read", Scope::none())
        .grant("session", Scope::none()))
}

/// Call the tool `tool` with `input` and parse what it returns.
fn call(host: &Host, tool: &str, input: &Value) -> Result<Value, Box<dyn Error>> {
    Ok(serde_json::from_str(
        &host.tools.call(tool, &input.to_string())?.to_text(),
    )?)
}

fn payloads(app: &App, topic: &str) -> Result<Vec<Value>, LogError> {
    Ok(app
        .events()
        .read(&Query::all().topics(topic))?
        .iter()
        .filter_map(|event| serde_json::from_str(&event.payload).ok())
        .collect())
}

#[test]
fn an_add_on_calls_tools_within_its_scope_and_through_the_gates() {
    let dir = scratch("add-on-tools");
    let mut host = host(EventStream::new()).unwrap();
    // A gate that holds add-ons, but not the model, to tools that only read.
    let gate: Arc<dyn Gate> = Arc::new(|_: &str, request: &str| {
        let request: Value = serde_json::from_str(request).ok()?;
        let from_add_on = request["caller"].as_str()?.starts_with("plugin:");
        Some(if from_add_on && request["read-only"] == false {
            Verdict::Deny("add-ons may only read".into())
        } else {
            Verdict::Allow
        })
    });
    host.gates.insert("readers", gate).unwrap();
    let scoped = [
        Scope::none().allow("peek").allow("poke"),
        Scope::none(),
        Scope::none(),
    ];
    host.app
        .plugin(testbed(&dir, "testbed", &json!({}), scoped).unwrap());

    // Listing leaves out what the scope does not reach, the add-on's own tools included.
    let listed = call(&host, "testbed__tools", &json!({})).unwrap();
    assert_eq!(listed, json!(["peek", "poke"]));

    let peeked = call(&host, "testbed__relay", &json!({"tool": "peek"})).unwrap();
    let poked = call(&host, "testbed__relay", &json!({"tool": "poke"})).unwrap();
    let outside = call(&host, "testbed__relay", &json!({"tool": "testbed__count"})).unwrap();

    assert_eq!(peeked, json!({"ok": "peek"}));
    assert_eq!(
        poked["error"],
        r#"ToolError::Denied("denied by gate `readers`: add-ons may only read")"#
    );
    assert_eq!(
        outside["error"],
        r#"ToolError::Denied("capability `tools` does not cover `testbed__count`")"#
    );
    // Each call the add-on made is on the stream, with the add-on as its source and caller.
    let calls = host
        .app
        .events()
        .read(&Query::all().topics("tool/call"))
        .unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].source.to_string(), "plugin:testbed");
    let decisions = payloads(&host.app, "gate/decision").unwrap();
    assert_eq!(decisions[1]["verdict"], "deny");
    assert_eq!(decisions[1]["caller"], "plugin:testbed");
    let results = payloads(&host.app, "tool/result").unwrap();
    assert_eq!(results[0]["output"], "peek");
    assert_eq!(results[1]["ok"], false);
}

/// A tool an add-on calls while serving a run's tool call is asked of the gates with the
/// session the add-on serves, as the loop's own calls are, and runs as a call inside that
/// one: it cannot make the add-on's call wait.
#[test]
fn an_add_ons_call_names_its_session_to_the_gates_and_cannot_make_its_caller_wait() {
    let dir = scratch("add-on-nested-call");
    let mut host = host(EventStream::new()).unwrap();
    let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
    let heard = Arc::clone(&seen);
    let gate: Arc<dyn Gate> = Arc::new(move |_: &str, request: &str| {
        let request: Value = serde_json::from_str(request).ok()?;
        heard.lock().unwrap().push(request["session"].clone());
        Some(Verdict::Allow)
    });
    host.gates.insert("watching", gate).unwrap();
    let spec = ToolSpec::new("hold", "", r#"{"type":"object"}"#).read_only(true);
    let hold = tool_fn(spec, |_| {
        Ok(if corduroy_core::call::wait_for("hold/done") {
            "waits"
        } else {
            "answers now"
        })
    });
    host.tools.insert("hold", Arc::new(hold)).unwrap();
    let scoped = [Scope::none().allow("hold"), Scope::none(), Scope::none()];
    host.app
        .plugin(testbed(&dir, "testbed", &json!({}), scoped).unwrap());

    let session = SessionId::new("main/2");
    let (relayed, waits) = corduroy_core::call::within(session, "c9".into(), || {
        call(&host, "testbed__relay", &json!({"tool": "hold"}))
    });

    assert_eq!(relayed.unwrap(), json!({"ok": "answers now"}));
    assert_eq!(waits.len(), 0);
    assert_eq!(*seen.lock().unwrap(), [json!("main/2")]);
}

/// The eight bytes every PNG file starts with. Not text, and not valid UTF-8.
const PNG: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

#[test]
fn an_add_ons_tool_returns_an_image_as_a_content_block() {
    let dir = scratch("add-on-picture");
    let mut host = host(EventStream::new()).unwrap();
    let scoped = [Scope::none(), Scope::none(), Scope::none()];
    host.app
        .plugin(testbed(&dir, "testbed", &json!({}), scoped).unwrap());

    let picture = host.tools.call("testbed__picture", "{}").unwrap();
    // Bytes of every value, to show that an image crosses the boundary as it is.
    let every_byte: Vec<u8> = (0..=u8::MAX).collect();
    let chosen = host
        .tools
        .call(
            "testbed__picture",
            &json!({"bytes": every_byte}).to_string(),
        )
        .unwrap();
    let text = host.tools.call("testbed__count", "{}").unwrap();

    assert_eq!(
        picture.content(),
        [
            Content::text("a picture of 8 bytes"),
            Content::image("image/png", PNG),
        ]
    );
    assert_eq!(
        picture.to_text(),
        "a picture of 8 bytes\n[image: image/png, 8 bytes]"
    );
    assert_eq!(
        chosen.content(),
        [
            Content::text("a picture of 256 bytes"),
            Content::image("image/png", every_byte),
        ]
    );
    // A tool that returns text returns one block of it.
    assert_eq!(text.content(), [Content::text("1")]);
    // Bad input to a tool that returns blocks is still that tool's error.
    assert!(matches!(
        host.tools.call("testbed__picture", "not json"),
        Err(corduroy_core::ToolError::InvalidInput(_))
    ));
}

#[test]
fn an_add_on_that_calls_a_tool_receives_its_content_blocks() {
    let dir = scratch("add-on-content");
    let mut host = host(EventStream::new()).unwrap();
    let spec = ToolSpec::new("snap", "", r#"{"type":"object"}"#).read_only(true);
    let snap = tool_fn(spec, |_| {
        Ok(vec![
            Content::text("the view"),
            Content::image("image/png", PNG),
        ])
    });
    host.tools.insert("snap", Arc::new(snap)).unwrap();
    let scoped = [
        Scope::none().allow("snap").allow("peek"),
        Scope::none(),
        Scope::none(),
    ];
    host.app
        .plugin(testbed(&dir, "testbed", &json!({}), scoped).unwrap());

    let snapped = call(&host, "testbed__relay", &json!({"tool": "snap"})).unwrap();
    let peeked = call(&host, "testbed__relay", &json!({"tool": "peek"})).unwrap();

    // The testbed says what `tools.call` gave it, block by block: the image's bytes arrived.
    assert_eq!(
        snapped,
        json!({
            "ok": "the view\n[image: image/png, 8 bytes]",
            "blocks": [["text", "the view"], ["image", "image/png", PNG]],
        })
    );
    assert_eq!(peeked, json!({"ok": "peek"}));
    // The add-on host recorded each result in the one shape every call's has: the image block
    // by block, the text as it always was, and the size of the text as a model reads it.
    assert_eq!(
        payloads(&host.app, "tool/result").unwrap(),
        [
            json!({
                "id": "plugin:testbed:1",
                "tool": "snap",
                "ok": true,
                "output": "the view\n[image: image/png, 8 bytes]",
                "bytes": 8,
                "tokens": 3,
                "content": [
                    {"type": "text", "text": "the view"},
                    {"type": "image", "mime_type": "image/png", "data": "iVBORw0KGgo="},
                ],
            }),
            json!({
                "id": "plugin:testbed:2", "tool": "peek", "ok": true, "output": "peek",
                "bytes": 4, "tokens": 2,
            }),
        ]
    );
}

#[test]
fn a_gate_that_asks_cannot_hold_an_add_ons_call() {
    let dir = scratch("add-on-tools-ask");
    let mut host = host(EventStream::new()).unwrap();
    let ask: Arc<dyn Gate> = Arc::new(|_: &str, _: &str| Some(Verdict::Ask("sure?".into())));
    host.gates.insert("asker", ask).unwrap();
    let scoped = [Scope::any(), Scope::none(), Scope::none()];
    host.app
        .plugin(testbed(&dir, "testbed", &json!({}), scoped).unwrap());

    let asked = call(&host, "testbed__relay", &json!({"tool": "peek"})).unwrap();

    assert_eq!(
        asked["error"],
        "ToolError::Denied(\"gate `asker` asked for a person's approval, which an add-on's call cannot \
         wait for: sure?\")"
    );
}

#[test]
fn an_add_on_that_gates_tool_calls_may_not_make_them() {
    let dir = scratch("gate-and-tools");
    let mut host = host(EventStream::new()).unwrap();
    let scoped = [Scope::any(), Scope::none(), Scope::none()];

    let id = host
        .app
        .plugin(testbed(&dir, "testbed", &json!({"gates": ["tool/call"]}), scoped).unwrap());

    let Some(FiberState::Failed(reason)) = host.app.state(id) else {
        panic!("a gate that imports `tools` must not start");
    };
    assert_eq!(
        reason,
        "add-on `testbed` gates `tool/call` and imports `tools`: an add-on may decide such \
         calls or make them, not both"
    );
}

#[test]
fn a_gate_guards_a_point_only_once_something_declares_it() {
    let dir = scratch("declared-point");
    let mut host = host(EventStream::new()).unwrap();
    let scoped = [Scope::none(), Scope::none(), Scope::none()];
    let config = json!({"gates": ["outbound/request"]});

    let id = host
        .app
        .plugin(testbed(&dir, "testbed", &config, scoped).unwrap());

    let Some(FiberState::Failed(reason)) = host.app.state(id) else {
        panic!("a gate for a point nobody asks at must not start");
    };
    assert_eq!(
        reason,
        "add-on `testbed` wants to gate `outbound/request`, which is not a declared decision \
         point; the points are: add-on/load, tool/call, tool/name"
    );

    // An extension that asks at a point of its own declares it; then the gate may guard it.
    host.gates
        .declare_point("outbound/request", "before a request leaves: {\"url\"}")
        .unwrap();
    host.app.reload(id).unwrap();

    assert_eq!(host.app.state(id), Some(&FiberState::Active));
    let decision = host.gates.decide("outbound/request", "{}").unwrap();
    assert_eq!(
        (decision.gate.as_str(), decision.verdict.kind()),
        ("testbed", "deny")
    );
}

#[test]
fn an_add_on_is_never_called_back_while_it_runs() {
    let dir = scratch("reentry");
    let mut host = host(EventStream::new()).unwrap();
    let scoped = [Scope::any(), Scope::none(), Scope::none().allow("testbed")];
    let config = json!({"provides": ["testbed"]});
    host.app
        .plugin(testbed(&dir, "testbed", &config, scoped).unwrap());

    // Its own tool, and its own service, while it is running the call that asks for them.
    let tool = call(&host, "testbed__relay", &json!({"tool": "testbed__count"})).unwrap();
    let service = call(
        &host,
        "testbed__relay",
        &json!({"service": "testbed", "method": "echo", "payload": "hi"}),
    )
    .unwrap();

    let refused = "add-on `testbed` is already running further up this call: an add-on is never \
                   called back while it runs";
    assert_eq!(tool["error"], format!("ToolError::Failed({refused:?})"));
    assert_eq!(service["error"], format!("CallError::Failed({refused:?})"));
    // Refusing is not a trap: the instance is the same one, its count where it was.
    assert_eq!(
        host.tools.call("testbed__count", "{}").unwrap().to_text(),
        "1"
    );
    assert_eq!(
        payloads(&host.app, "add-on/trapped").unwrap(),
        Vec::<Value>::new()
    );
}

/// Two testbeds: `alpha`, which may call `beta`, and `beta`, which may call `alpha` and
/// `native`. Each provides a service under its own name.
fn pair(host: &mut Host, dir: &Path) -> Result<(), Box<dyn Error>> {
    host.app.plugin(testbed(
        dir,
        "alpha",
        &json!({"provides": ["alpha"], "prefix": "a."}),
        [Scope::none(), Scope::none(), Scope::none().allow("beta")],
    )?);
    host.app.plugin(testbed(
        dir,
        "beta",
        &json!({"provides": ["beta"], "prefix": "b."}),
        [
            Scope::none(),
            Scope::none(),
            Scope::none().allow("alpha").allow("native"),
        ],
    )?);
    Ok(())
}

/// Have `beta` call `method` of `service` with `payload`, and say what came of it.
fn via(host: &Host, service: &str, method: &str, payload: &Value) -> Value {
    let input = json!({"service": service, "method": method, "payload": payload.to_string()});
    call(host, "beta__b.relay", &input).unwrap_or_else(|error| json!({"host": error.to_string()}))
}

#[test]
fn an_add_on_provides_a_loop_only_under_its_own_name() {
    let dir = scratch("loop-names");
    let mut host = host(EventStream::new()).unwrap();
    for (name, service) in [("own", "loop/own/red"), ("thief", "loop/own/green")] {
        let scopes = [Scope::none(), Scope::none(), Scope::none()];
        let config = json!({"provides": [service]});
        host.app
            .plugin(testbed(&dir, name, &config, scopes).unwrap());
    }
    assert!(host.services.get("loop/own/red").is_some());
    // What a loop says is recorded as the plugin it is named after, so not as another's.
    assert!(host.services.get("loop/own/green").is_none());
    assert!(host.tools.get("thief__count").is_none());
}

#[test]
fn a_cycle_of_service_calls_is_refused_where_it_closes() {
    let dir = scratch("service-cycle");
    let mut host = host(EventStream::new()).unwrap();
    pair(&mut host, &dir).unwrap();

    // Beta asks alpha to call beta back: beta is still running, so alpha is refused.
    let cycle = via(
        &host,
        "alpha",
        "relay",
        &json!({"service": "beta", "method": "echo", "payload": "back"}),
    );

    let inner: Value = serde_json::from_str(cycle["ok"].as_str().unwrap()).unwrap();
    assert!(
        inner["error"]
            .as_str()
            .unwrap()
            .contains("add-on `beta` is already running further up this call"),
        "{inner}"
    );
}

#[test]
fn services_cross_between_add_ons_with_the_callers_name() {
    let dir = scratch("services");
    let mut host = host(EventStream::new()).unwrap();
    let native: Arc<dyn Service> =
        Arc::new(|caller: &str, method: &str, payload: &str| match method {
            "shout" => Ok(format!("{caller} said {}", payload.to_uppercase())),
            _ => Err(CallError::Unknown(format!("method `{method}`"))),
        });
    host.services.insert("native", native).unwrap();
    pair(&mut host, &dir).unwrap();
    let via_beta =
        |service: &str, method: &str, payload: &Value| via(&host, service, method, payload);

    let echoed = via_beta("alpha", "echo", &json!("hello"));
    let shouted = via_beta("native", "shout", &json!("hello"));
    let unknown = via_beta("alpha", "dance", &json!(null));
    let outside = via_beta("gamma", "echo", &json!(null));

    let echoed: Value = serde_json::from_str(echoed["ok"].as_str().unwrap()).unwrap();
    assert_eq!(
        echoed,
        json!({"caller": "beta", "service": "alpha", "payload": "\"hello\""})
    );
    assert_eq!(shouted, json!({"ok": "beta said \"HELLO\""}));
    assert_eq!(unknown["error"], r#"CallError::Unknown("method `dance`")"#);
    assert_eq!(
        outside["error"],
        r#"CallError::Denied("capability `service` does not cover `gamma:echo`")"#
    );
    // A native caller reaches a WebAssembly service the same way.
    assert_eq!(
        host.services.call("harness", "alpha", "echo", "x").unwrap(),
        r#"{"caller":"harness","payload":"x","service":"alpha"}"#
    );
}

/// A host with the service `native`, which raises two `ping` events while it is called
/// (its payload with `1` and with `2` after it), and the testbed as `beta`, which may call
/// it, listens to `ping` and answers each with a `pong` of the same payload. `beta` is kept
/// at most `kept` events while it is in a call.
fn pinged(dir: &Path, kept: usize) -> Result<Host, Box<dyn Error>> {
    let mut host = host(EventStream::new())?;
    let events = Arc::clone(host.app.events());
    let native: Arc<dyn Service> = Arc::new(move |_: &str, _: &str, payload: &str| {
        for nth in 1..=2 {
            let ping = Draft::new(Source::Environment, "ping").payload(format!("{payload}{nth}"));
            events
                .emit(ping)
                .map_err(|error| CallError::Failed(error.to_string()))?;
        }
        Ok("pinged".to_owned())
    });
    host.services.insert("native", native)?;
    let limits = Limits {
        missed_events: kept,
        ..Limits::default()
    };
    let beta = WasmRuntime::new()?
        .with_limits(limits)
        .with_root(dir)
        .load(add_on("testbed"))?
        .named("beta")
        .config(json!({"prefix": "b.", "echo": {"on": "ping", "emit": "pong"}}).to_string())
        .grant("service", Scope::none().allow("native"))
        .grant("events", Scope::none().allow("pong"));
    let beta = [
        "log", "clock", "random", "tools", "state", "add-ons", "llm", "secret", "http", "log-read",
        "session",
    ]
    .into_iter()
    .fold(beta, |beta, capability| {
        beta.grant(capability, Scope::none())
    });
    host.app.plugin(beta);
    Ok(host)
}

/// Holds down the gap in D13 of `docs/open-questions.md`: what an add-on hears is not scoped.
/// The testbed here may read nothing with `log-read`, yet it subscribes to `message` and hears
/// a person's message in a session it has no part in; it echoes what it heard as `heard`,
/// which its `events` grant allows. When hearing is held to a grant, change this test and the
/// entry together.
#[test]
fn as_it_stands_an_add_on_hears_what_its_log_read_grant_does_not_reach() {
    let dir = scratch("hears-unscoped");
    let mut host = host(EventStream::new()).unwrap();
    let config = json!({"prefix": "l.", "echo": {"on": "message", "emit": "heard"}});
    let none = [Scope::none(), Scope::none(), Scope::none()];
    let listener = testbed(&dir, "listener", &config, none)
        .unwrap()
        .grant("events", Scope::none().allow("heard"));
    host.app.plugin(listener);

    let secret = r#"{"role":"user","content":"the launch code is 0000"}"#;
    host.app
        .events()
        .emit(
            Draft::new(Source::Harness, "message")
                .session(SessionId::new("someone-else"))
                .payload(secret),
        )
        .unwrap();

    let heard: Vec<String> = host
        .app
        .events()
        .read(&Query::all().topics("heard"))
        .unwrap()
        .iter()
        .map(|event| event.payload.clone())
        .collect();
    assert_eq!(heard, [secret]);
}

/// The testbed as `listener`, echoing each `message` it hears as `heard`, from a runtime that
/// holds hearing to the grant (a prototype: D13; X37), with `log-read` scoped as given.
fn granted_listener(dir: &Path, log_read: Scope) -> Result<WasmAddOn, Box<dyn Error>> {
    let config = json!({"prefix": "l.", "echo": {"on": "message", "emit": "heard"}});
    let listener = WasmRuntime::new()?
        .with_granted_hearing()
        .with_root(dir)
        .load(add_on("testbed"))?
        .named("listener")
        .config(config.to_string());
    let listener = [
        "log", "clock", "random", "tools", "state", "service", "add-ons", "llm", "secret", "http",
        "session",
    ]
    .into_iter()
    .fold(listener, |listener, capability| {
        listener.grant(capability, Scope::none())
    });
    Ok(listener
        .grant("events", Scope::none().allow("heard"))
        .grant("log-read", log_read))
}

/// A person's message in `session`, as the harness records it.
fn said_in(app: &App, session: &str, text: &str) -> Result<(), Box<dyn Error>> {
    let payload = json!({"role": "user", "content": text}).to_string();
    app.events().emit(
        Draft::new(Source::Harness, "message")
            .session(SessionId::new(session))
            .payload(payload),
    )?;
    Ok(())
}

#[test]
fn where_hearing_is_granted_an_add_on_that_may_read_nothing_is_refused_its_subscription() {
    let dir = scratch("hears-refused");
    let mut host = host(EventStream::new()).unwrap();

    let id = host
        .app
        .plugin(granted_listener(&dir, Scope::none()).unwrap());

    let Some(FiberState::Failed(reason)) = host.app.state(id) else {
        panic!("the listener started: {:?}", host.app.state(id));
    };
    assert!(reason.contains("`message`"), "{reason}");
    assert!(reason.contains("log-read"), "{reason}");
}

#[test]
fn where_hearing_is_granted_an_add_on_hears_only_the_sessions_its_grant_reaches() {
    let dir = scratch("hears-granted");
    let mut host = host(EventStream::new()).unwrap();
    let listener = granted_listener(&dir, Scope::none().allow("main:message")).unwrap();
    let id = host.app.plugin(listener);
    assert_eq!(host.app.state(id), Some(&FiberState::Active));

    said_in(&host.app, "main", "mine").unwrap();
    said_in(&host.app, "someone-else", "theirs").unwrap();

    let heard: Vec<String> = payloads(&host.app, "heard")
        .unwrap()
        .iter()
        .filter_map(|payload| payload["content"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(heard, ["mine"]);
}

#[test]
fn an_event_that_arrives_while_an_add_on_is_in_a_call_is_heard_when_the_call_returns() {
    let dir = scratch("missed-events");
    let host = pinged(&dir, 16).unwrap();

    // Beta calls `native`, which raises `ping` twice while beta is still in its call.
    let called = via(&host, "native", "poke", &json!(7));

    assert_eq!(called, json!({"ok": "pinged"}));
    // Beta heard both once its call had returned, in the order they were raised.
    assert_eq!(payloads(&host.app, "pong").unwrap(), [json!(71), json!(72)]);
    let stream = host.app.events();
    let raised: Vec<_> = stream.read(&Query::all().topics("ping")).unwrap();
    let answers: Vec<_> = stream.read(&Query::all().topics("pong")).unwrap();
    assert_eq!(
        answers.iter().map(|pong| pong.cause).collect::<Vec<_>>(),
        raised.iter().map(|ping| Some(ping.id)).collect::<Vec<_>>()
    );
    assert_eq!(
        payloads(&host.app, "add-on/missed").unwrap(),
        Vec::<Value>::new()
    );
    // An event that arrives while beta is free is heard at once, as before.
    stream
        .emit(Draft::new(Source::Environment, "ping").payload("3"))
        .unwrap();
    assert_eq!(payloads(&host.app, "pong").unwrap().last(), Some(&json!(3)));
}

#[test]
fn an_add_on_kept_more_events_than_the_limit_misses_the_oldest_and_the_log_says_so() {
    let dir = scratch("missed-events-full");
    let host = pinged(&dir, 1).unwrap();

    via(&host, "native", "poke", &json!(7));

    assert_eq!(payloads(&host.app, "pong").unwrap(), [json!(72)]);
    let stream = host.app.events();
    let first = stream.read(&Query::all().topics("ping")).unwrap()[0].id;
    assert_eq!(
        payloads(&host.app, "add-on/missed").unwrap(),
        [json!({"add-on": "beta", "event": first.get()})]
    );
}

#[test]
fn a_service_grant_can_name_one_method() {
    let dir = scratch("service-methods");
    let mut host = host(EventStream::new()).unwrap();
    let native: Arc<dyn Service> = Arc::new(|_: &str, method: &str, _: &str| Ok(method.to_owned()));
    host.services.insert("native", native).unwrap();
    // Beta may call one method of `native`, and every method of `alpha` but one.
    host.app.plugin(
        testbed(
            &dir,
            "alpha",
            &json!({"provides": ["alpha"], "prefix": "a."}),
            [Scope::none(), Scope::none(), Scope::none()],
        )
        .unwrap(),
    );
    host.app.plugin(
        testbed(
            &dir,
            "beta",
            &json!({"prefix": "b."}),
            [
                Scope::none(),
                Scope::none(),
                Scope::none()
                    .allow("native:start")
                    .allow("alpha")
                    .deny("alpha:relay"),
            ],
        )
        .unwrap(),
    );

    let start = via(&host, "native", "start", &json!(null));
    let signal = via(&host, "native", "signal", &json!(null));
    let echo = via(&host, "alpha", "echo", &json!("x"));
    let relay = via(&host, "alpha", "relay", &json!(null));

    assert_eq!(start, json!({"ok": "start"}));
    assert_eq!(
        signal["error"],
        r#"CallError::Denied("capability `service` does not cover `native:signal`")"#
    );
    assert!(echo["ok"].is_string(), "{echo}");
    assert_eq!(
        relay["error"],
        r#"CallError::Denied("capability `service` does not cover `alpha:relay`")"#
    );
    // The refusal is recorded with the method it was for.
    let refused: Vec<Value> = payloads(&host.app, "capability/denied")
        .unwrap()
        .into_iter()
        .map(|payload| payload["resource"].clone())
        .collect();
    assert_eq!(refused, [json!("native:signal"), json!("alpha:relay")]);
}

#[test]
fn state_is_kept_across_restarts_reloads_and_processes_but_not_from_a_trapped_call() {
    let dir = scratch("state");
    let mut host = host(EventStream::new()).unwrap();
    let scoped = || {
        [
            Scope::none(),
            Scope::none().allow("public/*"),
            Scope::none(),
        ]
    };
    let id = host
        .app
        .plugin(testbed(&dir, "testbed", &json!({}), scoped()).unwrap());
    let state = |host: &Host, input: Value| call(host, "testbed__state", &input).unwrap();

    assert_eq!(
        state(&host, json!({"op": "set", "key": "public/a", "value": "1"})),
        true
    );
    assert_eq!(
        state(&host, json!({"op": "set", "key": "secret", "value": "x"})),
        json!({"denied": "capability `state` does not cover `secret`"})
    );
    // A value over the cap is refused as a limit reached.
    let large = "x".repeat(65 << 10);
    let refused = state(
        &host,
        json!({"op": "set", "key": "public/large", "value": large}),
    );
    assert!(
        refused["limit"]
            .as_str()
            .is_some_and(|said| said.starts_with("keys are at most")),
        "{refused}"
    );
    // This write is made and then the call traps, so it is not kept.
    host.tools
        .call(
            "testbed__state",
            &json!({"op": "set", "key": "public/b", "value": "2", "trap": true}).to_string(),
        )
        .unwrap_err();
    // The next call restarts the add-on, which still has what its returned calls wrote.
    assert_eq!(state(&host, json!({"op": "get", "key": "public/a"})), "1");
    assert_eq!(state(&host, json!({"op": "keys"})), json!(["public/a"]));

    host.app.reload(id).unwrap();
    assert_eq!(state(&host, json!({"op": "get", "key": "public/a"})), "1");

    // A new process: the same events, a new app, a new add-on.
    let events = EventStream::load(host.app.events().read(&Query::all()).unwrap());
    let mut next = self::host(events).unwrap();
    next.app
        .plugin(testbed(&dir, "testbed", &json!({}), scoped()).unwrap());
    assert_eq!(state(&next, json!({"op": "get", "key": "public/a"})), "1");
    assert_eq!(
        state(&next, json!({"op": "remove", "key": "public/a"})),
        true
    );
    assert_eq!(state(&next, json!({"op": "keys"})), json!([]));
    assert_eq!(
        payloads(&next.app, "state/*").unwrap().last(),
        Some(&json!({"key": "public/a"}))
    );
}

/// A tool that keeps its caller busy, and the two ends that control it.
struct Hold {
    tool: Arc<dyn Tool>,
    /// Hears when the tool is called.
    entered: mpsc::Receiver<()>,
    /// Lets the tool return (it gives up by itself after ten seconds).
    release: mpsc::Sender<()>,
}

fn hold() -> Hold {
    let (entered, on_entered) = mpsc::channel();
    let (release, on_release) = mpsc::channel::<()>();
    let (entered, on_release) = (Mutex::new(entered), Mutex::new(on_release));
    let spec = ToolSpec::new("hold", "", r#"{"type":"object"}"#)
        .replay_safe(true)
        .read_only(true);
    let tool = tool_fn(spec, move |_| {
        if let Ok(entered) = entered.lock() {
            entered.send(()).unwrap_or_default();
        }
        if let Ok(on_release) = on_release.lock() {
            on_release
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_default();
        }
        Ok("held".to_owned())
    });
    Hold {
        tool: Arc::new(tool),
        entered: on_entered,
        release,
    }
}

/// The testbed as `alpha`, providing the service `alpha`, allowed to call `hold`, and making
/// calls from inside other add-ons wait at most 200 ms for it.
fn impatient_alpha() -> Result<WasmAddOn, Box<dyn Error>> {
    let limits = Limits {
        nested_wait: Duration::from_millis(200),
        ..Limits::default()
    };
    Ok(WasmRuntime::new()?
        .with_limits(limits)
        .load(add_on("testbed"))?
        .named("alpha")
        .config(json!({"provides": ["alpha"], "prefix": "a."}).to_string())
        .grant("log", Scope::none())
        .grant("clock", Scope::none())
        .grant("random", Scope::none())
        .grant("tools", Scope::none().allow("hold"))
        .grant("state", Scope::none())
        .grant("service", Scope::none())
        .grant("events", Scope::none())
        .grant("add-ons", Scope::none())
        .grant("llm", Scope::none())
        .grant("secret", Scope::none())
        .grant("http", Scope::none())
        .grant("log-read", Scope::none())
        .grant("session", Scope::none()))
}

#[test]
fn a_call_from_inside_an_add_on_waits_only_so_long_for_one_busy_elsewhere() {
    let dir = scratch("nested-wait");
    let mut host = host(EventStream::new()).unwrap();
    let hold = hold();
    host.tools.insert("hold", hold.tool).unwrap();
    host.app.plugin(impatient_alpha().unwrap());
    let beta = testbed(
        &dir,
        "beta",
        &json!({"prefix": "b."}),
        [Scope::none(), Scope::none(), Scope::none().allow("alpha")],
    );
    host.app.plugin(beta.unwrap());
    let tools = Arc::clone(&host.tools);

    // Alpha is busy on another thread, inside `hold`.
    let busy = thread::spawn(move || tools.call("alpha__a.relay", r#"{"tool":"hold"}"#));
    hold.entered.recv_timeout(Duration::from_secs(10)).unwrap();
    let started = Instant::now();
    let refused = via(&host, "alpha", "echo", &json!("hi"));
    let waited = started.elapsed();
    hold.release.send(()).unwrap();

    assert!(
        refused["error"]
            .as_str()
            .unwrap()
            .contains("add-on `alpha` stayed busy with another call for 200ms"),
        "{refused}"
    );
    assert!(waited >= Duration::from_millis(200), "{waited:?}");
    assert_eq!(busy.join().unwrap().unwrap().to_text(), r#"{"ok":"held"}"#);
    // Once alpha is free, the same call goes through.
    assert!(via(&host, "alpha", "echo", &json!("hi"))["ok"].is_string());
}
