//! Chat commands a plugin offers (a prototype: H21; X47): a prompt kept in a file, through
//! the add-on `saved-prompts`, and, as extensions of this test's, a guard whose mode the
//! person changes and a summary the person asks for. The model is a fake endpoint on the
//! loopback interface; the add-ons are built with `cargo add-ons`.

#[path = "support/chat.rs"]
pub mod chat;

use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use corduroy_cli::command::{Console, run_on};
use corduroy_harness::core::{
    CallError, GATES, Gate, Gates, Plugin, SERVICES, Service, Services, TOOL_CALL, Verdict,
    plugin_fn,
};
use corduroy_std::{Extensions, Standard};
use corduroy_test_support::{add_on, scratch};
use serde_json::{Value, json};

use crate::chat::{agent_file, answer, model, tool_call};

/// Run the command in `workspace` with the parts of `standard`, `typed` being what is typed,
/// and return what it wrote.
fn corduroy(standard: &Standard, workspace: &Path, typed: &str) -> Result<String, String> {
    let written = Arc::new(Mutex::new(Vec::new()));
    let console = Console {
        input: Box::new(std::io::Cursor::new(typed.as_bytes().to_vec())),
        out: Arc::<Mutex<Vec<u8>>>::clone(&written),
        err: Arc::<Mutex<Vec<u8>>>::clone(&written),
        piped: false,
        hidden: false,
    };
    let args = ["--workspace".to_owned(), workspace.display().to_string()];
    let _code = run_on(standard, args.into_iter(), console)?;
    let written = written.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(String::from_utf8_lossy(&written).into_owned())
}

/// The agent of the binary's other tests, asking the fake model at `address`, the approval
/// gate letting everything run, with `more` after it.
fn agent(address: SocketAddr, more: &str) -> String {
    let add_ons = add_on("approval")
        .parent()
        .map(Path::to_owned)
        .unwrap_or_default();
    let file = agent_file(address, &add_ons).replace("mode = \"smart\"", "mode = \"auto\"");
    format!("{file}\n{more}")
}

/// The entry of the add-on `saved-prompts`, its directory `prompts` in the workspace.
fn saved_prompts() -> String {
    format!(
        "[[add-ons]]\nname = \"saved-prompts\"\npath = \"{}\"\nconfig = {{ dir = \"prompts\" }}\n\
         grants = {{ fs-read = [\"{{workspace}}/prompts\", \"{{workspace}}/prompts/**\"] }}\n",
        add_on("saved-prompts").display()
    )
}

/// The events of `topic` in the log of `workspace`, each its line of the file.
fn recorded(workspace: &Path, topic: &str) -> std::io::Result<Vec<Value>> {
    let log = fs::read_to_string(workspace.join(".corduroy/log.jsonl"))?;
    let mut found = Vec::new();
    for line in log.lines() {
        let line: Value = serde_json::from_str(line)?;
        collect(&line, topic, &mut found);
    }
    Ok(found)
}

/// Put every object of `value` whose `topic` is `topic` in `found`.
fn collect(value: &Value, topic: &str, found: &mut Vec<Value>) {
    match value {
        Value::Object(fields) => {
            if fields.get("topic").and_then(Value::as_str) == Some(topic) {
                found.push(value.clone());
            }
            for inner in fields.values() {
                collect(inner, topic, found);
            }
        }
        Value::Array(items) => {
            for inner in items {
                collect(inner, topic, found);
            }
        }
        _ => {}
    }
}

/// The payload of `event`, whether the log holds it as JSON or as text.
fn payload(event: &Value) -> Value {
    match event.get("payload") {
        Some(Value::String(text)) => serde_json::from_str(text).unwrap_or(Value::Null),
        Some(other) => other.clone(),
        None => Value::Null,
    }
}

/// What the person last said in the request `sent`.
fn last_said(sent: &Value) -> String {
    sent.get("messages")
        .and_then(Value::as_array)
        .and_then(|messages| {
            messages
                .iter()
                .rfind(|message| message.get("role").and_then(Value::as_str) == Some("user"))
        })
        .and_then(|message| Some(message.get("content")?.to_string()))
        .unwrap_or_default()
}

/// A guard at `tool/call` that lets no tool named `write` run until the person types
/// `/mode auto`, and lets nobody else change that.
fn mode(name: &str) -> impl Plugin + 'static {
    let name = name.to_owned();
    plugin_fn(name.clone(), &[GATES, SERVICES], move |ctx| {
        let open = Arc::new(AtomicBool::new(false));
        let asked = Arc::clone(&open);
        let gate: Arc<dyn Gate> = Arc::new(move |point: &str, request: &str| {
            let request: Value = serde_json::from_str(request).ok()?;
            let held = point == TOOL_CALL
                && request.get("tool").and_then(Value::as_str) == Some("write")
                && !asked.load(Ordering::SeqCst);
            held.then(|| Verdict::Deny("the mode is `read`".to_owned()))
        });
        ctx.injected::<Gates>(GATES)?
            .register(ctx, name.clone(), gate)?;
        let service: Arc<dyn Service> =
            Arc::new(move |caller: &str, method: &str, payload: &str| {
                if caller != "user" {
                    return Err(CallError::Denied(format!("{caller} is not the person")));
                }
                if method == "list" {
                    let list = json!([
                        {"name": "mode", "args": "auto|read", "does": "say what may run"},
                        {"name": "tools", "does": "say which tools it holds"},
                    ]);
                    return Ok(list.to_string());
                }
                let asked: Value = serde_json::from_str(payload).unwrap_or(Value::Null);
                match asked.get("rest").and_then(Value::as_str) {
                    Some(mode @ ("auto" | "read")) => {
                        open.store(mode == "auto", Ordering::SeqCst);
                        Ok(json!({"show": format!("the mode is now {mode}")}).to_string())
                    }
                    _ => Err(CallError::InvalidInput("a mode is auto or read".to_owned())),
                }
            });
        ctx.injected::<Services>(SERVICES)?.register(
            ctx,
            format!("chat-commands/{name}"),
            service,
        )?;
        Ok(())
    })
}

/// The `compaction` service, due only once the person typed `/compact`.
fn compact(name: &str) -> impl Plugin + 'static {
    let name = name.to_owned();
    plugin_fn(name.clone(), &[SERVICES], move |ctx| {
        let due = Arc::new(AtomicBool::new(false));
        let services = ctx.injected::<Services>(SERVICES)?;
        let asked = Arc::clone(&due);
        let summary: Arc<dyn Service> = Arc::new(move |_: &str, method: &str, _: &str| {
            Ok::<_, CallError>(match method {
                "due" => json!({"due": asked.swap(false, Ordering::SeqCst)}).to_string(),
                _ => json!({"summary": "They spoke of a gate."}).to_string(),
            })
        });
        services.register(ctx, "compaction", summary)?;
        let typed: Arc<dyn Service> = Arc::new(move |_: &str, method: &str, _: &str| {
            Ok::<_, CallError>(if method == "list" {
                json!([{"name": "compact", "does": "summarize the conversation"}]).to_string()
            } else {
                due.store(true, Ordering::SeqCst);
                json!({"show": "summarized before your next message"}).to_string()
            })
        });
        services.register(ctx, format!("chat-commands/{name}"), typed)?;
        Ok(())
    })
}

/// The standard parts, with those two extensions.
fn standard() -> Standard {
    Standard::new().with_kinds(
        &Extensions::none()
            .kind("mode", |asked| Ok(Box::new(mode(asked.name))))
            .kind("compact", |asked| Ok(Box::new(compact(asked.name)))),
    )
}

#[test]
fn a_prompt_kept_in_a_file_is_typed_as_a_command() {
    let workspace = scratch("cli-chat-commands-prompts");
    let (address, seen) = model(vec![answer("It hangs well."), answer("As before.")]).unwrap();
    fs::create_dir(workspace.join("prompts")).unwrap();
    let write = |name: &str, text: &str| fs::write(workspace.join("prompts").join(name), text);
    write(
        "look-over.md",
        "---\ndescription: Looks something over\nargument-hint: <what>\n---\nLook over $ARGUMENTS.",
    )
    .unwrap();
    write("help.md", "Help me.").unwrap();
    write("Not A Name.md", "x").unwrap();
    let more = format!("{}[experimental]\nchat_commands = true\n", saved_prompts());
    fs::write(workspace.join("corduroy.toml"), agent(address, &more)).unwrap();

    let said = corduroy(
        &Standard::new(),
        &workspace,
        "/help\n/look-over the gate\n/saved-prompts/help\n/lookover\n/exit\n",
    )
    .unwrap();

    for line in [
        "/look-over <what>  Looks something over (saved-prompts)",
        // The command has a `/help` of its own, which nothing takes the place of.
        "/saved-prompts/help  Help me. (saved-prompts)",
        "› Look over the gate.",
        "It hangs well.",
        "unknown command /lookover; /help lists them",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
    assert!(!said.contains("Not A Name"), "{said}");
    let sent = seen.lock().unwrap().clone();
    assert!(last_said(&sent[0]).contains("Look over the gate."));
    assert!(last_said(&sent[1]).contains("Help me."));
    // The log says who typed, which plugin answered, and that the message after it is its.
    let typed = recorded(&workspace, "session/typed").unwrap();
    assert_eq!(typed.len(), 2, "{typed:?}");
    assert_eq!(typed[0]["source"], "user");
    assert_eq!(
        payload(&typed[0]),
        json!({
            "plugin": "saved-prompts", "command": "look-over", "rest": "the gate",
            "came": "said",
        })
    );
    let messages = recorded(&workspace, "message").unwrap();
    let ids = |event: &Value| event["id"].as_u64().unwrap();
    let after = messages
        .iter()
        .find(|message| ids(message) > ids(&typed[0]))
        .unwrap();
    assert_eq!(after["source"], "user");
}

#[test]
fn the_person_changes_a_guards_mode_and_an_add_on_cannot() {
    let workspace = scratch("cli-chat-commands-mode");
    let write = json!({"path": "gate.txt", "content": "mended"});
    let relay = json!({
        "service": "chat-commands/mode", "method": "call",
        "payload": json!({"name": "mode", "rest": "auto"}).to_string(),
    });
    let (address, seen) = model(vec![
        tool_call("write", &write),
        answer("I may not."),
        tool_call("bed__bed_relay", &relay),
        answer("Nor that."),
        tool_call("write", &write),
        answer("Written."),
    ])
    .unwrap();
    let more = format!(
        "[[add-ons]]\nname = \"bed\"\npath = \"{}\"\nconfig = {{ prefix = \"bed_\" }}\n\
         grants = {{ service = \"*\", events = [], log = [], clock = [], random = [], \
         tools = [], state = [], add-ons = [], llm = [], secret = [], http = [], \
         log-read = [], session = [] }}\n[extensions.mode]\nkind = \"mode\"\n\
         [experimental]\nchat_commands = true\n",
        add_on("testbed").display()
    );
    fs::write(workspace.join("corduroy.toml"), agent(address, &more)).unwrap();

    let said = corduroy(
        &standard(),
        &workspace,
        "/help\nwrite it\nopen it yourself\n/mode sideways\n/mode auto\nwrite it now\n/exit\n",
    )
    .unwrap();

    for line in [
        "/mode auto|read  say what may run (mode)",
        "/mode/tools  say which tools it holds (mode)",
        "! /mode (mode): a mode is auto or read",
        "the mode is now auto",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
    let seen = seen.lock().unwrap().clone();
    let results = |request: &Value| request["messages"].to_string();
    assert!(results(&seen[1]).contains("the mode is `read`"));
    assert!(results(&seen[3]).contains("bed is not the person"));
    assert_eq!(
        fs::read_to_string(workspace.join("gate.txt")).unwrap(),
        "mended"
    );
    let came: Vec<Value> = recorded(&workspace, "session/typed")
        .unwrap()
        .iter()
        .map(|event| payload(event)["came"].clone())
        .collect();
    assert_eq!(came, ["failed", "shown"]);
}

#[test]
fn the_person_asks_for_a_summary_which_is_made_before_the_next_request() {
    let workspace = scratch("cli-chat-commands-compact");
    let (address, seen) = model(vec![answer("It creaks."), answer("Oil it.")]).unwrap();
    let more = "[extensions.compact]\nkind = \"compact\"\n[experimental]\nchat_commands = true\n";
    fs::write(workspace.join("corduroy.toml"), agent(address, more)).unwrap();

    let said = corduroy(
        &standard(),
        &workspace,
        "how is the old gate\n/compact\nwhat now\n/exit\n",
    )
    .unwrap();

    assert!(
        said.contains("summarized before your next message"),
        "{said}"
    );
    let sent = seen.lock().unwrap()[1]["messages"].to_string();
    assert!(sent.contains("They spoke of a gate."), "{sent}");
    assert!(!sent.contains("how is the old gate"), "{sent}");
}

/// A gap (X47): only a loop is held to its plugin's own name, so an add-on can offer
/// commands in the name of a plugin that offers none.
#[test]
fn as_it_stands_an_add_on_can_offer_commands_under_another_plugins_name() {
    let workspace = scratch("cli-chat-commands-name");
    let (address, _seen) = model(Vec::new()).unwrap();
    // The testbed answers every method with the call it was given, which is no list.
    let more = format!(
        "[[add-ons]]\nname = \"bed\"\npath = \"{}\"\n\
         config = {{ prefix = \"bed_\", provides = [\"chat-commands/approval\"] }}\n\
         grants = {{ service = [], events = [], log = [], clock = [], random = [], \
         tools = [], state = [], add-ons = [], llm = [], secret = [], http = [], \
         log-read = [], session = [] }}\n[experimental]\nchat_commands = true\n",
        add_on("testbed").display()
    );
    fs::write(workspace.join("corduroy.toml"), agent(address, &more)).unwrap();

    let said = corduroy(&Standard::new(), &workspace, "/help\n/exit\n").unwrap();

    assert!(
        said.contains("! the commands of approval could not be read"),
        "{said}"
    );
}

#[test]
fn without_the_switch_what_a_plugin_offers_cannot_be_typed() {
    let workspace = scratch("cli-chat-commands-off");
    let (address, _seen) = model(Vec::new()).unwrap();
    fs::create_dir(workspace.join("prompts")).unwrap();
    fs::write(workspace.join("prompts/look.md"), "Look.").unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent(address, &saved_prompts()),
    )
    .unwrap();

    let said = corduroy(&Standard::new(), &workspace, "/help\n/look\n/exit\n").unwrap();

    assert!(!said.contains("saved-prompts"), "{said}");
    assert!(
        said.contains("unknown command /look; /help lists them"),
        "{said}"
    );
    assert_eq!(
        recorded(&workspace, "session/typed").unwrap(),
        Vec::<Value>::new()
    );
}
