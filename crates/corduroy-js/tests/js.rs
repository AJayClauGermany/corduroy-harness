//! The prototype add-on host that is not WebAssembly (F7; X36), held to the same checks
//! as the reference one, and to what a sandbox must take away.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use corduroy_add_on::{AddOnHost, Load, RESTARTED, STOPPED, TRAPPED};
use corduroy_conformance::add_on::{Probe, check};
use corduroy_core::call::{self, Serve};
use corduroy_core::{
    App, EventStream, FiberState, GATES, Gates, Query, SessionId, TOOLS, ToolError, Tools,
};
use corduroy_js::{JsHost, Limits};
use corduroy_test_support::scratch;
use serde_json::{Value, json};

// QuickJS also applies the call deadline while loading and activating the script.
// Leave room for scheduling delays on busy runners. Only `spin` should time out.
const SPIN_LIMITS: Limits = Limits::new(Duration::from_secs(1), 64 << 20, 1);

fn script(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/add-ons")
        .join(name)
}

#[test]
fn it_keeps_every_rule_the_reference_add_on_host_keeps() {
    let dir = scratch("js-conformance");
    let protected = dir.join("granted").join("protected.txt");
    let host = JsHost::new(&dir).protect(&protected);
    let probe = Probe::new(script("probe.js"), "read").protected(&protected);
    assert_eq!(check(&host, &probe, &dir), []);
}

/// What [`loaded`] gives: the tree, its tools, its events, and the add-on's state.
type Tree = (App, Arc<Tools>, Arc<EventStream>, Option<FiberState>);

/// A tree with the tools registry, and the add-on at `name` loaded by `host` in it.
fn loaded(host: &JsHost, name: &str) -> Result<Tree, String> {
    let events = Arc::new(EventStream::new());
    let tools = Arc::new(Tools::new());
    let mut app = App::with_events(Arc::clone(&events));
    app.provide(TOOLS, Arc::clone(&tools))
        .map_err(|error| error.to_string())?;
    app.provide(GATES, Arc::new(Gates::new()))
        .map_err(|error| error.to_string())?;
    let loaded = host.load(Load::new("odd", script(name)))?;
    let id = app.plugin(loaded.plugin);
    let state = app.state(id).cloned();
    Ok((app, tools, events, state))
}

#[test]
fn the_clock_and_randomness_are_capabilities_and_not_there_unless_granted() {
    let host = JsHost::new(scratch("js-reach"));
    let (_app, tools, _events, state) = loaded(&host, "odd.js").unwrap();
    assert_eq!(state, Some(FiberState::Active));
    let reached = tools.get("odd__reach").unwrap().call("{}").unwrap();
    let reached: Value = serde_json::from_str(&reached.to_text()).unwrap();
    assert_eq!(
        reached,
        json!({"date": "undefined", "random": "undefined", "host": [], "os": "undefined",
               "std": "undefined"})
    );
    // What is not text comes back as JSON.
    let echoed = tools.get("odd__echo").unwrap().call("{\"a\":1}").unwrap();
    assert_eq!(echoed.to_text(), "{\"said\":{\"a\":1}}");
}

#[test]
fn a_call_that_runs_too_long_traps_and_the_add_on_is_stopped_after_its_restarts() {
    let host = JsHost::new(scratch("js-spin")).limits(SPIN_LIMITS);
    let (_app, tools, events, state) = loaded(&host, "odd.js").unwrap();
    assert_eq!(state, Some(FiberState::Active));
    let spin = tools.get("odd__spin").unwrap();
    let spin_until_timeout = || {
        let error = spin.call("{}").unwrap_err();
        assert!(
            matches!(&error, ToolError::Failed(why) if why.contains("ran past its")),
            "{error}"
        );
    };
    spin_until_timeout();
    // Started again, it answers.
    assert!(tools.get("odd__echo").unwrap().call("{}").is_ok());
    spin_until_timeout();
    let stopped = tools.get("odd__echo").unwrap().call("{}").unwrap_err();
    assert!(stopped.to_string().contains("stopped"), "{stopped}");
    let topics: Vec<String> = events
        .read(&Query::first(100).topics("add-on/*"))
        .unwrap()
        .into_iter()
        .map(|event| event.topic)
        .collect();
    assert_eq!(topics, [TRAPPED, RESTARTED, TRAPPED, STOPPED]);
}

#[test]
fn a_stop_ends_the_call_and_what_the_call_raised_belongs_to_its_session() {
    let host = JsHost::new(scratch("js-stop"));
    let (_app, tools, events, _state) = loaded(&host, "odd.js").unwrap();
    let spin = tools.get("odd__spin").unwrap();
    let flag = Arc::new(AtomicBool::new(false));
    let stopping = Arc::clone(&flag);
    let asks = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        call::stop(&stopping);
    });
    let session = SessionId::new("s1");
    let (stopped, _waits) = Serve::session(session.clone())
        .call("c1")
        .stopped_by(flag)
        .run(|| spin.call("{}"));
    asks.join().unwrap();
    let stopped = stopped.unwrap_err().to_string();
    assert!(stopped.contains("stopped"), "{stopped}");
    // A stop is no trap: nothing was recorded, and the add-on answers.
    let recorded = events.read(&Query::first(100).topics("add-on/*")).unwrap();
    assert_eq!(recorded, []);
    assert!(tools.get("odd__echo").unwrap().call("{}").is_ok());

    // A trap while serving the session is recorded for it.
    let host = JsHost::new(scratch("js-session")).limits(SPIN_LIMITS);
    let (_app, tools, events, state) = loaded(&host, "odd.js").unwrap();
    assert_eq!(state, Some(FiberState::Active));
    let spin = tools.get("odd__spin").unwrap();
    let (trapped, _waits) = Serve::session(session.clone()).run(|| spin.call("{}"));
    assert!(trapped.is_err());
    let recorded = events.read(&Query::first(100).topics(TRAPPED)).unwrap();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].session.as_ref(), Some(&session));
}

#[test]
fn an_add_on_that_asks_for_what_this_host_lacks_is_refused_when_loaded() {
    let dir = scratch("js-lacks");
    let asks = dir.join("asks.js");
    std::fs::write(
        &asks,
        "var addOn = { requires: [\"kernel\"], activate() { return {}; } };",
    )
    .unwrap();
    let refused = JsHost::new(&dir)
        .load(Load::new("asks", &asks))
        .unwrap_err();
    assert!(refused.contains("does not have"), "{refused}");
    std::fs::write(
        &asks,
        "var addOn = { requires: [\"shell\"], activate() { return {}; } };",
    )
    .unwrap();
    let refused = JsHost::new(&dir)
        .load(Load::new("asks", &asks))
        .unwrap_err();
    assert!(refused.contains("no capability"), "{refused}");
}
