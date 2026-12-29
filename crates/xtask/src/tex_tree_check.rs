//! Tests for `scripts/check-tex-tree.py`, which CI runs before and after the Rust tests to fail
//! a push or PR run in which a test installed or updated a TeX package (bd-zcrh49hm).
//!
//! Why the check exists: an on-demand install can make `tinytex-rs` rebuild every TeX format,
//! and a test compiling at that moment reads a half-written one and fails with "Could not
//! undump". The test that fails is not the one that installed, so the check names the packages.
//!
//! Unix-only because the script needs `python3` on `PATH` and CI runs it on Linux and macOS.

#![cfg(all(test, unix))]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BASE: &[(&str, u32)] = &[("00texlive.config", 1), ("amsmath", 10), ("lm", 20)];

struct Tree {
    dir: tempfile::TempDir,
}

impl Tree {
    fn new(packages: &[(&str, u32)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("tlpkg")).unwrap();
        fs::create_dir_all(dir.path().join("texmf-var/web2c")).unwrap();
        let tree = Self { dir };
        tree.set_packages(packages);
        tree
    }

    fn set_packages(&self, packages: &[(&str, u32)]) {
        let db: String = packages
            .iter()
            .map(|(name, rev)| {
                format!("name {name}\ncategory Package\nrevision {rev}\nrunfiles size=1\n texmf-dist/{name}.sty\n\n")
            })
            .collect();
        fs::write(self.dir.path().join("tlpkg/texlive.tlpdb"), db).unwrap();
    }

    fn log(&self, text: &str) {
        fs::write(self.dir.path().join("texmf-var/web2c/tlmgr.log"), text).unwrap();
    }

    fn run(&self, action: &str) -> Output {
        Command::new("python3")
            .arg(script())
            .arg(action)
            .arg(self.dir.path())
            .arg(self.dir.path().join("snapshot.json"))
            .output()
            .expect("run check-tex-tree.py")
    }

    fn snapshot(&self) {
        let out = self.run("snapshot");
        assert!(out.status.success(), "{}", text(&out));
    }
}

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/check-tex-tree.py")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn an_unchanged_tree_passes() {
    let tree = Tree::new(BASE);
    tree.snapshot();
    let out = tree.run("check");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
}

#[test]
fn an_installed_package_fails_and_names_it_and_the_list_to_edit() {
    let tree = Tree::new(BASE);
    tree.log("[Mon Dec 28 08:00:00 2026] install: lm\n");
    tree.snapshot();
    tree.set_packages(&[BASE, &[("acmart", 30)]].concat());
    tree.log(
        "[Mon Dec 28 08:00:00 2026] install: lm\n[Mon Dec 28 09:00:00 2026] install: acmart\n",
    );
    let out = tree.run("check");
    let t = text(&out);
    assert_eq!(out.status.code(), Some(1), "{t}");
    assert!(t.contains("::error::"), "{t}");
    assert!(t.contains("installed: acmart"), "{t}");
    assert!(t.contains(".github/tinytex-packages.txt"), "{t}");
    // The log lines of this run only, so the time leads to the test that ran then.
    assert!(t.contains("09:00:00 2026] install: acmart"), "{t}");
    assert!(!t.contains("install: lm"), "{t}");
}

#[test]
fn an_updated_package_fails() {
    let tree = Tree::new(BASE);
    tree.snapshot();
    tree.set_packages(&[("00texlive.config", 1), ("amsmath", 11), ("lm", 20)]);
    let out = tree.run("check");
    let t = text(&out);
    assert_eq!(out.status.code(), Some(1), "{t}");
    assert!(t.contains("updated: amsmath (10 -> 11)"), "{t}");
}

#[test]
fn a_removed_package_fails() {
    let tree = Tree::new(BASE);
    tree.snapshot();
    tree.set_packages(&BASE[..2]);
    let out = tree.run("check");
    let t = text(&out);
    assert_eq!(out.status.code(), Some(1), "{t}");
    assert!(t.contains("removed: lm"), "{t}");
}

/// A tree with no package database is a broken setup, not an unchanged tree.
#[test]
fn a_missing_or_empty_database_is_an_error() {
    let tree = Tree::new(BASE);
    tree.set_packages(&[]);
    assert_eq!(tree.run("snapshot").status.code(), Some(2));
    fs::remove_file(tree.dir.path().join("tlpkg/texlive.tlpdb")).unwrap();
    assert_eq!(tree.run("snapshot").status.code(), Some(2));
    assert_eq!(tree.run("check").status.code(), Some(2));
}
