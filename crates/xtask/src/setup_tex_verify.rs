//! Tests for `.github/actions/setup-tex/verify-packages.sh`, which the `setup-tex` action runs
//! after installing the package list and before it saves the TinyTeX cache.
//!
//! Why the script exists: `tlmgr install` exits 0 when a download is corrupt (a `checksums
//! differ` warning on stderr, nothing installed; fixture `pathrepo-bad` in `tinytex-rs`), so an
//! install that "succeeded" can leave a tree without a package, and that tree would be cached
//! under a key that never changes. The script asks `tlmgr info --list --only-installed --data
//! name <names>` which names are present (one stdout line per installed name; a `not locally!`
//! line on stderr and exit 1 for each missing one: fixtures `info-installed`, `info-missing`,
//! `info-mixed`), retries the install of the missing names once, and fails if any is still
//! missing.
//!
//! The tests run the script against a fake `tlmgr` that replays those shapes. They are
//! Unix-only because the script is a shell script and CI runs it on Linux and macOS.

#![cfg(all(test, unix))]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const FAKE_TLMGR: &str = r#"#!/bin/sh
# A fake tlmgr with the output shapes of the real one.
state="$FAKE_DIR/installed"
touch "$state"
case "$1" in
  info)
    shift
    rc=0
    for a in "$@"; do
      case "$a" in
        --*|name) ;;
        *)
          if grep -qx -- "$a" "$state"; then echo "$a"
          else echo "tlmgr: package $a not locally!" >&2; rc=1; fi ;;
      esac
    done
    [ "$rc" = 0 ] || echo "tlmgr: action info returned an error; continuing." >&2
    exit $rc ;;
  install)
    shift
    echo "$*" >> "$FAKE_DIR/install.log"
    for a in "$@"; do
      # A corrupt download: exit 0 and install nothing.
      if grep -qx -- "$a" "$FAKE_DIR/corrupt" 2>/dev/null; then continue; fi
      echo "$a" >> "$state"
    done
    exit 0 ;;
esac
exit 2
"#;

struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new(installed: &[&str], corrupt: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let tlmgr = bin.join("tlmgr");
        fs::write(&tlmgr, FAKE_TLMGR).unwrap();
        fs::set_permissions(&tlmgr, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(dir.path().join("installed"), lines(installed)).unwrap();
        fs::write(dir.path().join("corrupt"), lines(corrupt)).unwrap();
        Self { dir }
    }

    fn packages_file(&self, text: &str) -> PathBuf {
        let p = self.dir.path().join("packages.txt");
        fs::write(&p, text).unwrap();
        p
    }

    fn run(&self, packages: &Path) -> std::process::Output {
        let path = format!(
            "{}:{}",
            self.dir.path().join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new("bash")
            .arg(script())
            .arg(packages)
            .env("PATH", path)
            .env("FAKE_DIR", self.dir.path())
            .output()
            .expect("run verify-packages.sh")
    }

    /// The argument lists `tlmgr install` received, one per call.
    fn installs(&self) -> Vec<String> {
        fs::read_to_string(self.dir.path().join("install.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

fn lines(names: &[&str]) -> String {
    names.iter().map(|n| format!("{n}\n")).collect()
}

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/actions/setup-tex/verify-packages.sh")
}

fn text(out: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn a_complete_tree_passes_without_installing() {
    let f = Fixture::new(&["framed", "animate"], &[]);
    let out = f.run(&f.packages_file("framed\nanimate\n"));
    assert!(out.status.success(), "{}", text(&out));
    assert!(f.installs().is_empty());
}

#[test]
fn comments_and_blank_lines_in_the_list_are_ignored() {
    let f = Fixture::new(&["framed"], &[]);
    let out = f.run(&f.packages_file("# a comment\n\nframed\n   \n  # indented comment\n"));
    assert!(out.status.success(), "{}", text(&out));
    assert!(f.installs().is_empty());
}

#[test]
fn a_missing_package_is_installed_once_and_then_passes() {
    let f = Fixture::new(&["framed"], &[]);
    let out = f.run(&f.packages_file("framed\nanimate\n"));
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(f.installs(), ["animate"]);
}

#[test]
fn a_package_that_installs_nothing_but_exits_zero_fails_after_one_retry() {
    let f = Fixture::new(&["framed"], &["ocgx2"]);
    let out = f.run(&f.packages_file("framed\nocgx2\n"));
    assert!(!out.status.success(), "{}", text(&out));
    assert_eq!(f.installs(), ["ocgx2"], "exactly one retry");
    let t = text(&out);
    assert!(t.contains("::error::"), "{t}");
    assert!(t.contains("ocgx2"), "{t}");
}

#[test]
fn an_empty_tree_retries_every_name() {
    let f = Fixture::new(&[], &[]);
    let out = f.run(&f.packages_file("framed\nanimate\nocgx2\n"));
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(f.installs(), ["framed animate ocgx2"]);
}

#[test]
fn a_name_is_matched_whole_not_as_a_prefix_of_an_installed_name() {
    // `fram` is a prefix of the installed `framed`, which is on tlmgr's stdout because it is also
    // listed; `fram` is still missing.
    let f = Fixture::new(&["framed"], &["fram"]);
    let out = f.run(&f.packages_file("framed\nfram\n"));
    assert!(!out.status.success(), "{}", text(&out));
    assert_eq!(f.installs(), ["fram"]);
}

#[test]
fn a_missing_package_list_is_an_error() {
    let f = Fixture::new(&[], &[]);
    let out = f.run(&f.dir.path().join("no-such-file.txt"));
    assert!(!out.status.success());
}
