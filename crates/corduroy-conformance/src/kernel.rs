//! The rules of a kernel: [`Kernel`].
//!
//! A kernel's cells are in its own language, so whoever checks one hands over the cells:
//! [`Cells`].

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use corduroy_backends::{Kernel, KernelError};
use corduroy_core::SessionId;
use corduroy_core::call::Serve;

use crate::{Broken, hold, note};

/// What one cell sets is there for the next.
pub const STATE: &str = "what one cell sets is there for the next";
/// A cell that fails says so through its status, and is not an error.
pub const FAILURE: &str = "a cell that fails is a status, not an error";
/// `reset` throws the kernel's state away.
pub const RESET: &str = "reset throws the state away";
/// A cell that runs past its timeout ends as timed out, and the kernel runs the next cell.
pub const TIMEOUT: &str = "a cell past its timeout ends as timed out, and the next cell runs";
/// A cell ends when the run it is for is asked to stop, and the kernel runs the next cell.
pub const STOP: &str = "a cell ends when its run is asked to stop, and the next cell runs";

/// Every rule [`check`] holds a kernel to.
pub const RULES: [&str; 5] = [STATE, FAILURE, RESET, TIMEOUT, STOP];

/// How long the check lets a kernel take to end a cell it was told to end.
const GRACE: Duration = Duration::from_secs(3);
/// How long a cell that is meant to finish may take.
const QUICK: Duration = Duration::from_secs(10);

/// Cells in a kernel's own language, for [`check`] to run.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Cells {
    /// Sets something the kernel keeps: for a shell, `marker=kept`.
    pub set: String,
    /// Writes what [`set`](Self::set) set: for a shell, `echo "is:$marker"`.
    pub get: String,
    /// What [`get`](Self::get) writes when it was set, and not otherwise: `is:kept`.
    pub holds: String,
    /// Fails without ending the kernel: for a shell, `false`.
    pub fail: String,
    /// Never finishes by itself: for a shell, `sleep 600`.
    pub endless: String,
}

impl Cells {
    /// The cells of a kernel. See each field.
    #[must_use]
    pub fn new(set: &str, get: &str, holds: &str, fail: &str, endless: &str) -> Self {
        Self {
            set: set.to_owned(),
            get: get.to_owned(),
            holds: holds.to_owned(),
            fail: fail.to_owned(),
            endless: endless.to_owned(),
        }
    }
}

/// Check `kernel`, and return the rules it broke: none, if it keeps them all.
pub fn check(kernel: &mut dyn Kernel, cells: &Cells) -> Vec<Broken> {
    let mut broken = Vec::new();
    note(&mut broken, STATE, keeps(kernel, cells));
    note(&mut broken, FAILURE, failure(kernel, cells));
    note(&mut broken, RESET, reset(kernel, cells));
    note(&mut broken, TIMEOUT, timeout(kernel, cells));
    note(&mut broken, STOP, stop(kernel, cells));
    broken
}

/// What `cell` wrote, if it ran to its end.
fn run(kernel: &mut dyn Kernel, cell: &str) -> Result<String, String> {
    kernel
        .exec(cell, QUICK)
        .map(|cell| cell.output)
        .map_err(|error| format!("`{cell}` did not run: {error}"))
}

/// Whether the kernel keeps state from one cell to the next, now.
fn keeps(kernel: &mut dyn Kernel, cells: &Cells) -> Result<(), String> {
    run(kernel, &cells.set)?;
    let got = run(kernel, &cells.get)?;
    hold(got.contains(&cells.holds), || {
        format!("after `{}`, `{}` wrote `{got}`", cells.set, cells.get)
    })
}

fn failure(kernel: &mut dyn Kernel, cells: &Cells) -> Result<(), String> {
    let cell = kernel
        .exec(&cells.fail, QUICK)
        .map_err(|error| format!("`{}` was the error `{error}`", cells.fail))?;
    hold(cell.status != 0, || {
        format!("`{}` ended with status 0", cells.fail)
    })
}

fn reset(kernel: &mut dyn Kernel, cells: &Cells) -> Result<(), String> {
    run(kernel, &cells.set)?;
    kernel.reset();
    let got = run(kernel, &cells.get)?;
    hold(!got.contains(&cells.holds), || {
        format!("after a reset, `{}` still wrote `{got}`", cells.get)
    })
}

fn timeout(kernel: &mut dyn Kernel, cells: &Cells) -> Result<(), String> {
    let wait = Duration::from_millis(300);
    let began = Instant::now();
    let ended = kernel.exec(&cells.endless, wait);
    let took = began.elapsed();
    hold(matches!(ended, Err(KernelError::TimedOut(_))), || {
        format!("a cell past its timeout ended as {ended:?}")
    })?;
    hold(took < wait + GRACE, || {
        format!("told to wait {wait:?}, it waited {took:?}")
    })?;
    keeps(kernel, cells)
}

fn stop(kernel: &mut dyn Kernel, cells: &Cells) -> Result<(), String> {
    let asked = Arc::new(AtomicBool::new(false));
    let asking = Arc::clone(&asked);
    let later = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        asking.store(true, Ordering::SeqCst);
    });
    // As the loop serves a tool call: the cell's thread can tell the run is to stop.
    let serve = Serve::session(SessionId::new("conformance")).stopped_by(asked);
    // Long enough that only the stop ends the cell in time.
    let wait = GRACE * 2;
    let began = Instant::now();
    let (ended, _) = serve.run(|| kernel.exec(&cells.endless, wait));
    let took = began.elapsed();
    drop(later.join());
    hold(matches!(ended, Err(KernelError::Stopped { .. })), || {
        format!("a cell whose run was asked to stop ended as {ended:?}")
    })?;
    hold(took < GRACE, || {
        format!("asked to stop after 300ms, the cell ended after {took:?}")
    })?;
    keeps(kernel, cells)
}
