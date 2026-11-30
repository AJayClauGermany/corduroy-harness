//! `corduroy acp` end to end: the binary driven over the Agent Client Protocol by a client
//! on its pipes, with a model behind a fake endpoint on the loopback interface, the Pi tools
//! and the approval gate. No network and no real model.

#[path = "support/chat.rs"]
pub mod chat;

use std::error::Error;
use std::fs;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use corduroy_test_support::{plugin, scratch};
use serde_json::{Value, json};

use crate::chat::{agent_file, answer, model, tool_call};

/// What goes wrong in a helper, for the test to unwrap.
type Failed = Box<dyn Error>;

/// A message, and the messages the agent sent before it.
type Heard = (Value, Vec<Value>);

/// How the command ended once its client left: its exit code, and what it said beside the
/// protocol.
type Left = (Option<i32>, String);

/// What `value` holds at `pointer` (`/result/sessionId`), or null.
fn at<'a>(value: &'a Value, pointer: &str) -> &'a Value {
    value.pointer(pointer).unwrap_or(&Value::Null)
}

/// A client of the protocol, on the pipes of a `corduroy acp` it started.
struct Client {
    child: Child,
    write: ChildStdin,
    read: BufReader<ChildStdout>,
    asked: u64,
}

impl Client {
    /// Start `corduroy acp` in `workspace`.
    fn start(workspace: &Path) -> Result<Self, Failed> {
        let mut child = Command::new(env!("CARGO_BIN_EXE_corduroy"))
            .arg("--workspace")
            .arg(workspace)
            .arg("acp")
            .env_remove("ANTHROPIC_API_KEY")
            .env_remove("OPENAI_API_KEY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let write = child.stdin.take().ok_or("no pipe to the agent")?;
        let read = BufReader::new(child.stdout.take().ok_or("no pipe from the agent")?);
        Ok(Self {
            child,
            write,
            read,
            asked: 0,
        })
    }

    /// Send `message`, on a line of its own.
    fn send(&mut self, message: &Value) -> Result<(), Failed> {
        writeln!(self.write, "{message}")?;
        Ok(())
    }

    /// Ask for `method`, and return the request's id.
    fn ask(&mut self, method: &str, params: &Value) -> Result<u64, Failed> {
        self.asked += 1;
        let id = self.asked;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        Ok(id)
    }

    /// Read until `wanted` says a message is the one, and return it with everything the
    /// agent sent before it. Every line the agent writes has to be a message.
    fn until(&mut self, wanted: impl Fn(&Value) -> bool) -> Result<Heard, Failed> {
        let mut before = Vec::new();
        loop {
            let mut line = String::new();
            if self.read.read_line(&mut line)? == 0 {
                return Err("the agent closed the connection".into());
            }
            let message: Value = serde_json::from_str(&line)
                .map_err(|error| format!("standard output held `{line}`: {error}"))?;
            if wanted(&message) {
                return Ok((message, before));
            }
            before.push(message);
        }
    }

    /// The response to the request `id`, with everything sent before it.
    fn answer_to(&mut self, id: u64) -> Result<Heard, Failed> {
        self.until(|message| *at(message, "/id") == id && message.get("method").is_none())
    }

    /// Ask for `method` and return what it is answered with: its result, or its error.
    fn call(&mut self, method: &str, params: &Value) -> Result<Value, Failed> {
        let id = self.ask(method, params)?;
        Ok(self.answer_to(id)?.0)
    }

    /// Leave: close the agent's input, and say how the command ended.
    fn leave(self) -> Result<Left, Failed> {
        let Self {
            mut child, write, ..
        } = self;
        drop(write);
        let mut said = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            stderr.read_to_string(&mut said)?;
        }
        Ok((child.wait()?.code(), said))
    }
}

/// The kinds of the updates among `messages`, in order.
fn kinds(messages: &[Value]) -> Vec<&str> {
    messages
        .iter()
        .filter(|message| at(message, "/method") == "session/update")
        .filter_map(|message| at(message, "/params/update/sessionUpdate").as_str())
        .collect()
}

#[test]
fn a_program_drives_the_agent_over_the_protocol_and_answers_its_gate() {
    let tools = plugin("pi-tools");
    let workspace = scratch("acp");
    let (address, _seen) = model(vec![
        tool_call("write", &json!({"path": "note.txt", "content": "hello"})),
        answer("written"),
    ])
    .unwrap();
    let agent = agent_file(address, tools.parent().unwrap());
    fs::write(workspace.join("corduroy.toml"), agent).unwrap();
    let mut client = Client::start(&workspace).unwrap();

    let hello = json!({"protocolVersion": 1, "clientCapabilities": {}});
    let hello = client.call("initialize", &hello).unwrap();
    assert_eq!(hello["result"]["protocolVersion"], 1);
    let new = json!({"cwd": workspace, "mcpServers": []});
    let started = client.call("session/new", &new).unwrap();
    assert_eq!(started["result"]["sessionId"], "acp-1");
    let prompt = json!([{"type": "text", "text": "write a note"}]);
    let prompt = json!({"sessionId": "acp-1", "prompt": prompt});
    let prompted = client.ask("session/prompt", &prompt).unwrap();

    // The approval gate asks about the write, and the client is the one it asks.
    let (question, before) = client
        .until(|message| message["method"] == "session/request_permission")
        .unwrap();
    assert_eq!(kinds(&before), ["tool_call"]);
    assert_eq!(question["params"]["toolCall"]["toolCallId"], "call_1");
    assert!(!workspace.join("note.txt").exists());
    let chosen = json!({"outcome": {"outcome": "selected", "optionId": "allow"}});
    let reply = json!({"jsonrpc": "2.0", "id": question["id"], "result": chosen});
    client.send(&reply).unwrap();

    let (ended, after) = client.answer_to(prompted).unwrap();
    assert_eq!(ended["result"]["stopReason"], "end_turn");
    let told = [
        "tool_call_update",
        "tool_call_update",
        "agent_message_chunk",
    ];
    assert_eq!(kinds(&after), told);
    let note = fs::read_to_string(workspace.join("note.txt")).unwrap();
    assert_eq!(note, "hello");

    // The client leaves; the command ends, having written nothing on the protocol's pipe
    // that was not the protocol.
    let (code, said) = client.leave().unwrap();
    assert_eq!(code, Some(0), "{said}");
    assert!(
        said.contains("speaking the Agent Client Protocol"),
        "{said}"
    );
    // The run is in the log like any other, with what was given through the front end.
    let log = fs::read_to_string(workspace.join(".corduroy/log.jsonl")).unwrap();
    assert!(
        log.contains(r#""allow":true,"reason":"","via":"acp""#),
        "{log}"
    );
    assert!(log.contains("the client closed the connection"), "{log}");
}

#[test]
fn a_session_somewhere_else_is_refused_and_the_command_says_where_it_works() {
    let workspace = scratch("acp-elsewhere");
    let mut client = Client::start(&workspace).unwrap();

    let elsewhere = json!({"cwd": std::env::temp_dir(), "mcpServers": []});
    let refused = client.call("session/new", &elsewhere).unwrap();

    assert_eq!(refused["error"]["code"], -32602);
    let why = refused["error"]["message"].as_str().unwrap();
    assert!(why.contains("--workspace"), "{why}");
    let (code, _) = client.leave().unwrap();
    assert_eq!(code, Some(0));
}

/// Run `corduroy` in `workspace` with `args`, typing `typed` at it, and return its exit
/// code and everything it wrote.
fn corduroy(workspace: &Path, args: &[&str], typed: &str) -> Result<Left, Failed> {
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
    let output = child.wait_with_output()?;
    let said = [output.stdout, output.stderr].concat();
    Ok((
        output.status.code(),
        String::from_utf8_lossy(&said).into_owned(),
    ))
}

#[test]
fn one_corduroy_hands_a_task_to_another_and_goes_on_with_its_answer() {
    let tools = plugin("pi-tools");
    let plugins = tools.parent().unwrap();
    // The other side: an agent of its own, in a workspace of its own, that writes a note.
    let far = scratch("acp-far");
    let (theirs, _) = model(vec![
        tool_call("write", &json!({"path": "note.txt", "content": "hello"})),
        answer("wrote note.txt"),
    ])
    .unwrap();
    fs::write(far.join("corduroy.toml"), agent_file(theirs, plugins)).unwrap();
    // This side: its model hands the task over, and is connected to the other through the
    // shell kernel, which starts the same command there.
    let near = scratch("acp-near");
    let (ours, _) = model(vec![
        tool_call(
            "other__prompt",
            &json!({"prompt": "write a note that says hello"}),
        ),
        answer("the other agent wrote it"),
    ])
    .unwrap();
    let connected = format!(
        "{}\n[experimental.harnesses.other]\ncommand = '{}'\n\
         args = ['--workspace', '{far}', 'acp']\ncwd = '{far}'\npermissions = \"allowed\"\n",
        agent_file(ours, plugins),
        env!("CARGO_BIN_EXE_corduroy"),
        far = far.display(),
    );
    fs::write(near.join("corduroy.toml"), connected).unwrap();

    // The person here allows the handing over; what the other side asks permission for is
    // allowed by the entry.
    let prompt = ["run", "have the other agent write a note"];
    let (code, said) = corduroy(&near, &prompt, "y\n").unwrap();

    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("the other agent wrote it"), "{said}");
    // The other side did the work, in its own workspace, and nowhere else.
    let note = fs::read_to_string(far.join("note.txt")).unwrap();
    assert_eq!(note, "hello");
    assert!(!near.join("note.txt").exists());
    // What it did is in this side's log, as events of the session the task was for.
    let log = fs::read_to_string(near.join(".corduroy/log.jsonl")).unwrap();
    for held in [
        r#""topic":"tool/wait""#,
        r#""topic":"connected/start""#,
        r#""topic":"connected/update""#,
        r#""verdict":"allow","gate":"harness-other""#,
        r#""stop":"end_turn""#,
        "wrote note.txt",
    ] {
        assert!(log.contains(held), "{held} is not in\n{log}");
    }
    // And the other side has a log of its own, which says who it was driven through.
    let theirs = fs::read_to_string(far.join(".corduroy/log.jsonl")).unwrap();
    assert!(theirs.contains(r#""via":"acp""#), "{theirs}");
}
