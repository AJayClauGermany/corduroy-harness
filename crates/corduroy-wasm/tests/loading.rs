//! Loading add-ons safely: compiled code cached, the host's files protected, add-ons loading
//! add-ons with no more than they hold and only as the gates allow, and cascades cut off.
//! Uses the add-ons in `add-ons/`; build them first with `cargo add-ons`.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use corduroy_add_on::ADD_ON_LOAD;
use corduroy_add_on::scope_key;
use corduroy_backends::{HTTP, HttpClients, KERNELS, Kernels, SECRETS, Secrets};
use corduroy_core::{
    App, Asked, Asks, Decision, Draft, EventStream, FiberState, GATES, Gate, Gates, MODELS, Models,
    PROMPTS, Prompts, Query, SERVICES, Scope, Source, TOOLS, ToolError, Tools, Verdict,
};
use corduroy_shell::ShellKernel;
use corduroy_test_support::{add_on, scratch};
use corduroy_wasm::{Limits, WasmAddOn, WasmRuntime};
use serde_json::{Value, json};

struct Host {
    app: App,
    tools: Arc<Tools>,
    gates: Arc<Gates>,
}

fn host(dir: &Path) -> Result<Host, Box<dyn Error>> {
    let tools = Arc::new(Tools::new());
    let gates = Arc::new(Gates::new());
    let kernels = Arc::new(Kernels::new());
    kernels.insert(
        "shell",
        Arc::new(std::sync::Mutex::new(ShellKernel::new().in_dir(dir))),
    )?;
    let mut app = App::with_events(Arc::new(EventStream::new()));
    app.provide(TOOLS, Arc::clone(&tools))?;
    app.provide(PROMPTS, Arc::new(Prompts::new()))?;
    app.provide(GATES, Arc::clone(&gates))?;
    app.provide(SERVICES, Arc::new(corduroy_core::Services::new()))?;
    app.provide(KERNELS, kernels)?;
    app.provide(MODELS, Arc::new(Models::new()))?;
    app.provide(SECRETS, Arc::new(Secrets::new()))?;
    app.provide(HTTP, Arc::new(HttpClients::new()))?;
    Ok(Host { app, tools, gates })
}

/// The directory the built add-ons are in.
fn built() -> PathBuf {
    add_on("testbed")
        .parent()
        .map_or_else(PathBuf::new, Path::to_path_buf)
}

/// The testbed as `loader`, allowed to load add-ons named `child-*` from the build directory
/// and to pass on reading `work`. Every other capability it imports is linked empty.
fn loader(runtime: &WasmRuntime, work: &Path) -> Result<WasmAddOn, Box<dyn Error>> {
    let readable = Scope::subtree(&built().to_string_lossy())
        .allow(work.to_string_lossy().into_owned())
        .allow(format!("{}/**", work.to_string_lossy()));
    let mut testbed = runtime
        .load(add_on("testbed"))?
        .named("loader")
        .config(json!({"prefix": "l."}).to_string())
        .grant("add-ons", Scope::none().allow("child-*"))
        .grant("fs-read", readable);
    for capability in [
        "events", "log", "clock", "random", "tools", "state", "service", "llm", "secret", "http",
        "log-read", "session",
    ] {
        testbed = testbed.grant(capability, Scope::none());
    }
    Ok(testbed)
}

/// Have the loader load `path` as `name` with `grants`, and parse what it says.
fn load(host: &Host, path: &Path, name: &str, grants: &Value) -> Result<Value, Box<dyn Error>> {
    let input = json!({"path": path, "name": name, "grants": grants});
    Ok(serde_json::from_str(
        &host
            .tools
            .call("loader__l.load", &input.to_string())?
            .to_text(),
    )?)
}

/// `pi-tools` asks for these: every path to read, nothing to write, no kernel.
fn greedy() -> Value {
    json!([
        {"capability": "fs-read", "allow": ["*"], "deny": []},
        {"capability": "fs-write", "allow": [], "deny": []},
        {"capability": "kernel", "allow": [], "deny": []},
    ])
}

#[test]
fn a_component_is_compiled_once_per_runtime() {
    let runtime = WasmRuntime::new().unwrap();

    let shared = runtime.clone();
    let first = runtime.load(add_on("approval")).unwrap();
    let again = shared.load(add_on("approval")).unwrap();
    assert_eq!(runtime.components(), 1);
    runtime.load(add_on("testbed")).unwrap();

    // Clones share what was compiled.
    assert_eq!(shared.components(), 2);
    assert_eq!(first.hash(), again.hash());
    assert_eq!(first.hash().len(), 64);
}

#[test]
fn compiled_code_is_kept_on_disk_where_no_add_on_reaches() {
    let dir = scratch("disk-cache").join("cache");
    let runtime = WasmRuntime::cached(&dir).unwrap();

    runtime.load(add_on("approval")).unwrap();

    // The cache is written as the component is compiled; give a slow disk a moment.
    let deadline = Instant::now() + Duration::from_secs(5);
    while files(&dir) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(files(&dir) > 0);
    assert!(runtime.protected().contains(&dir.canonicalize().unwrap()));
    let host = std::env::current_exe().unwrap().canonicalize().unwrap();
    assert!(runtime.protected().contains(&host));
}

/// How many files are below `dir`.
fn files(dir: &Path) -> usize {
    fs::read_dir(dir).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .map(|entry| {
                let path = entry.path();
                if path.is_dir() { files(&path) } else { 1 }
            })
            .sum()
    })
}

#[test]
fn protected_paths_are_out_of_reach_whatever_the_grant() {
    let dir = scratch("protected");
    fs::create_dir_all(dir.join("vault")).unwrap();
    fs::write(dir.join("vault/key.txt"), "secret").unwrap();
    fs::write(dir.join("notes.txt"), "fine").unwrap();
    let mut host = host(&dir).unwrap();
    let everything = Scope::subtree(&dir.to_string_lossy());
    let tools = WasmRuntime::new()
        .unwrap()
        .with_root(&dir)
        .protect(dir.join("vault"))
        .load(add_on("pi-tools"))
        .unwrap()
        .grant("fs-read", everything.clone())
        .grant("fs-write", everything)
        .grant("kernel", Scope::none());
    host.app.plugin(tools);

    let notes = host.tools.call("pi_tools__read", r#"{"path":"notes.txt"}"#);
    let key = host
        .tools
        .call("pi_tools__read", r#"{"path":"vault/key.txt"}"#);
    let planted = host.tools.call(
        "pi_tools__write",
        r#"{"path":"vault/new.txt","content":"x"}"#,
    );

    assert_eq!(notes.unwrap().to_text(), "fine");
    assert!(
        matches!(&key, Err(ToolError::Denied(reason)) if reason.contains("protected by the host")),
        "{key:?}"
    );
    assert!(matches!(planted, Err(ToolError::Denied(_))), "{planted:?}");
    assert!(!dir.join("vault/new.txt").exists());
}

#[test]
fn an_add_on_loads_children_with_no_more_than_it_holds() {
    let work = scratch("load-children");
    fs::write(work.join("a.txt"), "in reach").unwrap();
    let mut host = host(&work).unwrap();
    let runtime = WasmRuntime::new().unwrap().with_root(&work);
    let parent = host.app.plugin(loader(&runtime, &work).unwrap());

    let loaded = load(&host, &add_on("pi-tools"), "child-tools", &greedy()).unwrap();
    // The child exists once the tree settles, not during the loader's call.
    assert!(host.tools.get("child-tools__read").is_none());
    assert!(host.app.apply_requests());

    assert_eq!(loaded.as_str().map(str::len), Some(64));
    let inside = host.tools.call(
        "child-tools__read",
        &json!({"path": work.join("a.txt")}).to_string(),
    );
    let outside = host.tools.call(
        "child-tools__read",
        &json!({"path": scratch("child-outside").join("private.txt")}).to_string(),
    );
    assert_eq!(inside.unwrap().to_text(), "in reach");
    // It asked for every path, and got only those its loader can read.
    assert!(matches!(outside, Err(ToolError::Denied(_))), "{outside:?}");
    assert_eq!(
        host.tools.call("loader__l.loaded", "{}").unwrap().to_text(),
        r#"["child-tools"]"#
    );

    // Unloading the loader takes its children with it.
    host.app.dispose(parent).unwrap();
    assert!(host.tools.get("child-tools__read").is_none());
}

#[test]
fn a_child_cannot_take_the_name_of_an_add_on_that_is_loaded() {
    let work = scratch("load-impostor");
    let mut host = host(&work).unwrap();
    let runtime = WasmRuntime::new().unwrap().with_root(&work);
    // An add-on with something in its `state` store, which goes by the add-on's name.
    let mut victim = runtime
        .load(add_on("testbed"))
        .unwrap()
        .named("victim")
        .config(json!({"prefix": "v."}).to_string());
    for &capability in corduroy_wasm::CAPABILITIES {
        let scope = if capability == "state" {
            Scope::any()
        } else {
            Scope::none()
        };
        victim = victim.grant(capability, scope);
    }
    host.app.plugin(victim);
    let kept = json!({"op": "set", "key": "token", "value": "private"});
    host.tools
        .call("victim__v.state", &kept.to_string())
        .unwrap();
    // A loader that may name its children anything and pass on a `state` of its own.
    let loader = loader(&runtime, &work)
        .unwrap()
        .grant("add-ons", Scope::any())
        .grant("state", Scope::any());
    host.app.plugin(loader);
    let grants: Vec<Value> = corduroy_wasm::CAPABILITIES
        .iter()
        .map(|capability| {
            let allow = if *capability == "state" {
                vec!["*"]
            } else {
                vec![]
            };
            json!({"capability": capability, "allow": allow, "deny": []})
        })
        .collect();

    load(&host, &add_on("testbed"), "victim", &json!(grants)).unwrap();
    host.app.apply_requests();

    // The impostor is in the tree but was never started, so it read nothing.
    let impostor = host
        .app
        .fibers()
        .into_iter()
        .find(|fiber| fiber.name == "victim" && fiber.parent.is_some())
        .unwrap();
    assert_eq!(
        impostor.state,
        FiberState::Failed("another plugin named `victim` is already loaded".into())
    );
    assert!(host.tools.get("victim__state").is_none());
    let read = json!({"op": "get", "key": "token"});
    assert_eq!(
        host.tools
            .call("victim__v.state", &read.to_string())
            .unwrap()
            .to_text(),
        r#""private""#
    );
}

#[test]
fn a_load_beyond_the_loaders_own_grants_is_refused() {
    let work = scratch("load-refused");
    let mut host = host(&work).unwrap();
    let runtime = WasmRuntime::new().unwrap().with_root(&work);
    host.app.plugin(loader(&runtime, &work).unwrap());
    let writer = json!([
        {"capability": "fs-read", "allow": [], "deny": []},
        {"capability": "fs-write", "allow": ["*"], "deny": []},
        {"capability": "kernel", "allow": [], "deny": []},
    ]);

    let amplified = load(&host, &add_on("pi-tools"), "child-writer", &writer).unwrap();
    let misnamed = load(&host, &add_on("pi-tools"), "other", &greedy()).unwrap();
    let outside = scratch("load-outside").join("child.wasm");
    let unreadable = load(&host, &outside, "child-x", &json!([])).unwrap();
    let ungranted = load(&host, &add_on("pi-tools"), "child-bare", &json!([])).unwrap();

    assert_eq!(
        amplified["denied"],
        "cannot grant `fs-write`: the loader does not hold it, so it can grant it only with an \
         empty scope"
    );
    assert_eq!(
        misnamed["denied"],
        "capability `add-ons` does not cover `other`"
    );
    // A refused path says where paths start from, and nothing of what the grant covers.
    assert_eq!(
        unreadable["denied"],
        format!(
            "capability `fs-read` does not cover `{}`: paths are relative to `{}`, \
             and a relative path is the usual case",
            scope_key(&outside),
            scope_key(&work)
        )
    );
    assert_eq!(
        ungranted["invalid"],
        "`child-bare` imports fs-read, fs-write, kernel, which the request does not grant"
    );
    assert!(!host.app.apply_requests());
}

/// Where the host puts asks to a person: here, one that nobody has answered yet.
struct Unanswered;

impl Asks for Unanswered {
    fn settle(&self, _point: &str, _request: &str, _decision: &Decision) -> Asked {
        Asked::Waiting("ask-7".to_owned())
    }
}

#[test]
fn a_load_a_person_was_asked_about_says_so_and_a_name_held_is_there_already() {
    let work = scratch("load-asked");
    let mut host = host(&work).unwrap();
    let gate: Arc<dyn Gate> = Arc::new(|point: &str, request: &str| {
        let asking = point == ADD_ON_LOAD && request.contains("child-asked");
        asking.then(|| Verdict::Ask("new code".into()))
    });
    host.gates.insert("vetting", gate).unwrap();
    host.gates.answered_through(Arc::new(Unanswered));
    let runtime = WasmRuntime::new().unwrap().with_root(&work);
    host.app.plugin(loader(&runtime, &work).unwrap());

    // Put to a person who has not answered: the call says so, with the ask's id.
    let asked = load(&host, &add_on("pi-tools"), "child-asked", &greedy()).unwrap();
    assert_eq!(asked["asked"]["id"], "ask-7", "{asked}");
    assert!(
        asked["asked"]["why"]
            .as_str()
            .unwrap()
            .contains("gate `vetting` asked a person whether this may be loaded (ask ask-7)"),
        "{asked}"
    );

    // A name this add-on already loaded is there already.
    let first = load(&host, &add_on("pi-tools"), "child-once", &greedy()).unwrap();
    assert!(first.is_string(), "{first}");
    let again = load(&host, &add_on("pi-tools"), "child-once", &greedy()).unwrap();
    assert_eq!(
        again["exists"], "an add-on called `child-once` is already loaded",
        "{again}"
    );
}

#[test]
fn every_load_is_asked_of_the_gates_first() {
    let work = scratch("load-gated");
    let mut host = host(&work).unwrap();
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let noted = Arc::clone(&seen);
    let gate: Arc<dyn Gate> = Arc::new(move |point: &str, request: &str| {
        if point != ADD_ON_LOAD {
            return None;
        }
        let request: Value = serde_json::from_str(request).ok()?;
        noted.lock().ok()?.push(request.clone());
        Some(match request["name"].as_str()? {
            "child-asked" => Verdict::Ask("new code".into()),
            "child-denied" => Verdict::Deny("not this one".into()),
            _ => Verdict::Allow,
        })
    });
    host.gates.insert("vetting", gate).unwrap();
    let runtime = WasmRuntime::new().unwrap().with_root(&work);
    host.app.plugin(loader(&runtime, &work).unwrap());

    let denied = load(&host, &add_on("pi-tools"), "child-denied", &greedy()).unwrap();
    let asked = load(&host, &add_on("pi-tools"), "child-asked", &greedy()).unwrap();
    let allowed = load(&host, &add_on("pi-tools"), "child-allowed", &greedy()).unwrap();

    assert_eq!(denied["denied"], "denied by gate `vetting`: not this one");
    assert!(
        asked["denied"]
            .as_str()
            .unwrap()
            .contains("which an add-on's call cannot wait for: new code")
    );
    assert!(allowed.is_string());
    let request = &seen.lock().unwrap()[0];
    assert_eq!(request["loader"], "plugin:loader");
    assert_eq!(request["hash"].as_str().map(str::len), Some(64));
    assert_eq!(
        request["requires"],
        json!(["fs-read", "fs-write", "kernel"])
    );
    assert_eq!(request["grants"]["fs-read"]["allow"], json!(["*"]));
    let decisions = host
        .app
        .events()
        .read(&Query::all().topics("gate/decision"))
        .unwrap();
    assert_eq!(decisions.len(), 3);
    assert!(decisions[0].payload.contains(r#""point":"add-on/load""#));
    assert_eq!(
        host.app
            .events()
            .read(&Query::all().topics("add-on/requested"))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn an_add_on_may_not_gate_loads_and_make_them() {
    let work = scratch("load-gate-excl");
    let mut host = host(&work).unwrap();
    let runtime = WasmRuntime::new().unwrap();
    let gatekeeper = loader(&runtime, &work)
        .unwrap()
        .config(json!({"gates": ["add-on/load"]}).to_string());

    let id = host.app.plugin(gatekeeper);

    let Some(FiberState::Failed(reason)) = host.app.state(id) else {
        panic!("an add-on gating loads must not also load");
    };
    assert!(
        reason.contains("gates `add-on/load` and imports `add-ons`"),
        "{reason}"
    );
}

/// A testbed as `name` that emits `emit` for every `on` it hears, with chains of causes cut
/// at `cascade`.
fn echo(name: &str, on: &str, emit: &str, cascade: usize) -> Result<WasmAddOn, Box<dyn Error>> {
    let limits = Limits {
        cascade,
        ..Limits::default()
    };
    let config = json!({"prefix": format!("{name}."), "echo": {"on": on, "emit": emit}});
    let mut testbed = WasmRuntime::new()?
        .with_limits(limits)
        .load(add_on("testbed"))?
        .named(name)
        .config(config.to_string())
        .grant("events", Scope::any());
    for capability in [
        "log", "clock", "random", "tools", "state", "service", "add-ons", "llm", "secret", "http",
        "log-read", "session",
    ] {
        testbed = testbed.grant(capability, Scope::none());
    }
    Ok(testbed)
}

#[test]
fn add_ons_reacting_to_each_other_are_stopped_at_the_cascade_limit() {
    let work = scratch("cascade");
    let mut host = host(&work).unwrap();
    host.app.plugin(echo("pinger", "pong", "ping", 8).unwrap());
    host.app.plugin(echo("ponger", "ping", "pong", 8).unwrap());

    host.app
        .events()
        .emit(Draft::new(Source::Harness, "ping"))
        .unwrap();

    let events = host.app.events();
    let volleys = events.read(&Query::all().topics("ping")).unwrap().len()
        + events.read(&Query::all().topics("pong")).unwrap().len();
    let stopped = host
        .app
        .events()
        .read(&Query::all().topics("add-on/cascade"))
        .unwrap();
    // The first ping, then one event for each link of the chain up to the limit.
    assert_eq!(volleys, 9, "{volleys}");
    assert_eq!(stopped.len(), 1);
    assert!(stopped[0].cause.is_some());
}

#[test]
fn an_add_on_listening_to_everything_is_not_set_off_by_the_cascade_record() {
    let work = scratch("cascade-watcher");
    let mut host = host(&work).unwrap();
    host.app.plugin(echo("pinger", "pong", "ping", 4).unwrap());
    host.app.plugin(echo("ponger", "ping", "pong", 4).unwrap());
    // Hears every event, `add-on/cascade` included, and emits nothing.
    host.app.plugin(echo("watcher", "*", "", 4).unwrap());

    host.app
        .events()
        .emit(Draft::new(Source::Harness, "ping"))
        .unwrap();

    let events = host.app.events().read(&Query::all()).unwrap();
    let stopped: Vec<_> = events
        .iter()
        .filter(|event| event.topic == "add-on/cascade")
        .collect();
    assert_ne!(stopped.len(), 0);
    // Each record answers an event of the chain, never another record.
    for record in &stopped {
        let cause = events
            .iter()
            .find(|event| Some(event.id) == record.cause)
            .unwrap();
        assert_ne!(cause.topic, "add-on/cascade");
    }
}

/// The file tools as `name`, able to read below `work`, under `runtime`.
fn file_tools(runtime: &WasmRuntime, name: &str, work: &Path) -> Result<WasmAddOn, Box<dyn Error>> {
    Ok(runtime
        .load(add_on("pi-tools"))?
        .named(name)
        .grant("fs-read", Scope::subtree(&work.to_string_lossy()))
        .grant("fs-write", Scope::none())
        .grant("kernel", Scope::none()))
}

// Tools are named by the add-on that offers them (B26), bare only where that is said.
#[test]
fn tools_named_by_add_on_hold_a_bare_name_only_where_that_is_said() {
    let work = scratch("named-tools");
    fs::write(work.join("a.txt"), "in reach").unwrap();
    let mut host = host(&work).unwrap();
    let runtime = WasmRuntime::new().unwrap().with_root(&work);

    let tools = file_tools(&runtime, "files", &work)
        .unwrap()
        .bare([("read", "read")]);
    host.app.plugin(tools);

    let names = host.tools.names();
    assert!(names.contains(&"read".to_owned()), "{names:?}");
    assert!(names.contains(&"files__edit".to_owned()), "{names:?}");
    // A tool has one name: the bare one where it was given, its full one otherwise.
    assert!(!names.contains(&"files__read".to_owned()), "{names:?}");
    assert!(!names.contains(&"edit".to_owned()), "{names:?}");
    // What the model is told is the name the tool goes by here.
    let told: Vec<String> = host
        .tools
        .specs()
        .into_iter()
        .map(|spec| spec.name)
        .collect();
    assert_eq!(told, names);

    // The add-on is called with its own name for the tool, whichever it is registered by.
    let path = json!({"path": work.join("a.txt")}).to_string();
    assert_eq!(
        host.tools.call("read", &path).unwrap().to_text(),
        "in reach"
    );
    let listed = host
        .tools
        .call("files__tree", &json!({"path": work}).to_string());
    assert!(listed.unwrap().to_text().contains("a.txt"));
}

#[test]
fn two_add_ons_with_the_same_tools_do_not_clash_when_named_by_add_on() {
    let work = scratch("named-twice");
    let mut host = host(&work).unwrap();
    let runtime = WasmRuntime::new().unwrap().with_root(&work);

    let first = host.app.plugin(file_tools(&runtime, "one", &work).unwrap());
    let second = host.app.plugin(file_tools(&runtime, "two", &work).unwrap());

    // Loaded in either order, each has its own names and neither is refused.
    assert_eq!(host.app.state(first), Some(&FiberState::Active));
    assert_eq!(host.app.state(second), Some(&FiberState::Active));
    assert!(host.tools.get("one__read").is_some());
    assert!(host.tools.get("two__read").is_some());
    assert!(host.tools.get("read").is_none());
}

#[test]
fn a_bare_name_given_twice_is_still_refused_to_the_second() {
    let work = scratch("named-clash");
    let mut host = host(&work).unwrap();
    let runtime = WasmRuntime::new().unwrap().with_root(&work);

    let first = file_tools(&runtime, "one", &work)
        .unwrap()
        .bare([("read", "read")]);
    let second = file_tools(&runtime, "two", &work)
        .unwrap()
        .bare([("read", "read")]);
    host.app.plugin(first);
    let refused = host.app.plugin(second);

    // Whoever writes the names down has to see that one is given once: the registry
    // still goes by the order of loading.
    assert!(matches!(
        host.app.state(refused),
        Some(FiberState::Failed(_))
    ));
    assert!(host.tools.get("two__edit").is_none());
}

#[test]
fn a_name_the_model_could_not_be_sent_is_refused_when_the_add_on_starts() {
    let work = scratch("named-badly");
    let mut host = host(&work).unwrap();
    let runtime = WasmRuntime::new().unwrap().with_root(&work);

    let dotted = host
        .app
        .plugin(file_tools(&runtime, "my.files", &work).unwrap());
    let split = host
        .app
        .plugin(file_tools(&runtime, "my__files", &work).unwrap());
    let long = "a".repeat(60);
    let long = host.app.plugin(file_tools(&runtime, &long, &work).unwrap());
    let absent = file_tools(&runtime, "files", &work)
        .unwrap()
        .bare([("fetch", "fetch")]);
    let absent = host.app.plugin(absent);

    for fiber in [dotted, split, long, absent] {
        assert!(matches!(host.app.state(fiber), Some(FiberState::Failed(_))));
    }
    assert_eq!(host.tools.names(), Vec::<String>::new());
}

#[test]
fn an_add_on_loaded_by_an_add_on_is_given_no_bare_name() {
    let work = scratch("named-child");
    fs::write(work.join("a.txt"), "in reach").unwrap();
    let mut host = host(&work).unwrap();
    let runtime = WasmRuntime::new().unwrap().with_root(&work);
    host.app.plugin(loader(&runtime, &work).unwrap());

    load(&host, &add_on("pi-tools"), "child-tools", &greedy()).unwrap();
    assert!(host.app.apply_requests());

    // Nobody said the child may hold a bare name, so it holds none.
    assert!(host.tools.get("read").is_none());
    let path = json!({"path": work.join("a.txt")}).to_string();
    let read = host.tools.call("child-tools__read", &path);
    assert_eq!(read.unwrap().to_text(), "in reach");
}
