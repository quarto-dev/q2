//! The Typst gate (plan 8.1): a missing `typst` skips visibly on a developer
//! machine and fails under `QUARTO_REQUIRE_TYPST=1`, which CI and
//! `cargo xtask verify` (when it finds `typst`) set.

use std::path::PathBuf;

use quarto_test::typst_gate::{TypstGate, gate_in, typst_gate_status_in};

fn dir_with_typst() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let name = format!("typst{}", std::env::consts::EXE_SUFFIX);
    std::fs::write(dir.path().join(name), b"").unwrap();
    dir
}

#[test]
fn absent_without_require_skips_with_a_visible_reason() {
    let empty = tempfile::tempdir().unwrap();
    let path: Vec<PathBuf> = vec![empty.path().to_path_buf()];
    match typst_gate_status_in(&path, false) {
        TypstGate::Skip { reason } => {
            assert!(reason.contains("typst"), "{reason}");
            assert!(reason.contains("QUARTO_REQUIRE_TYPST=1"), "{reason}");
        }
        other => panic!("expected a skip, got {other:?}"),
    }
    assert!(matches!(gate_in(&path, false), TypstGate::Skip { .. }));
}

#[test]
#[should_panic(expected = "QUARTO_REQUIRE_TYPST=1")]
fn absent_with_require_panics() {
    let empty = tempfile::tempdir().unwrap();
    gate_in(&[empty.path().to_path_buf()], true);
}

#[test]
fn present_runs_with_or_without_require() {
    let dir = dir_with_typst();
    let path = vec![dir.path().to_path_buf()];
    assert_eq!(gate_in(&path, false), TypstGate::Run);
    assert_eq!(gate_in(&path, true), TypstGate::Run);
}
