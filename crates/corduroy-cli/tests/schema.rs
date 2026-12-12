//! X45. The schema and the file check run before the agent is put together.

use std::fs;
use std::process::Command;

use corduroy_test_support::scratch;

const AGENT: &str = r#"
provider = "main"
model = "local"
[providers.main]
kind = "ollama"
[kernels.work]
kind = "shell"
dir = 32
[extensions.ui]
kind = "page"
port = 65536
[extensions.retry]
kind = "nudges"
repeats = "private input"
[extensions.missing]
kind = "absent"
[[add-ons]]
name = "third-party"
path = "unavailable.wasm"
config = { retries = 3 }
"#;

#[test]
fn export_needs_no_working_agent_and_check_reports_each_bad_entry() {
    let workspace = scratch("config-command");
    let file = workspace.join("corduroy.toml");
    let run = |word| {
        Command::new(env!("CARGO_BIN_EXE_corduroy"))
            .current_dir(&workspace)
            .arg(word)
            .output()
            .unwrap()
    };
    fs::write(&file, "broken = ").unwrap();
    let schema = run("schema");
    assert!(schema.status.success());
    let root: serde_json::Value = serde_json::from_slice(&schema.stdout).unwrap();
    assert!(root["properties"]["extensions"].is_object());

    fs::write(&file, AGENT).unwrap();
    let failed = run("check-config");
    assert!(!failed.status.success());
    let errors = String::from_utf8(failed.stderr).unwrap();
    for expected in [
        "[kernels.work]",
        "`dir`",
        "[extensions.ui]",
        "65535",
        "`port`",
        "[extensions.retry]",
        "`repeats`",
        "[extensions.missing]",
        "absent",
    ] {
        assert!(errors.contains(expected), "{errors}");
    }
    assert!(!errors.contains("private input"));
    let fixed = AGENT
        .replace("dir = 32", "dir = \".\"")
        .replace("65536", "65535")
        .replace("\"private input\"", "3")
        .replace("absent", "nudges");
    fs::write(&file, fixed).unwrap();
    let passed = run("check-config");
    assert!(passed.status.success(), "{passed:?}");
    assert!(
        String::from_utf8(passed.stdout)
            .unwrap()
            .contains("third-party.config")
    );
    assert!(!workspace.join(".corduroy").exists());
}
