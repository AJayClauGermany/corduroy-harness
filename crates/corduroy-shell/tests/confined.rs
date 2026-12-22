//! The confined shell, held by the operating system: Landlock on Linux, Seatbelt on macOS.
//!
//! A prototype (X29 in `docs/prototypes.md`). Where the system cannot confine a shell these
//! tests say so and pass, unless `CORDUROY_REQUIRE_CONFINEMENT` is set (CI, on Linux and
//! macOS), when they fail.

#![cfg(unix)]

use std::error::Error;
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use corduroy_backends::{Cell, Kernel as _, KernelError};
use corduroy_shell::{Confinement, ShellKernel};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const PATIENT: Duration = Duration::from_secs(10);

/// A fresh folder of the test's own, under the system's temporary folder, with links
/// followed (macOS's `/tmp` is `/private/tmp`).
fn scratch(name: &str) -> Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("corduroy-confined-{name}-{}", std::process::id()));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir)?;
    Ok(dir.canonicalize()?)
}

/// A shell in `workspace` held to `confinement`, or `None` where the system cannot hold
/// one and that is allowed.
fn confined(workspace: &Path, confinement: &Confinement) -> Result<Option<ShellKernel>> {
    match confinement.prepare() {
        Ok(ready) => Ok(Some(ShellKernel::new().in_dir(workspace).confined(ready))),
        Err(KernelError::Unavailable(why))
            if std::env::var_os("CORDUROY_REQUIRE_CONFINEMENT").is_none() =>
        {
            let mut err = std::io::stderr();
            writeln!(err, "skipped: {why}")?;
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

fn run(kernel: &mut ShellKernel, code: &str) -> Result<Cell> {
    Ok(kernel.exec(code, PATIENT)?)
}

#[test]
fn a_confined_shell_writes_where_it_may_and_nowhere_else() {
    let workspace = scratch("writes").unwrap();
    let elsewhere = scratch("writes-elsewhere").unwrap();
    let confinement = Confinement::new().reading(&workspace).writing(&workspace);
    let Some(mut kernel) = confined(&workspace, &confinement).unwrap() else {
        return;
    };

    let inside = run(&mut kernel, "echo inside > made && cat made").unwrap();
    assert_eq!((inside.status, inside.output.as_str()), (0, "inside\n"));

    let outside = elsewhere.join("made");
    let cell = run(&mut kernel, &format!("echo out > '{}'", outside.display())).unwrap();
    assert_ne!(cell.status, 0, "{}", cell.output);
    assert!(!outside.exists());

    // A user-installed sh may need libraries outside the folders Seatbelt can read.
    #[cfg(target_os = "macos")]
    assert_eq!(
        run(&mut kernel, "command -v sh").unwrap().output,
        "/bin/sh\n"
    );

    // Programs still run, from the system's own folders.
    assert_eq!(run(&mut kernel, "ls /usr > /dev/null").unwrap().status, 0);
}

#[test]
fn a_confined_shell_reads_only_what_it_was_given() {
    let workspace = scratch("reads").unwrap();
    let elsewhere = scratch("reads-elsewhere").unwrap();
    std::fs::write(elsewhere.join("secret"), "hidden").unwrap();
    let confinement = Confinement::new().writing(&workspace);
    let Some(mut kernel) = confined(&workspace, &confinement).unwrap() else {
        return;
    };

    let cell = run(
        &mut kernel,
        &format!("cat '{}'", elsewhere.join("secret").display()),
    )
    .unwrap();
    assert_ne!(cell.status, 0, "{}", cell.output);
    assert!(!cell.output.contains("hidden"), "{}", cell.output);

    // Given to read, it reads.
    let readable = Confinement::new().writing(&workspace).reading(&elsewhere);
    let mut kernel = confined(&workspace, &readable).unwrap().unwrap();
    let cell = run(
        &mut kernel,
        &format!("cat '{}'", elsewhere.join("secret").display()),
    )
    .unwrap();
    assert_eq!(cell.output, "hidden");
}

#[test]
fn a_confined_shell_connects_only_through_its_proxy() {
    let workspace = scratch("connects").unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let served = thread::spawn(move || {
        // Answer whatever reaches it, the proxy's connection on behalf of the shell
        // included, with one response.
        for stream in listener.incoming().take(1) {
            let mut stream = stream.unwrap();
            let mut head = [0_u8; 1024];
            drop(stream.read(&mut head));
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nheard",
                )
                .unwrap();
        }
    });
    let confinement = Confinement::new()
        .reading(&workspace)
        .writing(&workspace)
        .reaching("127.0.0.1");
    let Some(mut kernel) = confined(&workspace, &confinement).unwrap() else {
        return;
    };
    if !kernel.confinement().unwrap().unheld().is_empty() {
        // The network is unconfined here by the person's choice: nothing to hold.
        return;
    }

    // Straight to the port, around the proxy: refused by the system.
    let around = run(
        &mut kernel,
        &format!("curl -sS --noproxy '*' --max-time 5 http://127.0.0.1:{port}/"),
    )
    .unwrap();
    assert_ne!(around.status, 0, "{}", around.output);

    // Through the proxy, to a host name listed: reached.
    let through = run(
        &mut kernel,
        &format!("curl -sS --max-time 5 http://127.0.0.1:{port}/"),
    )
    .unwrap();
    assert_eq!(
        (through.status, through.output.as_str()),
        (0, "heard"),
        "{}",
        through.output
    );
    served.join().unwrap();

    // Through the proxy, to a host name not listed: refused, and kept.
    let refused = run(
        &mut kernel,
        "curl -sS --max-time 5 -o /dev/null -w '%{http_code}' http://elsewhere.invalid/",
    )
    .unwrap();
    assert_eq!(refused.output, "403", "{}", refused.output);
    assert_eq!(
        kernel.confinement().unwrap().refused_hosts(),
        ["elsewhere.invalid"]
    );
}

#[test]
fn a_process_the_confined_kernel_spawns_is_held_too() {
    let workspace = scratch("spawns").unwrap();
    let elsewhere = scratch("spawns-elsewhere").unwrap();
    let confinement = Confinement::new().reading(&workspace).writing(&workspace);
    let Some(mut kernel) = confined(&workspace, &confinement).unwrap() else {
        return;
    };
    let outside = elsewhere.join("made");
    let spawn = corduroy_backends::Spawn {
        program: "sh".to_owned(),
        args: vec![
            "-c".to_owned(),
            format!("echo out > '{}'; echo done", outside.display()),
        ],
        ..corduroy_backends::Spawn::default()
    };
    let mut process = kernel.spawn(&spawn).unwrap();
    let mut said = String::new();
    process.stdout().unwrap().read_to_string(&mut said).unwrap();
    assert_eq!(said, "done\n");
    assert!(!outside.exists());
}

#[test]
fn a_confined_shell_has_a_temporary_folder_of_its_own() {
    let workspace = scratch("temporary").unwrap();
    let confinement = Confinement::new()
        .writing(&workspace)
        .with_temporary_folder();
    let Some(mut kernel) = confined(&workspace, &confinement).unwrap() else {
        return;
    };
    let folder = kernel
        .confinement()
        .unwrap()
        .temporary_folder()
        .unwrap()
        .to_owned();
    let cell = run(
        &mut kernel,
        // `mktemp` alone on macOS asks the system for the person's own temporary folder,
        // not `TMPDIR`, and is refused there; what reads `TMPDIR` writes the shell's own.
        "f=$(mktemp \"$TMPDIR/x.XXXXXX\") && echo kept > \"$f\" && cat \"$f\"",
    )
    .unwrap();
    assert_eq!((cell.status, cell.output.as_str()), (0, "kept\n"));
    drop(kernel);
    assert!(!folder.exists(), "{}", folder.display());
}
