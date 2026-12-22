//! An MCP server over standard input and output, started through a shell kernel: its tools
//! in the registry, called, and gone with the plugin. The server is a small Python script in
//! `tests/fixtures`, so these tests need `python3`.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::{Duration, Instant};

use corduroy_backends::{KERNELS, Kernels, Spawn};
use corduroy_core::call::{self, Serve};
use corduroy_core::{App, Content, FiberState, SessionId, TOOLS, ToolError, ToolOutput, Tools};
use corduroy_mcp::{Transport, mcp_server};
use corduroy_shell::shell_kernel;

struct Host {
    app: App,
    tools: Arc<Tools>,
}

fn host(dir: &Path) -> Result<Host, Box<dyn std::error::Error>> {
    let tools = Arc::new(Tools::new());
    let mut app = App::new();
    app.provide(TOOLS, Arc::clone(&tools))?;
    app.provide(KERNELS, Arc::new(Kernels::new()))?;
    app.plugin(shell_kernel("shell", dir));
    Ok(Host { app, tools })
}

fn fixture() -> Transport {
    let server = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/server.py");
    Transport::Stdio {
        kernel: "shell".into(),
        spawn: Spawn {
            program: "python3".into(),
            args: vec![server.to_string_lossy().into_owned()],
            env: vec![("GREETING".into(), "hello".into())],
        },
    }
}

#[test]
fn a_servers_tools_are_offered_under_its_name_and_called() {
    let dir = std::env::temp_dir().canonicalize().unwrap();
    let mut host = host(&dir).unwrap();
    let id = host
        .app
        .plugin(mcp_server("fixture", fixture()).with_timeout(Duration::from_secs(10)));
    assert_eq!(host.app.state(id), Some(&FiberState::Active));

    let specs = host.tools.specs();
    let flags: Vec<(&str, bool, bool)> = specs
        .iter()
        .map(|spec| (spec.name.as_str(), spec.read_only, spec.replay_safe))
        .collect();
    assert_eq!(
        flags,
        [
            ("fixture__add", false, true),
            ("fixture__chart", true, true),
            ("fixture__echo", true, true),
            ("fixture__fail", false, false),
            ("fixture__hang", false, false),
            ("fixture__where", false, false),
        ]
    );
    assert!(specs[0].input_schema.contains("\"a\""));

    assert_eq!(
        host.tools.call("fixture__echo", r#"{"text":"hi"}"#),
        Ok(ToolOutput::text("hi"))
    );
    assert_eq!(
        host.tools.call("fixture__add", r#"{"a":2,"b":3}"#),
        Ok(ToolOutput::text("5"))
    );
    assert_eq!(
        host.tools.call("fixture__fail", "{}"),
        Err(ToolError::Failed("boom".into()))
    );
    assert!(matches!(
        host.tools.call("fixture__echo", "[1]"),
        Err(ToolError::InvalidInput(_))
    ));
    // Started by the kernel: in its directory, with the environment asked for.
    let place = host.tools.call("fixture__where", "{}").unwrap();
    assert_eq!(place.to_text(), format!("{} hello", dir.display()));
    // An image stays an image, its bytes decoded, where the server put it; text around it
    // stays text, and text that follows text is one block.
    assert_eq!(
        host.tools.call("fixture__chart", "{}").unwrap().content(),
        [
            Content::text("sales by month"),
            Content::image("image/png", *b"\x89PNG\r\n\x1a\n"),
            Content::text("up in May\ndown in June"),
        ]
    );

    host.app.dispose(id).unwrap();
    assert_eq!(host.tools.specs(), []);
}

#[test]
fn a_server_that_does_not_start_fails_the_plugin() {
    let dir = std::env::temp_dir();
    let mut host = host(&dir).unwrap();
    let missing = Transport::Stdio {
        kernel: "shell".into(),
        spawn: Spawn {
            program: "/no/such/server".into(),
            ..Spawn::default()
        },
    };
    let id = host.app.plugin(mcp_server("missing", missing));
    assert!(
        matches!(host.app.state(id), Some(FiberState::Failed(reason)) if reason.contains("/no/such/server"))
    );
    // A server that starts and never answers; it writes its process id first.
    let pid_file = std::env::temp_dir().join(format!("corduroy-mcp-silent-{}", std::process::id()));
    let silent = Transport::Stdio {
        kernel: "shell".into(),
        spawn: Spawn {
            program: "sh".into(),
            args: vec![
                "-c".into(),
                format!("echo $$ > '{}'; exec sleep 30", pid_file.display()),
            ],
            env: Vec::new(),
        },
    };
    let id = host
        .app
        .plugin(mcp_server("silent", silent).with_timeout(Duration::from_millis(500)));
    assert!(
        matches!(host.app.state(id), Some(FiberState::Failed(reason)) if reason.contains("did not start")),
        "{:?}",
        host.app.state(id)
    );
    // Given up, it is stopped, not left running.
    let pid = std::fs::read_to_string(&pid_file).unwrap();
    let alive = || {
        std::process::Command::new("kill")
            .args(["-0", pid.trim()])
            .status()
            .is_ok_and(|status| status.success())
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while alive() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !alive(),
        "the silent server {} is still running",
        pid.trim()
    );
}

/// A prototype (B19; X32 in `docs/prototypes.md`): a call the server never answers ends as
/// soon as the run it is for is asked to stop, and not at the timeout.
#[test]
fn a_call_the_server_does_not_answer_ends_when_the_run_is_stopped() {
    let dir = std::env::temp_dir().canonicalize().unwrap();
    let mut host = host(&dir).unwrap();
    host.app
        .plugin(mcp_server("fixture", fixture()).with_timeout(Duration::from_secs(10)));
    let flag = Arc::new(AtomicBool::new(false));
    let serve = Serve::session(SessionId::new("main"))
        .call("1")
        .stopped_by(Arc::clone(&flag));
    let tools = Arc::clone(&host.tools);
    let calling = thread::spawn(move || serve.run(|| tools.call("fixture__hang", "{}")).0);

    thread::sleep(Duration::from_millis(300));
    let asked = Instant::now();
    call::stop(&flag);
    let answer = calling.join().unwrap();

    assert!(
        asked.elapsed() < Duration::from_secs(1),
        "{:?}",
        asked.elapsed()
    );
    let Err(ToolError::Failed(why)) = answer else {
        panic!("{answer:?}")
    };
    assert!(why.contains("stopped"), "{why}");
}
