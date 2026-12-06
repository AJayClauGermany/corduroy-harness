//! Reading the agent file again while the agent is up: what changed of its add-ons and its
//! `[tools]` table is put in place, the rest waits until it starts again, and a bare name
//! that moves to another tool is recorded, and refused where that tool takes other input.
//! Uses the add-ons in `add-ons/`; build them first with `cargo add-ons`.

use corduroy_cli::agent::{Agent, AgentError, AgentFile, Places, assemble};
use corduroy_harness::core::Pattern;
use corduroy_test_support::{add_on, scratch};
use serde_json::{Value, json};

/// An agent file with `pi-tools` and `search`, and `lean-shell` where `lean` is said; `tools`
/// is its `[tools]` table and `offered` what `pi-tools` offers.
fn file(tools: &str, offered: &str, lean: bool) -> Result<AgentFile, AgentError> {
    let lean = if lean {
        format!(
            "[[add-ons]]\nname = \"lean-shell\"\npath = \"{}\"\nconfig = {{ kernel = \"shell\" }}\n\
             grants = {{ kernel = \"shell\" }}\n",
            add_on("lean-shell").display()
        )
    } else {
        String::new()
    };
    let text = format!(
        "provider = \"p\"\nmodel = \"m\"\n[providers.p]\nkind = \"ollama\"\n\
         [kernels.shell]\nkind = \"shell\"\n[tools]\n{tools}\n\
         [[add-ons]]\nname = \"pi-tools\"\npath = \"{pi}\"\n\
         config = {{ kernel = \"shell\", tools = [{offered}] }}\n\
         grants = {{ kernel = \"shell\", fs-read = \"*\", fs-write = \"*\" }}\n\
         [[add-ons]]\nname = \"search\"\npath = \"{search}\"\ngrants = {{ fs-read = \"*\" }}\n{lean}",
        pi = add_on("pi-tools").display(),
        search = add_on("search").display(),
    );
    AgentFile::parse(&text)
}

/// The payloads of the `tool/named` events the agent's log holds.
fn named(agent: &Agent) -> Vec<Value> {
    agent
        .harness
        .events()
        .matching(&Pattern::new("tool/named"))
        .into_iter()
        .filter_map(|event| serde_json::from_str(&event.payload).ok())
        .collect()
}

const ALL: &str = "\"read\", \"bash\"";

#[test]
fn a_moved_bare_name_is_put_in_place_and_recorded() {
    let places = Places::new(scratch("cli-read-again"), None);
    let first = file("bash = \"pi-tools__bash\"", ALL, false).unwrap();
    let agent = assemble(&first, &places).unwrap();
    assert!(agent.failed.is_empty(), "{:?}", agent.failed);
    assert_eq!(
        named(&agent),
        [json!({"name": "bash", "tool": "pi-tools__bash"})]
    );

    // Read again as it was, nothing changes.
    let read = agent
        .read_again(&first, &places, &corduroy_std::Standard::new())
        .unwrap();
    assert!(!read.changed(), "{read:?}");

    // `bash` goes to lean-shell's, and pi-tools offers no shell of its own.
    let moved = file("bash = \"lean-shell__bash\"", "\"read\"", true).unwrap();
    let read = agent
        .read_again(&moved, &places, &corduroy_std::Standard::new())
        .unwrap();
    assert_eq!(read.loaded, ["pi-tools", "lean-shell"]);
    assert_eq!(read.removed, Vec::<String>::new());
    assert_eq!(read.on_restart, Vec::<&str>::new());
    assert!(agent.not_started().is_empty(), "{:?}", agent.not_started());
    let tools = agent.harness.tools();
    assert!(tools.get("bash").is_some());
    assert!(tools.get("pi-tools__bash").is_none());
    assert!(tools.get("pi-tools__read").is_some());
    assert_eq!(
        named(&agent).last(),
        Some(&json!({"name": "bash", "tool": "lean-shell__bash", "was": "pi-tools__bash"}))
    );

    // What is not an add-on or a line of [tools] waits until the agent starts again.
    let mut remodelled = moved;
    remodelled.model = "another".to_owned();
    let read = agent
        .read_again(&remodelled, &places, &corduroy_std::Standard::new())
        .unwrap();
    assert_eq!(read.on_restart, ["model"]);
    assert_eq!(read.loaded, Vec::<String>::new());
}

#[test]
fn a_bare_name_does_not_go_to_a_tool_that_takes_other_input() {
    let places = Places::new(scratch("cli-read-again-refused"), None);
    let agent = assemble(
        &file("read = \"pi-tools__read\"", ALL, false).unwrap(),
        &places,
    )
    .unwrap();

    // `search`'s `grep` takes a pattern where `read` took a path.
    let moved = file("read = \"search__grep\"", ALL, false).unwrap();
    let read = agent
        .read_again(&moved, &places, &corduroy_std::Standard::new())
        .unwrap();
    assert_eq!(read.loaded, ["pi-tools", "search"]);
    let refused = agent.not_started();
    let [search] = refused.as_slice() else {
        panic!("{refused:?}");
    };
    assert_eq!(search.plugin, "search");
    assert!(search.reason.contains("tool/name"), "{}", search.reason);
    assert!(agent.harness.tools().get("read").is_none());
    assert_eq!(named(&agent).len(), 1);

    // Moved back, the add-on that did not start is tried again.
    let back = file("read = \"pi-tools__read\"", ALL, false).unwrap();
    agent
        .read_again(&back, &places, &corduroy_std::Standard::new())
        .unwrap();
    assert!(agent.not_started().is_empty(), "{:?}", agent.not_started());
    assert!(agent.harness.tools().get("read").is_some());
}
