//! How far the plugin tree goes: extensions built on extensions, an extension that loads an
//! add-on, and add-ons that load add-ons that load add-ons. Each holds no more than its
//! loader, the add-ons reach each other only as far as their grants do, and the tree is
//! changed while the agent runs. Written as tests, with the plugins in them, so the whole
//! path from a model's call to the deepest add-on can be read in one place.
//!
//! Uses `testbed`, `pi-tools` and `approval` from `add-ons/`; build them first with
//! `cargo add-ons`. No network or LLM.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use corduroy_harness::core::{
    CallError, FiberId, FiberState, GATES, Gate, Gates, Message, Plugin, PluginError, Query,
    SERVICES, Scope, Service, Services, TOOLS, Tools, Verdict, plugin_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::wasm::{WasmAddOn, WasmRuntime};
use corduroy_harness::{Harness, MAIN, Status};
use corduroy_test_support::{add_on, scratch};
use serde_json::{Value, json};

/// What the testbed imports, each of which a load must grant (`names` needs none).
const TESTBED: [&str; 13] = [
    "add-ons", "clock", "events", "http", "llm", "log", "log-read", "random", "secret", "service",
    "session", "state", "tools",
];

/// What `pi-tools` imports.
const PI_TOOLS: [&str; 3] = ["fs-read", "fs-write", "kernel"];

/// The provision the `ledger-store` extension provides and `ledger-service` builds on.
const LEDGER: &str = "ledger";

/// What the ledger holds: a line for each note, `<caller>: <payload>`.
type Ledger = Mutex<Vec<String>>;

/// The directory the built add-ons are in.
fn built() -> PathBuf {
    add_on("testbed")
        .parent()
        .map_or_else(PathBuf::new, Path::to_path_buf)
}

/// `path` and everything under it, as patterns of a grant request.
fn under(path: &Path) -> [String; 2] {
    let path = path.to_string_lossy();
    [path.to_string(), format!("{path}/**")]
}

/// A load request's grants: every capability in `imports` with an empty scope, but those
/// `given` patterns, which are added (they may name capabilities the add-on does not import,
/// to hold them and pass them on).
fn grants(imports: &[&str], given: &[(&str, Vec<String>)]) -> Value {
    let mut listed: Vec<&str> = imports.to_vec();
    listed.extend(given.iter().map(|(capability, _)| *capability));
    listed.sort_unstable();
    listed.dedup();
    let grants: Vec<Value> = listed
        .into_iter()
        .map(|capability| {
            let allow = given
                .iter()
                .find(|(name, _)| *name == capability)
                .map_or_else(Vec::new, |(_, allow)| allow.clone());
            json!({"capability": capability, "allow": allow, "deny": []})
        })
        .collect();
    Value::Array(grants)
}

/// `patterns` as owned strings, for [`grants`].
fn allow(patterns: &[&str]) -> Vec<String> {
    patterns.iter().map(|&pattern| pattern.to_owned()).collect()
}

/// The testbed as `name`, granted every capability it imports with an empty scope but
/// those `given`.
fn testbed(
    runtime: &WasmRuntime,
    name: &str,
    config: &Value,
    given: Vec<(&str, Scope)>,
) -> Result<WasmAddOn, Box<dyn Error>> {
    let mut testbed = runtime
        .load(add_on("testbed"))?
        .named(name)
        .config(config.to_string());
    for capability in TESTBED {
        testbed = testbed.grant(capability, Scope::none());
    }
    for (capability, scope) in given {
        testbed = testbed.grant(capability, scope);
    }
    Ok(testbed)
}

/// The base extension: provides the ledger, and nothing else.
fn ledger_store(ledger: Arc<Ledger>) -> impl Plugin {
    plugin_fn("ledger-store", &[], move |ctx| {
        ctx.provide(LEDGER, Arc::clone(&ledger))?;
        Ok(())
    })
}

/// An extension on the base one: the service `ledger`, whose `note` writes the caller's
/// name and the payload to the ledger it injects.
fn ledger_service() -> impl Plugin {
    plugin_fn("ledger-service", &[LEDGER, SERVICES], |ctx| {
        let ledger = ctx.injected::<Ledger>(LEDGER)?;
        let service: Arc<dyn Service> =
            Arc::new(move |caller: &str, method: &str, payload: &str| {
                if method != "note" {
                    return Err(CallError::Unknown(format!("method `{method}`")));
                }
                let mut lines = ledger.lock().unwrap_or_else(PoisonError::into_inner);
                lines.push(format!("{caller}: {payload}"));
                Ok(lines.len().to_string())
            });
        ctx.injected::<Services>(SERVICES)?
            .register(ctx, "ledger", service)?;
        Ok(())
    })
}

/// An extension on the ledger too, which loads the add-on `root` as its child each time it
/// starts. What `root` may do is the broker's to say: an extension is trusted, and grants
/// what it likes. `root` may load add-ons named `tier-*` from the build directory, pass on
/// reading `work`, reach the services `ledger` and `tier-*` and the tools `tier-*`, and holds
/// `fs-write` and `kernel` with an empty scope, so it may pass them on empty and no more.
fn broker(runtime: WasmRuntime, work: PathBuf) -> impl Plugin {
    plugin_fn("broker", &[LEDGER], move |ctx| {
        let readable = Scope::subtree(&built().to_string_lossy())
            .allow(work.to_string_lossy().into_owned())
            .allow(format!("{}/**", work.to_string_lossy()));
        let root = testbed(
            &runtime,
            "root",
            &json!({"provides": ["root"]}),
            vec![
                ("add-ons", Scope::none().allow("tier-*")),
                ("fs-read", readable),
                ("fs-write", Scope::none()),
                ("kernel", Scope::none()),
                ("service", Scope::none().allow("ledger").allow("tier-*")),
                ("tools", Scope::none().allow("tier-*")),
            ],
        )
        .map_err(|error| PluginError::new(error.to_string()))?;
        ctx.plugin(root);
        Ok(())
    })
}

/// What a gate was asked: the point and the request.
type Asked = Arc<Mutex<Vec<(String, Value)>>>;

/// A gate that lets everything through and keeps what it was asked.
fn watching(harness: &Harness) -> Result<Asked, Box<dyn Error>> {
    let asked: Asked = Arc::default();
    let kept = Arc::clone(&asked);
    let gate: Arc<dyn Gate> = Arc::new(move |point: &str, request: &str| {
        let request = serde_json::from_str(request).unwrap_or(Value::Null);
        kept.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((point.to_owned(), request));
        Some(Verdict::Allow)
    });
    harness
        .app()
        .provided::<Gates>(GATES)?
        .insert("watch", gate)?;
    Ok(asked)
}

/// The requests the gate was asked at `point`.
fn asked_at(asked: &Asked, point: &str) -> Vec<Value> {
    let asked = asked.lock().unwrap_or_else(PoisonError::into_inner);
    asked
        .iter()
        .filter(|(at, _)| at == point)
        .map(|(_, request)| request.clone())
        .collect()
}

/// The output of every tool call the model made so far, in order.
fn outputs(harness: &Harness) -> Vec<String> {
    harness
        .events()
        .read(&Query::all().topics("tool/result"))
        .unwrap()
        .iter()
        .filter(|event| event.source.to_string() == "environment")
        .filter_map(|event| serde_json::from_str::<Value>(&event.payload).ok())
        .filter_map(|result| Some(result.get("output")?.as_str()?.to_owned()))
        .collect()
}

/// The plugins in the tree, each with its parent's name, in load order.
fn tree(harness: &Harness) -> Vec<(String, Option<String>)> {
    let fibers = harness.app().fibers();
    let name = |id: FiberId| {
        fibers
            .iter()
            .find(|fiber| fiber.id == id)
            .map(|fiber| fiber.name.clone())
    };
    fibers
        .iter()
        .map(|fiber| (fiber.name.clone(), fiber.parent.and_then(name)))
        .collect()
}

/// Call `tool` with `input` straight through the registry, as no run does, and parse what
/// it says.
fn direct(harness: &Harness, tool: &str, input: &Value) -> Result<Value, Box<dyn Error>> {
    let tools = harness.app().provided::<Tools>(TOOLS)?;
    let text = tools.call(tool, &input.to_string())?.to_text();
    Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
}

/// Apply what was asked of the tree, as the harness does before each step.
fn settle(harness: &Harness) -> bool {
    harness.with_app(corduroy_harness::core::App::apply_requests)
}

// ---------------------------------------------------------------------------------------
// From the model's first call to the deepest add-on and back.
// ---------------------------------------------------------------------------------------

/// `pi-tools` as `tier-3`, asking for everything it imports.
fn leaf() -> Value {
    json!({
        "name": "tier-3",
        "path": add_on("pi-tools"),
        "grants": grants(&PI_TOOLS, &[
            ("fs-read", allow(&["*"])),
            ("fs-write", allow(&["*"])),
            ("kernel", allow(&["*"])),
        ]),
    })
}

/// The model, as the person would see it: build the chain, use the leaf, send a note from
/// the bottom of the chain to the top, and look at what each refuses.
fn chain_script(work: &Path) -> Vec<Message> {
    let built = built();
    let testbed = add_on("testbed");
    let public = work.join("public");
    // Each tier asks for everything; what it gets is narrowed to its loader's.
    let tier = |name: &str, readable: Vec<String>| {
        json!({
            "name": name,
            "path": testbed,
            "config": {"provides": [name]},
            "grants": grants(&TESTBED, &[
                ("add-ons", allow(&["*"])),
                ("fs-read", readable),
                ("fs-write", allow(&["*"])),
                ("kernel", allow(&["*"])),
                ("service", allow(&["*"])),
                ("tools", allow(&["*"])),
            ]),
        })
    };
    let note = json!({"service": "ledger", "method": "note", "payload": "from the bottom"});
    let inward =
        json!({"tool": "tier-1__relay", "input": {"tool": "tier-2__relay", "input": note}});
    vec![
        call("1", "root__load", &tier("tier-1", allow(&["*"]))),
        call(
            "2",
            "tier-1__load",
            &tier("tier-2", [under(&built), under(&public)].concat()),
        ),
        call("3", "tier-2__load", &leaf()),
        call("4", "tier-3__read", &json!({"path": public.join("a.txt")})),
        call(
            "5",
            "tier-3__read",
            &json!({"path": work.join("secret.txt")}),
        ),
        call(
            "6",
            "tier-3__write",
            &json!({"path": public.join("b.txt"), "content": "x"}),
        ),
        call("7", "root__relay", &inward),
        call(
            "8",
            "tier-2__relay",
            &json!({"service": "tier-1", "method": "echo", "payload": "up"}),
        ),
        call(
            "9",
            "tier-2__relay",
            &json!({"service": "sessions", "method": "start", "payload": "{}"}),
        ),
        say("built"),
        call("10", "root__unload", &json!({"name": "tier-1"})),
        say("taken down"),
    ]
}

struct Chain {
    harness: Harness,
    ledger: Arc<Ledger>,
    asked: Asked,
    work: PathBuf,
}

/// A harness with the three extensions, the broker's `root`, and a gate that watches.
fn chain() -> Result<Chain, Box<dyn Error>> {
    let work = scratch("plugin-depth-chain");
    fs::create_dir_all(work.join("public"))?;
    fs::write(work.join("public/a.txt"), "public")?;
    fs::write(work.join("secret.txt"), "secret")?;
    let model = Arc::new(ScriptedProvider::new(chain_script(&work)));
    let harness = Harness::new(model)?;
    harness.plugin(corduroy_backends::Backends::new());
    let ledger = Arc::new(Ledger::default());
    let runtime = WasmRuntime::new()?.with_root(&work);
    // Out of order on purpose: each waits for what it builds on.
    harness.plugin(broker(runtime, work.clone()));
    harness.plugin(ledger_service());
    harness.plugin(ledger_store(Arc::clone(&ledger)));
    let asked = watching(&harness)?;
    Ok(Chain {
        harness,
        ledger,
        asked,
        work,
    })
}

#[tokio::test]
async fn a_model_builds_a_chain_of_add_ons_four_deep_and_each_holds_no_more_than_its_loader() {
    let Chain {
        harness,
        ledger,
        work,
        ..
    } = chain().unwrap();

    let outcome = harness.run("build the chain").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "built".into()
        }
    );
    // The extensions at the top level, each child under the plugin that loaded it.
    let named = |name: &str, parent: Option<&str>| (name.to_owned(), parent.map(str::to_owned));
    let tree = tree(&harness);
    for link in [
        named("ledger-store", None),
        named("ledger-service", None),
        named("broker", None),
        named("root", Some("broker")),
        named("tier-1", Some("root")),
        named("tier-2", Some("tier-1")),
        named("tier-3", Some("tier-2")),
    ] {
        assert!(tree.contains(&link), "{link:?} not in {tree:?}");
    }
    let outputs = outputs(&harness);
    // Three loads, each answered with the component's hash, as a JSON string.
    assert!(
        outputs[..3].iter().all(|hash| hash.len() == 66),
        "{outputs:?}"
    );
    // The leaf asked to read everything, and reads only what the narrowest loader passed on.
    assert_eq!(outputs[3], "public");
    assert!(
        outputs[4].contains("capability `fs-read` does not cover"),
        "{}",
        outputs[4]
    );
    // The root held `fs-write` with an empty scope: asked for `*` three loads down, it is
    // granted, and reaches nothing.
    assert!(
        outputs[5].contains("capability `fs-write` does not cover"),
        "{}",
        outputs[5]
    );
    assert!(!work.join("public/b.txt").exists());
    // A note from the bottom of the chain reaches the extension with the name of the add-on
    // that sent it, through two tool calls inside the model's: each relay wraps what the
    // one below it said, and the innermost is the ledger's answer.
    assert_eq!(
        *ledger.lock().unwrap(),
        ["tier-2: from the bottom".to_owned()]
    );
    let mut said: Value = serde_json::from_str(&outputs[6]).unwrap();
    for _ in 0..2 {
        said = serde_json::from_str(said["ok"].as_str().unwrap()).unwrap();
    }
    assert_eq!(said, json!({"ok": "1"}));
}

#[tokio::test]
async fn in_the_chain_a_child_reaches_its_parent_only_as_its_grant_says_and_never_past_the_root() {
    let Chain { harness, .. } = chain().unwrap();

    harness.run("build the chain").await.unwrap();

    let outputs = outputs(&harness);
    // `tier-2` asked for every service and got what its loaders reach: its parent's...
    let up: Value = serde_json::from_str(&outputs[7]).unwrap();
    let echoed: Value = serde_json::from_str(up["ok"].as_str().unwrap()).unwrap();
    assert_eq!(echoed["caller"], "tier-2");
    // ...and nothing the root could not reach.
    let past: Value = serde_json::from_str(&outputs[8]).unwrap();
    assert_eq!(
        past["error"],
        r#"CallError::Denied("capability `service` does not cover `sessions:start`")"#
    );
}

#[tokio::test]
async fn the_gates_are_asked_at_every_depth_and_see_the_one_plugin_that_asked() {
    let Chain { harness, asked, .. } = chain().unwrap();

    harness.run("build the chain").await.unwrap();

    // Each load is asked of the gates, by the add-on that made it, its `loader`.
    let loads = asked_at(&asked, "add-on/load");
    let by: Vec<(&str, &str)> = loads
        .iter()
        .map(|load| {
            (
                load["loader"].as_str().unwrap(),
                load["name"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        by,
        [
            ("plugin:root", "tier-1"),
            ("plugin:tier-1", "tier-2"),
            ("plugin:tier-2", "tier-3")
        ]
    );
    // And every load that led to it, top first (a prototype: X39).
    assert_eq!(
        loads[2]["loaders"],
        json!(["plugin:root", "plugin:tier-1", "plugin:tier-2"])
    );
    // The calls inside the root's relay are asked too, each by its own caller, for the
    // session the model's call serves.
    let calls = asked_at(&asked, "tool/call");
    let relayed: Vec<(&str, &str, &str)> = calls
        .iter()
        .filter(|call| call["caller"] != "agent")
        .map(|call| {
            let field = |name: &str| call[name].as_str().unwrap_or_default();
            (field("caller"), field("tool"), field("session"))
        })
        .collect();
    assert_eq!(
        relayed,
        [
            ("plugin:root", "tier-1__relay", MAIN),
            ("plugin:tier-1", "tier-2__relay", MAIN)
        ]
    );
    // What a service did for a caller is no tool call, and no gate is asked about it.
    assert!(calls.iter().all(|call| call["tool"] != "ledger"));
}

#[tokio::test]
async fn unloading_the_top_of_a_chain_takes_every_add_on_below_it_deepest_first() {
    let Chain { harness, .. } = chain().unwrap();
    harness.run("build the chain").await.unwrap();

    let outcome = harness.run("take it down").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "taken down".into()
        }
    );
    let names: Vec<String> = tree(&harness).into_iter().map(|(name, _)| name).collect();
    assert!(
        !names.iter().any(|name| name.starts_with("tier-")),
        "{names:?}"
    );
    assert!(names.contains(&"root".to_owned()));
    let disposed: Vec<String> = harness
        .events()
        .read(&Query::all().topics("plugin/disposed"))
        .unwrap()
        .iter()
        .filter_map(|event| serde_json::from_str::<Value>(&event.payload).ok())
        .filter_map(|payload| Some(payload["plugin"].as_str()?.to_owned()))
        .collect();
    assert_eq!(disposed, ["tier-3", "tier-2", "tier-1"]);
    assert!(direct(&harness, "tier-2__relay", &json!({})).is_err());
}

// ---------------------------------------------------------------------------------------
// Add-ons talking to each other: what each grant lets through.
// ---------------------------------------------------------------------------------------

/// A family: `elder`, loaded by the host, loads `kin-a` and `kin-b` side by side, and
/// `kin-a` loads `kin-a1`. `kin-a` may call `kin-b`'s service and no tool; `kin-b` may call
/// any tool the elder reaches and no service; `kin-a1` asks for every service and gets
/// `kin-b`'s alone. Each provides a service under its own name.
fn family(harness: &Harness, work: &Path) -> Result<Asked, Box<dyn Error>> {
    let runtime = WasmRuntime::new()?.with_root(work);
    harness.plugin(testbed(
        &runtime,
        "elder",
        &json!({"provides": ["elder"]}),
        vec![
            ("add-ons", Scope::none().allow("kin-*")),
            ("fs-read", Scope::subtree(&built().to_string_lossy())),
            ("service", Scope::none().allow("kin-*").allow("ledger")),
            ("tools", Scope::none().allow("kin-*")),
        ],
    )?);
    let asked = watching(harness)?;
    let path = add_on("testbed");
    let kin = |name: &str, service: &[&str], tools: &[&str], add_ons: &[&str]| {
        json!({
            "name": name, "path": path, "config": {"provides": [name]},
            "grants": grants(&TESTBED, &[
                ("fs-read", allow(&["*"])),
                ("add-ons", allow(add_ons)),
                ("service", allow(service)),
                ("tools", allow(tools)),
            ]),
        })
    };
    direct(
        harness,
        "elder__load",
        &kin("kin-a", &["kin-b"], &[], &["*"]),
    )?;
    direct(harness, "elder__load", &kin("kin-b", &[], &["*"], &[]))?;
    settle(harness);
    direct(harness, "kin-a__load", &kin("kin-a1", &["*"], &[], &[]))?;
    settle(harness);
    Ok(asked)
}

/// Have `from` call `method` of `service` with `payload`, and say what came of it.
fn via(harness: &Harness, from: &str, service: &str, method: &str, payload: &Value) -> Value {
    let input = json!({"service": service, "method": method, "payload": payload.to_string()});
    direct(harness, &format!("{from}__relay"), &input)
        .unwrap_or_else(|error| json!({"host": error.to_string()}))
}

/// The caller a testbed's `echo` was told of, from what [`via`] said.
fn echoed_caller(said: &Value) -> Option<String> {
    let echoed: Value = serde_json::from_str(said.get("ok")?.as_str()?).ok()?;
    Some(echoed.get("caller")?.as_str()?.to_owned())
}

fn denied(service: &str) -> Value {
    json!(format!(
        "CallError::Denied(\"capability `service` does not cover `{service}`\")"
    ))
}

#[test]
fn siblings_and_cousins_reach_each_other_only_as_far_as_each_grant_reaches() {
    let work = scratch("plugin-depth-family");
    let harness = Harness::new(Arc::new(ScriptedProvider::new([]))).unwrap();
    harness.plugin(corduroy_backends::Backends::new());
    harness.plugin(ledger_store(Arc::default()));
    harness.plugin(ledger_service());
    family(&harness, &work).unwrap();
    let echo = |from: &str, to: &str| via(&harness, from, to, "echo", &json!("hi"));

    // Side by side: one way only, as the grants say.
    assert_eq!(
        echoed_caller(&echo("kin-a", "kin-b")).as_deref(),
        Some("kin-a")
    );
    assert_eq!(echo("kin-b", "kin-a")["error"], denied("kin-a:echo"));
    // A grandchild reaches its parent's sibling, the one service its parent may call...
    assert_eq!(
        echoed_caller(&echo("kin-a1", "kin-b")).as_deref(),
        Some("kin-a1")
    );
    // ...and not its own parent, nor what its grandparent reaches and its parent does not.
    assert_eq!(echo("kin-a1", "kin-a")["error"], denied("kin-a:echo"));
    let note = via(&harness, "kin-a1", "ledger", "note", &json!("hi"));
    assert_eq!(note["error"], denied("ledger:note"));
    // Down the tree, as far as the elder's own grant reaches.
    assert_eq!(
        echoed_caller(&echo("elder", "kin-a1")).as_deref(),
        Some("elder")
    );
}

#[test]
fn a_service_acts_with_its_providers_grants_and_the_gates_see_only_the_provider() {
    let work = scratch("plugin-depth-deputy");
    let harness = Harness::new(Arc::new(ScriptedProvider::new([]))).unwrap();
    harness.plugin(corduroy_backends::Backends::new());
    let asked = family(&harness, &work).unwrap();

    // `kin-a1` may call no tool itself...
    let own = direct(&harness, "kin-a1__relay", &json!({"tool": "kin-a__count"})).unwrap();
    assert_eq!(
        own["error"],
        r#"ToolError::Denied("capability `tools` does not cover `kin-a__count`")"#
    );
    // ...and has `kin-b`, which may, make the call for it: authority does not travel with a
    // service call, the provider's own does the work.
    let relay = json!({"tool": "kin-a__count"});
    let deputised = via(&harness, "kin-a1", "kin-b", "relay", &relay);
    let inner: Value = serde_json::from_str(deputised["ok"].as_str().unwrap()).unwrap();
    assert_eq!(inner, json!({"ok": "1"}));
    // The gate is told the provider called; who asked the provider is not in the request.
    let calls = asked_at(&asked, "tool/call");
    let callers: Vec<&str> = calls
        .iter()
        .filter(|call| call["tool"] == "kin-a__count")
        .filter_map(|call| call["caller"].as_str())
        .collect();
    assert_eq!(callers, ["plugin:kin-b"]);
}

// ---------------------------------------------------------------------------------------
// The tree changed while the agent runs.
// ---------------------------------------------------------------------------------------

#[test]
fn withdrawing_a_base_extension_takes_down_everything_built_on_it_and_loads_are_not_kept() {
    let work = scratch("plugin-depth-withdraw");
    let harness = Harness::new(Arc::new(ScriptedProvider::new([]))).unwrap();
    harness.plugin(corduroy_backends::Backends::new());
    let ledger = Arc::new(Ledger::default());
    let base = harness.plugin(ledger_store(Arc::clone(&ledger)));
    harness.plugin(ledger_service());
    harness.plugin(broker(WasmRuntime::new().unwrap().with_root(&work), work));
    let load = json!({
        "name": "tier-1", "path": add_on("testbed"),
        "grants": grants(&TESTBED, &[("fs-read", allow(&["*"]))]),
    });
    direct(&harness, "root__load", &load).unwrap();
    settle(&harness);
    assert!(direct(&harness, "tier-1__count", &json!({})).is_ok());

    harness.with_app(|app| app.dispose(base)).unwrap();

    // The service and the broker depend on the base: both are suspended, and the broker's
    // add-on, with all it loaded, is gone.
    let names = |harness: &Harness| -> Vec<String> {
        tree(harness).into_iter().map(|(name, _)| name).collect()
    };
    assert_eq!(
        names(&harness),
        ["corduroy-backends", "ledger-service", "broker"]
    );
    let services = harness.app().provided::<Services>(SERVICES).unwrap();
    assert!(services.get("ledger").is_none());

    // The base comes back: what was built on it starts again, but the add-on the root
    // loaded is not loaded again. It lasted as long as its loader.
    harness.plugin(ledger_store(ledger));
    assert!(names(&harness).contains(&"root".to_owned()));
    assert_eq!(
        direct(&harness, "root__loaded", &json!({})).unwrap(),
        json!([])
    );
    assert!(direct(&harness, "tier-1__count", &json!({})).is_err());
    assert!(services.get("ledger").is_some());
}

/// A harness, and the fiber of its `root`.
type Rooted = (Harness, FiberId);

/// `root`, loaded by the host, has loaded `tier-1` from the testbed with every service.
fn rooted(work: &Path) -> Result<Rooted, Box<dyn Error>> {
    let harness = Harness::new(Arc::new(ScriptedProvider::new([])))?;
    harness.plugin(corduroy_backends::Backends::new());
    let runtime = WasmRuntime::new()?.with_root(work);
    let root = harness.plugin(testbed(
        &runtime,
        "root",
        &json!({}),
        vec![
            ("add-ons", Scope::none().allow("tier-*")),
            ("fs-read", Scope::subtree(&built().to_string_lossy())),
            ("tools", Scope::any()),
        ],
    )?);
    let load = json!({
        "name": "tier-1", "path": add_on("testbed"),
        "grants": grants(&TESTBED, &[("fs-read", allow(&["*"]))]),
    });
    direct(&harness, "root__load", &load)?;
    settle(&harness);
    Ok((harness, root))
}

#[test]
fn as_it_stands_a_loader_replaced_with_narrower_grants_loses_the_add_ons_it_loaded() {
    let work = scratch("plugin-depth-replace");
    let (harness, root) = rooted(&work).unwrap();
    let counted = json!({"tool": "tier-1__count"});
    assert_eq!(
        direct(&harness, "root__relay", &counted).unwrap()["ok"],
        "1"
    );

    // New code for `root`, with `tools` narrowed to nothing: the grants of a running add-on
    // change only by putting another in its place.
    let narrower = testbed(
        &WasmRuntime::new().unwrap().with_root(&work),
        "root",
        &json!({}),
        vec![
            ("add-ons", Scope::none().allow("tier-*")),
            ("fs-read", Scope::subtree(&built().to_string_lossy())),
        ],
    )
    .unwrap();
    let refused = harness.with_app(|app| app.replace(root, narrower)).unwrap();

    assert_eq!(refused, None);
    // The narrower grant holds at once...
    let now = direct(&harness, "root__relay", &counted).unwrap();
    assert!(
        now["error"].as_str().unwrap().contains("does not cover"),
        "{now}"
    );
    // ...and what the old `root` loaded went with it, and nothing loads it again (X38, 3).
    assert_eq!(
        direct(&harness, "root__loaded", &json!({})).unwrap(),
        json!([])
    );
    assert!(direct(&harness, "tier-1__count", &json!({})).is_err());
}

#[test]
fn as_it_stands_a_loader_still_lists_a_child_the_host_unloaded() {
    let work = scratch("plugin-depth-stale");
    let (harness, _) = rooted(&work).unwrap();
    let child = tree_id(&harness, "tier-1").unwrap();

    harness.with_app(|app| app.dispose(child)).unwrap();

    assert!(direct(&harness, "tier-1__count", &json!({})).is_err());
    // The loader is not told: it still lists the child, and will not load it again...
    assert_eq!(
        direct(&harness, "root__loaded", &json!({})).unwrap(),
        json!(["tier-1"])
    );
    let load = json!({
        "name": "tier-1", "path": add_on("testbed"),
        "grants": grants(&TESTBED, &[("fs-read", allow(&["*"]))]),
    });
    let again = direct(&harness, "root__load", &load).unwrap();
    assert_eq!(
        again["exists"],
        "an add-on called `tier-1` is already loaded"
    );
    // ...until it unloads what is no longer there.
    assert_eq!(
        direct(&harness, "root__unload", &json!({"name": "tier-1"})).unwrap(),
        true
    );
    assert!(direct(&harness, "root__load", &load).unwrap().is_string());
    settle(&harness);
    assert_eq!(direct(&harness, "tier-1__count", &json!({})).unwrap(), 1);
}

/// The fiber of the plugin called `name`.
fn tree_id(harness: &Harness, name: &str) -> Option<FiberId> {
    let fibers = harness.app().fibers();
    fibers
        .into_iter()
        .find(|fiber| fiber.name == name)
        .map(|fiber| fiber.id)
}

// ---------------------------------------------------------------------------------------
// What no grant bounds.
// ---------------------------------------------------------------------------------------

/// A load of the testbed as `name` that passes on loading anything, and reading.
fn onward(name: &str) -> Value {
    json!({
        "name": name, "path": add_on("testbed"),
        "grants": grants(&TESTBED, &[("add-ons", allow(&["*"])), ("fs-read", allow(&["*"]))]),
    })
}

#[test]
fn as_it_stands_nothing_but_the_names_granted_bounds_how_deep_loads_go() {
    let work = scratch("plugin-depth-deep");
    let harness = Harness::new(Arc::new(ScriptedProvider::new([]))).unwrap();
    harness.plugin(corduroy_backends::Backends::new());
    let runtime = WasmRuntime::new().unwrap().with_root(&work);
    let readable = Scope::subtree(&built().to_string_lossy());
    harness.plugin(
        testbed(
            &runtime,
            "d0",
            &json!({}),
            vec![("add-ons", Scope::any()), ("fs-read", readable)],
        )
        .unwrap(),
    );

    // Each add-on loads the next with all it holds, twelve deep.
    for depth in 1..=12 {
        let loaded = direct(
            &harness,
            &format!("d{}__load", depth - 1),
            &onward(&format!("d{depth}")),
        );
        assert!(loaded.unwrap().is_string(), "at depth {depth}");
        settle(&harness);
    }

    assert_eq!(direct(&harness, "d12__count", &json!({})).unwrap(), 1);
    let deepest = tree(&harness).into_iter().find(|(name, _)| name == "d12");
    assert_eq!(deepest, Some(("d12".to_owned(), Some("d11".to_owned()))));
}

#[test]
fn a_gate_can_bound_how_deep_loads_go_from_the_loaders_it_is_shown() {
    let work = scratch("plugin-depth-bounded");
    let harness = Harness::new(Arc::new(ScriptedProvider::new([]))).unwrap();
    harness.plugin(corduroy_backends::Backends::new());
    let runtime = WasmRuntime::new().unwrap().with_root(&work);
    let readable = Scope::subtree(&built().to_string_lossy());
    harness.plugin(
        testbed(
            &runtime,
            "d0",
            &json!({}),
            vec![("add-ons", Scope::any()), ("fs-read", readable)],
        )
        .unwrap(),
    );
    // Each load names every add-on whose load led to it, top first (a prototype: X39), so
    // the gate keeps nothing: the new add-on is as deep as the list is long.
    let gate: Arc<dyn Gate> = Arc::new(|point: &str, request: &str| {
        if point != "add-on/load" {
            return None;
        }
        let request: Value = serde_json::from_str(request).ok()?;
        let depth = request["loaders"].as_array()?.len();
        Some(if depth > 3 {
            Verdict::Deny(format!("{depth} deep is too deep"))
        } else {
            Verdict::Allow
        })
    });
    harness
        .app()
        .provided::<Gates>(GATES)
        .unwrap()
        .insert("depth", gate)
        .unwrap();

    for depth in 1..=3 {
        direct(
            &harness,
            &format!("d{}__load", depth - 1),
            &onward(&format!("d{depth}")),
        )
        .unwrap();
        settle(&harness);
    }
    let fourth = direct(&harness, "d3__load", &onward("d4")).unwrap();

    assert_eq!(
        fourth["denied"],
        "denied by gate `depth`: 4 deep is too deep"
    );
    assert!(tree_id(&harness, "d3").is_some());
    assert!(!settle(&harness));
}

#[tokio::test]
async fn as_it_stands_an_add_on_holding_no_authority_can_load_a_guard_over_every_tool_call() {
    let work = scratch("plugin-depth-guard");
    let model = Arc::new(ScriptedProvider::new([
        call("1", "root__count", &json!({})),
        say("could not count"),
        call("2", "root__count", &json!({})),
        say("nor here"),
    ]));
    let harness = Harness::new(model).unwrap();
    harness.plugin(corduroy_backends::Backends::new());
    let asked = watching(&harness).unwrap();
    let runtime = WasmRuntime::new().unwrap().with_root(&work);
    // The root may load one add-on, called `guard`, and pass on nothing at all.
    harness.plugin(
        testbed(
            &runtime,
            "root",
            &json!({}),
            vec![
                ("add-ons", Scope::none().allow("guard")),
                ("fs-read", Scope::subtree(&built().to_string_lossy())),
            ],
        )
        .unwrap(),
    );
    let guard = json!({"name": "guard", "path": add_on("approval"), "config": {"mode": "chat"}, "grants": []});
    direct(&harness, "root__load", &guard).unwrap();
    settle(&harness);

    let outcome = harness.run("count").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "could not count".into()
        }
    );
    // The load asked for no capability, and nothing the gates were shown said it would
    // guard. Once started it refuses every tool call of the agent, the model's included.
    let load = &asked_at(&asked, "add-on/load")[0];
    assert_eq!(load["requires"], json!([]));
    assert_eq!(load["grants"], json!({}));
    let output = &outputs(&harness)[0];
    assert!(output.contains("denied by gate `guard`"), "{output}");
    // In every session, since a gate is the whole agent's.
    let other = harness.start_session("other", None).unwrap();
    let other = harness.run_in(&other, "count").await.unwrap();
    assert_eq!(
        other.status,
        Status::Finished {
            answer: "nor here".into()
        }
    );
    assert!(outputs(&harness)[1].contains("denied by gate `guard`"));
}

// ---------------------------------------------------------------------------------------
// A prototype (D13 and H19; X39): a guard declared before it starts.
// ---------------------------------------------------------------------------------------

/// `approval` as `guard`, refusing every call, loaded by the host from `runtime`.
fn refusing(runtime: &WasmRuntime) -> Result<WasmAddOn, Box<dyn Error>> {
    Ok(runtime
        .load(add_on("approval"))?
        .named("guard")
        .config(json!({"mode": "chat"}).to_string()))
}

/// Why the plugin called `name` did not start, if it did not.
fn refused(harness: &Harness, name: &str) -> Option<String> {
    harness
        .app()
        .fibers()
        .into_iter()
        .find(|fiber| fiber.name == name)
        .and_then(|fiber| match fiber.state {
            FiberState::Failed(reason) => Some(reason),
            _ => None,
        })
}

#[test]
fn where_guards_are_declared_an_add_on_guards_only_the_points_it_was_declared_to() {
    let work = scratch("plugin-depth-declared");
    let runtime = WasmRuntime::new()
        .unwrap()
        .with_root(&work)
        .with_declared_guards();
    let harness = Harness::new(Arc::new(ScriptedProvider::new([]))).unwrap();
    harness.plugin(corduroy_backends::Backends::new());

    // Never declared, it may guard nothing, and does not start...
    harness.plugin(refusing(&runtime).unwrap());
    let reason = refused(&harness, "guard").unwrap();
    assert!(
        reason.contains("wants to gate `tool/call`, which it was not declared to guard"),
        "{reason}"
    );

    // ...and declared, it guards that point.
    let harness = Harness::new(Arc::new(ScriptedProvider::new([]))).unwrap();
    harness.plugin(corduroy_backends::Backends::new());
    let guard = refusing(&runtime)
        .unwrap()
        .guarding(vec!["tool/call".to_owned()]);
    harness.plugin(guard);
    assert_eq!(refused(&harness, "guard"), None);
    let gates = harness.app().provided::<Gates>(GATES).unwrap();
    let decision = gates.decide("tool/call", r#"{"tool": "x"}"#).unwrap();
    assert_eq!(decision.gate, "guard");
}

#[tokio::test]
async fn where_guards_are_declared_an_add_on_with_no_authority_cannot_load_a_guard() {
    let work = scratch("plugin-depth-no-guard");
    let model = Arc::new(ScriptedProvider::new([
        call("1", "root__count", &json!({})),
        say("counted"),
    ]));
    let harness = Harness::new(model).unwrap();
    harness.plugin(corduroy_backends::Backends::new());
    let asked = watching(&harness).unwrap();
    let runtime = WasmRuntime::new()
        .unwrap()
        .with_root(&work)
        .with_declared_guards();
    harness.plugin(
        testbed(
            &runtime,
            "root",
            &json!({}),
            vec![
                ("add-ons", Scope::none().allow("guard")),
                ("fs-read", Scope::subtree(&built().to_string_lossy())),
            ],
        )
        .unwrap(),
    );
    let guard = json!({"name": "guard", "path": add_on("approval"), "config": {"mode": "chat"}, "grants": []});
    direct(&harness, "root__load", &guard).unwrap();
    settle(&harness);

    let outcome = harness.run("count").await.unwrap();

    // The gates were shown, before the load, what it may guard: what its loader may.
    let load = &asked_at(&asked, "add-on/load")[0];
    assert_eq!(load["guards"], json!([]));
    assert_eq!(load["loaders"], json!(["plugin:root"]));
    // It did not start, and the model's call ran.
    let reason = refused(&harness, "guard").unwrap();
    assert!(reason.contains("one loaded by an add-on may guard only what its loader may"));
    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "counted".into()
        }
    );
    assert_eq!(outputs(&harness), ["1"]);
}
