//! Confinement on Linux, by Landlock: the files a shell may read and write, and, from
//! Landlock's fourth version on, the one port it may connect to.
//!
//! Landlock holds the thread that asks it, and every process that thread then starts. So
//! the shell is started from a thread of its own, which restricts itself first and ends
//! once the shell is started; the program's other threads are left as they were.

use std::io;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::thread;

use landlock::{
    ABI, Access as _, AccessFs, AccessNet, CompatLevel, Compatible as _, NetPort, PathBeneath,
    PathFd, Ruleset, RulesetAttr as _, RulesetCreatedAttr as _, RulesetError,
};

/// The version files are held by: the third, Linux 6.2, the first in which a file can be
/// kept from being truncated.
const FILES: ABI = ABI::V3;

/// The version a connection is held by: the fourth, Linux 6.7.
const NETWORK: ABI = ABI::V4;

/// What Landlock is asked to hold a shell to.
#[derive(Debug, Clone)]
pub(super) struct Rules {
    /// Folders read beneath, and their programs run.
    pub(super) read: Vec<PathBuf>,
    /// Folders read and written beneath.
    pub(super) write: Vec<PathBuf>,
    /// Single files read and written, such as `/dev/null`.
    pub(super) files: Vec<PathBuf>,
    /// The one port of loopback the shell may connect to, where the network is held.
    pub(super) port: Option<u16>,
}

/// What this machine's Landlock can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Support {
    /// Files, and connections by port.
    Both,
    /// Files and not connections: Linux 6.2 to 6.6.
    Files,
    /// Not files: no Landlock, or a version before the third.
    Nothing,
}

/// What this machine's Landlock can hold, found by making a ruleset that requires each
/// version, without restricting anything.
pub(super) fn support() -> Support {
    let required = |abi: ABI, network: bool| -> Result<(), RulesetError> {
        let ruleset = Ruleset::default()
            .set_compatibility(CompatLevel::HardRequirement)
            .handle_access(AccessFs::from_all(abi))?;
        let ruleset = if network {
            ruleset.handle_access(AccessNet::from_all(abi))?
        } else {
            ruleset
        };
        ruleset.create().map(drop)
    };
    if required(NETWORK, true).is_ok() {
        Support::Both
    } else if required(FILES, false).is_ok() {
        Support::Files
    } else {
        Support::Nothing
    }
}

/// Start `command` held to `rules`.
pub(super) fn spawn(rules: &Rules, mut command: Command) -> io::Result<Child> {
    thread::scope(|scope| {
        scope
            .spawn(move || {
                restrict(rules).map_err(|error| {
                    io::Error::other(format!("Landlock could not hold the shell: {error}"))
                })?;
                command.spawn()
            })
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("the thread that starts the shell failed")))
    })
}

/// Restrict the calling thread, and whatever it starts, to `rules`.
fn restrict(rules: &Rules) -> Result<(), RulesetError> {
    let ruleset = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessFs::from_all(FILES))?;
    let ruleset = if rules.port.is_some() {
        ruleset.handle_access(AccessNet::from_all(NETWORK))?
    } else {
        ruleset
    };
    let mut created = ruleset.create()?;
    let beneath = |paths: &[PathBuf], access| {
        paths
            .iter()
            .filter_map(|path| PathFd::new(path).ok())
            .map(move |fd| PathBeneath::new(fd, access))
            .collect::<Vec<_>>()
    };
    for rule in beneath(&rules.read, AccessFs::from_read(FILES)) {
        created = created.add_rule(rule)?;
    }
    for rule in beneath(&rules.write, AccessFs::from_all(FILES)) {
        created = created.add_rule(rule)?;
    }
    for rule in beneath(&rules.files, AccessFs::from_file(FILES)) {
        created = created.add_rule(rule)?;
    }
    if let Some(port) = rules.port {
        created = created.add_rule(NetPort::new(port, AccessNet::ConnectTcp))?;
    }
    created.restrict_self()?;
    Ok(())
}
