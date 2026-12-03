//! Colocated-jj detection against a real repository. The scenario step lists in `fixtures/scenarios` run
//! through `decide` in `decide_replay.rs`; the classifier loop that used to run here left with the classifier.
//! The jj test runs when `jj` is on PATH and skips with a message otherwise.

use crate::support::{git, put, temp_dir};
use quarto_git_epochs::probe::{ControllerProbe, ProbeOptions, SubprocessProbe};
use std::process::Command;

fn has_jj() -> bool {
    Command::new("jj")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Under colocated jj every file takes the jj row of `decide`; the probe reports the colocation so the caller
/// can apply it.
#[test]
fn a_real_colocated_jj_repository_is_detected() {
    if !has_jj() {
        eprintln!("skipping: jj is not on PATH");
        return;
    }
    let (_t, dir) = temp_dir();
    crate::support::init_repo(&dir);
    put(&dir, "a.qmd", b"1\n");
    crate::support::commit_all(&dir, "base");
    let out = Command::new("jj")
        .args(["git", "init", "--colocate"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(out.status.success());
    let p = SubprocessProbe::new(ProbeOptions::new(&dir));
    p.head_sha().unwrap();
    assert!(p.is_colocated_jj());
    let _ = git(&dir, &["status", "--short"]);
}
