//! The `corduroy` binary end to end: an agent file, a model behind a fake OpenAI-compatible
//! endpoint on the loopback interface, the Pi tools and the approval gate, and a person
//! answering at the terminal. No network and no real model.

#[path = "support/chat.rs"]
pub mod chat;

use std::fs;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::thread;

use corduroy_test_support::{add_on, scratch};
use serde_json::{Value, json};

use crate::chat::{agent_file, answer, completion, model, tool_call};

/// Run `corduroy` in `workspace` with `args`, typing `typed` at it.
fn corduroy(workspace: &Path, args: &[&str], typed: &str) -> std::io::Result<Output> {
    corduroy_with(workspace, args, typed, &[])
}

/// The same, with `env` added to the command's environment.
fn corduroy_with(
    workspace: &Path,
    args: &[&str],
    typed: &str,
    env: &[(&str, &str)],
) -> std::io::Result<Output> {
    // Everything on standard output, as at a terminal, unless the test says otherwise.
    let together: &[&str] = if args.contains(&"--progress") {
        &[]
    } else {
        &["--progress", "stdout"]
    };
    let mut child = Command::new(env!("CARGO_BIN_EXE_corduroy"))
        .arg("--workspace")
        .arg(workspace)
        .args(together)
        .args(args)
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(typed.as_bytes())?;
    }
    child.wait_with_output()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_prompt_runs_through_a_real_provider_tools_and_a_person_answering_the_gate() {
    let workspace = scratch("cli-run");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let target = workspace.join("hello.txt");
    let (address, seen) = model(vec![
        tool_call("write", &json!({"path": target, "content": "hi\n"})),
        answer("I wrote hello.txt."),
    ])
    .unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, &add_ons),
    )
    .unwrap();

    // `y` answers the approval gate, which asks before a tool that writes.
    let output = corduroy(&workspace, &["run", "say", "hi", "in", "a", "file"], "y\n").unwrap();
    let stdout = text(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        text(&output.stderr)
    );
    assert!(stdout.contains("▸ write"), "{stdout}");
    assert!(stdout.contains("approval asks"), "{stdout}");
    assert!(stdout.contains("✓ Wrote 3 bytes"), "{stdout}");
    assert!(stdout.contains("I wrote hello.txt."), "{stdout}");
    assert_eq!(fs::read_to_string(&target).unwrap(), "hi\n");

    // The model saw the tools and the user's prompt; the key is in no request.
    let seen = seen.lock().unwrap().clone();
    let tools: Vec<&str> = seen[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["function"]["name"].as_str())
        .collect();
    assert!(
        tools.contains(&"bash") && tools.contains(&"write"),
        "{tools:?}"
    );
    assert!(seen[0].to_string().contains("say hi in a file"));

    // Everything is in the log, which a later process reads back.
    let log = corduroy(&workspace, &["log"], "").unwrap();
    let log = text(&log.stdout);
    for topic in [
        "tool/call",
        "gate/decision",
        "gate/answer",
        "tool/result",
        "run/end",
    ] {
        assert!(log.contains(topic), "{topic} missing from\n{log}");
    }
}

/// Start `corduroy` in `workspace` with `args` and somebody at its terminal: what they
/// type and what it says are the child's pipes.
fn attended(workspace: &Path, args: &[&str]) -> std::io::Result<std::process::Child> {
    Command::new(env!("CARGO_BIN_EXE_corduroy"))
        .arg("--workspace")
        .arg(workspace)
        .args(["--progress", "stdout"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
}

/// Where `line` says the agent's page is: `127.0.0.1:<port>`, and the token of its address.
fn page_at(line: &str) -> Option<(String, String)> {
    let address = line
        .split_whitespace()
        .find_map(|word| word.strip_prefix("http://"))?;
    let mut parts = address.split('/');
    Some((parts.next()?.to_owned(), parts.next()?.to_owned()))
}

/// Post `body` to `what` of the page at `host`, as its browser would, and return the status
/// line of the answer.
fn post_to_page(host: &str, token: &str, what: &str, body: &Value) -> std::io::Result<String> {
    let body = body.to_string();
    let mut stream = TcpStream::connect(host)?;
    write!(
        stream,
        "POST /{token}/{what} HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )?;
    let mut answered = String::new();
    stream.read_to_string(&mut answered)?;
    Ok(answered.lines().next().unwrap_or_default().to_owned())
}

/// Ask the page at `host` for `file`, and return the status line of the answer.
fn get_from_page(host: &str, token: &str, file: &str) -> std::io::Result<String> {
    let mut stream = TcpStream::connect(host)?;
    write!(
        stream,
        "GET /{token}/{file} HTTP/1.1\r\nHost: {host}\r\n\r\n"
    )?;
    let mut answered = String::new();
    stream.read_to_string(&mut answered)?;
    Ok(answered.lines().next().unwrap_or_default().to_owned())
}

/// Allow the call `call_1` of the session `main` on the page at `host`.
fn allow_on_page(host: &str, token: &str) -> std::io::Result<String> {
    let allow = json!({"session": "main", "call": "call_1", "allow": true});
    post_to_page(host, token, "answer", &allow)
}

/// Say `text` to the session `main` on the page at `host`, once the session is free: a run
/// that has said its last word has not quite ended. Returns the status line of the answer.
fn say_on_page(host: &str, token: &str, text: &str) -> std::io::Result<String> {
    let said = json!({"session": "main", "text": text});
    let mut answered = String::new();
    for _ in 0..100 {
        answered = post_to_page(host, token, "say", &said)?;
        if !answered.contains("409") {
            break;
        }
        thread::sleep(std::time::Duration::from_millis(50));
    }
    Ok(answered)
}

/// The lines `lines` gives up to and including the first for which `last` holds.
fn said_until(
    lines: &mut impl Iterator<Item = std::io::Result<String>>,
    last: impl Fn(&str) -> bool,
) -> Vec<String> {
    let mut said = Vec::new();
    for line in lines.map_while(Result::ok) {
        let done = last(&line);
        said.push(line);
        if done {
            break;
        }
    }
    said
}

#[test]
fn a_prompt_typed_on_the_page_runs_in_the_conversation_and_a_stop_ends_what_waits() {
    let workspace = scratch("cli-page-say");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let target = workspace.join("hello.txt");
    let (address, _seen) = model(vec![
        answer("hello from the model"),
        tool_call("write", &json!({"path": target, "content": "hi\n"})),
    ])
    .unwrap();
    let agent = format!(
        "{}\n[extensions.page]\nkind = \"page\"\n",
        agent_file(address, &add_ons)
    );
    fs::write(workspace.join("corduroy.toml"), agent).unwrap();
    // A conversation, with somebody at the terminal who types nothing.
    let mut child = attended(&workspace, &["--session", "main"]).unwrap();
    let terminal = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut said = said_until(&mut lines, |line| line.contains("type a prompt"));
    let (host, token) = said.iter().find_map(|line| page_at(line)).unwrap();

    let sent = say_on_page(&host, &token, "say hello").unwrap();
    assert!(sent.contains("200"), "{sent}");
    said.extend(said_until(&mut lines, |line| {
        line.contains("hello from the model")
    }));
    let sent = say_on_page(&host, &token, "write a file").unwrap();
    assert!(sent.contains("200"), "{sent}");
    said.extend(said_until(&mut lines, |line| line.contains("allow?")));
    // While the question waits a prompt is kept for the next run (decided, G24), and the
    // run can be stopped, which begins nothing: the kept prompt waits on.
    let hello = json!({"session": "main", "text": "hello?"});
    let kept = post_to_page(&host, &token, "say", &hello).unwrap();
    assert!(kept.contains("200"), "{kept}");
    let stop = json!({"session": "main"});
    let stopped = post_to_page(&host, &token, "stop", &stop).unwrap();
    assert!(stopped.contains("200"), "{stopped}");
    // The terminal, which was waiting for an answer, says the run has ended, with nothing
    // typed at it: this line comes while its input is still open.
    said.extend(said_until(&mut lines, |line| line == "stopped"));

    // The person leaves: the end of what they type.
    drop(terminal);
    said.extend(lines.map_while(Result::ok));
    assert!(child.wait().unwrap().success(), "{said:?}");
    let said = said.join("\n");
    for line in ["say hello (typed on page)", "■ stopping, as asked on page"] {
        assert!(said.contains(line), "{line} missing from\n{said}");
    }
    // Typed while the first run was ending, it may have been kept for a moment first.
    assert!(
        said.contains("write a file (typed on page)")
            || said.contains("kept until its time comes: write a file"),
        "{said}"
    );
    assert!(!target.exists(), "the call that was asked about ran");
    let log = text(&corduroy(&workspace, &["log"], "").unwrap().stdout);
    assert!(
        log.contains(r#""status":"stopped""#) && !log.contains(&token),
        "{log}"
    );
    assert!(log.contains("message/waiting"), "{log}");
}

#[test]
fn the_page_serves_its_reads_as_json_only_where_the_switch_says() {
    for (switch, json) in [("", "404"), ("[experimental]\npage_json = true\n", "200")] {
        let workspace = scratch("cli-page-json");
        let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
        let (address, _seen) = model(vec![]).unwrap();
        let agent = format!(
            "{}\n[extensions.page]\nkind = \"page\"\n{switch}",
            agent_file(address, &add_ons)
        );
        fs::write(workspace.join("corduroy.toml"), agent).unwrap();
        let mut child = attended(&workspace, &[]).unwrap();
        let terminal = child.stdin.take().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let said = said_until(&mut lines, |line| line.contains("type a prompt"));
        let (host, token) = said.iter().find_map(|line| page_at(line)).unwrap();

        // What the page itself reads is served either way, as the scripts it loads.
        for file in ["index.js", "agent.js", "live.js"] {
            let got = get_from_page(&host, &token, file).unwrap();
            assert!(got.contains("200"), "{switch}{file}: {got}");
        }
        for file in [
            "index.json",
            "events.json",
            "agent.json",
            "asks.json",
            "live.json",
        ] {
            let got = get_from_page(&host, &token, file).unwrap();
            assert!(got.contains(json), "{switch}{file}: {got}");
        }

        drop(terminal);
        let rest: Vec<String> = lines.map_while(Result::ok).collect();
        assert!(child.wait().unwrap().success(), "{said:?} {rest:?}");
    }
}

#[test]
fn a_gates_question_is_answered_on_the_page_while_the_terminal_waits() {
    let workspace = scratch("cli-page");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let target = workspace.join("hello.txt");
    let (address, _seen) = model(vec![
        tool_call("write", &json!({"path": target, "content": "hi\n"})),
        answer("I wrote hello.txt."),
    ])
    .unwrap();
    let agent = format!(
        "{}\n[extensions.page]\nkind = \"page\"\n",
        agent_file(address, &add_ons)
    );
    fs::write(workspace.join("corduroy.toml"), agent).unwrap();
    let mut child = attended(
        &workspace,
        &["--session", "main", "run", "say hi in a file"],
    )
    .unwrap();
    // Somebody is at the terminal, and types nothing.
    let terminal = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut said = Vec::new();
    for line in lines.by_ref().map_while(Result::ok) {
        let asked = line.contains("allow?");
        said.push(line);
        if asked {
            break;
        }
    }
    let (host, token) = said.iter().find_map(|line| page_at(line)).unwrap();

    let answered = allow_on_page(&host, &token).unwrap();

    assert!(answered.contains("200"), "{answered}");
    said.extend(lines.map_while(Result::ok));
    assert!(child.wait().unwrap().success(), "{said:?}");
    drop(terminal);
    let said = said.join("\n");
    assert!(said.contains("✓ allowed on page"), "{said}");
    assert!(said.contains("✓ Wrote 3 bytes"), "{said}");
    assert!(said.contains("I wrote hello.txt."), "{said}");
    assert_eq!(fs::read_to_string(&target).unwrap(), "hi\n");
    // The answer is in the log as given through the page. The address is not: it lets in
    // whoever has it, and the log is something the agent's tools can read.
    let log = text(&corduroy(&workspace, &["log"], "").unwrap().stdout);
    assert!(
        log.contains(r#""allow":true"#) && log.contains(r#""via":"page""#),
        "{log}"
    );
    assert!(
        !log.contains(&token) && !log.contains("the agent's page"),
        "{log}"
    );
}

#[test]
fn a_report_says_what_a_run_waited_on_and_a_session_has_its_part_of_the_log() {
    let workspace = scratch("cli-report");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let target = workspace.join("hello.txt");
    let (address, _seen) = model(vec![
        tool_call("write", &json!({"path": target, "content": "hi\n"})),
        answer("I wrote hello.txt."),
    ])
    .unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, &add_ons),
    )
    .unwrap();
    let run = corduroy(&workspace, &["--session", "main", "run", "write it"], "y\n").unwrap();
    assert!(run.status.success(), "{}", text(&run.stderr));

    // The report says what the run waited on, and names the build and the agent's model.
    let report = corduroy(&workspace, &["report"], "").unwrap();
    let report = text(&report.stdout);
    for said in [
        "corduroy 0.",
        "model     fake-model from fake",
        "run 1 of 1 in `main`: ",
        ", finished",
        "model   fake/fake-model asked with 1 messages and",
        "answered: 10 in, 5 out, stop tool_calls",
        "person  approval asked about write (call_1) in `main`: allowed",
        "tool    write (call_1) in `main`: returned",
        "[harness] model/request",
    ] {
        assert!(report.contains(said), "{said} missing from\n{report}");
    }

    // A session's part of the log is its own events, each with its time to the millisecond.
    let own = corduroy(&workspace, &["--session", "main", "log"], "").unwrap();
    let own = text(&own.stdout);
    assert!(
        own.contains("run/end") && !own.contains("process/start"),
        "{own}"
    );
    assert!(
        own.lines()
            .all(|line| line.get(19..20) == Some(".") && line.get(23..24) == Some("Z")),
        "{own}"
    );
}

#[test]
fn the_providers_settings_reach_the_model() {
    let workspace = scratch("cli-settings");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let (address, seen) = model(vec![answer("Hello.")]).unwrap();
    let agent = agent_file(address, &add_ons).replace(
        "streaming = false\n",
        "streaming = false\nmax_tokens = 1234\ntemperature = 0.25\n",
    );
    fs::write(workspace.join("corduroy.toml"), agent).unwrap();

    let output = corduroy(&workspace, &["run", "hi"], "").unwrap();
    assert!(output.status.success(), "{}", text(&output.stderr));

    let seen = seen.lock().unwrap().clone();
    let request = &seen[0];
    let max_tokens = request
        .get("max_tokens")
        .or_else(|| request.get("max_completion_tokens"));
    assert_eq!(max_tokens, Some(&json!(1234)), "{request}");
    assert_eq!(request["temperature"], json!(0.25), "{request}");
}

/// A prompt given with an id is run once: given again, by a program that sent it again
/// after a timeout, it is not run and the command says so and succeeds.
#[test]
fn a_prompt_given_again_with_its_id_is_not_run_again() {
    let workspace = scratch("cli-message-id");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let (address, seen) = model(vec![answer("Done.")]).unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, &add_ons),
    )
    .unwrap();

    let first = corduroy(&workspace, &["--id", "job-1", "run", "do it"], "").unwrap();
    assert!(first.status.success(), "{}", text(&first.stderr));
    let again = corduroy(&workspace, &["--id", "job-1", "run", "do it"], "").unwrap();
    assert!(again.status.success(), "{}", text(&again.stderr));
    assert!(
        text(&again.stdout).contains("it is not run again"),
        "{}",
        text(&again.stdout)
    );
    // The model was asked once.
    assert_eq!(seen.lock().unwrap().len(), 1);
    let log = corduroy(&workspace, &["log"], "").unwrap();
    assert!(
        text(&log.stdout).contains("message/repeated"),
        "{}",
        text(&log.stdout)
    );
}

/// With nobody at the terminal the run waits in the log; a later process answers it.
#[test]
fn a_run_waits_across_processes_for_its_answer() {
    let workspace = scratch("cli-wait");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let target = workspace.join("later.txt");
    let (address, _seen) = model(vec![
        tool_call("write", &json!({"path": target, "content": "later"})),
        answer("Done, once you said so."),
    ])
    .unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, &add_ons),
    )
    .unwrap();

    let first = corduroy(&workspace, &["run", "write", "later"], "").unwrap();
    assert_eq!(
        first.status.code(),
        Some(7),
        "waiting has a code of its own"
    );
    assert!(text(&first.stdout).contains("corduroy continue"));
    assert!(!target.exists());

    let second = corduroy(&workspace, &["continue"], "y\n").unwrap();
    let stdout = text(&second.stdout);
    assert!(
        second.status.success(),
        "{stdout}\n{}",
        text(&second.stderr)
    );
    assert!(stdout.contains("Done, once you said so."), "{stdout}");
    assert_eq!(fs::read_to_string(&target).unwrap(), "later");
}

/// A program that drives the command reads the answer on standard output and nothing else,
/// and an answer it gives a gate goes to the question it names or to none.
#[test]
fn a_program_reads_the_answer_alone_and_answers_a_question_by_its_id() {
    let workspace = scratch("cli-driven");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let target = workspace.join("later.txt");
    let (address, _seen) = model(vec![
        tool_call("write", &json!({"path": target, "content": "later"})),
        answer("Done, once you said so."),
    ])
    .unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, &add_ons),
    )
    .unwrap();
    // Standard output is a pipe here, so progress is kept apart without being asked.
    let driven = |args: &[&str], typed: &str| {
        let mut all = vec!["--progress", "stderr"];
        all.extend_from_slice(args);
        corduroy(&workspace, &all, typed).unwrap()
    };

    let first = driven(&["run", "write", "later"], "");
    assert_eq!(first.status.code(), Some(7));
    assert_eq!(text(&first.stdout), "", "nothing was answered yet");
    let progress = text(&first.stderr);
    assert!(
        progress.contains("▸ write") && progress.contains("approval asks (call_1):"),
        "{progress}"
    );
    assert!(progress.contains("about call_1"), "{progress}");

    // Answers prepared for other questions are given to none, however many there are.
    let wrong = driven(&["continue"], "@call_9 y\n@call_8 y\n");
    assert_eq!(wrong.status.code(), Some(7), "{}", text(&wrong.stderr));
    assert!(
        text(&wrong.stderr).contains("no question `call_9` is waiting"),
        "{}",
        text(&wrong.stderr)
    );
    assert!(!target.exists());

    let right = driven(&["continue"], "@call_1 y\n");
    assert!(right.status.success(), "{}", text(&right.stderr));
    assert_eq!(text(&right.stdout), "Done, once you said so.\n");
    assert!(text(&right.stderr).contains("✓"), "{}", text(&right.stderr));
    assert_eq!(fs::read_to_string(&target).unwrap(), "later");
}

/// Left to itself, the command keeps progress apart whenever its output is not a terminal.
#[test]
fn progress_goes_to_standard_error_when_the_output_is_piped() {
    let workspace = scratch("cli-piped");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let (address, _seen) = model(vec![
        tool_call("read", &json!({"path": "notes.txt"})),
        answer("It says hello."),
    ])
    .unwrap();
    fs::write(workspace.join("notes.txt"), "hello").unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, &add_ons),
    )
    .unwrap();

    let piped = Command::new(env!("CARGO_BIN_EXE_corduroy"))
        .arg("--workspace")
        .arg(&workspace)
        .args(["run", "what does notes.txt say?"])
        .stdin(Stdio::null())
        .output()
        .unwrap();

    assert!(piped.status.success(), "{}", text(&piped.stderr));
    assert_eq!(text(&piped.stdout), "It says hello.\n");
    assert!(
        text(&piped.stderr).contains("▸ read"),
        "{}",
        text(&piped.stderr)
    );
}

#[test]
fn a_run_left_waiting_can_be_stopped_from_another_process() {
    let workspace = scratch("cli-stop");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let target = workspace.join("never.txt");
    let (address, _seen) = model(vec![
        tool_call("write", &json!({"path": target, "content": "never"})),
        answer("Starting over."),
    ])
    .unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, &add_ons),
    )
    .unwrap();
    let waiting = corduroy(&workspace, &["--session", "main", "run", "write it"], "").unwrap();
    assert!(text(&waiting.stdout).contains("corduroy continue"));

    let stopped = corduroy(&workspace, &["stop"], "").unwrap();
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    assert!(text(&stopped.stdout).contains("stopped the run of `main`"));
    let again = corduroy(&workspace, &["stop"], "").unwrap();
    assert!(text(&again.stdout).contains("`main` has no run to stop"));

    // The write never ran, and the session takes a new prompt.
    assert!(!target.exists());
    let next = corduroy(&workspace, &["run", "start", "over"], "").unwrap();
    assert!(
        text(&next.stdout).contains("Starting over."),
        "{}",
        text(&next.stdout)
    );
}

#[test]
fn a_declined_call_goes_back_to_the_model_with_the_reason() {
    let workspace = scratch("cli-decline");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let target = workspace.join("nope.txt");
    let (address, seen) = model(vec![
        tool_call("write", &json!({"path": target, "content": "x"})),
        answer("Understood, I left it alone."),
    ])
    .unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, &add_ons),
    )
    .unwrap();

    let output = corduroy(&workspace, &["run", "write", "nope"], "not today\n").unwrap();
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(!target.exists());
    // The second request carries the person's reason as the tool's error.
    let seen = seen.lock().unwrap().clone();
    assert!(seen[1].to_string().contains("not today"), "{}", seen[1]);
}

#[test]
fn each_process_records_what_it_runs_as_before_anything_else() {
    let workspace = scratch("cli-process");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let (address, _seen) = model(Vec::new()).unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, &add_ons),
    )
    .unwrap();

    let check = corduroy(&workspace, &["check"], "").unwrap();
    assert!(check.status.success(), "{}", text(&check.stderr));
    let log = text(&corduroy(&workspace, &["log"], "").unwrap().stdout);

    // `check`'s; the `log` that read it back only read it, and wrote nothing.
    let starts: Vec<&str> = log
        .lines()
        .filter(|line| line.contains("[harness] process/start"))
        .collect();
    assert_eq!(starts.len(), 1, "{log}");
    let again = text(&corduroy(&workspace, &["log"], "").unwrap().stdout);
    assert_eq!(again, log, "reading the log changed it");
    assert!(
        log.starts_with(starts[0]) && starts[0].contains(" #1 "),
        "{log}"
    );
    let version = format!(r#""version":"{}""#, env!("CARGO_PKG_VERSION"));
    for field in [
        r#""program":"corduroy""#,
        r#""world":"corduroy:add-on@0.1.0""#,
        &version,
    ] {
        assert!(
            starts[0].contains(field),
            "{field} missing from {}",
            starts[0]
        );
    }
}

#[test]
fn a_name_no_session_may_have_is_said_and_the_conversation_goes_on() {
    let workspace = scratch("cli-session-name");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let (address, _seen) = model(Vec::new()).unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, &add_ons),
    )
    .unwrap();

    let typed = "/session My Chat\n/session kid\n/exit\n";
    let chat = corduroy(&workspace, &[], typed).unwrap();
    let named = corduroy(&workspace, &["--session", "Side"], "/exit\n").unwrap();

    assert!(chat.status.success(), "{}", text(&chat.stderr));
    let shown = text(&chat.stdout);
    assert!(shown.contains("`My Chat` cannot name a session"), "{shown}");
    assert!(!named.status.success());
    let why = text(&named.stderr);
    assert!(why.contains("`Side` cannot name a session"), "{why}");
    let sessions = text(&corduroy(&workspace, &["sessions"], "").unwrap().stdout);
    assert_eq!(sessions.lines().count(), 1, "{sessions}");
    assert!(sessions.starts_with("kid (from 2"), "{sessions}");
}

#[test]
fn a_session_is_removed_with_those_it_started_and_leaves_a_marker() {
    let workspace = scratch("cli-remove");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let (address, _seen) = model(Vec::new()).unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, &add_ons),
    )
    .unwrap();
    // `side`, and `kid` started from it at the prompt.
    let chat = corduroy(&workspace, &["--session", "side"], "/session kid\n/exit\n").unwrap();
    assert!(chat.status.success(), "{}", text(&chat.stderr));

    let removed = corduroy(&workspace, &["sessions", "remove", "side"], "").unwrap();
    let missing = corduroy(&workspace, &["sessions", "remove", "nobody"], "").unwrap();

    assert!(removed.status.success(), "{}", text(&removed.stderr));
    assert!(
        text(&removed.stdout)
            .contains("removed `side` from the log, with the sessions it started: `kid`"),
        "{}",
        text(&removed.stdout)
    );
    assert!(!missing.status.success());
    assert!(
        text(&missing.stderr).contains("there is no session `nobody`"),
        "{}",
        text(&missing.stderr)
    );
    let sessions = text(&corduroy(&workspace, &["sessions"], "").unwrap().stdout);
    assert_eq!(sessions.trim(), "");
    let log = text(&corduroy(&workspace, &["log"], "").unwrap().stdout);
    for marker in [
        r#"session/removed {"session":"kid"}"#,
        r#"session/removed {"session":"side"}"#,
    ] {
        assert!(log.contains(marker), "{marker} missing from\n{log}");
    }
    assert!(!log.contains(" side [") && !log.contains(" kid ["), "{log}");
}

#[test]
fn a_tree_granted_the_old_way_is_pointed_at() {
    let workspace = scratch("cli-narrow");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    fs::create_dir_all(workspace.join("deep")).unwrap();
    fs::write(workspace.join("deep/a.txt"), "deep down").unwrap();
    let (address, _seen) = model(vec![
        tool_call("read", &json!({"path": "deep/a.txt"})),
        answer("Done."),
    ])
    .unwrap();
    let agent = agent_file(address, &add_ons);
    let at = format!("{{{}}}", "workspace");
    let old = agent.replace(
        &format!("fs-read = [\"{at}/**\"]"),
        &format!("fs-read = [\"{at}\", \"{at}/*\"]"),
    );
    assert_ne!(old, agent);
    fs::write(workspace.join("corduroy.toml"), old).unwrap();

    let said = format!("pi-tools: fs-read `{at}/*` reaches one level; write `{at}/**`");
    let report = text(&corduroy(&workspace, &["check"], "").unwrap().stdout);
    assert!(report.contains(&format!("narrow    {said}")), "{report}");
    let stdout = text(&corduroy(&workspace, &["run", "read"], "").unwrap().stdout);
    assert!(stdout.contains(&format!("! add-on {said}")), "{stdout}");
    assert!(
        stdout.contains("! pi-tools was refused `fs-read`"),
        "{stdout}"
    );
}

#[test]
fn check_says_what_the_agent_has_and_an_add_on_cannot_read_the_agent_file() {
    let workspace = scratch("cli-check");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let agent = workspace.join("corduroy.toml");
    let (address, _seen) = model(vec![
        tool_call("read", &json!({"path": agent})),
        answer("I could not read it."),
    ])
    .unwrap();
    fs::write(&agent, agent_file(address, &add_ons)).unwrap();

    let check = corduroy(&workspace, &["check"], "").unwrap();
    let report = text(&check.stdout);
    assert!(check.status.success(), "{report}\n{}", text(&check.stderr));
    assert!(report.contains("tool      read (read-only)"), "{report}");
    assert!(report.contains("gates     approval"), "{report}");
    // Which file it read, since a person may keep several, and that no page is turned on.
    let read = format!("agent     {}", agent.display());
    assert!(report.starts_with(&read), "{report}");
    assert!(
        report.contains("fronts    none (the terminal alone)"),
        "{report}"
    );
    // A provider asked for by a name the file does not have is refused at once.
    let unknown = corduroy(&workspace, &["--provider", "elsewhere", "check"], "").unwrap();
    assert!(!unknown.status.success());
    let refused = text(&unknown.stderr);
    assert!(
        refused.contains("`--provider elsewhere` names no [providers.elsewhere] entry")
            && refused.contains("this agent has fake"),
        "{refused}"
    );
    // With the page turned on, `check` says so, and serves nothing to say it.
    let with_page = format!(
        "{}\n[extensions.page]\nkind = \"page\"\n",
        agent_file(address, &add_ons)
    );
    fs::write(&agent, with_page).unwrap();
    let report = text(&corduroy(&workspace, &["check"], "").unwrap().stdout);
    assert!(report.contains("fronts    page"), "{report}");
    assert!(!report.contains("http://"), "{report}");
    fs::write(&agent, agent_file(address, &add_ons)).unwrap();

    // `read` only reads, so smart mode lets it run; the add-on host still refuses the agent file.
    let output = corduroy(&workspace, &["run", "read", "your", "grants"], "").unwrap();
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains("! pi-tools was refused `fs-read`"),
        "{stdout}"
    );
}

#[test]
fn missing_certificate_paths_leave_check_working_and_only_affect_clients_that_use_them() {
    let workspace = scratch("cli-certificates");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let (address, seen) = model(vec![answer("Reached the model.")]).unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, &add_ons),
    )
    .unwrap();
    let missing = workspace.join("no-such-certificates.pem");
    // Both places certificates are looked for: a test run is given a directory of them.
    let env = [
        ("SSL_CERT_FILE", missing.to_str().unwrap()),
        ("SSL_CERT_DIR", missing.to_str().unwrap()),
    ];

    // A command that asks no model says what the agent has, as ever.
    let check = corduroy_with(&workspace, &["check"], "", &env).unwrap();
    let report = text(&check.stdout);
    assert!(check.status.success(), "{report}\n{}", text(&check.stderr));
    assert!(report.contains("tool      read (read-only)"), "{report}");

    assert!(seen.lock().unwrap().is_empty(), "check asked the model");

    let run = corduroy_with(&workspace, &["run", "hi"], "", &env).unwrap();
    let said = format!("{}{}", text(&run.stdout), text(&run.stderr));
    if cfg!(any(target_vendor = "apple", windows)) {
        // The native verifier uses the system trust store. These paths do not break it.
        assert!(run.status.success(), "{said}");
        assert!(said.contains("Reached the model."), "{said}");
        assert_eq!(seen.lock().unwrap().len(), 1);
    } else {
        // Where the paths supply the roots, building the client fails before sending.
        assert_eq!(run.status.code(), Some(1), "{said}");
        assert!(said.contains("SSL_CERT_FILE names"), "{said}");
        assert!(said.contains("no-such-certificates.pem"), "{said}");
        assert!(seen.lock().unwrap().is_empty(), "the model was asked");
    }
}

#[test]
fn a_broken_agent_file_is_reported_with_where() {
    let workspace = scratch("cli-broken");
    fs::write(
        workspace.join("corduroy.toml"),
        "provider = \"x\"\nmodel = 3\n",
    )
    .unwrap();
    let output = corduroy(&workspace, &["check"], "").unwrap();
    assert!(!output.status.success());
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("corduroy.toml") && stderr.contains("model"),
        "{stderr}"
    );
}

/// An MCP server in the agent file: started through the shell kernel, its tools offered to
/// the model under the server's name. The server is a Python script, so this needs `python3`.
#[test]
fn an_mcp_server_in_the_agent_file_gives_the_model_its_tools() {
    let workspace = scratch("cli-mcp");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let server =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../corduroy-mcp/tests/fixtures/server.py");
    let (address, seen) = model(vec![
        tool_call("fixture__add", &json!({"a": 20, "b": 22})),
        answer("It is 42."),
    ])
    .unwrap();
    let agent = format!(
        "{}\n[mcp.fixture]\ncommand = \"python3\"\nargs = [\"{}\"]\n",
        agent_file(address, &add_ons),
        server.display()
    );
    fs::write(workspace.join("corduroy.toml"), agent).unwrap();

    let output = corduroy(&workspace, &["run", "add", "them"], "y\n").unwrap();
    let stdout = text(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        text(&output.stderr)
    );
    assert!(stdout.contains("▸ fixture__add"), "{stdout}");
    assert!(stdout.contains("✓ 42"), "{stdout}");
    let seen = seen.lock().unwrap().clone();
    assert!(seen[0].to_string().contains("fixture__echo"));
}

/// A sub-agent from the agent file: the model delegates, the child's work is shown indented
/// under its session, and its answer comes back to the parent.
#[test]
fn tools_go_by_full_names_but_for_the_bare_names_the_table_gives() {
    let workspace = scratch("cli-tool-names");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let (address, _seen) = model(vec![answer("Hello.")]).unwrap();
    let agent = agent_file(address, &add_ons)
        .replace(
            "bash = \"pi-tools__bash\"\n",
            "shell = \"pi-tools__bash\"\n",
        )
        .replace("edit = \"pi-tools__edit\"\n", "");
    fs::write(workspace.join("corduroy.toml"), &agent).unwrap();

    let output = corduroy(&workspace, &["check"], "").unwrap();
    let check = text(&output.stdout);
    for tool in [
        "tool      shell (= pi-tools__bash)\n",
        "tool      read (read-only) (= pi-tools__read)\n",
        "tool      pi-tools__edit\n",
    ] {
        assert!(check.contains(tool), "{tool}: {check}");
    }
    assert!(!check.contains("tool      bash"), "{check}");
    assert!(!check.contains("tool      edit"), "{check}");

    // A line for an add-on the file does not list is found before anything starts.
    let wrong = agent.replace("read = \"pi-tools__read\"", "read = \"files__read\"");
    fs::write(workspace.join("corduroy.toml"), wrong).unwrap();
    let output = corduroy(&workspace, &["check"], "").unwrap();
    let said = text(&output.stderr);
    assert!(
        !output.status.success() && said.contains("of an add-on this file lists"),
        "{said}"
    );
}

#[test]
fn a_bare_name_that_moves_is_said() {
    let workspace = scratch("cli-name-moved");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let (address, _seen) = model(vec![answer("Hello.")]).unwrap();
    let agent = agent_file(address, &add_ons);
    fs::write(workspace.join("corduroy.toml"), &agent).unwrap();
    let output = corduroy(&workspace, &["check"], "").unwrap();
    assert!(!text(&output.stdout).contains("now goes to"));

    let lean = format!(
        "{}\n[[add-ons]]\nname = \"lean-shell\"\npath = \"{}\"\nconfig = {{ kernel = \"shell\" }}\n\
         grants = {{ kernel = \"shell\" }}\n",
        agent.replace("bash = \"pi-tools__bash\"", "bash = \"lean-shell__bash\""),
        add_ons.join("lean_shell.wasm").display()
    );
    fs::write(workspace.join("corduroy.toml"), lean).unwrap();
    let output = corduroy(&workspace, &["check"], "").unwrap();
    let said = text(&output.stdout);
    assert!(
        said.contains(
            "! `bash` now goes to `lean-shell__bash`, in the place of `pi-tools__bash`, which \
             keeps its own name"
        ),
        "{said}"
    );
    assert!(said.contains("tool      pi-tools__bash"), "{said}");
}

#[test]
fn a_deny_list_that_names_no_tool_drives_no_run() {
    let workspace = scratch("cli-unmatched");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let (address, _seen) = model(vec![answer("Hello.")]).unwrap();
    let agent = agent_file(address, &add_ons);
    let lists = |deny: &str| {
        agent.replace(
            "config = { mode = \"smart\" }",
            &format!("config = {{ mode = \"smart\", deny = [\"{deny}\"], allow = [\"note\"] }}"),
        )
    };
    fs::write(workspace.join("corduroy.toml"), lists("shell")).unwrap();

    let output = corduroy(&workspace, &["check"], "").unwrap();
    let said = text(&output.stdout);
    for line in [
        "! `shell` on approval's deny list is the name of no tool",
        "! `note` on approval's allow list is the name of no tool",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
    let output = corduroy(&workspace, &["run", "hi"], "").unwrap();
    let said = text(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(
        said.contains("no run is driven while a deny list names no tool (`shell`)"),
        "{said}"
    );

    // Named as [tools] names it, the run goes ahead; an allow naming nothing only warns.
    fs::write(workspace.join("corduroy.toml"), lists("bash")).unwrap();
    let output = corduroy(&workspace, &["run", "hi"], "").unwrap();
    assert!(output.status.success(), "{}", text(&output.stderr));
}

#[test]
fn a_delegated_task_is_shown_under_its_sub_agent() {
    let workspace = scratch("cli-subagent");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let (address, seen) = model(vec![
        tool_call("delegate", &json!({"task": "List the workspace."})),
        tool_call("tree", &json!({})),
        answer("It is empty but for corduroy.toml."),
        answer("The sub-agent found only corduroy.toml."),
    ])
    .unwrap();
    let agent = format!(
        "{}\n[[add-ons]]\nname = \"subagents\"\npath = \"{}\"\ngrants = {{ service = \"sessions\" }}\n",
        agent_file(address, &add_ons)
            .replace("[tools]\n", "[tools]\ndelegate = \"subagents__delegate\"\n"),
        add_ons.join("subagents.wasm").display()
    );
    fs::write(workspace.join("corduroy.toml"), agent).unwrap();

    // `y` lets the delegate call through the approval gate; the sub-agent's tree only reads.
    let output = corduroy(
        &workspace,
        &["--session", "main", "run", "what is here?"],
        "y\n",
    )
    .unwrap();
    let stdout = text(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        text(&output.stderr)
    );
    assert!(stdout.contains("▸ delegate"), "{stdout}");
    assert!(stdout.contains("  [main/1] ▸ tree"), "{stdout}");
    assert!(
        stdout.contains("The sub-agent found only corduroy.toml."),
        "{stdout}"
    );
    // The parent's next request carried the child's answer as the delegate call's result.
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen[3]
            .to_string()
            .contains("It is empty but for corduroy.toml."),
        "{}",
        seen[3]
    );
}

/// A provider the agent does not use, whose key is not set, is reported, not fatal.
#[test]
fn a_spare_provider_without_its_key_does_not_stop_the_agent() {
    let workspace = scratch("cli-spare");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let (address, _seen) = model(vec![answer("Still here.")]).unwrap();
    let agent = format!(
        "{}\n[providers.spare]\nkind = \"anthropic\"\napi_key_env = \"CORDUROY_TEST_UNSET_KEY\"\n",
        agent_file(address, &add_ons)
    );
    fs::write(workspace.join("corduroy.toml"), agent).unwrap();

    let check = corduroy(&workspace, &["check"], "").unwrap();
    let report = text(&check.stdout);
    assert!(
        report.contains("provider spare"),
        "{report}\n{}",
        text(&check.stderr)
    );
    assert!(report.contains("CORDUROY_TEST_UNSET_KEY"), "{report}");
    assert!(report.contains("tool      read"), "{report}");

    // The agent can do without it, so runs are driven all the same.
    let run = corduroy(&workspace, &["run", "hi"], "").unwrap();
    assert!(run.status.success(), "{}", text(&run.stdout));
    assert!(text(&run.stdout).contains("Still here."));
}

/// A gate that does not start is no reason to allow what it would have asked about: no run
/// is driven until the agent file is fixed, and the model is never asked.
#[test]
fn a_part_that_did_not_start_keeps_every_run_from_starting() {
    let workspace = scratch("cli-unstarted");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let target = workspace.join("unasked.txt");
    let (address, seen) = model(vec![
        tool_call("write", &json!({"path": target, "content": "unasked"})),
        answer("Written."),
    ])
    .unwrap();
    let agent = agent_file(address, &add_ons).replace("mode = \"smart\"", "mode = \"yolo\"");
    fs::write(workspace.join("corduroy.toml"), agent).unwrap();

    for args in [&["run", "write", "it"][..], &["continue"], &[]] {
        let refused = corduroy(&workspace, args, "write it\n").unwrap();
        let said = format!("{}{}", text(&refused.stdout), text(&refused.stderr));
        assert_eq!(refused.status.code(), Some(1), "{args:?}: {said}");
        assert!(said.contains("plugin approval did not start"), "{said}");
        assert!(
            said.contains("no run is driven while part of the agent did not start (`approval`)"),
            "{said}"
        );
    }
    assert!(!target.exists());
    assert!(seen.lock().unwrap().is_empty(), "the model was asked");
    let check = corduroy(&workspace, &["check"], "").unwrap();
    assert_eq!(check.status.code(), Some(1));
}

/// A prompt given to a session whose run still waits is kept, to begin the next run when
/// that one ends, and the command says so rather than leaving the wait to be taken for the
/// prompt's own (decided 6 December 2026, G24).
#[test]
fn a_prompt_for_a_session_that_waits_is_kept_for_the_next_run() {
    let workspace = scratch("cli-kept");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let target = workspace.join("later.txt");
    let (address, seen) = model(vec![
        tool_call("write", &json!({"path": target, "content": "later"})),
        answer("Done."),
        answer("Something else, done."),
    ])
    .unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, &add_ons),
    )
    .unwrap();
    let first = corduroy(&workspace, &["--session", "main", "run", "write later"], "").unwrap();
    assert_eq!(first.status.code(), Some(7));

    let second = corduroy(&workspace, &["--last", "run", "something else"], "").unwrap();
    let said = text(&second.stdout);
    assert_eq!(second.status.code(), Some(7), "{said}");
    assert!(
        said.contains("! the prompt is kept: `main` has a run that still waits"),
        "{said}"
    );
    let log = text(&corduroy(&workspace, &["log"], "").unwrap().stdout);
    assert!(log.contains("message/waiting"), "{log}");
    assert_eq!(
        seen.lock().unwrap().len(),
        1,
        "only the first prompt was sent"
    );

    // The answer lets the first run end, and the kept prompt then begins its own.
    let continued = corduroy(&workspace, &["continue"], "y\n").unwrap();
    let said = text(&continued.stdout);
    assert!(continued.status.success(), "{said}");
    assert!(said.contains("Something else, done."), "{said}");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 3);
    assert!(
        seen[2].to_string().contains("something else"),
        "{}",
        seen[2]
    );
}

/// The help is what was asked for, on standard output, whatever it is asked about.
#[test]
fn help_is_on_standard_output_and_a_command_has_its_part() {
    let workspace = scratch("cli-help");
    for args in [&["help"][..], &["--help"], &["-h"]] {
        let help = corduroy(&workspace, args, "").unwrap();
        let said = text(&help.stdout);
        assert!(help.status.success(), "{args:?}: {}", text(&help.stderr));
        assert!(said.contains("commands:") && said.contains("driven by a program:"));
        assert!(said.contains("  run PROMPT"), "{said}");
    }
    for args in [&["help", "run"][..], &["run", "--help"], &["--help", "run"]] {
        let help = corduroy(&workspace, args, "").unwrap();
        let said = text(&help.stdout);
        assert!(help.status.success(), "{args:?}: {}", text(&help.stderr));
        assert!(
            said.contains("The words after `run` are the prompt"),
            "{said}"
        );
        assert!(!said.contains("commands:"), "{said}");
    }
    // Nothing is put together, and nothing is written, for help.
    assert!(!workspace.join(".corduroy").exists());

    let unknown = corduroy(&workspace, &["frobnicate"], "").unwrap();
    assert_eq!(unknown.status.code(), Some(1));
    assert!(
        text(&unknown.stderr).contains("there is no command `frobnicate`: `corduroy help`"),
        "{}",
        text(&unknown.stderr)
    );
    let bare = corduroy(&workspace, &["run"], "").unwrap();
    assert_eq!(bare.status.code(), Some(1));
    assert!(
        text(&bare.stderr).contains("which is: `corduroy run PROMPT`"),
        "{}",
        text(&bare.stderr)
    );
}

/// While another corduroy drives runs in the workspace, the log is read alongside it, and a
/// second writer is told who has the log. On Windows the writer's lock keeps readers out.
#[cfg(not(windows))]
#[test]
fn the_log_is_read_while_another_corduroy_holds_it() {
    let workspace = scratch("cli-alongside");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let (address, _seen) = model(vec![answer("First answer.")]).unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        agent_file(address, &add_ons),
    )
    .unwrap();
    let first = corduroy(
        &workspace,
        &["--session", "main", "run", "first prompt"],
        "",
    )
    .unwrap();
    assert!(first.status.success(), "{}", text(&first.stdout));

    // A conversation holds the log while it waits for something to be typed.
    let mut held = attended(&workspace, &[]).unwrap();
    let mut said = BufReader::new(held.stdout.take().unwrap()).lines();
    let ready = said_until(&mut said, |line| line.contains("type a prompt"));
    assert!(!ready.is_empty(), "the conversation did not start");

    let log = corduroy(&workspace, &["log"], "").unwrap();
    assert!(log.status.success(), "{}", text(&log.stderr));
    assert!(text(&log.stdout).contains("first prompt"));
    let sessions = corduroy(&workspace, &["sessions"], "").unwrap();
    assert_eq!(text(&sessions.stdout), "main  first prompt\n");
    let report = corduroy(&workspace, &["report"], "").unwrap();
    let reported = text(&report.stdout);
    assert!(report.status.success(), "{}", text(&report.stderr));
    assert!(
        reported.contains("agent     not put together here"),
        "{reported}"
    );
    assert!(reported.contains("run 1 of 1 in `main`"), "{reported}");

    let second = corduroy(&workspace, &["run", "again"], "").unwrap();
    assert_eq!(second.status.code(), Some(1));
    // The refusal names the process that holds it, which a signal stops.
    let holds = format!("the process that last opened it is {}", held.id());
    assert!(
        text(&second.stderr).contains(&holds),
        "{}",
        text(&second.stderr)
    );
    assert!(
        text(&second.stderr).contains("another process holds it"),
        "{}",
        text(&second.stderr)
    );
    let stop = corduroy(&workspace, &["stop"], "").unwrap();
    assert!(
        text(&stop.stderr).contains("Ctrl-C (SIGINT) to that process"),
        "{}",
        text(&stop.stderr)
    );

    drop(held.stdin.take());
    assert!(held.wait().unwrap().success());
}

/// The second of the six guarantees, as far as it is built: the shell holds no variable of
/// the command's own environment, where the provider's key is, unless the agent file says.
#[test]
fn the_shell_sees_the_variables_the_agent_file_lists_and_not_the_providers_key() {
    let workspace = scratch("cli-shell-env");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let shown = "echo \"key=[$FAKE_MODEL_KEY] set=[$GREETING] passed=[$PASSED] not=[$NOT_PASSED]\"";
    let (address, _seen) = model(vec![
        tool_call("bash", &json!({"command": shown})),
        answer("Looked."),
    ])
    .unwrap();
    let agent = agent_file(address, &add_ons)
        .replace(
            "streaming = false\n",
            "streaming = false\napi_key_env = \"FAKE_MODEL_KEY\"\n",
        )
        .replace(
            "kind = \"shell\"\n",
            "kind = \"shell\"\nenv = { GREETING = \"hello\" }\npass = [\"PASSED\"]\n",
        );
    fs::write(workspace.join("corduroy.toml"), agent).unwrap();
    let env = [
        ("FAKE_MODEL_KEY", "s3cret-key"),
        ("PASSED", "through"),
        ("NOT_PASSED", "kept"),
    ];

    // `y` answers the approval gate, which asks before a command runs.
    let output = corduroy_with(&workspace, &["run", "look"], "y\n", &env).unwrap();
    let stdout = text(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        text(&output.stderr)
    );

    let log = corduroy_with(&workspace, &["log"], "", &env).unwrap();
    let log = text(&log.stdout);
    assert!(
        log.contains("key=[] set=[hello] passed=[through] not=[]"),
        "{log}\n{stdout}"
    );
    assert!(!log.contains("s3cret-key"), "{log}");
}

/// The confined shell (X29): the agent's commands write the workspace and nothing outside
/// it, and what the system does not hold of what the agent file lists is said every time.
/// Where the system cannot confine a shell the test says so and passes, unless
/// `CORDUROY_REQUIRE_CONFINEMENT` is set (CI).
#[test]
fn the_confined_shell_writes_the_workspace_and_says_what_it_does_not_hold() {
    let workspace = scratch("cli-confined");
    let elsewhere = scratch("cli-confined-elsewhere");
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let command = format!(
        "echo in > made; echo out > '{}'; echo done",
        elsewhere.join("made").display()
    );
    let (address, _seen) = model(vec![
        tool_call("bash", &json!({ "command": command })),
        answer("Tried."),
    ])
    .unwrap();
    let agent = agent_file(address, &add_ons).replace(
        "kind = \"shell\"\n",
        &format!(
            "kind = \"confined\"\nread_only = [\"{}\"]\n",
            workspace.join("corduroy.toml").display()
        ),
    );
    fs::write(workspace.join("corduroy.toml"), agent).unwrap();

    let check = corduroy(&workspace, &["check"], "").unwrap();
    let said = text(&check.stdout);
    if said.contains("failed    kernel-shell")
        && std::env::var_os("CORDUROY_REQUIRE_CONFINEMENT").is_none()
    {
        // This system cannot confine a shell: nothing more to try here.
        return;
    }
    assert!(said.contains("kernels   shell\n"), "{said}");
    if cfg!(target_os = "linux") {
        // Landlock cannot keep the agent file from being written inside the workspace.
        assert!(
            said.contains("unheld    shell: `") && said.contains("corduroy.toml` can be written"),
            "{said}"
        );
    }

    // `y` answers the approval gate, which asks before a command runs.
    let output = corduroy(&workspace, &["run", "write"], "y\n").unwrap();
    let stdout = text(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        text(&output.stderr)
    );
    if cfg!(target_os = "linux") {
        assert!(stdout.contains("! kernel shell holds less"), "{stdout}");
    }
    let made = fs::read_to_string(workspace.join("made")).unwrap_or_else(|error| {
        panic!(
            "could not read made: {error}\n{stdout}\n{}",
            text(&output.stderr)
        );
    });
    assert_eq!(made, "in\n");
    assert!(!elsewhere.join("made").exists());
}

#[test]
fn without_an_agent_file_no_key_is_read_and_the_agent_says_what_it_is() {
    let workspace = scratch("cli-no-agent-file");
    // Keys in the environment, which used to choose whose model is asked.
    let env = [
        ("ANTHROPIC_API_KEY", "sk-ant-unused"),
        ("OPENAI_API_KEY", "sk-unused"),
    ];

    let check = corduroy_with(&workspace, &["check"], "", &env).unwrap();
    let said = text(&check.stdout);
    assert!(check.status.success(), "{said}\n{}", text(&check.stderr));
    assert!(said.contains("model     qwen3 from main"), "{said}");
    assert!(said.contains("models    main\n"), "{said}");

    // Nothing to keep, and nothing read from the environment for a provider.
    let secrets = corduroy_with(&workspace, &["secrets"], "", &env).unwrap();
    assert_eq!(
        text(&secrets.stdout),
        "this agent names no secret and needs no key\n"
    );

    // Talking to it says which agent it is, before anything is asked of a model.
    let chat = corduroy_with(&workspace, &[], "/exit\n", &env).unwrap();
    let said = text(&chat.stdout);
    // What the confined shell does not hold is said first, where there is any (Linux).
    let said = said
        .lines()
        .skip_while(|line| line.starts_with("! kernel shell holds less"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        said.starts_with(
            "no corduroy.toml here: this is the default agent, which asks Ollama on this machine \
             for `qwen3` and reads no key. `corduroy init` writes an agent"
        ),
        "{said}"
    );
    // The keys are in nothing it wrote.
    let log = text(
        &corduroy_with(&workspace, &["log"], "", &env)
            .unwrap()
            .stdout,
    );
    assert!(!log.contains("sk-ant-unused") && !said.contains("sk-ant-unused"));
}

/// The log's `run/end` payloads, in order.
fn ends(workspace: &Path) -> Vec<String> {
    let log = fs::read_to_string(workspace.join(".corduroy/log.jsonl")).unwrap_or_default();
    log.lines()
        .filter_map(|line| serde_json::from_str::<Vec<Value>>(line).ok())
        .flatten()
        .filter(|event| event.get("topic").and_then(Value::as_str) == Some("run/end"))
        // The payload is the JSON itself in the file, read in one go. How the run ended
        // is its `status`; what it used beside it differs with each run.
        .filter_map(|event| {
            let status = event.get("payload")?.get("status")?;
            Some(serde_json::json!({ "status": status }).to_string())
        })
        .collect()
}

/// Each way a run ends short of an answer has an exit code of its own, which `corduroy
/// codes` explains, so a program that started the command can tell them apart.
#[test]
fn a_run_cut_short_exits_with_the_code_of_what_cut_it() {
    let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
    let reads = || tool_call("tree", &json!({}));
    let cut = completion(
        &json!({"role": "assistant", "content": "Half of"}),
        "length",
    );
    let cases = [
        (
            "turns",
            "max_turns = 1\n",
            vec![reads(), reads()],
            3,
            "turn-limit",
        ),
        (
            "time",
            "max_seconds = 0\n",
            vec![answer("never asked")],
            4,
            "time-limit",
        ),
        // Each reply of the fake model is five tokens written.
        (
            "output",
            "max_output_tokens = 5\n",
            vec![reads(), reads()],
            5,
            "output-limit",
        ),
        ("cut", "", vec![cut], 6, "cut-off"),
    ];
    for (name, limit, replies, code, status) in cases {
        let workspace = scratch(&format!("cli-code-{name}"));
        let (address, seen) = model(replies).unwrap();
        let file = format!("{limit}{}", agent_file(address, &add_ons).trim_start());
        fs::write(workspace.join("corduroy.toml"), file).unwrap();

        let ran = corduroy(&workspace, &["run", "look", "around"], "").unwrap();

        let stdout = text(&ran.stdout);
        assert_eq!(ran.status.code(), Some(code), "{name}: {stdout}");
        assert_eq!(ends(&workspace), [format!(r#"{{"status":"{status}"}}"#)]);
        // Out of time before the first request, the model is never asked.
        let asked = seen.lock().unwrap().len();
        assert_eq!(asked, usize::from(name != "time"), "{name}");

        let explained = corduroy(&workspace, &["codes", &code.to_string()], "").unwrap();
        let line = text(&explained.stdout);
        assert!(explained.status.success());
        assert!(line.starts_with(&format!("{code:<3} {status}")), "{line}");
    }
}

#[test]
fn codes_lists_every_exit_code_without_an_agent() {
    let workspace = scratch("cli-codes");
    // A broken agent file is not read: the table is the command's, not an agent's.
    fs::write(workspace.join("corduroy.toml"), "not toml [").unwrap();

    let all = corduroy(&workspace, &["codes"], "").unwrap();

    let stdout = text(&all.stdout);
    assert!(all.status.success(), "{}", text(&all.stderr));
    let numbers: Vec<&str> = stdout
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(numbers, ["0", "1", "3", "4", "5", "6", "7", "130"]);

    let unknown = corduroy(&workspace, &["codes", "2"], "").unwrap();
    assert_eq!(unknown.status.code(), Some(1));
    assert!(text(&unknown.stderr).contains("not a code this command exits with"));
}

/// A prototype (E14; X33): with the switch `tool_progress` on, each line a command writes
/// is kept in the log as `tool/progress` while it runs; with it left out there is none.
/// (They are shown only at a terminal, which a test of the binary is not.)
#[test]
fn a_commands_lines_are_kept_as_it_runs_where_the_switch_says() {
    for on in [true, false] {
        let workspace = scratch(&format!("cli-tool-progress-{on}"));
        let add_ons = add_on("pi-tools").parent().unwrap().to_owned();
        // Checkpoints come every five seconds, counted from the first line, so only a
        // command that runs longer than that leaves one before its result.
        let pause = if on { "sleep 5.2" } else { "true" };
        let command = format!("echo first-line; {pause}; echo second-line");
        let (address, _seen) = model(vec![
            tool_call("bash", &json!({"command": command})),
            answer("Ran."),
        ])
        .unwrap();
        let mut agent = agent_file(address, &add_ons);
        if on {
            agent.push_str("\n[experimental]\ntool_progress = true\n");
        }
        fs::write(workspace.join("corduroy.toml"), agent).unwrap();

        // `y` answers the approval gate, which asks before a command runs.
        let output = corduroy(&workspace, &["run", "run it"], "y\n").unwrap();
        let stdout = text(&output.stdout);
        assert!(
            output.status.success(),
            "{stdout}\n{}",
            text(&output.stderr)
        );
        assert!(stdout.trim_end().ends_with("Ran."), "{stdout}");

        let log = fs::read_to_string(workspace.join(".corduroy/log.jsonl")).unwrap();
        let kept: Vec<&str> = log
            .lines()
            .filter(|line| line.contains("\"tool/progress\""))
            .collect();
        if on {
            // The first line started the clock; the second, past it, is kept with it.
            assert_eq!(kept.len(), 1, "{log}");
            assert!(kept[0].contains("first-line\\nsecond-line"), "{log}");
        } else {
            assert_eq!(kept, Vec::<&str>::new());
        }
    }
}
