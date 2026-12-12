//! Add-ons under different capability grants, through the public API only.

use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use corduroy_core::{
    ADD_ON_LOAD, App, FiberState, GATES, Gates, HTTP, HttpClients, KERNELS, Kernels, MODELS,
    Models, PROMPTS, Pattern, Prompts, SECRETS, SERVICES, Scope, Secrets, Services, TOOL_CALL,
    TOOLS, ToolError, Tools, Verdict,
};
use corduroy_shell::ShellKernel;
use corduroy_test_support::{add_on, scratch};
use corduroy_wasm::{Limits, WasmAddOn, WasmError, WasmRuntime};

struct Host {
    app: App,
    tools: Arc<Tools>,
    prompts: Arc<Prompts>,
    gates: Arc<Gates>,
}

/// An app providing the registries an add-on's plugin injects, with a shell kernel in `dir`.
fn host(dir: &Path) -> Result<Host, Box<dyn Error>> {
    let tools = Arc::new(Tools::new());
    let prompts = Arc::new(Prompts::new());
    let kernels = Arc::new(Kernels::new());
    let gates = Arc::new(Gates::new());
    kernels.insert(
        "shell",
        Arc::new(Mutex::new(ShellKernel::new().in_dir(dir))),
    )?;
    let mut app = App::new();
    app.provide(TOOLS, Arc::clone(&tools))?;
    app.provide(PROMPTS, Arc::clone(&prompts))?;
    app.provide(GATES, Arc::clone(&gates))?;
    app.provide(SERVICES, Arc::new(Services::new()))?;
    app.provide(KERNELS, kernels)?;
    app.provide(MODELS, Arc::new(Models::new()))?;
    app.provide(SECRETS, Arc::new(Secrets::new()))?;
    app.provide(HTTP, Arc::new(HttpClients::new()))?;
    Ok(Host {
        app,
        tools,
        prompts,
        gates,
    })
}

fn load(name: &str, dir: &Path) -> Result<WasmAddOn, WasmError> {
    Ok(WasmRuntime::new()?
        .with_root(dir)
        .load(add_on(name))?
        .named(name))
}

fn topics(app: &App, pattern: &str) -> Vec<String> {
    app.events()
        .matching(&Pattern::new(pattern))
        .into_iter()
        .map(|event| event.payload)
        .collect()
}

#[test]
fn an_add_on_declares_its_capabilities_through_its_imports() {
    let dir = scratch("imports");

    assert_eq!(
        load("pi-tools", &dir).unwrap().requires(),
        ["fs-read", "fs-write", "kernel"]
    );
}

#[test]
fn an_add_on_without_its_capabilities_is_never_instantiated() {
    let dir = scratch("ungranted");
    let mut host = host(&dir).unwrap();

    let id = host.app.plugin(
        load("pi-tools", &dir)
            .unwrap()
            .grant("fs-read", Scope::any()),
    );

    assert_eq!(
        host.app.state(id),
        Some(&FiberState::Failed(
            "add-on `pi-tools` was not granted: fs-write, kernel".into()
        ))
    );
    assert_eq!(host.tools.names(), Vec::<String>::new());
}

#[test]
fn granted_tools_work_within_their_scope() {
    let dir = scratch("granted");
    let mut host = host(&dir).unwrap();
    let scope = Scope::subtree(&dir.to_string_lossy());
    host.app.plugin(
        load("pi-tools", &dir)
            .unwrap()
            .named("pi-tools")
            .grant("fs-read", scope.clone())
            .grant("fs-write", scope)
            .grant("kernel", Scope::none().allow("shell")),
    );

    let tools = ["bash", "edit", "read", "tree", "write"].map(|tool| format!("pi-tools__{tool}"));
    assert_eq!(host.tools.names(), tools);
    assert_eq!(
        host.tools.call(
            "pi-tools__write",
            r#"{"path":"notes/a.txt","content":"one\ntwo\nthree\n"}"#
        ),
        Ok("Wrote 14 bytes to notes/a.txt".into())
    );
    assert_eq!(
        host.tools.call(
            "pi-tools__edit",
            r#"{"path":"notes/a.txt","edits":[{"oldText":"two","newText":"2"}]}"#
        ),
        Ok("Applied 1 edit(s) to notes/a.txt".into())
    );
    // One replacement written flat, as a model that loses the list's shape sends it.
    assert_eq!(
        host.tools.call(
            "pi-tools__edit",
            r#"{"path":"notes/a.txt","oldText":"three","newText":"3"}"#
        ),
        Ok("Applied 1 edit(s) to notes/a.txt".into())
    );
    assert_eq!(
        host.tools
            .call("pi-tools__edit", r#"{"path":"notes/a.txt"}"#)
            .map_err(|error| error.to_string()),
        Err(
            "invalid input: give `edits`, a list of {\"oldText\": .., \"newText\": ..}, or one \
             `oldText` and `newText` beside `path`"
                .to_owned()
        )
    );
    assert_eq!(
        host.tools.call(
            "pi-tools__read",
            r#"{"path":"notes/a.txt","offset":2,"limit":1}"#
        ),
        Ok("2\n\n[Showing lines 2-2 of 3. Use offset=3 to continue.]".into())
    );
    assert_eq!(
        fs::read_to_string(dir.join("notes/a.txt")).unwrap(),
        "one\n2\n3\n"
    );
}

#[test]
fn write_and_edit_refuse_a_file_that_changed_since_it_was_last_read() {
    let dir = scratch("stale");
    let mut host = host(&dir).unwrap();
    let workspace = Scope::subtree(&dir.to_string_lossy());
    host.app.plugin(
        load("pi-tools", &dir)
            .unwrap()
            .grant("fs-read", workspace.clone())
            .grant("fs-write", workspace)
            .grant("kernel", Scope::none()),
    );
    let call = |tool: &str, input: &str| host.tools.call(&format!("pi-tools__{tool}"), input);
    let stale = |what: &str| {
        Err::<corduroy_core::ToolOutput, _>(ToolError::Failed(format!(
            "{what} has changed since it was last read: something else wrote to it. Read it \
             again, then make the change against what it holds now."
        )))
    };
    let edit = r#"{"path":"a.txt","edits":[{"oldText":"one","newText":"1"}]}"#;

    // A file these tools wrote and nobody else touched is theirs to change.
    call("write", r#"{"path":"a.txt","content":"one two"}"#).unwrap();
    call("edit", edit).unwrap();
    // Something else writes to it: the person's editor, a command.
    fs::write(dir.join("a.txt"), "one by another").unwrap();
    let edited = call("edit", edit);
    let written = call("write", r#"{"path":"./a.txt","content":"mine"}"#);
    assert_eq!(edited, stale("a.txt"));
    assert_eq!(written, stale("./a.txt"));
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "one by another"
    );
    // Reading it again is what lifts the refusal.
    call("read", r#"{"path":"a.txt"}"#).unwrap();
    call("edit", edit).unwrap();
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "1 by another"
    );
    // A file never read here is written as before, and so is one that has gone.
    fs::write(dir.join("b.txt"), "theirs").unwrap();
    call("write", r#"{"path":"b.txt","content":"mine"}"#).unwrap();
    fs::remove_file(dir.join("b.txt")).unwrap();
    call("write", r#"{"path":"b.txt","content":"again"}"#).unwrap();
    assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "again");
}

#[test]
fn bash_runs_in_a_kernel_that_keeps_its_state() {
    let dir = scratch("kernel");
    let mut host = host(&dir).unwrap();
    host.app.plugin(
        load("pi-tools", &dir)
            .unwrap()
            .grant("fs-read", Scope::none())
            .grant("fs-write", Scope::none())
            .grant("kernel", Scope::none().allow("shell")),
    );

    host.tools
        .call(
            "pi-tools__bash",
            r#"{"command":"mkdir sub && cd sub && answer=42"}"#,
        )
        .unwrap();

    assert_eq!(
        host.tools.call(
            "pi-tools__bash",
            r#"{"command":"echo $answer in $(basename $(pwd))"}"#
        ),
        Ok("42 in sub\n[the shell is now in `sub`, not the directory it started in]".into())
    );
    assert_eq!(
        host.tools
            .call("pi-tools__bash", r#"{"command":"echo oops; false"}"#),
        Ok(
            "oops\n[the shell is now in `sub`, not the directory it started in]\n[exit status 1]"
                .into()
        )
    );
}

#[test]
fn calls_outside_the_scope_are_denied_and_logged() {
    let dir = scratch("scope");
    let secret = scratch("scope-secret").join("key.txt");
    fs::write(&secret, "hunter2").unwrap();
    let mut host = host(&dir).unwrap();
    host.app.plugin(
        load("pi-tools", &dir)
            .unwrap()
            .named("pi-tools")
            .grant("fs-read", Scope::subtree(&dir.to_string_lossy()))
            .grant("fs-write", Scope::none())
            .grant("kernel", Scope::none().allow("python")),
    );

    let read = host.tools.call(
        "pi-tools__read",
        &format!(r#"{{"path":"{}"}}"#, secret.display()),
    );
    let escape = host
        .tools
        .call("pi-tools__read", r#"{"path":"../../etc/passwd"}"#);
    let write = host
        .tools
        .call("pi-tools__write", r#"{"path":"a.txt","content":"x"}"#);
    let bash = host
        .tools
        .call("pi-tools__bash", r#"{"command":"cat /etc/passwd"}"#);

    for result in [&read, &escape, &write, &bash] {
        assert!(matches!(result, Err(ToolError::Denied(_))), "{result:?}");
    }
    assert!(!dir.join("a.txt").exists());
    let denied = topics(&host.app, "capability/denied");
    assert_eq!(denied.len(), 4);
    assert_eq!(
        denied[3],
        r#"{"add-on":"pi-tools","capability":"kernel","resource":"shell"}"#
    );
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_does_not_widen_a_scope() {
    let dir = scratch("symlink");
    let outside = scratch("symlink-outside");
    fs::write(outside.join("key.txt"), "hunter2").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("link")).unwrap();
    let mut host = host(&dir).unwrap();
    host.app.plugin(
        load("pi-tools", &dir)
            .unwrap()
            .grant("fs-read", Scope::subtree(&dir.to_string_lossy()))
            .grant("fs-write", Scope::none())
            .grant("kernel", Scope::none()),
    );

    let result = host
        .tools
        .call("pi-tools__read", r#"{"path":"link/key.txt"}"#);

    assert!(matches!(result, Err(ToolError::Denied(_))), "{result:?}");
}

#[test]
fn unloading_an_add_on_removes_everything_it_registered() {
    let dir = scratch("unload");
    let mut host = host(&dir).unwrap();
    let skills = load("skills", &dir)
        .unwrap()
        .grant("fs-read", Scope::subtree(&dir.to_string_lossy()))
        .grant("fs-write", Scope::subtree(&dir.to_string_lossy()))
        .grant("events", Scope::none().allow("skills/*"));

    let id = host.app.plugin(skills);
    assert_eq!(
        host.tools.names(),
        ["skills__list", "skills__manage", "skills__view"]
    );
    assert_eq!(host.prompts.names(), ["skills"]);

    host.app.dispose(id).unwrap();

    assert_eq!(host.tools.names(), Vec::<String>::new());
    assert_eq!(host.prompts.names(), Vec::<String>::new());
}

#[test]
fn a_gate_answers_at_its_point_and_leaves_with_its_add_on() {
    let dir = scratch("gate");
    let mut host = host(&dir).unwrap();
    let approval = load("approval", &dir)
        .unwrap()
        .config(r#"{"mode":"smart","deny":["bash"]}"#);
    // A gate holds no authority of its own.
    assert!(approval.requires().is_empty(), "{:?}", approval.requires());

    let id = host.app.plugin(approval);
    let verdict = |tool: &str, read_only: bool| {
        let request = format!(r#"{{"tool":"{tool}","input":{{}},"read-only":{read_only}}}"#);
        host.gates
            .decide(TOOL_CALL, &request)
            .map(|decision| decision.verdict)
    };

    assert_eq!(host.gates.names(), ["approval"]);
    assert_eq!(verdict("read", true), Some(Verdict::Allow));
    assert_eq!(
        verdict("write", false),
        Some(Verdict::Ask("`write` can change things".into()))
    );
    assert_eq!(
        verdict("bash", false),
        Some(Verdict::Deny("`bash` is on the deny list".into()))
    );
    // It is asked only at the point it named, and nobody is asked at a point never declared.
    assert_eq!(host.gates.decide(ADD_ON_LOAD, "{}"), None);
    let undeclared = host.gates.decide("model/request", "{}");
    assert_eq!(
        undeclared.map(|decision| decision.gate),
        Some("gates".to_owned())
    );

    host.app.dispose(id).unwrap();
    assert_eq!(host.gates.names(), Vec::<String>::new());
}

#[test]
fn a_gate_that_cannot_be_configured_does_not_start() {
    let dir = scratch("gate-config");
    let mut host = host(&dir).unwrap();
    let approval = load("approval", &dir).unwrap().config(r#"{"mode":"yolo"}"#);

    let id = host.app.plugin(approval);

    assert!(matches!(host.app.state(id), Some(FiberState::Failed(_))));
    assert_eq!(host.gates.names(), Vec::<String>::new());
    assert_eq!(topics(&host.app, "add-on/trapped"), Vec::<String>::new());
}

#[test]
fn a_runaway_add_on_runs_out_of_fuel() {
    let dir = scratch("fuel");
    let mut host = host(&dir).unwrap();
    let starved = WasmRuntime::new()
        .unwrap()
        .with_limits(Limits {
            fuel_per_call: 1_000,
            ..Limits::default()
        })
        .load(add_on("skills"))
        .unwrap()
        .grant("fs-read", Scope::any())
        .grant("fs-write", Scope::any())
        .grant("events", Scope::any());

    let id = host.app.plugin(starved);

    let Some(FiberState::Failed(reason)) = host.app.state(id) else {
        panic!("the add-on should have failed to activate");
    };
    assert!(reason.contains("fuel"), "{reason}");
    // Depending on the component build, even instantiation can use up the budget.
    let trapped = topics(&host.app, "add-on/trapped");
    assert_eq!(trapped.len(), 1, "{reason}");
    let trap: serde_json::Value = serde_json::from_str(&trapped[0]).unwrap();
    assert_eq!(trap["add-on"], "skills");
    assert_eq!(trap["traps"], 1);
    assert!(trap["reason"].as_str().unwrap().contains("fuel"), "{trap}");
    assert_eq!(topics(&host.app, "add-on/restarted"), Vec::<String>::new());
}

#[test]
fn bytes_that_are_not_an_add_on_are_rejected() {
    let runtime = WasmRuntime::new().unwrap();

    assert!(runtime.load_bytes("junk", b"not wasm").is_err());
    assert!(
        runtime
            .load("/no/such/add-on.wasm")
            .unwrap_err()
            .to_string()
            .starts_with("cannot read `/no/such/add-on.wasm`")
    );
}

/// The output of the testbed's `probe`, as JSON.
fn probe(host: &Host) -> Result<serde_json::Value, Box<dyn Error>> {
    Ok(serde_json::from_str(
        &host.tools.call("testbed__probe", "{}")?.to_text(),
    )?)
}

#[test]
fn log_clock_and_random_answer_within_their_grants() {
    let dir = scratch("host-calls");
    let mut host = host(&dir).unwrap();
    let testbed = load("testbed", &dir)
        .unwrap()
        .grant("log", Scope::any())
        .grant("clock", Scope::any())
        .grant("random", Scope::any())
        .grant("tools", Scope::none())
        .grant("state", Scope::none())
        .grant("service", Scope::none())
        .grant("events", Scope::none())
        .grant("add-ons", Scope::none())
        .grant("llm", Scope::none())
        .grant("secret", Scope::none())
        .grant("http", Scope::none())
        .grant("log-read", Scope::none())
        .grant("session", Scope::none());
    assert_eq!(
        testbed.requires(),
        [
            "events", "log", "clock", "random", "tools", "state", "service", "add-ons", "llm",
            "secret", "http", "log-read", "session"
        ]
    );
    host.app.plugin(testbed);
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();

    let first = probe(&host).unwrap();
    let second = probe(&host).unwrap();

    assert_eq!(first["logged"], true);
    let seconds = first["now"][0].as_u64().unwrap();
    assert!((before..before + 60).contains(&seconds), "{first}");
    assert_eq!(first["monotonic"], true);
    let random = first["random"].as_str().unwrap();
    assert_eq!(random.len(), 32);
    assert_ne!(first["random"], second["random"]);
    // The log line is on the stream under the add-on's name.
    let logged = host.app.events().matching(&Pattern::new("plugin/log"));
    assert_eq!(logged.len(), 2);
    assert_eq!(logged[0].source.to_string(), "plugin:testbed");
    assert_eq!(
        logged[0].payload,
        r#"{"level":"info","message":"probing the host","truncated":false}"#
    );
}

#[test]
fn log_clock_and_random_are_scoped_like_any_capability() {
    let dir = scratch("host-calls-denied");
    let mut host = host(&dir).unwrap();
    let testbed = load("testbed", &dir)
        .unwrap()
        .grant("log", Scope::none().allow("error"))
        .grant("clock", Scope::none().allow("monotonic"))
        .grant("random", Scope::none())
        .grant("tools", Scope::none())
        .grant("state", Scope::none())
        .grant("service", Scope::none())
        .grant("events", Scope::none())
        .grant("add-ons", Scope::none())
        .grant("llm", Scope::none())
        .grant("secret", Scope::none())
        .grant("http", Scope::none())
        .grant("log-read", Scope::none())
        .grant("session", Scope::none());
    host.app.plugin(testbed);

    let probed = probe(&host).unwrap();

    assert_eq!(
        probed["logged"]["denied"],
        "capability `log` does not cover `info`"
    );
    assert_eq!(
        probed["now"]["denied"],
        "capability `clock` does not cover `wall`"
    );
    assert_eq!(probed["monotonic"], true);
    assert_eq!(
        probed["random"]["denied"],
        "capability `random` does not cover `secure`"
    );
    assert_eq!(topics(&host.app, "plugin/log").len(), 0);
    assert_eq!(topics(&host.app, "capability/denied").len(), 3);
}

fn restartable(dir: &Path, restarts: u32) -> Result<WasmAddOn, WasmError> {
    Ok(WasmRuntime::new()?
        .with_root(dir)
        .with_limits(Limits {
            restarts,
            ..Limits::default()
        })
        .load(add_on("testbed"))?
        .grant("log", Scope::any())
        .grant("clock", Scope::any())
        .grant("random", Scope::any())
        .grant("tools", Scope::none())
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
fn a_trapped_add_on_starts_again_from_fresh_memory_on_its_next_call() {
    let dir = scratch("restart");
    let mut host = host(&dir).unwrap();
    host.app.plugin(restartable(&dir, 3).unwrap());
    assert_eq!(
        host.tools.call("testbed__count", "{}").unwrap().to_text(),
        "1"
    );
    assert_eq!(
        host.tools.call("testbed__count", "{}").unwrap().to_text(),
        "2"
    );

    let trapped = host.tools.call("testbed__trap", "{}");

    assert!(
        matches!(&trapped, Err(ToolError::Failed(reason)) if reason.contains("trapped")),
        "{trapped:?}"
    );
    assert_eq!(topics(&host.app, "add-on/restarted").len(), 0);
    // The next call finds a new instance, with its registrations intact and its memory new.
    assert_eq!(
        host.tools.call("testbed__count", "{}").unwrap().to_text(),
        "1"
    );
    assert_eq!(
        topics(&host.app, "add-on/restarted"),
        [r#"{"add-on":"testbed","attempt":1}"#]
    );
    assert_eq!(
        topics(&host.app, "add-on/trapped").len(),
        1,
        "{:?}",
        topics(&host.app, "add-on/trapped")
    );
}

#[test]
fn an_add_on_that_keeps_trapping_is_stopped_until_reloaded() {
    let dir = scratch("restart-limit");
    let mut host = host(&dir).unwrap();
    let id = host.app.plugin(restartable(&dir, 1).unwrap());

    host.tools.call("testbed__trap", "{}").unwrap_err();
    host.tools.call("testbed__trap", "{}").unwrap_err();
    let stopped = host.tools.call("testbed__count", "{}").unwrap_err();

    assert_eq!(
        stopped.to_string(),
        "tool failed: add-on `testbed` was stopped after trapping 2 times and must be reloaded"
    );
    assert_eq!(topics(&host.app, "add-on/restarted").len(), 1);
    assert_eq!(
        topics(&host.app, "add-on/stopped"),
        [r#"{"add-on":"testbed","traps":2}"#]
    );

    // Reloading applies the add-on afresh, with a new count of traps.
    host.app.reload(id).unwrap();
    assert_eq!(
        host.tools.call("testbed__count", "{}").unwrap().to_text(),
        "1"
    );
}

#[test]
fn effective_settings_belong_to_the_instance_until_disposal() {
    use corduroy_wasm::settings::EffectiveConfig;
    let dir = scratch("policy-report");
    let mut host = host(&dir).unwrap();
    let runtime = WasmRuntime::new()
        .unwrap()
        .with_root(&dir)
        .with_checked_config();
    let approval = runtime
        .load(add_on("approval"))
        .unwrap()
        .named("policy")
        .config(r#"{"deny":["bash"]}"#);
    assert!(approval.config_schema().is_some());
    let id = host.app.plugin(approval);
    let other = runtime.load(add_on("approval")).unwrap().named("second");
    assert!(other.config_schema().is_some());
    host.app.plugin(other);
    let report = EffectiveConfig::get(&host.app, "policy").unwrap();
    assert_eq!(
        report.value(),
        &serde_json::json!({"mode":"smart","allow":[],"deny":["bash"]})
    );
    assert!(EffectiveConfig::get(&host.app, "approval").is_err());
    host.app.dispose(id).unwrap();
    assert!(EffectiveConfig::get(&host.app, "policy").is_err());
    let second = EffectiveConfig::get(&host.app, "second").unwrap();
    assert_eq!(
        second.value(),
        &serde_json::json!({"mode":"smart","allow":[],"deny":[]})
    );
}

#[test]
fn a_guest_reporting_an_undeclared_field_cannot_install_its_gate() {
    let dir = scratch("policy-mismatch");
    let mut host = host(&dir).unwrap();
    // Change only the declaration. Empty input still passes, but the real
    // activation result will include the original field.
    let mut bytes = fs::read(add_on("approval")).unwrap();
    let offset = wasmparser::Parser::new(0)
        .parse_all(&bytes)
        .find_map(|part| match part.unwrap() {
            wasmparser::Payload::CustomSection(section)
                if section.name() == "corduroy.config.v1" =>
            {
                usize::try_from(section.data_offset()).ok()
            }
            _ => None,
        })
        .unwrap();
    let needle = br#""allow":{"#;
    let pos = offset
        + bytes[offset..]
            .windows(needle.len())
            .position(|s| s == needle)
            .unwrap();
    bytes[pos..pos + needle.len()].copy_from_slice(br#""other":{"#);
    let runtime = WasmRuntime::new().unwrap().with_root(&dir);
    let unchecked = runtime.load_bytes("unchecked", &bytes).unwrap();
    assert!(unchecked.config_schema().is_none());
    let approval = runtime
        .with_checked_config()
        .load_bytes("policy", &bytes)
        .unwrap();
    let id = host.app.plugin(approval);
    assert!(
        matches!(host.app.state(id), Some(FiberState::Failed(reason))
        if reason.contains("reported invalid settings") && reason.contains("allow")),
        "{:?}",
        host.app.state(id)
    );
    assert_eq!(host.gates.names(), Vec::<String>::new());
    assert!(corduroy_wasm::settings::EffectiveConfig::get(&host.app, "policy").is_err());
}
