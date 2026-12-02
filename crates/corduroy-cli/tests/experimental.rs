//! The `[experimental]` table through the command: prototypes switched on by an agent file,
//! and the two commands that came with them. The command runs in this process against a
//! fake Responses endpoint on the loopback interface. No network and no model.

#[path = "support/responses.rs"]
pub mod responses;

use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use corduroy_cli::command::{Console, run_on};
use corduroy_std::Standard;
use corduroy_std::keyring::{Keyring, Memory};
use corduroy_test_support::scratch;

use crate::responses::endpoint;

/// The standard set as it ships, but for a keyring in memory with a key in it.
fn standard() -> Result<Standard, String> {
    let keyring = Arc::new(Memory::new());
    keyring.set("token", "sk-test")?;
    Ok(Standard::new().with_keyring(keyring))
}

/// Run the command in `workspace` with `args`, and return whether it succeeded and what it
/// wrote.
fn corduroy(workspace: &Path, args: &[&str]) -> (bool, String) {
    let written = Arc::new(Mutex::new(Vec::new()));
    let console = Console {
        input: Box::new(Cursor::new(Vec::new())),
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
    let ended = standard().and_then(|standard| run_on(&standard, args, console));
    let mut said = String::from_utf8_lossy(
        &written
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    )
    .into_owned();
    let succeeded = match ended {
        Ok(code) => format!("{code:?}") == format!("{:?}", ExitCode::SUCCESS),
        Err(error) => {
            said.push_str(&error);
            false
        }
    };
    (succeeded, said)
}

/// Write an agent file for a model at `address` into `workspace`, ending with `table`.
fn agent(workspace: &Path, address: std::net::SocketAddr, table: &str) -> std::io::Result<()> {
    fs::write(
        workspace.join("corduroy.toml"),
        format!(
            "provider = \"plan\"\nmodel = \"gpt-6-fake\"\n\n[providers.plan]\n\
             kind = \"openai\"\nbase_url = \"http://{address}/v1/chat/completions\"\n\
             secret = \"token\"\n\n[secrets.token]\nkind = \"keyring\"\n\n\
             [kernels.shell]\nkind = \"shell\"\n\n{table}"
        ),
    )
}

/// Run the command, which has to succeed, and return what it wrote.
fn run(workspace: &Path, args: &[&str]) -> String {
    let (succeeded, said) = corduroy(workspace, args);
    assert!(succeeded, "{args:?}: {said}");
    said
}

#[test]
fn the_log_is_kept_as_a_folder_where_the_agent_file_says_so() {
    let workspace = scratch("cli-experimental-folder");
    let (address, seen) = endpoint("Hello.").unwrap();
    agent(&workspace, address, "[experimental]\nstore = \"folder\"\n").unwrap();

    assert!(run(&workspace, &["run", "say hello"]).contains("Hello."));
    run(&workspace, &["--session", "other", "run", "elsewhere"]);
    let sent = seen.lock().unwrap().last().unwrap().authorization.clone();
    assert_eq!(sent, "Bearer sk-test");

    // The log is a folder in the agent's own directory, with a file for each session.
    let log = workspace.join(".corduroy").join("log");
    assert!(log.join("workspace.jsonl").is_file());
    assert!(log.join("sessions").join("s-main.jsonl").is_file());
    assert!(!workspace.join(".corduroy").join("log.jsonl").exists());
    // What reads the log, and what removes a session from it, goes through that store.
    let read = run(&workspace, &["log"]);
    assert!(
        read.contains("say hello") && read.contains("elsewhere"),
        "{read}"
    );
    run(&workspace, &["sessions", "remove", "main"]);
    assert!(!log.join("sessions").join("s-main.jsonl").exists());
    let read = run(&workspace, &["log"]);
    assert!(
        !read.contains("say hello") && read.contains("elsewhere"),
        "{read}"
    );
    // And the agent says it is one that tries this.
    let check = run(&workspace, &["check"]);
    assert!(check.contains("trying    store = \"folder\""), "{check}");
}

#[test]
fn the_switches_are_listed_and_an_agent_says_which_it_has_on() {
    let workspace = scratch("cli-experimental-list");
    let (address, _seen) = endpoint("Hello.").unwrap();
    agent(
        &workspace,
        address,
        "[experimental]\ntool_seconds = 90\ntool_input = true\ntrim_results = 4\n\
         tool_descriptions = \"short\"\ngo_on = 2\nqueue = \"after\"\n",
    )
    .unwrap();

    let listed = run(&workspace, &["experiments"]);
    assert!(listed.contains("Nothing here is promised"), "{listed}");
    assert!(listed.contains("on   tool_seconds = 90"), "{listed}");
    assert!(listed.contains("on   queue = \"after\""), "{listed}");
    assert!(listed.contains("off  fallback"), "{listed}");
    assert!(listed.contains("off  store"), "{listed}");

    // `check` shows the steps and shapers the switches added, and each switch that is on.
    let check = run(&workspace, &["check"]);
    assert!(
        check.contains("steps     go-on/cut-off, tool-input/check"),
        "{check}"
    );
    assert!(
        check.contains("shapers   short-tools, trim-results"),
        "{check}"
    );
    for trying in [
        "trying    tool_seconds = 90",
        "trying    tool_input = true",
        "trying    trim_results = 4",
        "trying    tool_descriptions = \"short\"",
        "trying    go_on = 2",
        "trying    queue = \"after\"",
    ] {
        assert!(check.contains(trying), "{trying}: {check}");
    }
    // With these on, the agent still runs.
    assert!(run(&workspace, &["run", "say hello"]).contains("Hello."));
}

// B26: an add-on's tools named by the add-on, and a bare name only where the table gives one.
#[test]
fn tools_are_named_by_add_on_but_for_the_bare_names_the_table_gives() {
    let workspace = scratch("cli-experimental-names");
    let (address, _seen) = endpoint("Hello.").unwrap();
    let add_ons = "[[add-ons]]\nname = \"pi-tools\"\npath = \"pi_tools.wasm\"\n\
                   grants = { fs-read = \"{workspace}\", fs-write = \"{workspace}\", \
                   kernel = \"shell\" }\n\n\
                   [[add-ons]]\nname = \"search\"\npath = \"search.wasm\"\n\
                   grants = { fs-read = \"{workspace}\" }\n\n";
    let names = "[experimental.tool_names]\nread = \"pi-tools\"\nbash = \"pi-tools\"\n";
    agent(&workspace, address, &format!("{add_ons}{names}")).unwrap();

    let check = run(&workspace, &["check"]);
    for tool in [
        "tool      bash\n",
        "tool      read (read-only)\n",
        "tool      pi-tools__edit\n",
        "tool      search__grep (read-only)\n",
    ] {
        assert!(check.contains(tool), "{tool}: {check}");
    }
    assert!(!check.contains("tool      edit"), "{check}");
    assert!(
        check.contains("trying    tool_names = {bash = pi-tools, read = pi-tools}"),
        "{check}"
    );
    assert!(run(&workspace, &["run", "say hello"]).contains("Hello."));

    // Without the table the same agent's tools are bare, as they were.
    agent(&workspace, address, add_ons).unwrap();
    let check = run(&workspace, &["check"]);
    assert!(check.contains("tool      edit\n"), "{check}");
    assert!(!check.contains("__"), "{check}");

    // A bare name for an add-on the file does not load is found before anything starts.
    let wrong = "[experimental.tool_names]\nread = \"files\"\n";
    agent(&workspace, address, &format!("{add_ons}{wrong}")).unwrap();
    let (succeeded, said) = corduroy(&workspace, &["check"]);
    assert!(
        !succeeded && said.contains("loads no add-on of that name"),
        "{said}"
    );
}

#[test]
fn an_agent_without_the_table_is_what_it_was() {
    let workspace = scratch("cli-experimental-none");
    let (address, _seen) = endpoint("Hello.").unwrap();
    agent(&workspace, address, "").unwrap();

    let check = run(&workspace, &["check"]);
    assert!(!check.contains("trying"), "{check}");
    assert!(!check.contains("shapers"), "{check}");
    assert!(run(&workspace, &["run", "say hello"]).contains("Hello."));
    assert!(workspace.join(".corduroy").join("log.jsonl").is_file());
}

#[test]
fn a_fallback_and_a_loop_that_are_not_there_are_said_when_the_agent_is_loaded() {
    let workspace = scratch("cli-experimental-wrong");
    let (address, _seen) = endpoint("Hello.").unwrap();

    agent(&workspace, address, "[experimental]\nloop = \"careful\"\n").unwrap();
    let (succeeded, said) = corduroy(&workspace, &["check"]);
    assert!(!succeeded, "{said}");
    assert!(
        said.contains("names no loop: this agent has default"),
        "{said}"
    );

    agent(
        &workspace,
        address,
        "[experimental]\nfallback = \"spare/small\"\n",
    )
    .unwrap();
    let (succeeded, said) = corduroy(&workspace, &["check"]);
    assert!(!succeeded, "{said}");
    assert!(said.contains("there is no [providers.spare]"), "{said}");

    // A fallback that names a provider of the file is a provider the loop asks.
    agent(
        &workspace,
        address,
        "[providers.spare]\nkind = \"ollama\"\n\n[experimental]\nfallback = \"spare/small\"\n",
    )
    .unwrap();
    let check = run(&workspace, &["check"]);
    assert!(check.contains("plan+fallback"), "{check}");
    assert!(run(&workspace, &["run", "say hello"]).contains("Hello."));
}

#[test]
fn a_session_branches_from_another_and_goes_its_own_way() {
    let workspace = scratch("cli-branch");
    let (address, seen) = endpoint("Hello.").unwrap();
    agent(&workspace, address, "").unwrap();
    run(&workspace, &["run", "the first thing"]);

    let said = run(&workspace, &["sessions", "branch", "aside"]);
    assert!(
        said.contains("started `aside` as a branch of `main`"),
        "{said}"
    );
    run(&workspace, &["run", "only in main"]);
    run(&workspace, &["--session", "aside", "run", "only aside"]);

    // The branch was sent what `main` held when it began, and not what `main` did since.
    let last = seen.lock().unwrap().last().unwrap().body.to_string();
    assert!(
        last.contains("the first thing") && last.contains("only aside"),
        "{last}"
    );
    assert!(!last.contains("only in main"), "{last}");
    let sessions = run(&workspace, &["sessions"]);
    assert!(sessions.contains("aside (from main)"), "{sessions}");
    // An event that is no place to branch is refused, saying why.
    let (succeeded, said) = corduroy(&workspace, &["sessions", "branch", "bad", "x"]);
    assert!(
        !succeeded && said.contains("is not an event's number"),
        "{said}"
    );
}

#[test]
fn a_picture_is_sent_with_the_prompt() {
    let workspace = scratch("cli-attach");
    let (address, seen) = endpoint("A torn box.").unwrap();
    // A model nobody has described is taken not to see: the file says this one does.
    agent(
        &workspace,
        address,
        "[providers.plan.models.gpt-6-fake]\ntakes = [\"text\", \"image\"]\n",
    )
    .unwrap();
    let picture = workspace.join("box.png");
    fs::write(&picture, [0x89, 0x50, 0x4e, 0x47]).unwrap();
    let picture = picture.display().to_string();

    let said = run(&workspace, &["--attach", &picture, "run", "what is this?"]);

    assert!(said.contains("A torn box."), "{said}");
    let sent = seen.lock().unwrap().last().unwrap().body.to_string();
    assert!(sent.contains("what is this?"), "{sent}");
    // The picture went out with the words, as the provider's API takes one.
    assert!(
        sent.contains("image/png") && sent.contains("iVBORw=="),
        "{sent}"
    );
    // A file that is no picture is refused before anything is asked.
    let (succeeded, said) = corduroy(&workspace, &["--attach", "notes.txt", "run", "read"]);
    assert!(!succeeded && said.contains("a picture is a .png"), "{said}");
}
