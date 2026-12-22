//! The loop with the add-ons from `add-ons/`. Build them first: `cargo add-ons`.
//! No network or LLM.

use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use corduroy_add_on::scope_key;
use corduroy_harness::core::Message;
use corduroy_harness::core::{FiberId, Query, Scope, SessionId};
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::wasm::WasmRuntime;
use corduroy_harness::{Answer, Harness, MAIN, Status};
use corduroy_shell::shell_kernel;
use corduroy_test_support::{add_on, bare_names, scratch};
use serde_json::json;

const SKILL: &str = "---\nname: count-lines\ndescription: Count the lines of a text file\n---\n\
                     Run `wc -l < FILE`.\n";

struct Agent {
    harness: Harness,
    model: Arc<ScriptedProvider>,
    kernel: FiberId,
    skills: FiberId,
}

/// A harness confined to `work`: a shell kernel, `pi-tools` over the whole directory and
/// `skills` over `work/skills` only.
fn agent(work: &Path, replies: impl IntoIterator<Item = Message>) -> Result<Agent, Box<dyn Error>> {
    let model = Arc::new(ScriptedProvider::new(replies));
    let provider: Arc<ScriptedProvider> = Arc::clone(&model);
    let harness = Harness::new(provider)?.with_system_prompt("Be brief.");
    let runtime = WasmRuntime::new()?.with_root(work);
    let workspace = Scope::subtree(&work.to_string_lossy());
    let skills_dir = work.join("skills");
    let skills_scope = Scope::subtree(&skills_dir.to_string_lossy());

    harness.plugin(corduroy_backends::Backends::new());
    let kernel = harness.plugin(shell_kernel("shell", work));
    harness.plugin(
        runtime
            .load(add_on("pi-tools"))?
            .named("pi-tools")
            .bare(bare_names("pi-tools"))
            .grant("fs-read", workspace.clone())
            .grant("fs-write", workspace)
            .grant("kernel", Scope::none().allow("shell")),
    );
    let skills = harness.plugin(
        runtime
            .load(add_on("skills"))?
            .bare(bare_names("skills"))
            .grant("fs-read", skills_scope.clone())
            .grant("fs-write", skills_scope)
            .grant("events", Scope::none().allow("skills/*"))
            .config(json!({"dir": skills_dir, "nudge_interval": 2}).to_string()),
    );
    Ok(Agent {
        harness,
        model,
        kernel,
        skills,
    })
}

fn payloads(harness: &Harness, topics: &str) -> Vec<String> {
    harness
        .events()
        .read(&Query::all().topics(topics))
        .unwrap()
        .into_iter()
        .map(|event| event.payload)
        .collect()
}

/// The output of every tool call so far, in order.
fn outputs(harness: &Harness) -> Vec<String> {
    payloads(harness, "tool/result")
        .iter()
        .filter_map(|payload| serde_json::from_str::<serde_json::Value>(payload).ok())
        .filter_map(|result| Some(result.get("output")?.as_str()?.to_owned()))
        .collect()
}

/// A real file in a separate directory, outside the agent's grants.
fn outside_file(test: &str) -> String {
    let path = scratch(test).join("private.txt");
    fs::write(&path, "out of reach").unwrap();
    scope_key(&path)
}

/// What a tool says when `fs-read` refuses `path` to an add-on working in `work`: where
/// paths start from, and nothing of what the grant covers.
fn refused_read(work: &Path, path: &str) -> String {
    format!(
        "permission denied: capability `fs-read` does not cover `{path}`: paths are relative \
         to `{}`, and a relative path is the usual case",
        scope_key(work)
    )
}

#[tokio::test]
async fn a_task_runs_across_both_add_ons_within_their_grants() {
    let work = scratch("task");
    let outside = outside_file("task-outside");
    let agent = agent(
        &work,
        [
            call(
                "1",
                "write",
                &json!({"path": "notes.txt", "content": "one\ntwo\nthree\n"}),
            ),
            call(
                "2",
                "bash",
                &json!({"command": "lines=$(wc -l < notes.txt)"}),
            ),
            call("3", "bash", &json!({"command": "echo $lines"})),
            call("4", "read", &json!({"path": outside})),
            call(
                "5",
                "skill_manage",
                &json!({"action": "create", "name": "count-lines", "content": SKILL}),
            ),
            say("three lines"),
        ],
    )
    .unwrap();

    let outcome = agent.harness.run("how long is notes.txt?").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "three lines".into()
        }
    );
    assert_eq!(
        outputs(&agent.harness),
        [
            "Wrote 14 bytes to notes.txt",
            "",
            "3\n",
            &refused_read(&work, &outside),
            "Created skill `count-lines`.",
        ]
    );
    assert_eq!(
        fs::read_to_string(work.join("skills/count-lines/SKILL.md")).unwrap(),
        SKILL
    );
    assert_eq!(
        agent.model.requests()[0].tools,
        [
            "bash",
            "edit",
            "read",
            "skill_manage",
            "skill_view",
            "skills_list",
            "tree",
            "write"
        ]
    );
}

#[tokio::test]
async fn a_made_up_path_is_answered_with_the_one_that_exists() {
    let work = scratch("meant");
    fs::write(work.join("notes.txt"), "the code is 7\n").unwrap();
    let agent = agent(
        &work,
        [
            // Outside the grant, as a small model writes it: a directory it invented.
            call("1", "read", &json!({"path": "/workspace/notes.txt"})),
            // Inside the grant, and not there.
            call("2", "read", &json!({"path": "workspace/notes.txt"})),
            // Nothing by that name anywhere: the refusal is the plain one.
            call("3", "read", &json!({"path": "/workspace/other.txt"})),
            call("4", "read", &json!({"path": "notes.txt"})),
            say("7"),
        ],
    )
    .unwrap();

    agent.harness.run("what is the code?").await.unwrap();

    let outputs = outputs(&agent.harness);
    assert_eq!(
        outputs[0],
        "permission denied: capability `fs-read` does not cover `/workspace/notes.txt`: paths \
         are relative to the working directory, where `notes.txt` exists; use that path"
    );
    assert!(
        outputs[1].ends_with("; `notes.txt` exists, if that is the path meant"),
        "{}",
        outputs[1]
    );
    assert_eq!(outputs[2], refused_read(&work, "/workspace/other.txt"));
    assert!(outputs[3].contains("the code is 7"), "{}", outputs[3]);
}

#[tokio::test]
async fn a_new_file_written_to_a_made_up_place_is_answered_with_one_that_works() {
    let work = scratch("fresh");
    fs::create_dir_all(work.join("src")).unwrap();
    let agent = agent(
        &work,
        [
            // A scratch file where a small model keeps one, and a file in a directory it
            // put a made-up one in front of.
            call(
                "1",
                "write",
                &json!({"path": "/tmp/compute.py", "content": "print(1)\n"}),
            ),
            call(
                "2",
                "write",
                &json!({"path": "/workspace/src/new.py", "content": "x = 1\n"}),
            ),
            call(
                "3",
                "write",
                &json!({"path": "src/new.py", "content": "x = 1\n"}),
            ),
            say("done"),
        ],
    )
    .unwrap();

    agent.harness.run("write the files").await.unwrap();

    let outputs = outputs(&agent.harness);
    // `/tmp` is a link on some systems, so the path refused is the one it leads to.
    assert!(
        outputs[0].starts_with("permission denied: capability `fs-write` does not cover `/"),
        "{}",
        outputs[0]
    );
    assert!(
        outputs[0].ends_with(
            "tmp/compute.py`: paths are relative to the working directory, and `compute.py` \
             would make the file there; use that path"
        ),
        "{}",
        outputs[0]
    );
    assert!(
        outputs[1].ends_with("and `src/new.py` would make the file there; use that path"),
        "{}",
        outputs[1]
    );
    assert!(!work.join("compute.py").exists());
    assert_eq!(
        fs::read_to_string(work.join("src/new.py")).unwrap(),
        "x = 1\n"
    );
}

#[tokio::test]
async fn a_directory_read_as_a_file_is_answered_with_what_it_holds() {
    let work = scratch("directory");
    fs::create_dir_all(work.join("src")).unwrap();
    fs::write(work.join("src/main.py"), "print(1)\n").unwrap();
    fs::write(work.join("src/util.py"), "").unwrap();
    fs::create_dir_all(work.join("empty")).unwrap();
    let agent = agent(
        &work,
        [
            call("1", "read", &json!({"path": "src"})),
            call("2", "read", &json!({"path": "empty"})),
            say("two files"),
        ],
    )
    .unwrap();

    agent.harness.run("what is in src?").await.unwrap();

    let outputs = outputs(&agent.harness);
    assert!(
        outputs[0].contains(
            "`src` is a directory, not a file. It holds main.py, util.py. Read one of those, or \
             use `tree` to see further down."
        ),
        "{}",
        outputs[0]
    );
    assert!(
        outputs[1].contains("`empty` is a directory, not a file, and it is empty."),
        "{}",
        outputs[1]
    );
}

#[tokio::test]
async fn denials_and_add_on_events_are_on_the_stream() {
    let work = scratch("stream");
    let outside = outside_file("stream-outside");
    let agent = agent(
        &work,
        [
            call("1", "read", &json!({"path": outside})),
            call(
                "2",
                "skill_manage",
                &json!({"action": "create", "name": "count-lines", "content": SKILL}),
            ),
            say("ok"),
        ],
    )
    .unwrap();

    agent.harness.run("try things").await.unwrap();

    assert_eq!(
        payloads(&agent.harness, "capability/denied"),
        // With the tool call that was being served when it was refused.
        [json!({
            "add-on": "pi-tools",
            "capability": "fs-read",
            "resource": outside,
            "call": "1"
        })
        .to_string()]
    );
    assert_eq!(
        payloads(&agent.harness, "skills/changed"),
        [r#"{"action":"create","name":"count-lines"}"#]
    );
}

#[tokio::test]
async fn saved_skills_are_indexed_in_the_prompt_and_loaded_on_demand() {
    let work = scratch("skills-index");
    let agent = agent(
        &work,
        [
            call("1", "skill_manage", &json!({"action": "create", "name": "count-lines", "content": SKILL})),
            say("saved"),
            call("2", "skill_view", &json!({"name": "count-lines"})),
            call(
                "3",
                "skill_manage",
                &json!({"action": "patch", "name": "count-lines", "old_string": "wc -l < FILE", "new_string": "wc -l FILE"}),
            ),
            say("patched"),
        ],
    )
    .unwrap();

    agent
        .harness
        .run("remember how to count lines")
        .await
        .unwrap();
    agent
        .harness
        .run("the redirect is unnecessary; fix the skill")
        .await
        .unwrap();

    let requests = agent.model.requests();
    assert!(requests[0].system.starts_with("Be brief.\n\n"));
    assert!(
        requests[0]
            .system
            .contains("<available_skills>\n(none yet)\n")
    );
    // Only the name and description are in the prompt; the body is fetched with skill_view.
    assert!(
        requests[2]
            .system
            .contains("- count-lines: Count the lines of a text file\n")
    );
    assert!(!requests[2].system.contains("wc -l"));
    assert_eq!(outputs(&agent.harness)[1], SKILL);
    assert!(
        fs::read_to_string(work.join("skills/count-lines/SKILL.md"))
            .unwrap()
            .contains("Run `wc -l FILE`.")
    );
}

#[tokio::test]
async fn the_skills_add_on_cannot_reach_outside_its_directory() {
    let work = scratch("skills-scope");
    fs::write(work.join("notes.txt"), "private").unwrap();
    let agent = agent(
        &work,
        [
            call("1", "skill_view", &json!({"name": "../notes.txt"})),
            call(
                "2",
                "skill_manage",
                &json!({"action": "create", "name": "x", "content": "no front matter"}),
            ),
            say("gave up"),
        ],
    )
    .unwrap();

    agent.harness.run("poke around").await.unwrap();

    let outputs = outputs(&agent.harness);
    assert!(outputs[0].starts_with("invalid input: `../notes.txt` is not a valid skill name"));
    assert_eq!(
        outputs[1],
        "invalid input: a skill must start with a `---` front matter line"
    );
    assert!(!work.join("skills/x").exists());
}

#[tokio::test]
async fn enough_work_without_saving_a_skill_triggers_a_review_nudge() {
    let work = scratch("nudge");
    let agent = agent(
        &work,
        [
            call("1", "bash", &json!({"command": "true"})),
            call("2", "bash", &json!({"command": "true"})),
            say("done"),
            call(
                "3",
                "skill_manage",
                &json!({"action": "create", "name": "count-lines", "content": SKILL}),
            ),
            say("saved"),
            say("nothing to do"),
        ],
    )
    .unwrap();

    agent.harness.run("do some work").await.unwrap();
    assert_eq!(
        payloads(&agent.harness, "skills/review-due"),
        [r#"{"tool_calls":2}"#]
    );
    agent.harness.run("anything worth keeping?").await.unwrap();
    agent.harness.run("and now?").await.unwrap();

    let requests = agent.model.requests();
    assert!(!requests[0].system.contains("<skill_review>"));
    assert!(requests[3].system.contains("<skill_review>"));
    // Saving a skill answers the nudge.
    assert!(!requests[5].system.contains("<skill_review>"));
}

#[tokio::test]
async fn reloading_an_add_on_starts_it_from_fresh_memory() {
    let work = scratch("reload");
    let agent = agent(
        &work,
        [
            call("1", "bash", &json!({"command": "true"})),
            call("2", "bash", &json!({"command": "true"})),
            say("done"),
            say("hello again"),
        ],
    )
    .unwrap();

    agent.harness.run("do some work").await.unwrap();
    agent.harness.app().reload(agent.skills).unwrap();
    agent.harness.run("hello").await.unwrap();

    // The nudge was due, but that lived in the old instance's memory.
    assert!(!agent.model.requests()[3].system.contains("<skill_review>"));
    assert_eq!(payloads(&agent.harness, "plugin/suspended").len(), 1);
}

#[tokio::test]
async fn a_kernel_lasts_as_long_as_the_plugin_that_provides_it() {
    let work = scratch("kernel-plugin");
    let agent = agent(
        &work,
        [
            call("1", "bash", &json!({"command": "kept=yes"})),
            say("set"),
            call("2", "bash", &json!({"command": "echo $kept"})),
            say("gone"),
            call("3", "bash", &json!({"command": "echo \"[$kept]\""})),
            say("back, but empty"),
        ],
    )
    .unwrap();

    agent.harness.run("set a variable").await.unwrap();
    agent.harness.app().dispose(agent.kernel).unwrap();
    agent.harness.run("read it").await.unwrap();
    agent.harness.plugin(shell_kernel("shell", &work));
    agent.harness.run("read it again").await.unwrap();

    assert_eq!(
        outputs(&agent.harness),
        ["", "tool failed: unknown kernel `shell`", "[]\n"]
    );
}

#[tokio::test]
async fn the_approval_gate_lets_reads_through_and_holds_writes_for_a_person() {
    let work = scratch("approval");
    fs::write(work.join("notes.txt"), "one\n").unwrap();
    let agent = agent(
        &work,
        [
            call("1", "read", &json!({"path": "notes.txt"})),
            call(
                "2",
                "write",
                &json!({"path": "notes.txt", "content": "two\n"}),
            ),
            call("3", "bash", &json!({"command": "rm notes.txt"})),
            say("rewrote it"),
        ],
    )
    .unwrap();
    agent.harness.plugin(
        WasmRuntime::new()
            .unwrap()
            .load(add_on("approval"))
            .unwrap()
            .config(json!({"mode": "smart", "deny": ["bash"]}).to_string()),
    );

    let first = agent.harness.run("rewrite notes.txt").await.unwrap();

    let Status::Waiting { asks, .. } = first.status else {
        panic!("expected to wait for the write, got {:?}", first.status);
    };
    assert_eq!(asks[0].tool, "write");
    assert_eq!(asks[0].gate, "approval");
    assert_eq!(outputs(&agent.harness), ["one"]);
    assert_eq!(fs::read_to_string(work.join("notes.txt")).unwrap(), "one\n");

    let main = SessionId::new(MAIN);
    let outcome = agent
        .harness
        .answer(&main, "2", Answer::Allow)
        .await
        .unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "rewrote it".into()
        }
    );
    assert_eq!(
        outputs(&agent.harness),
        [
            "one",
            "Wrote 4 bytes to notes.txt",
            "denied by gate `approval`: `bash` is on the deny list"
        ]
    );
    assert_eq!(fs::read_to_string(work.join("notes.txt")).unwrap(), "two\n");
}

#[tokio::test]
async fn an_add_on_loaded_during_a_run_is_there_for_the_next_step() {
    let built = add_on("testbed");
    let dir = built.parent().unwrap().to_owned();
    let empty: Vec<serde_json::Value> = [
        "log", "clock", "random", "tools", "state", "service", "events", "llm", "secret", "http",
        "log-read", "add-ons", "session",
    ]
    .iter()
    .map(|capability| json!({"capability": capability, "allow": [], "deny": []}))
    .collect();
    let model = Arc::new(ScriptedProvider::new([
        call(
            "1",
            "loader__l.load",
            &json!({"path": built, "name": "child", "config": {"prefix": "c."}, "grants": empty}),
        ),
        call("2", "child__c.count", &json!({})),
        say("loaded and counted"),
    ]));
    let harness = Harness::new(model).unwrap();
    harness.plugin(corduroy_backends::Backends::new());
    let mut loader = WasmRuntime::new()
        .unwrap()
        .load(&built)
        .unwrap()
        .named("loader")
        .config(json!({"prefix": "l."}).to_string())
        .grant("add-ons", Scope::none().allow("child"))
        .grant("fs-read", Scope::subtree(&dir.to_string_lossy()));
    for capability in [
        "log", "clock", "random", "tools", "state", "service", "events", "llm", "secret", "http",
        "log-read", "session",
    ] {
        loader = loader.grant(capability, Scope::none());
    }
    harness.plugin(loader);

    let outcome = harness.run("load a counter and use it").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "loaded and counted".into()
        }
    );
    let outputs = outputs(&harness);
    assert_eq!(outputs[0].len(), 66, "{outputs:?}");
    assert_eq!(outputs[1], "1");
}
