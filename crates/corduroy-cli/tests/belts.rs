//! Tool belts (a prototype: H20; X46): add-ons and MCP servers turned on together by one
//! word of the agent file, put in place before the next run while the agent is up. The MCP
//! server is a Python script, so this needs `python3`; the add-ons are built with
//! `cargo add-ons`.

#[path = "support/chat.rs"]
pub mod chat;

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use corduroy_cli::agent::{Agent, AgentError, AgentFile, Places, assemble};
use corduroy_cli::belts::Level;
use corduroy_cli::command::{Console, run_on};
use corduroy_std::Standard;
use corduroy_test_support::{add_on, scratch};
use serde_json::{Value, json};

use crate::chat::{agent_file, answer, model, tool_call};

/// The belts `files` (`pi-tools`) and `fixture` (an MCP server), at these levels, as the
/// tables of an agent file.
fn belts(files: &str, fixture: &str) -> String {
    let server =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../corduroy-mcp/tests/fixtures/server.py");
    format!(
        r#"
[experimental.belts.files]
level = "{files}"
tools = {{ look = "pi-tools__read", change = "pi-tools__write" }}

[[experimental.belts.files.add-ons]]
name = "pi-tools"
path = "{pi}"
config = {{ kernel = "shell", tools = ["read", "write", "tree"] }}
grants = {{ kernel = "shell", fs-read = "*", fs-write = "*" }}

[experimental.belts.fixture]
level = "{fixture}"
read_only = ["fixture__where"]

[experimental.belts.fixture.mcp.fixture]
command = "python3"
args = ["{server}"]
"#,
        pi = add_on("pi-tools").display(),
        server = server.display(),
    )
}

/// An agent file that has `search` and those belts, and `more` before them.
fn text(files: &str, fixture: &str, more: &str) -> String {
    format!(
        "provider = \"p\"\nmodel = \"m\"\n[providers.p]\nkind = \"ollama\"\n\
         [kernels.shell]\nkind = \"shell\"\n\
         [[add-ons]]\nname = \"search\"\npath = \"{}\"\ngrants = {{ fs-read = \"*\" }}\n{more}{}",
        add_on("search").display(),
        belts(files, fixture)
    )
}

fn file(files: &str, fixture: &str) -> Result<AgentFile, AgentError> {
    AgentFile::parse(&text(files, fixture, ""))
}

const FILES_READ: [&str; 2] = ["look", "pi-tools__tree"];
const FIXTURE_READ: [&str; 3] = ["fixture__chart", "fixture__echo", "fixture__where"];
const FIXTURE_HELD: [&str; 3] = ["fixture__add", "fixture__fail", "fixture__hang"];
const SEARCH: [&str; 2] = ["search__find", "search__grep"];

/// The tools of `agent` are those of `groups` and no others.
fn has(agent: &Agent, groups: &[&[&str]]) {
    let mut expected: Vec<&str> = groups.concat();
    expected.sort_unstable();
    assert_eq!(agent.harness.tools().names(), expected);
}

#[test]
fn a_level_says_which_of_a_belts_tools_there_are() {
    let places = Places::new(scratch("cli-belts-levels"), None);

    let agent = assemble(&file("read-only", "read-only").unwrap(), &places).unwrap();
    assert!(agent.failed.is_empty(), "{:?}", agent.failed);
    has(&agent, &[&SEARCH, &FILES_READ, &FIXTURE_READ]);

    // What is held back is said, and cannot be called by anything.
    let said: Vec<String> = agent.belts().iter().map(ToString::to_string).collect();
    assert_eq!(
        said,
        [
            "files = read-only: look, pi-tools__tree (held back: change)",
            "fixture = read-only: fixture__chart, fixture__echo, fixture__where (held back: \
             fixture__add, fixture__fail, fixture__hang)",
        ]
    );
    let refused = agent.harness.tools().call("change", "{}").unwrap_err();
    assert!(refused.to_string().contains("change"), "{refused}");
    drop(agent);

    // A belt that is off loads nothing: its server is not started. In a workspace of its own:
    // stopping the first agent's server starts a `kill`, which may hold the log's lock a moment.
    let places = Places::new(scratch("cli-belts-levels-off"), None);
    let agent = assemble(&file("full", "none").unwrap(), &places).unwrap();
    has(&agent, &[&SEARCH, &FILES_READ, &["change"]]);
    assert_eq!(
        agent.belts()[1].to_string(),
        "fixture = none: mcp fixture not loaded"
    );
}

/// A tool that says it only looks and writes would be offered; its add-on can write nothing.
#[test]
fn an_add_on_in_a_read_only_belt_is_granted_no_file_to_write() {
    for (level, granted) in [("read-only", 0), ("full", 1)] {
        let file = file(level, "none").unwrap();
        let pi = file.add_ons.iter().find(|a| a.name == "pi-tools").unwrap();
        assert_eq!(pi.grants["fs-write"].allowed().len(), granted, "{level}");
        assert_eq!(pi.grants["fs-read"].allowed().len(), 1, "{level}");
    }
}

#[test]
fn a_level_changed_in_the_file_is_put_in_place_while_the_agent_is_up() {
    let places = Places::new(scratch("cli-belts-again"), None);
    let standard = Standard::new();
    let agent = assemble(&file("none", "none").unwrap(), &places).unwrap();
    has(&agent, &[&SEARCH]);

    let read = agent
        .read_again(&file("read-only", "full").unwrap(), &places, &standard)
        .unwrap();
    assert_eq!(read.loaded, ["pi-tools", "fixture"]);
    assert_eq!(read.on_restart, Vec::<&str>::new());
    assert!(read.failed.is_empty(), "{:?}", read.failed);
    has(
        &agent,
        &[&SEARCH, &FILES_READ, &FIXTURE_READ, &FIXTURE_HELD],
    );

    // Read again as it is, nothing is loaded again.
    let read = agent
        .read_again(&file("read-only", "full").unwrap(), &places, &standard)
        .unwrap();
    assert!(!read.changed(), "{read:?}");

    // One belt changes and the other stays as it was.
    let read = agent
        .read_again(&file("read-only", "none").unwrap(), &places, &standard)
        .unwrap();
    assert_eq!(read.removed, ["fixture"]);
    assert_eq!(read.loaded, Vec::<String>::new());
    has(&agent, &[&SEARCH, &FILES_READ]);
}

#[test]
fn a_level_changed_for_the_process_holds_until_the_file_says_another() {
    let places = Places::new(scratch("cli-belts-flip"), None);
    let standard = Standard::new();
    let written = file("read-only", "none").unwrap();
    let agent = assemble(&written, &places).unwrap();

    agent.flip("files", Level::Full).unwrap();
    let read = agent.read_again(&written, &places, &standard).unwrap();
    assert_eq!(read.loaded, ["pi-tools"]);
    has(&agent, &[&SEARCH, &FILES_READ, &["change"]]);
    let read = agent.read_again(&written, &places, &standard).unwrap();
    assert!(!read.changed(), "{read:?}");

    let changed = file("none", "none").unwrap();
    agent.read_again(&changed, &places, &standard).unwrap();
    has(&agent, &[&SEARCH]);

    let error = agent.flip("tools", Level::Full).unwrap_err().to_string();
    assert_eq!(
        error,
        "there is no belt `tools`: this agent has files, fixture"
    );
}

/// The approval gate's lists hold names a belt holds back or has off, so that a belt can be
/// turned down with the lists as they are; a name nothing accounts for is still found.
#[test]
fn a_name_on_the_approval_gates_lists_may_wait_in_a_belt() {
    let gate = format!(
        "[[add-ons]]\nname = \"approval\"\npath = \"{}\"\n\
         config = {{ deny = [\"change\", \"fixture__fail\", \"chnage\"], allow = [\"look\"] }}\n",
        add_on("approval").display()
    );
    for (files, fixture) in [
        ("read-only", "read-only"),
        ("none", "none"),
        ("full", "full"),
    ] {
        let file = AgentFile::parse(&text(files, fixture, &gate)).unwrap();
        // A workspace each, as above.
        let places = Places::new(scratch(&format!("cli-belts-lists-{files}")), None);
        let agent = assemble(&file, &places).unwrap();
        let unmatched: Vec<String> = agent.unmatched().into_iter().map(|u| u.name).collect();
        assert_eq!(unmatched, ["chnage"], "{files}, {fixture}");
    }
}

#[test]
fn a_guard_in_a_belt_does_not_start() {
    let places = Places::new(scratch("cli-belts-guard"), None);
    let guard = format!(
        "[experimental.belts.guards]\nlevel = \"full\"\n\
         [[experimental.belts.guards.add-ons]]\nname = \"approval\"\npath = \"{}\"\n",
        add_on("approval").display()
    );
    let file = AgentFile::parse(&text("none", "none", &guard)).unwrap();

    let agent = assemble(&file, &places).unwrap();

    let [refused] = agent.failed.as_slice() else {
        panic!("{:?}", agent.failed);
    };
    assert_eq!(refused.plugin, "approval");
    assert!(refused.reason.contains("outside the belt"), "{refused:?}");
}

#[test]
fn what_is_wrong_with_a_belt_is_said_as_the_file_is_read() {
    let wrong = |more: &str| {
        AgentFile::parse(&text("none", "none", more))
            .unwrap_err()
            .to_string()
    };
    let belt = "[experimental.belts.more]\n";

    let error = wrong(&format!("{belt}level = \"write\"\n"));
    assert!(error.contains("`none`, `read-only`"), "{error}");
    let error = wrong(&format!("{belt}tools = {{ grep = \"search__grep\" }}\n"));
    assert!(error.contains("an add-on in this belt"), "{error}");
    let error = wrong("[tools]\nlook = \"search__grep\"\n");
    assert!(
        error.contains("the bare name `look` is in this file twice"),
        "{error}"
    );
    let error =
        wrong("[[experimental.belts.more.add-ons]]\nname = \"search\"\npath = \"search.wasm\"\n");
    assert!(
        error.contains("the add-on `search` is in this file twice"),
        "{error}"
    );
    let error = wrong("[mcp.fixture]\nurl = \"http://127.0.0.1:1\"\n");
    assert!(
        error.contains("the MCP server `fixture` is in this file twice"),
        "{error}"
    );
    let error = wrong("[experimental.belts.more.mcp.x]\ncommand = \"x\"\nkernel = \"none\"\n");
    assert!(error.contains("no [kernels.none] entry"), "{error}");
}

/// Run the command in `workspace`, with `typed` as what is typed, and return what it wrote.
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

/// The names of the tools the request `sent` offered the model.
fn offered(sent: &Value) -> Vec<&str> {
    let mut names: Vec<&str> = sent
        .get("tools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|tool| tool.pointer("/function/name")?.as_str())
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn a_belt_is_turned_up_and_down_from_the_prompt() {
    let workspace = scratch("cli-belts-prompt");
    let add_ons = add_on("todo").parent().unwrap().to_owned();
    let (address, seen) = model(vec![
        tool_call("todo_write", &json!({"content": "- mend the gate"})),
        answer("I cannot write it down."),
        tool_call("todo_write", &json!({"content": "- mend the gate"})),
        answer("Written down."),
    ])
    .unwrap();
    let agent = format!(
        "{}\n[experimental.belts.notes]\nlevel = \"read-only\"\n\
         tools = {{ todo_read = \"todo__read\", todo_write = \"todo__write\" }}\n\
         [[experimental.belts.notes.add-ons]]\nname = \"todo\"\npath = \"{}\"\n\
         grants = {{ state = \"*\", session = \"*\" }}\n",
        agent_file(address, &add_ons).replace("mode = \"smart\"", "mode = \"auto\""),
        add_ons.join("todo.wasm").display()
    );
    fs::write(workspace.join("corduroy.toml"), agent).unwrap();

    let checked = corduroy(&workspace, &["check"], "").unwrap();
    assert!(
        checked.contains("belt      notes = read-only: todo_read (held back: todo_write)"),
        "{checked}"
    );

    let said = corduroy(
        &workspace,
        &[],
        "/help\n/belts\n/belts notes most\n/belts papers full\nmend the gate\n\
         /belts notes full\nagain\n/exit\n",
    )
    .unwrap();

    for line in [
        "/belts NAME LEVEL",
        "notes = read-only: todo_read (held back: todo_write)",
        "a level is none, read-only, full",
        "there is no belt `papers`: this agent has notes",
        "notes = full: todo_read, todo_write",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
    let seen = seen.lock().unwrap();
    assert!(offered(&seen[0]).contains(&"todo_read"));
    assert!(!offered(&seen[0]).contains(&"todo_write"));
    assert!(offered(&seen[2]).contains(&"todo_write"));
    // The call made while the tool was held back ran nothing, and the later one did.
    let system = |request: &Value| request["messages"][0].to_string();
    assert!(!system(&seen[1]).contains("mend the gate"), "{}", seen[1]);
    assert!(system(&seen[3]).contains("mend the gate"), "{}", seen[3]);
}
