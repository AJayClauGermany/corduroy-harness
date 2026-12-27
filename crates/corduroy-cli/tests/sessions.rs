//! Which session the command speaks in where the command line does not say: a new one, named
//! for when it was made, for each conversation and `run`, and the last one for what looks
//! back at a run. The binary runs against a fake OpenAI-compatible endpoint on the loopback
//! interface. No network and no real model.

#[path = "support/chat.rs"]
pub mod chat;

use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use corduroy_test_support::{add_on, scratch};
use serde_json::{Value, json};

use crate::chat::{agent_file, answer, model, tool_call};

/// Run `corduroy` in `workspace` with `args`, typing `typed` at it, and return how it exited
/// and all it wrote.
fn corduroy(workspace: &Path, args: &[&str], typed: &str) -> std::io::Result<(i32, String)> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_corduroy"))
        .arg("--workspace")
        .arg(workspace)
        .args(["--progress", "stdout"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(typed.as_bytes())?;
    }
    let output = child.wait_with_output()?;
    let said = [output.stdout, output.stderr].concat();
    Ok((
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&said).into_owned(),
    ))
}

/// What the model was sent, a request each.
type Sent = Arc<Mutex<Vec<Value>>>;

/// Write into `workspace` an agent whose model gives `answers`.
fn agent(workspace: &Path, answers: Vec<Value>) -> std::io::Result<Sent> {
    let pi_tools = add_on("pi-tools");
    let add_ons = pi_tools.parent().unwrap_or(&pi_tools);
    let (address, seen) = model(answers)?;
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, add_ons),
    )?;
    Ok(seen)
}

/// The session a command said it started.
fn started(said: &str) -> Option<&str> {
    said.lines().find_map(|line| line.strip_prefix("session "))
}

#[test]
fn each_run_has_a_session_of_its_own_and_last_goes_on_in_the_one_before() {
    let answers = ["One.", "Two.", "Three."].map(answer).to_vec();
    let workspace = scratch("sessions-own");
    let seen = agent(&workspace, answers).unwrap();

    let (_, first) = corduroy(&workspace, &["run", "the first thing"], "").unwrap();
    let (_, second) = corduroy(&workspace, &["run", "the second thing"], "").unwrap();
    let (first, second) = (started(&first).unwrap(), started(&second).unwrap());
    assert_ne!(first, second);
    let (code, third) = corduroy(&workspace, &["--last", "run", "and then"], "").unwrap();
    assert_eq!(code, 0, "{third}");
    assert_eq!(started(&third), None, "{third}");

    let sent = seen.lock().unwrap().clone();
    assert!(!sent[1].to_string().contains("the first thing"));
    assert!(sent[2].to_string().contains("the second thing"));
    // A list says what each was about, and leaves out the `main` nobody spoke in.
    let (_, listed) = corduroy(&workspace, &["sessions"], "").unwrap();
    let mut lines = [
        format!("{first}  the first thing"),
        format!("{second}  the second thing"),
    ];
    lines.sort();
    assert_eq!(listed.lines().collect::<Vec<_>>(), lines);
    let (_, report) = corduroy(&workspace, &["report"], "").unwrap();
    assert!(report.contains(&format!("in `{second}`")), "{report}");

    let (code, both) = corduroy(&workspace, &["--last", "--session", "a", "run", "x"], "").unwrap();
    assert_eq!(code, 1);
    assert!(both.contains("--last and --session"), "{both}");
}

#[test]
fn a_run_left_waiting_is_said_and_continue_finds_it_past_a_later_session() {
    let workspace = scratch("sessions-left");
    let target = workspace.join("later.txt");
    let answers = vec![
        tool_call("write", &json!({"path": target, "content": "later"})),
        answer("Something else, done."),
        answer("Written."),
    ];
    let _seen = agent(&workspace, answers).unwrap();

    let (code, waiting) = corduroy(&workspace, &["run", "write later"], "").unwrap();
    assert_eq!(code, 7, "{waiting}");
    let waits = started(&waiting).unwrap();

    // Another conversation is not held up by it, and says it is there.
    let (code, other) = corduroy(&workspace, &["run", "something else"], "").unwrap();
    assert_eq!(code, 0, "{other}");
    assert!(
        other.contains(&format!("! session `{waits}` has a run that has not ended")),
        "{other}"
    );
    assert!(!target.exists());

    let (code, continued) = corduroy(&workspace, &["continue"], "y\n").unwrap();
    assert_eq!(code, 0, "{continued}");
    assert!(target.exists(), "{continued}");
    let (_, nothing) = corduroy(&workspace, &["stop"], "").unwrap();
    assert!(
        nothing.contains(&format!("`{waits}` has no run to stop")),
        "{nothing}"
    );
}

#[test]
fn a_prompt_given_again_with_its_id_finds_the_session_it_was_given_to() {
    let answers = ["One.", "Two."].map(answer).to_vec();
    let workspace = scratch("sessions-id");
    let seen = agent(&workspace, answers).unwrap();

    let (_, first) = corduroy(&workspace, &["--id", "job-1", "run", "do it"], "").unwrap();
    corduroy(&workspace, &["run", "something between"], "").unwrap();
    let (code, again) = corduroy(&workspace, &["--id", "job-1", "run", "do it"], "").unwrap();

    assert_eq!(code, 0, "{again}");
    let given = format!("was given to `{}` before", started(&first).unwrap());
    assert!(again.contains(&given), "{again}");
    assert_eq!(seen.lock().unwrap().len(), 2);
}

/// A log from before sessions were named for when they were made goes on where it was.
#[test]
fn a_conversation_in_main_is_still_there_to_go_on_with() {
    let answers = ["One.", "Two."].map(answer).to_vec();
    let workspace = scratch("sessions-main");
    let seen = agent(&workspace, answers).unwrap();
    corduroy(&workspace, &["--session", "main", "run", "long ago"], "").unwrap();

    // A conversation opened and left with nothing said is no conversation to go back to.
    corduroy(&workspace, &[], "/exit\n").unwrap();
    let (code, said) = corduroy(&workspace, &["--last"], "go on\n/sessions\n").unwrap();

    assert_eq!(code, 0, "{said}");
    assert!(seen.lock().unwrap()[1].to_string().contains("long ago"));
    let listed: Vec<&str> = said
        .lines()
        .filter(|line| line.contains("long ago"))
        .collect();
    assert_eq!(listed.len(), 1, "{said}");
    assert!(listed[0].ends_with("* main  long ago"), "{said}");
}
