//! Reading the agent file again while the agent is up: what changed of its add-ons and its
//! `[tools]` table is put in place, the rest waits until it starts again, and a bare name
//! that moves to another tool is recorded, and refused where that tool takes other input.
//! Uses the add-ons in `add-ons/`; build them first with `cargo add-ons`.

use corduroy_cli::agent::{Agent, AgentError, AgentFile, Places, assemble};
use corduroy_harness::core::{LogError, Query};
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
fn named(agent: &Agent) -> Result<Vec<Value>, LogError> {
    let named = agent
        .harness
        .events()
        .read(&Query::all().topics("tool/named"))?;
    Ok(named
        .into_iter()
        .filter_map(|event| serde_json::from_str(&event.payload).ok())
        .collect())
}

const ALL: &str = "\"read\", \"bash\"";

#[test]
fn a_moved_bare_name_is_put_in_place_and_recorded() {
    let places = Places::new(scratch("cli-read-again"), None);
    let first = file("bash = \"pi-tools__bash\"", ALL, false).unwrap();
    let agent = assemble(&first, &places).unwrap();
    assert!(agent.failed.is_empty(), "{:?}", agent.failed);
    assert_eq!(
        named(&agent).unwrap(),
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
        named(&agent).unwrap().last(),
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
    assert_eq!(named(&agent).unwrap().len(), 1);

    // Moved back, the add-on that did not start is tried again.
    let back = file("read = \"pi-tools__read\"", ALL, false).unwrap();
    agent
        .read_again(&back, &places, &corduroy_std::Standard::new())
        .unwrap();
    assert!(agent.not_started().is_empty(), "{:?}", agent.not_started());
    assert!(agent.harness.tools().get("read").is_some());
}

/// An agent with one add-on, `x`, whose code is the file `code`, granted `fs-read`, and with
/// `[experimental] replace_add_ons` as `replace` says.
fn replaceable(code: &std::path::Path, replace: bool) -> Result<AgentFile, AgentError> {
    AgentFile::parse(&format!(
        "provider = \"p\"\nmodel = \"m\"\n[providers.p]\nkind = \"ollama\"\n\
         [[add-ons]]\nname = \"x\"\npath = \"{}\"\ngrants = {{ fs-read = \"*\" }}\n\
         [experimental]\nreplace_add_ons = {replace}\n",
        code.display()
    ))
}

/// The names of the tools of `x` the agent has.
fn tools_of_x(agent: &Agent) -> Vec<String> {
    let mut names: Vec<String> = agent
        .harness
        .tools()
        .names()
        .into_iter()
        .filter(|name| name.starts_with("x__"))
        .collect();
    names.sort();
    names
}

/// A prototype (F8; X38): new code behind an entry that did not change is put in its
/// place, and code that does not start leaves the old in place.
#[test]
fn where_replacing_is_on_an_add_on_whose_code_changed_is_replaced_in_place() {
    let dir = scratch("cli-read-again-replace");
    let code = dir.join("x.wasm");
    std::fs::copy(add_on("search"), &code).unwrap();
    let places = Places::new(dir, None);
    let file = replaceable(&code, true).unwrap();
    let agent = assemble(&file, &places).unwrap();
    assert!(agent.failed.is_empty(), "{:?}", agent.failed);
    assert_eq!(tools_of_x(&agent), ["x__find", "x__grep"]);

    // The same code, read again: nothing changes.
    let read = agent
        .read_again(&file, &places, &corduroy_std::Standard::new())
        .unwrap();
    assert!(!read.changed(), "{read:?}");

    // New code, which the same grants allow: it takes the old one's place.
    std::fs::copy(add_on("probe"), &code).unwrap();
    let read = agent
        .read_again(&file, &places, &corduroy_std::Standard::new())
        .unwrap();
    assert_eq!(read.replaced, ["x"]);
    assert_eq!(read.loaded, Vec::<String>::new());
    assert_eq!(tools_of_x(&agent), ["x__read"]);
    let replaced = agent
        .harness
        .events()
        .read(&Query::all().topics("plugin/replaced"))
        .unwrap();
    assert_eq!(replaced.len(), 1);

    // New code that needs what the entry does not grant: the old code goes on.
    std::fs::copy(add_on("fetch"), &code).unwrap();
    let read = agent
        .read_again(&file, &places, &corduroy_std::Standard::new())
        .unwrap();
    let [(name, reason)] = read.not_replaced.as_slice() else {
        panic!("{read:?}");
    };
    assert_eq!(name, "x");
    assert!(reason.contains("http"), "{reason}");
    assert_eq!(tools_of_x(&agent), ["x__read"]);
    assert!(agent.not_started().is_empty(), "{:?}", agent.not_started());
}

#[test]
fn without_the_switch_new_code_waits_for_a_restart() {
    let dir = scratch("cli-read-again-no-replace");
    let code = dir.join("x.wasm");
    std::fs::copy(add_on("search"), &code).unwrap();
    let places = Places::new(dir, None);
    let file = replaceable(&code, false).unwrap();
    let agent = assemble(&file, &places).unwrap();

    std::fs::copy(add_on("probe"), &code).unwrap();
    let read = agent
        .read_again(&file, &places, &corduroy_std::Standard::new())
        .unwrap();

    assert!(!read.changed(), "{read:?}");
    assert_eq!(tools_of_x(&agent), ["x__find", "x__grep"]);
}

/// The default agent with hearing held to the grant, `text` its file, and only those of its
/// add-ons that listen: `skills` (which it leaves off, turned on here), `inspect` and
/// `viewer`.
fn listeners(text: &str) -> Result<AgentFile, AgentError> {
    let mut file = AgentFile::parse(text)?;
    file.experimental.hearing = Some("granted".to_owned());
    file.add_ons
        .retain(|entry| ["skills", "inspect", "viewer"].contains(&entry.name.as_str()));
    for entry in &mut file.add_ons {
        entry.enabled = true;
    }
    Ok(file)
}

/// A prototype (D13; X37): with hearing held to the grant, the add-ons of the default agent
/// that listen still start, each holding a `log-read` grant for what it hears.
#[test]
fn the_default_agents_listeners_start_where_hearing_is_granted() {
    let places = Places::new(scratch("cli-hearing-granted"), None);
    let file = listeners(&AgentFile::default_text()).unwrap();
    assert_eq!(file.add_ons.len(), 3, "{:?}", file.add_ons);

    let agent = assemble(&file, &places).unwrap();

    assert!(agent.failed.is_empty(), "{:?}", agent.failed);
    assert!(agent.not_started().is_empty(), "{:?}", agent.not_started());

    // Without the grant, the add-on that listens does not start.
    let text = AgentFile::default_text().replace(
        "grants = { log-read = [\"*:tool/result\", \"*:run/end\"] }\n",
        "",
    );
    let places = Places::new(scratch("cli-hearing-ungranted"), None);
    let agent = assemble(&listeners(&text).unwrap(), &places).unwrap();
    let refused: Vec<&str> = agent
        .failed
        .iter()
        .map(|unstarted| unstarted.plugin.as_str())
        .collect();
    assert_eq!(refused, ["inspect"]);
}

/// The default agent with guards held to what each entry declares, `text` its file, and
/// only its two guards, `approval` and `inspect`.
fn guards(text: &str) -> Result<AgentFile, AgentError> {
    let mut file = AgentFile::parse(text)?;
    file.experimental.guards = Some("declared".to_owned());
    file.add_ons
        .retain(|entry| ["approval", "inspect"].contains(&entry.name.as_str()));
    Ok(file)
}

/// A prototype (D13 and H19; X39): with guards held to what is declared, the default agent's
/// guards start, each declaring `tool/call`; one whose entry does not is refused.
#[test]
fn the_default_agents_guards_start_where_guards_are_declared() {
    let places = Places::new(scratch("cli-guards-declared"), None);
    let file = guards(&AgentFile::default_text()).unwrap();
    assert_eq!(file.add_ons.len(), 2, "{:?}", file.add_ons);

    let agent = assemble(&file, &places).unwrap();

    assert!(agent.failed.is_empty(), "{:?}", agent.failed);

    // Without the line, the add-on that guards does not start.
    let text = AgentFile::default_text().replacen("gates = [\"tool/call\"]\n", "", 1);
    let places = Places::new(scratch("cli-guards-undeclared"), None);
    let agent = assemble(&guards(&text).unwrap(), &places).unwrap();
    let refused: Vec<&str> = agent
        .failed
        .iter()
        .map(|unstarted| unstarted.plugin.as_str())
        .collect();
    assert_eq!(refused, ["approval"]);
}

/// The names of the tools `agent` has, in order.
fn tools_of(agent: &Agent) -> Vec<String> {
    let mut names: Vec<String> = agent
        .harness
        .tools()
        .specs()
        .into_iter()
        .map(|spec| spec.name)
        .collect();
    names.sort();
    names
}

/// The default agent offers few tools, and does not warn that approval's allow list names
/// tools of the add-ons it leaves off.
#[test]
fn the_default_agent_offers_few_tools_and_warns_of_none_it_leaves_off() {
    let places = Places::new(scratch("cli-default-on"), None);
    let file = AgentFile::parse(&AgentFile::default_text()).unwrap();

    let agent = assemble(&file, &places).unwrap();

    assert!(agent.failed.is_empty(), "{:?}", agent.failed);
    assert_eq!(
        tools_of(&agent),
        [
            "bash",
            "edit",
            "find",
            "grep",
            "now",
            "read",
            "tree",
            "web_fetch",
            "write"
        ]
    );
    assert_eq!(agent.unmatched(), []);
}

/// Each add-on the default agent leaves off works once it is turned on: its grants, its
/// tools' bare names and their place on approval's allow list are ready.
#[test]
fn what_the_default_agent_leaves_off_is_ready_to_be_turned_on() {
    let places = Places::new(scratch("cli-default-off"), None);
    let mut file = AgentFile::parse(&AgentFile::default_text()).unwrap();
    // `pi-tools` and the like start in the test above; `approval` holds the allow list.
    file.add_ons
        .retain(|entry| !entry.enabled || entry.name == "approval");
    for entry in &mut file.add_ons {
        entry.enabled = true;
    }
    let mut ready: Vec<&str> = corduroy_test_support::SHIPPED_NAMES
        .iter()
        .filter(|(add_on, ..)| file.add_ons.iter().any(|entry| entry.name == *add_on))
        .map(|(_, _, bare)| *bare)
        .collect();
    ready.sort_unstable();
    assert_eq!(ready.len(), 17);

    let agent = assemble(&file, &places).unwrap();

    assert!(agent.failed.is_empty(), "{:?}", agent.failed);
    assert_eq!(tools_of(&agent), ready);
    assert_eq!(agent.unmatched(), []);
}
