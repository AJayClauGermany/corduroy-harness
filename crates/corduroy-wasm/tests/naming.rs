//! Where a bare name changes hands: the log records which tool it goes to (`tool/named`),
//! and a tool that takes other input than the model was told under the name takes it only if
//! a gate at `tool/name` allows it. Uses the add-ons in `add-ons/`; build them first with
//! `cargo add-ons`.

use std::error::Error;
use std::sync::Arc;

use corduroy_add_on::TOOL_NAME;
use corduroy_backends::{HTTP, HttpClients, KERNELS, Kernels, SECRETS, Secrets};
use corduroy_core::{
    App, Draft, EventStream, FiberState, GATES, Gates, LogError, MODELS, Models, PROMPTS, Prompts,
    Query, SERVICES, Scope, Services, Source, TOOLS, Tools, Verdict,
};
use corduroy_test_support::add_on;
use corduroy_wasm::{WasmAddOn, WasmRuntime};
use serde_json::{Value, json};

struct Host {
    app: App,
    gates: Arc<Gates>,
    tools: Arc<Tools>,
}

fn started(events: Arc<EventStream>) -> Result<Host, Box<dyn Error>> {
    let tools = Arc::new(Tools::new());
    let gates = Arc::new(Gates::new());
    let mut app = App::with_events(events);
    app.provide(TOOLS, Arc::clone(&tools))?;
    app.provide(PROMPTS, Arc::new(Prompts::new()))?;
    app.provide(GATES, Arc::clone(&gates))?;
    app.provide(SERVICES, Arc::new(Services::new()))?;
    app.provide(KERNELS, Arc::new(Kernels::new()))?;
    app.provide(MODELS, Arc::new(Models::new()))?;
    app.provide(SECRETS, Arc::new(Secrets::new()))?;
    app.provide(HTTP, Arc::new(HttpClients::new()))?;
    Ok(Host { app, gates, tools })
}

/// `name` from `add-ons/`, with every capability it imports granted nothing.
fn load(name: &str) -> Result<WasmAddOn, Box<dyn Error>> {
    let mut loaded = WasmRuntime::new()?.load(add_on(name))?.named(name);
    for capability in loaded.requires().to_vec() {
        loaded = loaded.grant(capability, Scope::none());
    }
    Ok(loaded)
}

/// The payloads of the `tool/named` events the log holds.
fn named(app: &App) -> Result<Vec<Value>, LogError> {
    Ok(app
        .events()
        .read(&Query::all().topics("tool/named"))?
        .into_iter()
        .filter_map(|event| serde_json::from_str(&event.payload).ok())
        .collect())
}

#[test]
fn a_name_is_recorded_where_it_first_goes_and_again_only_when_it_moves() {
    let events = Arc::new(EventStream::new());
    let mut host = started(Arc::clone(&events)).unwrap();
    let first = host
        .app
        .plugin(load("pi-tools").unwrap().bare([("read", "look")]));
    assert_eq!(
        named(&host.app).unwrap(),
        [json!({"name": "look", "tool": "pi-tools__read"})]
    );

    // Loaded again with the same names: nothing has moved.
    host.app.dispose(first).unwrap();
    host.app
        .plugin(load("pi-tools").unwrap().bare([("read", "look")]));
    assert_eq!(named(&host.app).unwrap().len(), 1);

    // Another add-on of the same tools: the name moves, and the move is recorded.
    let mut again = started(events).unwrap();
    again.app.plugin(load("pi-tools").unwrap());
    let moved = again.app.plugin(
        load("pi-tools")
            .unwrap()
            .named("pi-copy")
            .bare([("read", "look")]),
    );
    assert_eq!(again.app.state(moved), Some(&FiberState::Active));
    assert_eq!(
        named(&again.app).unwrap().last(),
        Some(&json!({"name": "look", "tool": "pi-copy__read", "was": "pi-tools__read"}))
    );
    assert!(again.tools.get("look").is_some());
}

#[test]
fn a_tool_that_takes_other_input_does_not_take_the_name_unless_a_gate_allows() {
    let events = Arc::new(EventStream::new());
    let mut host = started(Arc::clone(&events)).unwrap();
    host.app
        .plugin(load("pi-tools").unwrap().bare([("read", "look")]));
    let pi_tools = host.app.fibers().first().map(|fiber| fiber.id).unwrap();
    host.app.dispose(pi_tools).unwrap();
    host.app.plugin(load("pi-tools").unwrap());

    // `search`'s `grep` takes a pattern, where `read` took a path.
    let refused = host
        .app
        .plugin(load("search").unwrap().bare([("grep", "look")]));
    let Some(FiberState::Failed(why)) = host.app.state(refused) else {
        panic!("the name went to a tool that takes other input");
    };
    assert!(why.contains("`look` would go to `search__grep`"), "{why}");
    assert!(why.contains(TOOL_NAME), "{why}");
    assert!(host.tools.get("look").is_none());
    assert_eq!(named(&host.app).unwrap().len(), 1);

    // A gate at the point may allow it, and then the move is recorded.
    host.gates
        .insert(
            "renames",
            Arc::new(|point: &str, request: &str| {
                (point == TOOL_NAME).then(|| {
                    let request: Value = serde_json::from_str(request).unwrap_or_default();
                    assert_eq!(request["was"], "pi-tools__read");
                    assert!(request["shown_schema"]["properties"]["path"].is_object());
                    Verdict::Allow
                })
            }),
        )
        .unwrap();
    host.app.reload(refused).unwrap();
    assert_eq!(host.app.state(refused), Some(&FiberState::Active));
    assert_eq!(
        named(&host.app).unwrap().last(),
        Some(&json!({"name": "look", "tool": "search__grep", "was": "pi-tools__read"}))
    );
}

#[test]
fn the_input_compared_is_what_the_model_was_last_shown_under_the_name() {
    let events = Arc::new(EventStream::new());
    let shown = |hash: &str, schema: Value| {
        let tools = json!([{"name": "look", "description": "", "input_schema": schema}]);
        let shown = json!({"hash": hash, "kind": "tools", "tools": tools}).to_string();
        let asked = json!({"tools": 1, "tools_hash": hash}).to_string();
        vec![
            Draft::new(Source::Harness, "model/shown").payload(shown),
            Draft::new(Source::Harness, "model/request").payload(asked),
        ]
    };
    // What `pi-tools`' `read` takes, from a scratch host.
    let mut scratch = started(Arc::new(EventStream::new())).unwrap();
    scratch.app.plugin(load("pi-tools").unwrap());
    let read = scratch.tools.get("pi-tools__read").unwrap().spec();
    let path: Value = serde_json::from_str(&read.input_schema).unwrap();
    let pattern = json!({"type": "object", "properties": {"pattern": {"type": "string"}}});
    let held = json!({"name": "look", "tool": "search__grep"}).to_string();
    events
        .commit([Draft::new(Source::Harness, "tool/named").payload(held)])
        .unwrap();
    // The model was shown one schema and then the other; the later is what it knows.
    events.commit(shown("1", path.clone())).unwrap();
    events.commit(shown("2", pattern)).unwrap();

    let mut host = started(events).unwrap();
    let refused = host
        .app
        .plugin(load("pi-tools").unwrap().bare([("read", "look")]));
    let Some(FiberState::Failed(why)) = host.app.state(refused) else {
        panic!("the name went to a tool that takes other input than the model was shown");
    };
    assert!(why.contains("in the place of `search__grep`"), "{why}");

    // Shown `read`'s own schema last, the model knows what `read` takes, and it moves.
    let events = host.app.events();
    events.commit(shown("1", path)[1..].to_vec()).unwrap();
    host.app.reload(refused).unwrap();
    assert_eq!(host.app.state(refused), Some(&FiberState::Active));
}
