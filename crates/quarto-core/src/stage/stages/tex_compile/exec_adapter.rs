/*
 * stage/stages/tex_compile/exec_adapter.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.7 of the TeX output epic.
 */

//! q2's [`tinytex::Exec`]: `run_child` plus the render's [`Cancellation`] and one deadline for
//! the whole compile.
//!
//! `run_child` gives each child its own deadline measured from its spawn, so a compile that
//! runs many children would get the budget many times over. [`QuartoExec`] keeps one start
//! `Instant` and hands each child only what remains.
//!
//! The crate cannot tell a kill from a failure except through [`Exec::interrupted`] (it tests
//! `interrupted()` first after any `Err` or non-zero exit). So the adapter sets its stop flag
//! **before** it returns the `Err` for a kill; otherwise the crate would report `Io`,
//! `PackageInstall` or `EngineNotFound` for a cancel.
//!
//! Commands that change the TeX installation (`CommandSpec::changes_installation`, set by the
//! crate on `tlmgr` mutations, `fmtutil` and `updmap`) are shielded from a cancel: killing
//! `tlmgr` half way can leave the distribution broken. They still obey the deadline. The
//! adapter reads the flag, never the program name, because the program is `tlmgr.bat` on
//! Windows and `fmtutil --sys` and `updmap --sys` are the same kind of command.

use std::io;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use tinytex::{CommandSpec, Exec};

use super::compile_lock::{CancelledWhileWaiting, CompileGuard, CompileLock};
use super::progress::TexProgress;
use crate::child_runner::{ChildError, ChildLimits, run_child};
use crate::stage::Cancellation;

/// Why a compile was stopped. Plan 6.8a words `tex` code 10 from this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// The render was cancelled (a superseding edit, Ctrl+C).
    Cancelled,
    /// The whole-compile budget ran out.
    TimedOut,
}

const NONE: u8 = 0;
const CANCELLED: u8 = 1;
const TIMED_OUT: u8 = 2;

/// The [`Exec`] q2 injects into the crate.
///
/// Construct it **after** taking the compile lock ([`begin_compile`] does both), so the time
/// spent waiting for another build is not part of the budget.
pub struct QuartoExec {
    cancellation: Cancellation,
    start: Instant,
    budget: Option<Duration>,
    stop: AtomicU8,
}

impl QuartoExec {
    /// The clock starts now.
    pub fn new(cancellation: Cancellation, budget: Option<Duration>) -> Self {
        Self {
            cancellation,
            start: Instant::now(),
            budget,
            stop: AtomicU8::new(NONE),
        }
    }

    fn remaining(&self) -> Option<Duration> {
        self.budget.map(|b| b.saturating_sub(self.start.elapsed()))
    }

    fn expired(&self) -> bool {
        self.remaining().is_some_and(|r| r.is_zero())
    }

    fn mark(&self, reason: StopReason) {
        let v = match reason {
            StopReason::Cancelled => CANCELLED,
            StopReason::TimedOut => TIMED_OUT,
        };
        // The first reason wins: a kill by deadline stays a timeout even if a cancel follows.
        let _ = self
            .stop
            .compare_exchange(NONE, v, Ordering::SeqCst, Ordering::SeqCst);
    }

    /// Which of cancel and timeout stopped the compile, or `None` when neither did.
    pub fn stop_reason(&self) -> Option<StopReason> {
        match self.stop.load(Ordering::SeqCst) {
            CANCELLED => return Some(StopReason::Cancelled),
            TIMED_OUT => return Some(StopReason::TimedOut),
            _ => {}
        }
        if self.cancellation.is_cancelled() {
            Some(StopReason::Cancelled)
        } else if self.expired() {
            Some(StopReason::TimedOut)
        } else {
            None
        }
    }
}

fn stop_error(reason: StopReason) -> io::Error {
    match reason {
        StopReason::TimedOut => io::Error::new(
            io::ErrorKind::TimedOut,
            "the TeX compile's time budget ran out",
        ),
        StopReason::Cancelled => {
            io::Error::new(io::ErrorKind::Interrupted, "the TeX compile was cancelled")
        }
    }
}

impl Exec for QuartoExec {
    fn run(&self, spec: &CommandSpec) -> io::Result<Output> {
        let shielded = spec.changes_installation;
        if let Some(reason) = self.stop_reason() {
            // A stopped compile starts nothing more, a shielded command included.
            self.mark(reason);
            return Err(stop_error(reason));
        }
        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args);
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }
        if let Some(cwd) = &spec.cwd {
            cmd.current_dir(cwd);
        }
        let limits = ChildLimits {
            deadline: self.remaining(),
            cancellation: (!shielded).then(|| self.cancellation.clone()),
        };
        match run_child(cmd, limits) {
            Ok(out) => {
                if shielded && self.cancellation.is_cancelled() {
                    // The install finished; the crate sees `interrupted()` and ends the
                    // compile as cancelled.
                    self.mark(StopReason::Cancelled);
                }
                Ok(Output {
                    status: out.status,
                    stdout: out.stdout,
                    stderr: out.stderr,
                })
            }
            Err(ChildError::TimedOut) => {
                self.mark(StopReason::TimedOut);
                Err(stop_error(StopReason::TimedOut))
            }
            Err(ChildError::Cancelled) => {
                self.mark(StopReason::Cancelled);
                Err(stop_error(StopReason::Cancelled))
            }
            Err(ChildError::Io(e)) => Err(e),
        }
    }

    fn interrupted(&self) -> bool {
        self.stop_reason().is_some()
    }
}

/// Take the compile lock, then start the compile's clock.
///
/// `progress` receives [`TexProgress::Waiting`] once when another build holds the lock, and
/// [`TexProgress::Resumed`] when the wait ends.
/// Returns the guard (keep it alive for the whole compile) and the adapter.
pub fn begin_compile<'a>(
    lock: &'a CompileLock,
    cancellation: &Cancellation,
    budget: Option<Duration>,
    progress: &dyn Fn(TexProgress),
) -> Result<(CompileGuard<'a>, QuartoExec), CancelledWhileWaiting> {
    let waited = std::cell::Cell::new(false);
    let guard = lock.acquire(cancellation, || {
        waited.set(true);
        progress(TexProgress::Waiting)
    })?;
    if waited.get() {
        progress(TexProgress::Resumed);
    }
    Ok((guard, QuartoExec::new(cancellation.clone(), budget)))
}

#[cfg(test)]
mod tests;
