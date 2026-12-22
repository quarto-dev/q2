/*
 * quarto-test/src/typst_gate.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The gate for tests that need a real `typst` binary (plan 8.1).
 */

//! The Typst gate: one rule for every test that compiles Typst.
//!
//! It mirrors the TeX gate ([`crate::tex_gate`]). A missing `typst` **skips
//! with a visible reason** on a developer machine, unless
//! `QUARTO_REQUIRE_TYPST=1`, where it **panics**. CI sets the variable, and
//! `cargo xtask verify` sets it when it finds `typst`, so a CI machine that
//! loses `typst` fails instead of passing without running the tests.
//!
//! The probe is the same one the render uses: the `typst` executable on
//! `PATH`.

use std::path::{Path, PathBuf};

/// The variable that turns a missing `typst` from a skip into a failure.
pub const REQUIRE_ENV: &str = "QUARTO_REQUIRE_TYPST";

/// What the gate decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypstGate {
    /// `typst` was found.
    Run,
    /// `typst` is missing and `QUARTO_REQUIRE_TYPST` is not set.
    Skip {
        /// Why the test skips, including where `typst` was looked for.
        reason: String,
    },
}

/// The value of `QUARTO_REQUIRE_TYPST` meaning "required".
pub fn require_typst_from_env() -> bool {
    std::env::var(REQUIRE_ENV).is_ok_and(|v| v == "1")
}

fn path_dirs_from_process() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default()
}

fn has_typst(dir: &Path) -> bool {
    dir.join(format!("typst{}", std::env::consts::EXE_SUFFIX))
        .is_file()
}

/// The non-panicking gate over explicit `PATH` directories.
pub fn typst_gate_status_in(path_dirs: &[PathBuf], require: bool) -> TypstGate {
    if path_dirs.iter().any(|d| has_typst(d)) {
        return TypstGate::Run;
    }
    TypstGate::Skip {
        reason: format!(
            "Typst missing: typst (looked in PATH){}",
            if require {
                ""
            } else {
                ". Set QUARTO_REQUIRE_TYPST=1 to fail instead of skipping"
            }
        ),
    }
}

/// The non-panicking status form over the process environment.
pub fn typst_gate_status() -> TypstGate {
    typst_gate_status_in(&path_dirs_from_process(), require_typst_from_env())
}

/// [`typst_gate`] over explicit `PATH` directories and `require` flag.
pub fn gate_in(path_dirs: &[PathBuf], require: bool) -> TypstGate {
    let status = typst_gate_status_in(path_dirs, require);
    if let TypstGate::Skip { reason } = &status {
        if require {
            panic!("{REQUIRE_ENV}=1 but {reason}");
        }
        eprintln!("SKIPPED (Typst gate): {reason}");
    }
    status
}

/// The gate. Returns [`TypstGate::Run`] when `typst` is found and
/// [`TypstGate::Skip`] (after printing the reason to stderr) when it is
/// missing. Panics instead of skipping when `QUARTO_REQUIRE_TYPST=1`.
pub fn typst_gate() -> TypstGate {
    gate_in(&path_dirs_from_process(), require_typst_from_env())
}
