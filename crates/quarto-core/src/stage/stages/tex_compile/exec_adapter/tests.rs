//! Tests for the `Exec` adapter (plan 6.7, phase 1).
//!
//! The children are real short-lived processes: a shell script on Unix, `ping` on Windows
//! (where the cancellation tests need a manual run; see the plan).

use super::*;
use std::path::Path;
use std::sync::Arc;
// Used only by the Unix-only compile test below.
#[cfg(unix)]
use tinytex::compile::{CompileError, CompileRequest, Compiler};
#[cfg(unix)]
use tinytex::{Config, NullObserver};

/// A command that sleeps `secs` seconds. On Unix it is a script named `name`, so a test can
/// give it a program name no name-based classifier would match.
#[cfg(unix)]
fn sleep_spec(dir: &Path, name: &str, secs: &str, changes_installation: bool) -> CommandSpec {
    use std::os::unix::fs::PermissionsExt;
    // lint:allow(config-path-base) a test script name in a temp dir, not a YAML path
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\nsleep {secs}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut spec = CommandSpec::new(path);
    spec.changes_installation = changes_installation;
    spec
}

#[cfg(not(unix))]
fn sleep_spec(_dir: &Path, _name: &str, secs: &str, changes_installation: bool) -> CommandSpec {
    // `ping -n N` takes N - 1 seconds: a fraction of a second is one ping, which returns at once.
    let secs = secs.parse::<f64>().unwrap_or(1.0);
    let n = if secs < 1.0 {
        1
    } else {
        secs.ceil() as u32 + 1
    };
    let mut spec = CommandSpec::new("ping");
    spec.args = vec!["-n".into(), n.to_string().into(), "127.0.0.1".into()];
    spec.changes_installation = changes_installation;
    spec
}

fn dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn flag_is_set_before_run_returns_err_for_a_timeout() {
    let d = dir();
    for (name, shielded) in [("pdflatex", false), ("tlmgr", false)] {
        let exec = QuartoExec::new(Cancellation::new(), Some(Duration::from_millis(200)));
        let err = exec
            .run(&sleep_spec(d.path(), name, "5", shielded))
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert!(
            exec.interrupted(),
            "{name}: interrupted() must already hold"
        );
        assert_eq!(exec.stop_reason(), Some(StopReason::TimedOut));
    }
}

#[test]
fn flag_is_set_before_run_returns_err_for_a_cancel() {
    let d = dir();
    // An engine command and a read-only `tlmgr search` are both cancellable.
    for name in ["lualatex", "tlmgr"] {
        let cancel = Cancellation::new();
        let exec = QuartoExec::new(cancel.clone(), None);
        let started = Instant::now();
        let err = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(150));
                cancel.cancel();
            });
            exec.run(&sleep_spec(d.path(), name, "5", false))
                .unwrap_err()
        });
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "{name}: child must be killed"
        );
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert!(exec.interrupted());
        assert_eq!(exec.stop_reason(), Some(StopReason::Cancelled));
    }
}

// Unix only: the compiler runs `request.tools.engine` only when its file name is an engine's, and
// feeds it the engine's arguments. A shell script named `pdflatex` ignores them; on Windows there
// is no argument-ignoring program to copy under that name (`ping` rejects them).
#[cfg(unix)]
#[test]
fn a_cancelled_compile_ends_as_cancelled_through_interrupted() {
    // The crate tests `interrupted()` first after an `Err`, so a kill is `Cancelled`, not `Io`.
    let d = dir();
    let cancel = Cancellation::new();
    let exec = QuartoExec::new(cancel.clone(), None);
    let slow = sleep_spec(d.path(), "pdflatex", "5", false);
    let tex = d.path().join("doc.tex");
    std::fs::write(
        &tex,
        "\\documentclass{article}\\begin{document}x\\end{document}",
    )
    .unwrap();
    let mut request = CompileRequest::default();
    request.tools.engine = Some(slow.program.clone());
    request.auto_install = false;
    let compiler = Compiler::auto(Config::default()).unwrap();
    let result = std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(Duration::from_millis(200));
            cancel.cancel();
        });
        compiler.compile(&tex, &request, &exec, &NullObserver)
    });
    assert!(
        matches!(result, Err(CompileError::Cancelled)),
        "got {result:?}"
    );
}

#[test]
fn the_budget_covers_the_whole_compile() {
    let d = dir();
    // Each child finishes inside the budget; together they do not.
    // `ping` sleeps whole seconds on Windows, so the children and the budget scale up there.
    let (secs, budget_ms) = if cfg!(windows) {
        ("1", 2500)
    } else {
        ("0.3", 700)
    };
    let exec = QuartoExec::new(Cancellation::new(), Some(Duration::from_millis(budget_ms)));
    let spec = sleep_spec(d.path(), "pdflatex", secs, false);
    let mut outcome = Ok(());
    for _ in 0..5 {
        if let Err(e) = exec.run(&spec) {
            outcome = Err(e);
            break;
        }
    }
    let err = outcome.expect_err("five children cannot fit in the budget");
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert_eq!(exec.stop_reason(), Some(StopReason::TimedOut));
    // Once stopped, nothing more starts.
    assert!(exec.run(&spec).is_err());
}

#[test]
fn a_deadline_that_expires_mid_child_kills_that_child() {
    let d = dir();
    let exec = QuartoExec::new(Cancellation::new(), Some(Duration::from_millis(250)));
    let t = Instant::now();
    let err = exec
        .run(&sleep_spec(d.path(), "lualatex", "5", false))
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert!(t.elapsed() < Duration::from_secs(4));
}

#[test]
fn lock_wait_time_is_not_part_of_the_budget() {
    let d = dir();
    let lock = CompileLock::new();
    let cancel = Cancellation::new();
    let holder = lock.acquire(&cancel, || {}).unwrap();
    let waits = std::sync::atomic::AtomicUsize::new(0);
    let result = std::thread::scope(|s| {
        let h = s.spawn(|| {
            let (guard, exec) =
                begin_compile(&lock, &cancel, Some(Duration::from_millis(900)), &|p| {
                    if p == TexProgress::Waiting {
                        waits.fetch_add(1, Ordering::SeqCst);
                    } else {
                        assert_eq!(p, TexProgress::Resumed);
                    }
                })
                .unwrap();
            let r = exec.run(&sleep_spec(d.path(), "pdflatex", "0.2", false));
            drop(guard);
            r.map(|o| o.status.success())
        });
        // Longer than the budget: waiting must not eat it.
        std::thread::sleep(Duration::from_millis(1100));
        drop(holder);
        h.join().unwrap()
    });
    assert!(result.unwrap());
    assert_eq!(waits.load(Ordering::SeqCst), 1);
}

#[test]
fn a_cancel_during_an_install_lets_it_finish_and_keeps_the_lock() {
    let d = dir();
    let lock = CompileLock::new();
    let cancel = Cancellation::new();
    let (guard, exec) = begin_compile(&lock, &cancel, None, &|_| {}).unwrap();
    // `tlmgr.bat` would defeat a name test; the flag alone shields.
    // `ping` sleeps whole seconds on Windows: a one-second install there.
    let (secs, floor) = if cfg!(windows) {
        ("1", Duration::from_millis(900))
    } else {
        ("0.6", Duration::from_millis(550))
    };
    let spec = sleep_spec(d.path(), "tlmgr.bat", secs, true);
    let started = Instant::now();
    let other_got_lock_at = std::thread::scope(|s| {
        let waiter = s.spawn(|| {
            // Another compile, never cancelled, queues behind this one.
            let g = lock.acquire(&Cancellation::new(), || {}).unwrap();
            let at = started.elapsed();
            drop(g);
            at
        });
        s.spawn(|| {
            std::thread::sleep(Duration::from_millis(150));
            cancel.cancel();
        });
        let out = exec
            .run(&spec)
            .expect("a shielded install is not killed by a cancel");
        assert!(out.status.success());
        assert!(started.elapsed() >= floor);
        assert!(exec.interrupted());
        assert_eq!(exec.stop_reason(), Some(StopReason::Cancelled));
        drop(guard);
        waiter.join().unwrap()
    });
    assert!(
        other_got_lock_at >= floor,
        "the lock was released before the install returned ({other_got_lock_at:?})"
    );
}

#[test]
fn every_installation_changing_name_is_shielded_by_the_flag() {
    let d = dir();
    for name in ["tlmgr.bat", "fmtutil", "updmap"] {
        let cancel = Cancellation::new();
        let exec = QuartoExec::new(cancel.clone(), None);
        let spec = sleep_spec(d.path(), name, "0.4", true);
        let out = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(100));
                cancel.cancel();
            });
            exec.run(&spec)
        });
        assert!(out.is_ok(), "{name}: a cancel must not kill an install");
        assert_eq!(exec.stop_reason(), Some(StopReason::Cancelled));
    }
}

#[test]
fn a_deadline_still_kills_an_install() {
    let d = dir();
    let cancel = Cancellation::new();
    let exec = QuartoExec::new(cancel.clone(), Some(Duration::from_millis(250)));
    cancel.cancel();
    let t = Instant::now();
    // Already cancelled: nothing starts.
    assert!(exec.run(&sleep_spec(d.path(), "tlmgr", "5", true)).is_err());
    // Not cancelled: the deadline alone kills the install.
    let exec = QuartoExec::new(Cancellation::new(), Some(Duration::from_millis(250)));
    let err = exec
        .run(&sleep_spec(d.path(), "tlmgr", "5", true))
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert_eq!(exec.stop_reason(), Some(StopReason::TimedOut));
    assert!(t.elapsed() < Duration::from_secs(4));
}

#[test]
fn a_deadline_kills_an_install_that_was_also_cancelled() {
    let d = dir();
    let cancel = Cancellation::new();
    let exec = QuartoExec::new(cancel.clone(), Some(Duration::from_millis(400)));
    let err = std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(Duration::from_millis(100));
            cancel.cancel();
        });
        exec.run(&sleep_spec(d.path(), "tlmgr", "5", true))
            .unwrap_err()
    });
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    // The first reason recorded is the kill's, a timeout.
    assert_eq!(exec.stop_reason(), Some(StopReason::TimedOut));
}

#[test]
fn concurrent_compiles_needing_the_same_package_install_it_once() {
    // The compile lock serializes the two compiles, so the second finds the package present.
    // This models that contract with a counter standing in for the install.
    use std::sync::atomic::AtomicBool;
    let lock = Arc::new(CompileLock::new());
    let installed = Arc::new(AtomicBool::new(false));
    let installs = Arc::new(AtomicUsize::new(0));
    std::thread::scope(|s| {
        for _ in 0..4 {
            let (lock, installed, installs) = (lock.clone(), installed.clone(), installs.clone());
            s.spawn(move || {
                let g = lock.acquire(&Cancellation::new(), || {}).unwrap();
                if !installed.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(30));
                    installs.fetch_add(1, Ordering::SeqCst);
                    installed.store(true, Ordering::SeqCst);
                }
                drop(g);
            });
        }
    });
    assert_eq!(installs.load(Ordering::SeqCst), 1);
}

use std::sync::atomic::AtomicUsize;
