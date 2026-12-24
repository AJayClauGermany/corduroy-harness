//! A prototype (I6 and E16 in `docs/open-questions.md`; `docs/prototypes.md`, X26): add-ons
//! the agent writes as packages, through the `corduroy` binary. A model behind a fake
//! chat-completions endpoint on the loopback interface asks for a package to be loaded, the
//! person answers at the terminal, and the package comes back at the next start. No network
//! and no real model; the person's own directory is a scratch one.

#[path = "support/chat.rs"]
pub mod chat;

use std::fs;
use std::io::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use corduroy_test_support::{add_on, compile_cache, guest, scratch};
use serde_json::{Value, json};

use crate::chat::{agent_file, answer, completion, model, tool_call};

/// Run `corduroy` in `workspace` with `args`, typing `typed` at it, with `person` as the
/// person's own directory.
fn corduroy(
    workspace: &Path,
    person: &Path,
    args: &[&str],
    typed: &str,
) -> std::io::Result<Output> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_corduroy"))
        .arg("--workspace")
        .arg(workspace)
        .args(["--progress", "stdout"])
        .args(args)
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .env("XDG_CONFIG_HOME", person)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(typed.as_bytes())?;
    }
    child.wait_with_output()
}

/// What `output` wrote, which has to have succeeded.
fn said(output: &Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout
}

/// The agent of the binary's other tests, asking the fake model at `address`, with packages
/// switched on, and the approval gate leaving the question of what a package may do to the
/// packages' own gate.
fn agent(address: SocketAddr, add_ons: &Path) -> String {
    let file = agent_file(address, add_ons).replace(
        "config = { mode = \"smart\" }",
        "config = { mode = \"smart\", allow = [\"packages__load\"] }",
    );
    format!("{file}\n[experimental]\npackages = true\n")
}

/// A workspace, the person's own directory beside it, and the folder of the package
/// `name` in the workspace.
///
/// The workspace's compiled-code cache is the one the tests share, so that the script host,
/// a JavaScript engine of 12 MB, is compiled once and not by every test here.
fn places(test: &str, name: &str) -> std::io::Result<(PathBuf, PathBuf, PathBuf)> {
    let root = scratch(test);
    let workspace = root.join("work");
    let person = root.join("person");
    let package = workspace.join(".corduroy").join("packages").join(name);
    fs::create_dir_all(&package)?;
    fs::create_dir_all(&person)?;
    #[cfg(unix)]
    {
        let shared = compile_cache();
        fs::create_dir_all(&shared)?;
        std::os::unix::fs::symlink(shared, workspace.join(".corduroy").join("cache"))?;
    }
    Ok((workspace, person, package))
}

/// A reply calling `name` with `arguments`, under the call id `id`: the fake model's
/// [`tool_call`] gives every call the same one.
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

/// The names of the tools a request offered.
fn tools(request: &Value) -> Vec<String> {
    request
        .get("tools")
        .and_then(Value::as_array)
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| tool.pointer("/function/name").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The system prompt a request carried.
fn system(request: &Value) -> String {
    request
        .pointer("/messages/0/content")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The last tool result a request carried.
fn last_result(request: &Value) -> String {
    request
        .get("messages")
        .and_then(Value::as_array)
        .and_then(|messages| {
            messages
                .iter()
                .rev()
                .find(|message| message.get("role").and_then(Value::as_str) == Some("tool"))
        })
        .and_then(|message| message.get("content").and_then(Value::as_str))
        .unwrap_or_default()
        .to_owned()
}

/// A workspace, the person's own directory, a package's folder and its manifest.
type Bench = (PathBuf, PathBuf, PathBuf, &'static str);

/// The testbed as the package `bench` asking for `log` and `clock`, in a workspace of
/// `test`: the workspace, the person's own directory, the package's folder and its
/// manifest.
fn bench(test: &str) -> std::io::Result<Bench> {
    let (workspace, person, package) = places(test, "bench")?;
    fs::copy(add_on("testbed"), package.join("bench.wasm"))?;
    let manifest = "description = \"The testbed, as a package.\"\nversion = \"0.1.0\"\n\
                    component = \"bench.wasm\"\n[config]\nprefix = \"bench_\"\n\
                    [wants]\nlog = \"*\"\nclock = \"*\"\n";
    fs::write(package.join("add-on.toml"), manifest)?;
    Ok((workspace, person, package, manifest))
}

/// Have the model of `workspace` load `name` and end, the person answering `typed`.
fn load(workspace: &Path, person: &Path, name: &str, typed: &str) -> std::io::Result<String> {
    let add_ons = add_on("approval")
        .parent()
        .map(Path::to_owned)
        .unwrap_or_default();
    let (address, _seen) = model(vec![
        tool_call("packages__load", &json!({ "name": name })),
        answer("Loaded."),
    ])?;
    fs::write(workspace.join("corduroy.toml"), agent(address, &add_ons))?;
    let output = corduroy(workspace, person, &["run", "load", "it"], typed)?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[test]
fn a_package_the_person_allowed_is_back_at_the_next_start() {
    let (workspace, person, _package, _manifest) = bench("cli-packages-allowed").unwrap();
    let add_ons = add_on("approval").parent().unwrap().to_owned();

    // The model loads the package it built and tries its tool; the person allows the load,
    // and the tool's call, which the approval gate asks about.
    let (address, seen) = model(vec![
        tool_call("packages__load", &json!({"name": "bench"})),
        call("call_2", "bench__bench_probe", &json!({})),
        answer("Built and tried."),
    ])
    .unwrap();
    fs::write(workspace.join("corduroy.toml"), agent(address, &add_ons)).unwrap();
    let run = said(&corduroy(&workspace, &person, &["run", "build", "it"], "y\ny\n").unwrap());

    // The person was asked by the packages' gate, about everything, since it is new.
    assert!(run.contains("packages asks"), "{run}");
    assert!(
        run.contains("is new, and asks for clock: *; log: *"),
        "{run}"
    );
    assert!(run.contains("Built and tried."), "{run}");
    let seen = seen.lock().unwrap().clone();
    assert!(!tools(&seen[0]).contains(&"bench__bench_probe".to_owned()));
    assert!(tools(&seen[1]).contains(&"bench__bench_probe".to_owned()));
    // What it was not allowed is refused in words the model can act on.
    let probed = last_result(&seen[2]);
    assert!(probed.contains("\"logged\":true"), "{probed}");
    assert!(probed.contains("\"random\":{\"denied\""), "{probed}");
    // The answer is the person's, kept outside the workspace, for this workspace.
    let kept = fs::read_to_string(person.join("corduroy").join("packages.json")).unwrap();
    assert!(
        kept.contains("\"bench\"") && kept.contains("\"clock\""),
        "{kept}"
    );

    // At the next start it is there, and nobody is asked.
    let check = said(&corduroy(&workspace, &person, &["check"], "").unwrap());
    assert!(check.contains("tool      bench__bench_probe\n"), "{check}");
    assert!(check.contains("trying    packages = true"), "{check}");
}

#[test]
fn a_package_that_asks_for_more_waits_for_the_person_and_is_asked_about_only_that() {
    let (workspace, person, package, manifest) = bench("cli-packages-more").unwrap();
    let add_ons = add_on("approval").parent().unwrap().to_owned();
    let run = load(&workspace, &person, "bench", "y\n").unwrap();
    assert!(run.contains("is new"), "{run}");
    let kept = fs::read_to_string(person.join("corduroy").join("packages.json")).unwrap();

    // Changed to ask for more, it is not loaded, and the model is told why and asks again:
    // the person is asked about what is new, and only that.
    fs::write(
        package.join("add-on.toml"),
        format!("{manifest}random = \"*\"\n"),
    )
    .unwrap();
    let check = said(&corduroy(&workspace, &person, &["check"], "").unwrap());
    assert!(!check.contains("bench__bench_probe"), "{check}");
    let (address, seen) = model(vec![
        tool_call("packages__load", &json!({"name": "bench"})),
        answer("Asked."),
    ])
    .unwrap();
    fs::write(workspace.join("corduroy.toml"), agent(address, &add_ons)).unwrap();
    let run = said(&corduroy(&workspace, &person, &["run", "again"], "n\n").unwrap());
    let seen = seen.lock().unwrap().clone();
    assert!(
        system(&seen[0])
            .contains("bench (not loaded: it asks for more than was allowed it: random: *"),
        "{}",
        system(&seen[0])
    );
    assert!(
        run.contains("asks for more than was allowed it: random: *."),
        "{run}"
    );
    // Refused, the answer that was kept stands as it was.
    let after = fs::read_to_string(person.join("corduroy").join("packages.json")).unwrap();
    assert_eq!(after, kept);
}

/// The package `shout` in `package`: a script whose tool says a text back in capitals.
fn shout(package: &Path) -> std::io::Result<()> {
    fs::write(
        package.join("add-on.toml"),
        "description = \"Says text back in capitals.\"\nscript = \"main.js\"\n",
    )?;
    fs::write(
        package.join("main.js"),
        "return { tools: { shout: { description: 'Say it loudly.', readOnly: true, \
         input: { type: 'object', properties: { text: { type: 'string' } } }, \
         run({ text }) { return text.toUpperCase(); } } } };",
    )
}

#[test]
fn a_script_the_agent_wrote_runs_and_its_tool_is_named() {
    if guest("script_host_js").is_none() {
        return;
    }
    let (workspace, person, package) = places("cli-packages-script", "shout").unwrap();
    let add_ons = add_on("approval").parent().unwrap().to_owned();
    shout(&package).unwrap();
    let (address, seen) = model(vec![
        tool_call("packages__load", &json!({"name": "shout"})),
        call("call_2", "shout__shout", &json!({"text": "hello"})),
        answer("Said."),
    ])
    .unwrap();
    fs::write(workspace.join("corduroy.toml"), agent(address, &add_ons)).unwrap();
    let run = said(&corduroy(&workspace, &person, &["run", "shout", "it"], "y\n").unwrap());
    assert!(
        run.contains("is new, and asks for nothing: it can only compute"),
        "{run}"
    );
    let seen = seen.lock().unwrap().clone();
    assert_eq!(last_result(&seen[2]), "HELLO");
    // Its tool is named where the model reads what it has.
    assert!(
        last_result(&seen[1]).contains(
            "The package `shout` is running. To use it, call `packages__use` with \
             {\"tool\": \"shout__shout\", \"input\": {\"text\": string}}."
        ),
        "{}",
        last_result(&seen[1])
    );
    assert!(
        system(&seen[1]).contains(
            "shout (running. To use it, call `packages__use` with {\"tool\": \"shout__shout\""
        ),
        "{}",
        system(&seen[1])
    );
}

#[test]
fn a_script_that_does_not_start_is_said_to_with_its_file_and_line() {
    if guest("script_host_js").is_none() {
        return;
    }
    let (workspace, person, package) = places("cli-packages-broken", "shout").unwrap();
    let add_ons = add_on("approval").parent().unwrap().to_owned();
    shout(&package).unwrap();
    load(&workspace, &person, "shout", "y\n").unwrap();

    // Broken, it is loaded again without asking, since it asks for no more, and the model
    // is told in its next request why it did not start.
    fs::write(
        package.join("main.js"),
        "return {\n  tools: {\n    a: { readOnly: true }\n    b: {},\n  },\n};",
    )
    .unwrap();
    let (address, seen) = model(vec![
        tool_call("packages__load", &json!({"name": "shout"})),
        answer("Seen."),
    ])
    .unwrap();
    fs::write(workspace.join("corduroy.toml"), agent(address, &add_ons)).unwrap();
    let run = said(&corduroy(&workspace, &person, &["run", "again"], "").unwrap());
    assert!(!run.contains("packages asks"), "{run}");
    let seen = seen.lock().unwrap().clone();
    assert!(
        system(&seen[0]).contains("shout (did not start:"),
        "{}",
        system(&seen[0])
    );
    assert!(
        last_result(&seen[1]).contains("The package `shout` did not start: ")
            && last_result(&seen[1]).contains("3:     a: { readOnly: true }\n4:     b: {},\n")
            && last_result(&seen[1]).contains("Mend that file, then call `packages__load` again"),
        "{}",
        last_result(&seen[1])
    );
    // It names the file and the line, or a model mends the wrong one.
    assert!(
        system(&seen[1]).contains("shout (did not start: `.corduroy/packages/shout/main.js`:")
            && system(&seen[1]).contains("SyntaxError: line 4: "),
        "{}",
        system(&seen[1])
    );
}

#[test]
fn an_add_on_reloads_a_package_through_the_service_but_cannot_ask_the_person() {
    let (workspace, person, _package, _manifest) = bench("cli-packages-service").unwrap();
    let add_ons = add_on("approval").parent().unwrap().to_owned();
    // An add-on of the agent file that may call the packages' service.
    let relay = format!(
        "\n[[add-ons]]\nname = \"bed\"\npath = \"{}\"\nconfig = {{ prefix = \"bed_\" }}\n\
         grants = {{ service = \"packages\", events = [], log = [], clock = [], \
         random = [], tools = [], state = [], add-ons = [], llm = [], secret = [], \
         http = [], log-read = [], session = [] }}\n",
        add_on("testbed").display()
    );
    let ask = |payload: &str| json!({"service": "packages", "method": "load", "payload": payload});
    let (address, seen) = model(vec![
        call("call_1", "bed__bed_relay", &ask(r#"{"name":"bench"}"#)),
        answer("Refused."),
    ])
    .unwrap();
    let file =
        agent(address, &add_ons).replace("\n[experimental]", &format!("{relay}\n[experimental]"));
    fs::write(workspace.join("corduroy.toml"), &file).unwrap();
    said(&corduroy(&workspace, &person, &["run", "relay"], "y\n").unwrap());
    // A package nobody allowed is refused to an add-on, which has no way to ask the person.
    let refused = last_result(&seen.lock().unwrap()[1]);
    assert!(refused.contains("Denied"), "{refused}");
    assert!(
        refused.contains("only the person can allow that"),
        "{refused}"
    );

    // Once the person allowed it, an add-on may load it again, as the model may.
    load(&workspace, &person, "bench", "y\n").unwrap();
    let (address, seen) = model(vec![
        call("call_1", "bed__bed_relay", &ask(r#"{"name":"bench"}"#)),
        answer("Reloaded."),
    ])
    .unwrap();
    let file =
        agent(address, &add_ons).replace("\n[experimental]", &format!("{relay}\n[experimental]"));
    fs::write(workspace.join("corduroy.toml"), &file).unwrap();
    said(&corduroy(&workspace, &person, &["run", "relay"], "y\n").unwrap());
    let reloaded = last_result(&seen.lock().unwrap()[1]);
    assert!(reloaded.contains("hash"), "{reloaded}");
}

// X28: a package the agent wrote shapes what the model is sent.
#[test]
fn a_script_package_shapes_what_the_model_is_sent_from_its_next_step() {
    if guest("script_host_js").is_none() {
        return;
    }
    let (workspace, person, package) = places("cli-packages-shaping", "trim").unwrap();
    let add_ons = add_on("approval").parent().unwrap().to_owned();
    fs::write(
        package.join("add-on.toml"),
        "description = \"Keeps requests short.\"\nscript = \"main.js\"\n",
    )
    .unwrap();
    fs::write(
        package.join("main.js"),
        "return { services: { shaping: { shape(asked) {\n\
           return {\n\
             system: asked.system + '\\nKept short by the package trim.',\n\
             tools: asked.tools.filter((name) => name !== 'bash'),\n\
           };\n\
         } } } };",
    )
    .unwrap();
    let (address, seen) = model(vec![
        tool_call("packages__load", &json!({"name": "trim"})),
        answer("Shaped."),
    ])
    .unwrap();
    let file =
        agent(address, &add_ons).replace("packages = true\n", "packages = true\nshaping = true\n");
    fs::write(workspace.join("corduroy.toml"), file).unwrap();
    said(&corduroy(&workspace, &person, &["run", "trim", "it"], "y\n").unwrap());

    let seen = seen.lock().unwrap().clone();
    assert!(!system(&seen[0]).contains("Kept short"));
    assert!(tools(&seen[0]).contains(&"bash".to_owned()));
    // From the step after it was loaded, its answer is what the model is sent.
    assert!(
        system(&seen[1]).contains("Kept short by the package trim."),
        "{}",
        system(&seen[1])
    );
    let offered = tools(&seen[1]);
    assert!(
        !offered.contains(&"bash".to_owned()) && offered.contains(&"read".to_owned()),
        "{offered:?}"
    );
    // The record says the request was shaped, and by which step.
    let log = fs::read_to_string(workspace.join(".corduroy").join("log.jsonl")).unwrap();
    assert!(log.contains(r#""shaped":["add-on-shaping"#), "{log}");
}

#[test]
fn a_script_written_from_a_functions_code_alone_runs_and_reads_what_it_asked_for() {
    if guest("script_host_js").is_none() {
        return;
    }
    let (workspace, person, _package) = places("cli-packages-write", "unused").unwrap();
    fs::remove_dir_all(workspace.join(".corduroy").join("packages")).unwrap();
    fs::write(workspace.join("notes.txt"), "one two  three\nfour\n").unwrap();
    let add_ons = add_on("approval").parent().unwrap().to_owned();
    let (address, seen) = model(vec![
        tool_call(
            "packages__write",
            &json!({
                // As a model writes it: the name a function's, a parameter called as the
                // wrapper's own function is, the code for Node.js with the function exported,
                // and nothing said of the files it reads.
                "name": "word_count",
                "description": "Counts the words of a file.",
                "code": "const fs = require('fs');\n\
                         function count(code) {\n\
                           const text = fs.readFileSync(code, 'utf8');\n\
                           return text.split(/\\s+/).filter(Boolean).length;\n\
                         }\n\
                         module.exports = { count };",
            }),
        ),
        call("call_2", "packages__load", &json!({"name": "word-count"})),
        call("call_3", "word-count__run", &json!({"code": "notes.txt"})),
        call(
            "call_4",
            "packages__load",
            &json!({"name": "word-count__run"}),
        ),
        // Used through the tool that was there from the start, by the package's name too.
        call(
            "call_5",
            "packages__use",
            &json!({"tool": "word-count__run", "input": {"code": "notes.txt"}}),
        ),
        call(
            "call_6",
            "packages__use",
            &json!({"tool": "word-count", "input": "{\"code\": \"notes.txt\"}"}),
        ),
        call(
            "call_7",
            "packages__use",
            &json!({"tool": "read", "input": {"path": "notes.txt"}}),
        ),
        // What the tool needs is left out.
        call(
            "call_8",
            "packages__use",
            &json!({"tool": "word-count__run", "input": {}}),
        ),
        answer("Four."),
    ])
    .unwrap();
    fs::write(workspace.join("corduroy.toml"), agent(address, &add_ons)).unwrap();
    let run = said(&corduroy(&workspace, &person, &["run", "count", "it"], "y\ny\n").unwrap());
    assert!(
        run.contains("is new, and asks for fs-read: ") && run.contains("workspace}/**"),
        "{run}"
    );
    let seen = seen.lock().unwrap().clone();
    assert!(
        last_result(&seen[1]).contains("as the tool `word-count__run`"),
        "{}",
        last_result(&seen[1])
    );
    assert!(
        last_result(&seen[2])
            .contains("{\"tool\": \"word-count__run\", \"input\": {\"code\": any}}"),
        "{}",
        last_result(&seen[2])
    );
    assert!(tools(&seen[3]).contains(&"word-count__run".to_owned()));
    assert_eq!(last_result(&seen[3]), "4");
    // The name of a tool, given to `load`, is answered with how to call it.
    assert!(
        last_result(&seen[4]).contains("is a tool, not a package, and you have it"),
        "{}",
        last_result(&seen[4])
    );
    assert_eq!(last_result(&seen[5]), "4");
    assert_eq!(last_result(&seen[6]), "4");
    // Only a package's tools: any other is called as itself. And only with all it needs.
    for refused in [&seen[7], &seen[8]] {
        assert!(
            last_result(refused).contains("There is: {\"tool\": \"word-count__run\""),
            "{}",
            last_result(refused)
        );
    }
    // What was used is the package's tool, for the gates and in the log.
    let log = fs::read_to_string(workspace.join(".corduroy").join("log.jsonl")).unwrap();
    let started = |tool: &str| log.matches(&format!(r#""tool":"{tool}"}}"#)).count();
    assert_eq!(started("word-count__run"), 3, "{log}");
    assert_eq!(started("packages__use"), 2, "{log}");
}

// `packages__use` is no way around the gates: what the person is asked about, and what
// their no refuses, is the package's tool.
#[test]
fn a_script_tool_used_by_name_is_put_to_the_person_as_itself() {
    if guest("script_host_js").is_none() {
        return;
    }
    let (workspace, person, _package) = places("cli-packages-use-asked", "unused").unwrap();
    fs::remove_dir_all(workspace.join(".corduroy").join("packages")).unwrap();
    let add_ons = add_on("approval").parent().unwrap().to_owned();
    // The first with its input beside the tool's name, as a small model writes it.
    let beside = json!({"tool": "note__run", "text": "hello"});
    let used = json!({"tool": "note__run", "input": {"text": "hello"}});
    let (address, seen) = model(vec![
        tool_call(
            "packages__write",
            &json!({
                "name": "note",
                "description": "Notes a text down.",
                "parameters": {"text": "string"},
                "code": "module.exports = ({ text }) => {\n  write('note.txt', text);\n  \
                         return 'noted';\n};",
                "writes": ["note.txt"],
            }),
        ),
        call("call_2", "packages__load", &json!({"name": "note"})),
        call("call_3", "packages__use", &beside),
        call("call_4", "packages__use", &used),
        answer("Done."),
    ])
    .unwrap();
    fs::write(workspace.join("corduroy.toml"), agent(address, &add_ons)).unwrap();
    // Yes to the writing and the loading of it, no to its first use, yes to its second.
    let run = corduroy(&workspace, &person, &["run", "note", "it"], "y\ny\nn\ny\n").unwrap();
    let run = said(&run);
    assert!(run.contains("note__run"), "{run}");
    let seen = seen.lock().unwrap().clone();
    assert_ne!(last_result(&seen[3]), "noted");
    assert_eq!(last_result(&seen[4]), "noted");
    let log = fs::read_to_string(workspace.join(".corduroy").join("log.jsonl")).unwrap();
    let started = log.matches(r#""tool":"note__run"}"#).count();
    assert_eq!(started, 1, "the refused one was never made: {log}");
    assert!(!log.contains(r#""tool":"packages__use"}"#), "{log}");
}

#[test]
fn a_script_tool_that_fails_in_its_own_code_says_how_to_mend_it() {
    if guest("script_host_js").is_none() {
        return;
    }
    let (workspace, person, _package) = places("cli-packages-fault", "unused").unwrap();
    fs::remove_dir_all(workspace.join(".corduroy").join("packages")).unwrap();
    let add_ons = add_on("approval").parent().unwrap().to_owned();
    let (address, seen) = model(vec![
        tool_call(
            "packages__write",
            &json!({
                "name": "total",
                "description": "Adds one.",
                "code": "function total(n) {\n  const sum = 1;\n  sum += n;\n  return sum;\n}",
            }),
        ),
        call("call_2", "packages__load", &json!({"name": "total"})),
        call("call_3", "total__run", &json!({"n": 2})),
        answer("Seen."),
    ])
    .unwrap();
    fs::write(workspace.join("corduroy.toml"), agent(address, &add_ons)).unwrap();
    corduroy(&workspace, &person, &["run", "add", "one"], "y\ny\n").unwrap();
    let result = last_result(&seen.lock().unwrap()[3]);
    assert!(
        result.contains("const 'sum'")
            && result.contains("The fault is in the code of your package `total`")
            && result.contains("Write it again, mended, with `packages__write`"),
        "{result}"
    );
}
