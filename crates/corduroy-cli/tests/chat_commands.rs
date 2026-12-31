//! Chat commands the shipped add-ons offer (a prototype: H21; X47): a prompt kept in a file
//! (`saved-prompts`), the mode of the approval gate (`/mode`) and a summary the person asks
//! for (`/compact`). The model is a fake endpoint on the
//! loopback interface; the add-ons are built with `cargo add-ons`.

#[path = "support/chat.rs"]
pub mod chat;

use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use corduroy_cli::command::{Console, run_on};
use corduroy_std::Standard;
use corduroy_test_support::{add_on, scratch};
use serde_json::{Value, json};

use crate::chat::{agent_file, answer, model, tool_call};

/// Run the command in `workspace`, `typed` being what is typed, and return what it wrote.
fn corduroy(workspace: &Path, args: &[&str], typed: &str) -> Result<String, String> {
    let written = Arc::new(Mutex::new(Vec::new()));
    let console = Console {
        input: Box::new(std::io::Cursor::new(typed.as_bytes().to_vec())),
        out: Arc::<Mutex<Vec<u8>>>::clone(&written),
        err: Arc::<Mutex<Vec<u8>>>::clone(&written),
        piped: false,
        hidden: false,
    };
    let workspace = workspace.display().to_string();
    let args = ["--workspace", &workspace]
        .into_iter()
        .chain(args.iter().copied())
        .map(str::to_owned);
    let _code = run_on(&Standard::new(), args, console)?;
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
        &workspace,
        &[],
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

/// The testbed as the add-on `bed`, which may call any service and provides `provides`.
fn bed(provides: &str) -> String {
    format!(
        "[[add-ons]]\nname = \"bed\"\npath = \"{}\"\n\
         config = {{ prefix = \"bed_\", provides = [{provides}] }}\n\
         grants = {{ service = \"*\", events = [], log = [], clock = [], random = [], \
         tools = [], state = [], add-ons = [], llm = [], secret = [], http = [], \
         log-read = [], session = [] }}\n",
        add_on("testbed").display()
    )
}

/// The table that turns the switch on.
const ON: &str = "[experimental]\nchat_commands = true\n";

#[test]
fn the_person_changes_the_approval_mode_and_an_add_on_cannot() {
    let workspace = scratch("cli-chat-commands-mode");
    let write = json!({"path": "gate.txt", "content": "mended"});
    let relay = json!({
        "service": "chat-commands/approval", "method": "call",
        "payload": json!({"name": "mode", "rest": "chat"}).to_string(),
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
    let more = format!("{}{ON}", bed(""));
    fs::write(workspace.join("corduroy.toml"), agent(address, &more)).unwrap();

    let said = corduroy(
        &workspace,
        &[],
        "/help\n/mode\n/mode chat\nwrite it\n/mode sideways\n/mode auto\nclose it yourself\n\
         write it now\n/exit\n",
    )
    .unwrap();

    for line in [
        "/mode [auto|smart|approve|chat]  say which tool calls ask you, or change it (approval)",
        "auto: every tool runs\n",
        "chat: no tool runs, until corduroy ends",
        "! /mode (approval): a mode is one of auto, smart, approve, chat",
        "auto: every tool runs, until corduroy ends",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
    let seen = seen.lock().unwrap().clone();
    let results = |request: &Value| request["messages"].to_string();
    assert!(results(&seen[1]).contains("tools are switched off"));
    assert!(results(&seen[3]).contains("a chat command is the person's to type"));
    // What the add-on asked changed nothing: the mode is still the person's.
    assert_eq!(
        fs::read_to_string(workspace.join("gate.txt")).unwrap(),
        "mended"
    );
    let came: Vec<Value> = recorded(&workspace, "session/typed")
        .unwrap()
        .iter()
        .map(|event| payload(event)["came"].clone())
        .collect();
    assert_eq!(came, ["shown", "shown", "failed", "shown"]);
}

#[test]
fn the_person_asks_for_a_summary_which_is_made_before_the_next_request_and_once() {
    let workspace = scratch("cli-chat-commands-compact");
    let (address, seen) = model(vec![
        answer("It creaks."),
        answer("They spoke of a gate."),
        answer("Oil it."),
        answer("Yes."),
    ])
    .unwrap();
    let more = format!(
        "[[add-ons]]\nname = \"compact\"\npath = \"{}\"\n\
         config = {{ model = \"fake/fake-model\" }}\ngrants = {{ llm = \"fake/fake-model\" }}\n{ON}",
        add_on("compact").display()
    );
    fs::write(workspace.join("corduroy.toml"), agent(address, &more)).unwrap();

    let said = corduroy(
        &workspace,
        &[],
        "how is the old gate\n/compact now\n/compact\nwhat now\nis that all\n/exit\n",
    )
    .unwrap();

    assert!(
        said.contains("! /compact (compact): nothing is typed after it"),
        "{said}"
    );
    assert!(
        said.contains("summarized before the agent's next request"),
        "{said}"
    );
    let seen = seen.lock().unwrap().clone();
    let sent = |at: usize| seen[at]["messages"].to_string();
    assert!(
        sent(1).contains("Condense this conversation"),
        "{}",
        sent(1)
    );
    assert!(sent(2).contains("They spoke of a gate."), "{}", sent(2));
    assert!(!sent(2).contains("how is the old gate"), "{}", sent(2));
    // The one after is asked with no summary made again.
    assert_eq!(seen.len(), 4);
    assert!(sent(3).contains("is that all"), "{}", sent(3));
}

#[test]
fn an_add_on_offers_commands_under_its_own_name_and_no_other() {
    let (address, _seen) = model(Vec::new()).unwrap();
    let wrote = |scratched: &str, provides: &str, args: &[&str]| {
        let workspace = scratch(scratched);
        let more = format!("{}{ON}", bed(provides));
        fs::write(workspace.join("corduroy.toml"), agent(address, &more)).unwrap();
        corduroy(&workspace, args, "/help\n/exit\n")
    };

    // The testbed answers every method with the call it was given, which is no list.
    let said = wrote("cli-chat-commands-own", "\"chat-commands\"", &[]).unwrap();
    assert!(
        said.contains("! the commands of bed could not be read"),
        "{said}"
    );
    // One that names another's does not start, so no run is driven, and `check` says why.
    let said = wrote(
        "cli-chat-commands-others",
        "\"chat-commands/approval\"",
        &["check"],
    )
    .unwrap();
    assert!(
        said.contains("it provides `chat-commands/approval`, and an add-on offers"),
        "{said}"
    );
}

#[test]
fn two_gates_of_one_add_on_start_as_ever_and_each_has_its_mode() {
    let workspace = scratch("cli-chat-commands-twice");
    let (address, _seen) = model(Vec::new()).unwrap();
    let strict = format!(
        "[[add-ons]]\nname = \"strict\"\npath = \"{}\"\nconfig = {{ mode = \"approve\" }}\n",
        add_on("approval").display()
    );
    let wrote = |table: &str| {
        let more = format!("{strict}{table}");
        fs::write(workspace.join("corduroy.toml"), agent(address, &more)).unwrap();
        corduroy(
            &workspace,
            &[],
            "/mode\n/strict/mode\n/approval/mode\n/exit\n",
        )
    };

    let said = wrote("").unwrap();
    assert!(!said.contains("failed"), "{said}");
    assert!(said.contains("unknown command /mode"), "{said}");

    let said = wrote(ON).unwrap();
    for line in [
        "/mode is offered by several: /approval/mode, /strict/mode",
        "approve: every tool asks you\n",
        "auto: every tool runs\n",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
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

    let said = corduroy(&workspace, &[], "/help\n/look\n/exit\n").unwrap();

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
