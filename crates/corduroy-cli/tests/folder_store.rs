//! The command over the folder store: the same commands, with the log kept as a file for
//! each session. A prototype (C21 in `docs/open-questions.md`; `docs/prototypes.md`, X11):
//! the store is handed in as a part of the `Standard`, as any other store would be, and is
//! in no agent file. The command runs in this process against a fake Responses endpoint on
//! the loopback interface. No network and no model.

#[path = "support/responses.rs"]
pub mod responses;

use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use corduroy_cli::command::{Console, run_on};
use corduroy_harness::core::LogError;
use corduroy_std::Standard;
use corduroy_std::keyring::{Keyring, Memory};
use corduroy_test_support::scratch;

use crate::responses::endpoint;

/// The standard set with its log in a folder, and a key in a keyring in memory.
fn standard() -> Result<Standard, String> {
    let keyring = Arc::new(Memory::new());
    keyring.set("token", "sk-test")?;
    Ok(Standard::new()
        .with_keyring(keyring)
        .with_log(|path| corduroy_folder::open(path).map_err(|error| error.to_string()))
        .with_removal(|path, session| {
            let removed = corduroy_folder::remove(path, |events| {
                corduroy_harness::removal(events, session)
                    .map(|removal| (removal.sessions, removal.markers))
                    .map_err(|error| LogError::new(error.to_string()))
            });
            removed
                .map(|sessions| sessions.into_iter().collect())
                .map_err(|error| error.to_string())
        }))
}

/// Run the command in `workspace` with `args`, and return whether it succeeded and what it
/// wrote.
fn corduroy(standard: &Standard, workspace: &Path, args: &[&str]) -> (bool, String) {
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
    let ended = run_on(standard, args, console);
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

#[test]
fn the_command_runs_reads_and_removes_over_a_folder() {
    let workspace = scratch("cli-folder-store");
    let (address, seen) = endpoint("Hello.").unwrap();
    let history = workspace.join("history");
    fs::write(
        workspace.join("corduroy.toml"),
        format!(
            "provider = \"plan\"\nmodel = \"gpt-6-fake\"\nlog = \"{}\"\n\n[providers.plan]\n\
             kind = \"openai\"\nbase_url = \"http://{address}/v1/chat/completions\"\n\
             secret = \"token\"\n\n[secrets.token]\nkind = \"keyring\"\n\n\
             [kernels.shell]\nkind = \"shell\"\n",
            history.display()
        ),
    )
    .unwrap();
    let standard = standard().unwrap();
    let run = |args: &[&str]| {
        let (succeeded, said) = corduroy(&standard, &workspace, args);
        assert!(succeeded, "{args:?}: {said}");
        said
    };

    // Two runs, each a process of its own as far as the log knows: the second is sent what
    // the first said, read back from the session's file.
    assert!(run(&["--session", "main", "run", "say hello"]).contains("Hello."));
    run(&["--last", "run", "and again"]);
    let second = seen.lock().unwrap()[1].clone();
    assert_eq!(second.authorization, "Bearer sk-test");
    let second = second.body.to_string();
    assert!(second.contains("say hello"), "{second}");

    // The log is a folder, with a file for the session.
    assert!(history.join("workspace.jsonl").is_file());
    assert!(history.join("sessions").join("s-main.jsonl").is_file());

    // What reads the log reads it through the store.
    let log = run(&["log"]);
    assert!(
        log.contains("say hello") && log.contains("and again"),
        "{log}"
    );
    let report = run(&["report"]);
    assert!(report.contains("run 2 of 2 in `main`"), "{report}");

    // A second session, and the first removed: its file goes, the other stays.
    run(&["--session", "other", "run", "elsewhere"]);
    let sessions = run(&["sessions"]);
    assert!(
        sessions.contains("main") && sessions.contains("other"),
        "{sessions}"
    );
    run(&["sessions", "remove", "main"]);
    assert!(!history.join("sessions").join("s-main.jsonl").exists());
    let log = run(&["log"]);
    assert!(
        !log.contains("say hello") && log.contains("elsewhere"),
        "{log}"
    );
}
