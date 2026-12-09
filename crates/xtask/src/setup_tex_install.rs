//! Tests for `.github/actions/setup-tex/install-packages.sh`, which the `setup-tex` action runs
//! to install the TeX package list from the primary mirror, or from the fallback when the primary
//! fails or runs past its time budget (bd-eo2yetnp).
//!
//! The tests run the script against a fake `tlmgr` whose behavior depends on the repository it
//! was pointed at: a URL containing `fail` fails `update --self`, one containing `stall` hangs it
//! in a child process. They are Unix-only because the script is a shell script and CI runs it on
//! Linux and macOS.

#![cfg(all(test, unix))]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

const FAKE_TLMGR: &str = r#"#!/bin/sh
state="$FAKE_DIR/installed"
touch "$state"
repo="$(cat "$FAKE_DIR/repo" 2>/dev/null)"
echo "$*" >> "$FAKE_DIR/calls.log"
case "$1" in
  option) echo "$3" > "$FAKE_DIR/repo"; exit 0 ;;
  update)
    case "$repo" in
      *fail*) exit 1 ;;
      *stall*) sleep 300 & echo $! > "$FAKE_DIR/stalled.pid"; wait; exit 0 ;;
    esac
    exit 0 ;;
  info)
    shift
    rc=0
    for a in "$@"; do
      case "$a" in
        --*|name) ;;
        *) if grep -qx -- "$a" "$state"; then echo "$a"; else rc=1; fi ;;
      esac
    done
    exit $rc ;;
  install)
    shift
    for a in "$@"; do echo "$a" >> "$state"; done
    exit 0 ;;
esac
exit 2
"#;

const PRIMARY: &str = "https://primary.example.org/tlnet";
const FALLBACK: &str = "https://fallback.example.org/tlnet";
/// The budget of the stall tests: each attempt gets it, so a working fallback must fit in it,
/// and the fake's stall (300 s) must not.
const STALL_BUDGET: u32 = 10;

struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let tlmgr = bin.join("tlmgr");
        fs::write(&tlmgr, FAKE_TLMGR).unwrap();
        fs::set_permissions(&tlmgr, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(
            dir.path().join("packages.txt"),
            "# list\nframed\n\nanimate\n",
        )
        .unwrap();
        Self { dir }
    }

    fn run(&self, primary: &str, fallback: &str, budget: u32) -> Output {
        let path = format!(
            "{}:{}",
            self.dir.path().join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let budget = budget.to_string();
        Command::new("bash")
            .arg(script())
            .arg(self.dir.path().join("packages.txt"))
            .args([primary, fallback, budget.as_str()])
            .env("PATH", path)
            .env("FAKE_DIR", self.dir.path())
            .output()
            .expect("run install-packages.sh")
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.dir.path().join(name)).unwrap_or_default()
    }

    /// The repository the tree ends on.
    fn repository(&self) -> String {
        self.read("repo").trim().to_owned()
    }

    /// The `option repository` calls, in order.
    fn repositories_set(&self) -> Vec<String> {
        self.read("calls.log")
            .lines()
            .filter_map(|l| l.strip_prefix("option repository "))
            .map(str::to_owned)
            .collect()
    }

    fn installed(&self) -> Vec<String> {
        self.read("installed").lines().map(str::to_owned).collect()
    }
}

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.github/actions/setup-tex/install-packages.sh")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn a_working_primary_installs_without_the_fallback() {
    let f = Fixture::new();
    let out = f.run(PRIMARY, FALLBACK, 60);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(f.repositories_set(), [PRIMARY]);
    assert_eq!(f.installed(), ["framed", "animate"]);
}

#[test]
fn a_failing_primary_installs_from_the_fallback_and_ends_on_the_primary() {
    let f = Fixture::new();
    let primary = "https://fail.example.org/tlnet";
    let out = f.run(primary, FALLBACK, 60);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(f.repositories_set(), [primary, FALLBACK, primary]);
    assert_eq!(f.repository(), primary);
    assert_eq!(f.installed(), ["framed", "animate"]);
    assert!(text(&out).contains("::warning::"), "{}", text(&out));
}

#[test]
fn when_both_mirrors_fail_the_install_fails_naming_both() {
    let f = Fixture::new();
    let primary = "https://fail-1.example.org/tlnet";
    let fallback = "https://fail-2.example.org/tlnet";
    let out = f.run(primary, fallback, 60);
    assert!(!out.status.success(), "{}", text(&out));
    let t = text(&out);
    assert!(
        t.contains("::error::") && t.contains(primary) && t.contains(fallback),
        "{t}"
    );
    assert!(f.installed().is_empty());
}

/// The fallback gets the same budget: a fallback that hangs after a failed primary is stopped,
/// and the install fails naming both mirrors instead of holding the job.
#[test]
fn a_stalled_fallback_is_stopped_at_its_budget_and_the_install_fails() {
    let f = Fixture::new();
    let primary = "https://fail.example.org/tlnet";
    let fallback = "https://stall.example.org/tlnet";
    let started = Instant::now();
    let out = f.run(primary, fallback, STALL_BUDGET);
    let took = started.elapsed();
    assert!(
        took < Duration::from_secs(60),
        "took {took:?}; the stalled fallback was not stopped"
    );
    assert!(!out.status.success(), "{}", text(&out));
    let t = text(&out);
    assert!(
        t.contains("::error::") && t.contains(primary) && t.contains(fallback),
        "{t}"
    );
    assert!(f.installed().is_empty());
}

/// The case the budget exists for: a primary that hangs. The attempt is stopped at the budget,
/// its whole process group goes (the fake's hanging child included, so it cannot hold the tree
/// while the fallback runs), and the fallback installs.
#[test]
fn a_stalled_primary_is_stopped_at_its_budget_and_the_fallback_installs() {
    let f = Fixture::new();
    let primary = "https://stall.example.org/tlnet";
    let started = Instant::now();
    let out = f.run(primary, FALLBACK, STALL_BUDGET);
    let took = started.elapsed();
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        took < Duration::from_secs(60),
        "took {took:?}; the stalled primary was not stopped"
    );
    assert_eq!(f.repositories_set(), [primary, FALLBACK, primary]);
    assert_eq!(f.installed(), ["framed", "animate"]);
    let pid = f.read("stalled.pid").trim().to_owned();
    assert!(!pid.is_empty(), "the stall never started: {}", text(&out));
    // Gone, or a zombie not yet reaped by its new parent (the kill orphans it): either way it
    // can no longer touch the tree. `kill -0` would also succeed on a zombie.
    let ps = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid])
        .output()
        .unwrap();
    let state = String::from_utf8_lossy(&ps.stdout).trim().to_owned();
    assert!(
        state.is_empty() || state.starts_with('Z'),
        "the stalled child {pid} outlived the attempt (state {state})"
    );
}
