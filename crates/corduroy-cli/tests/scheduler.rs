//! A prototype (I6, E6 and G29 in `docs/open-questions.md`; `docs/prototypes.md`, X27): a
//! tool call that waits for a time, the model's and an add-on's, through the `corduroy`
//! binary. A model behind a fake chat-completions endpoint on the loopback interface; no
//! network and no real model.

#[path = "support/chat.rs"]
pub mod chat;

use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::SocketAddr;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use corduroy_test_support::{add_on, scratch};
use serde_json::{Value, json};

use crate::chat::{agent_file, answer, completion, model, tool_call};

/// Start `corduroy` in `workspace` with `args`, typing `typed` at it.
fn start(workspace: &Path, args: &[&str], typed: &str) -> std::io::Result<Child> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_corduroy"))
        .arg("--workspace")
        .arg(workspace)
        .args(["--progress", "stdout"])
        .args(args)
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(typed.as_bytes())?;
    }
    Ok(child)
}

/// What `output` wrote to standard output.
fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The agent of the binary's other tests, asking the fake model at `address`, with the
/// scheduler switched on, the testbed as the add-on `bed` that may call the scheduler's
/// service, and the approval gate letting both wait without asking.
fn agent(address: SocketAddr) -> String {
    let add_ons = add_on("approval")
        .parent()
        .map(Path::to_owned)
        .unwrap_or_default();
    let file = agent_file(address, &add_ons).replace(
        "config = { mode = \"smart\" }",
        "config = { mode = \"smart\", allow = [\"scheduler__wait\", \"bed__bed_relay\"] }",
    );
    format!(
        "{file}\n[[add-ons]]\nname = \"bed\"\npath = \"{}\"\nconfig = {{ prefix = \"bed_\" }}\n\
         grants = {{ service = \"scheduler\", events = [], log = [], clock = [], random = [], \
         tools = [], state = [], add-ons = [], llm = [], secret = [], http = [], \
         log-read = [], session = [] }}\n\n[experimental]\nscheduler = true\n",
        add_on("testbed").display()
    )
}

/// A reply calling `name` with `arguments` under the call id `id`: [`tool_call`] gives
/// every call the same one.
fn call(id: &str, name: &str, arguments: &Value) -> Value {
    completion(
        &json!({
            "role": "assistant",
            "content": null,
            "tool_calls": [{
                "id": id,
                "type": "function",
                "function": {"name": name, "arguments": arguments.to_string()},
            }],
        }),
        "tool_calls",
    )
}

/// The tool results a request carried, in order.
fn results(request: &Value) -> Vec<String> {
    request
        .get("messages")
        .and_then(Value::as_array)
        .map(|messages| {
            messages
                .iter()
                .filter(|message| message.get("role").and_then(Value::as_str) == Some("tool"))
                .filter_map(|message| message.get("content").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn the_model_and_an_add_on_each_wait_for_a_time_and_the_run_goes_on() {
    let workspace = scratch("cli-scheduler-wait");
    let (address, seen) = model(vec![
        tool_call("scheduler__wait", &json!({"seconds": 1})),
        call(
            "call_2",
            "bed__bed_relay",
            &json!({"service": "scheduler", "method": "wait", "payload": "{\"seconds\":1}"}),
        ),
        answer("Waited twice."),
    ])
    .unwrap();
    fs::write(workspace.join("corduroy.toml"), agent(address)).unwrap();

    let began = Instant::now();
    let output = start(&workspace, &["run", "wait"], "")
        .unwrap()
        .wait_with_output()
        .unwrap();
    let run = text(&output);
    assert!(output.status.success(), "{run}");
    assert!(began.elapsed() >= Duration::from_secs(2), "{run}");
    assert!(run.contains("Waited twice."), "{run}");
    // Each call's result is the signal's: what the add-on returned after saying it would
    // wait (the service's answer, which its relay hands back) is nobody's.
    let seen = seen.lock().unwrap().clone();
    assert_eq!(
        results(&seen[2]),
        ["The wait is over.", "The wait is over."]
    );
}

#[cfg(unix)]
#[test]
fn a_wait_an_earlier_process_left_is_over_when_a_later_one_takes_the_run_on() {
    let workspace = scratch("cli-scheduler-restart");
    // Long enough that the first process is interrupted before it is over, on a machine
    // that is busy too.
    let (address, seen) = model(vec![
        tool_call("scheduler__wait", &json!({"seconds": 4})),
        answer("Done after a restart."),
    ])
    .unwrap();
    fs::write(workspace.join("corduroy.toml"), agent(address)).unwrap();

    // The first process stays with the run while it waits, and is interrupted once it says
    // it is only waiting: Ctrl-C while a run is working stops the run instead.
    let mut child = start(&workspace, &["run", "wait"], "").unwrap();
    let said = child.stdout.take().unwrap();
    let (lines, heard) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(said).lines().map_while(Result::ok) {
            drop(lines.send(line));
        }
    });
    let mut first = Vec::new();
    while !first
        .last()
        .is_some_and(|line: &String| line.contains("Ctrl-C leaves it waiting"))
    {
        let line = heard.recv_timeout(Duration::from_secs(10));
        first.push(line.unwrap_or_else(|_| panic!("it never waited: {first:?}")));
    }
    let interrupted = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(interrupted.success());
    assert_eq!(child.wait().unwrap().code(), Some(7), "{first:?}");

    // Its time passes with no process to raise it; the next one arms it, and it is over.
    thread::sleep(Duration::from_millis(4500));
    let second = start(&workspace, &["continue"], "")
        .unwrap()
        .wait_with_output()
        .unwrap();
    let run = text(&second);
    assert!(second.status.success(), "{run}");
    assert!(
        run.contains("1 wait(s) an earlier process left are armed again"),
        "{run}"
    );
    assert!(run.contains("Done after a restart."), "{run}");
    let seen = seen.lock().unwrap().clone();
    let over = results(&seen[1]);
    assert!(
        over.first()
            .is_some_and(|said| said.starts_with("The wait is over")),
        "{over:?}"
    );
}
