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

const WITH_GUEST: &str = r#"
provider = "main"
model = "local"
[providers.main]
kind = "ollama"
[[add-ons]]
name = "outbound"
path = "renamed.wasm"
"#;

fn command(workspace: &std::path::Path, args: &[&str]) -> std::io::Result<std::process::Output> {
    Command::new(env!("CARGO_BIN_EXE_corduroy"))
        .current_dir(workspace)
        .args(args)
        .output()
}

#[test]
fn the_binary_supplies_the_schema_and_bad_input_fails_before_startup() {
    use corduroy_test_support::add_on;
    let workspace = scratch("config-wasm");
    let file = workspace.join("corduroy.toml");
    let binary = workspace.join("renamed.wasm");
    fs::copy(add_on("approval"), &binary).unwrap();
    for (config, expected) in [
        (r#"mode = "private input""#, "config.mode: expected one of"),
        ("deny = [123]", "config.deny[0]: expected a string"),
        ("denny = []", "unknown setting"),
    ] {
        fs::write(&file, format!("{WITH_GUEST}config = {{ {config} }}")).unwrap();
        let check = command(&workspace, &["check-config"]).unwrap();
        assert!(!check.status.success());
        let error = String::from_utf8(check.stderr).unwrap();
        assert!(
            error.contains("outbound") && error.contains(expected),
            "{error}"
        );
        assert!(!error.contains("private input"));
    }
    let schema = || {
        let output = command(&workspace, &["schema", "--add-ons"]).unwrap();
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let root = schema();
    let rule = &root["definitions"]["AddOnEntry"]["allOf"][0];
    assert_eq!(rule["if"]["properties"]["path"]["const"], "renamed.wasm");
    let mode = &rule["then"]["properties"]["config"]["properties"]["mode"];
    assert_eq!(mode["default"], "smart");
    assert_eq!(mode["oneOf"][0]["const"], "auto");
    assert!(mode["description"].is_string());
    fs::copy(add_on("todo"), &binary).unwrap();
    assert!(schema()["definitions"]["AddOnEntry"].get("allOf").is_none());
    let skipped = command(&workspace, &["check-config"]).unwrap();
    assert!(skipped.status.success());
    assert!(
        String::from_utf8(skipped.stdout)
            .unwrap()
            .contains("outbound.config")
    );
    assert!(!workspace.join(".corduroy").exists());
}

#[test]
fn the_guest_reports_expanded_input_and_its_own_defaults_over_wit() {
    let workspace = scratch("config-wasm-report").canonicalize().unwrap();
    fs::copy(
        corduroy_test_support::add_on("approval"),
        workspace.join("renamed.wasm"),
    )
    .unwrap();
    fs::write(
        workspace.join("corduroy.toml"),
        format!("{WITH_GUEST}config = {{ deny = [\"{{workspace}}\"] }}"),
    )
    .unwrap();
    let check = command(&workspace, &["check-config"]).unwrap();
    assert!(check.status.success(), "{check:?}");
    assert!(!workspace.join(".corduroy").exists());
    let output = command(&workspace, &["check", "--config", "outbound"]).unwrap();
    assert!(output.status.success(), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report,
        serde_json::json!({"mode":"smart","allow":[],"deny":[workspace]})
    );
}

#[test]
fn enforcing_the_declaration_during_normal_startup_is_opt_in() {
    let workspace = scratch("config-wasm-switch");
    fs::copy(
        corduroy_test_support::add_on("approval"),
        workspace.join("renamed.wasm"),
    )
    .unwrap();
    let file = workspace.join("corduroy.toml");
    let invalid = format!(r#"{WITH_GUEST}config = {{ mode = "unknown" }}"#);
    fs::write(&file, &invalid).unwrap();
    let ordinary = command(&workspace, &["check"]).unwrap();
    assert!(!ordinary.status.success());
    assert!(
        !String::from_utf8(ordinary.stdout)
            .unwrap()
            .contains("config.mode:")
    );
    fs::write(
        &file,
        format!("{invalid}\n[experimental]\nwasm_config = true\n"),
    )
    .unwrap();
    let checked = command(&workspace, &["check"]).unwrap();
    assert!(!checked.status.success());
    let message = String::from_utf8(checked.stdout).unwrap();
    assert!(
        message.contains("config.mode: expected one of"),
        "{message}"
    );
}
