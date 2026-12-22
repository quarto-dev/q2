//! The skip ledger: a record of every test that skipped itself, so CI can fail on a skip that
//! its allowlist does not permit.
//!
//! A test that cannot run because a precondition is missing calls one of two functions:
//!
//! - [`skip_tex`] for a precondition CI must satisfy (a TeX engine): it fails
//!   under `QUARTO_REQUIRE_TEX=1` and otherwise ledgers the skip.
//! - [`skip_network`] for the network: it ledgers `gate=network` and fails only under
//!   `QUARTO_REQUIRE_NETWORK=1` (see [`crate::network`]).
//! - [`skip_allowed`] for a tool CI does not provide (R, Ghostscript): it only ledgers the
//!   skip, so it cannot panic where the plan allows one.
//!
//! Each appends one line, `gate=<id> <reason>`, to the file named by `QUARTO_SKIP_LEDGER`
//! (unset: nothing is written). The reason is free text (it carries paths and versions), so
//! only the `gate=` token is ever matched. Nextest runs every test in its own process with the
//! crate directory as the working directory, so the variable must hold an absolute path.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::tex_gate::{TexGate, Tool, tex_gate};

/// The environment variable naming the ledger file.
pub const LEDGER_ENV: &str = "QUARTO_SKIP_LEDGER";

/// Ledger a skip whose precondition CI must satisfy, and fail under `QUARTO_REQUIRE_TEX=1`.
pub fn skip_tex(gate: &str, reason: &str) {
    skip_tex_with(
        ledger_from_env().as_deref(),
        crate::tex_gate::require_tex_from_env(),
        gate,
        reason,
    );
}

/// Ledger a `network` skip, and fail under `QUARTO_REQUIRE_NETWORK=1` (not under
/// `QUARTO_REQUIRE_TEX=1`: CI's PR runs require TeX but close the network; bd-eo2yetnp).
pub fn skip_network(reason: &str) {
    skip_network_with(
        ledger_from_env().as_deref(),
        crate::network::require_network_from_env(),
        reason,
    );
}

/// [`skip_network`] over an explicit ledger and `require` flag. The ledger line is written
/// before the panic, so a failing skip is still recorded.
pub fn skip_network_with(ledger: Option<&Path>, require: bool, reason: &str) {
    record(ledger, "network", reason);
    if require {
        panic!("QUARTO_REQUIRE_NETWORK=1: the network is required but closed: {reason}");
    }
}

/// Ledger a skip for a tool CI does not provide. Never fails.
pub fn skip_allowed(gate: &str, reason: &str) {
    record(ledger_from_env().as_deref(), gate, reason);
}

fn ledger_from_env() -> Option<std::path::PathBuf> {
    std::env::var_os(LEDGER_ENV).map(Into::into)
}

/// [`skip_tex`] over an explicit ledger and `require` flag. The ledger line is written before
/// the panic, so a failing skip is still recorded.
pub fn skip_tex_with(ledger: Option<&Path>, require: bool, gate: &str, reason: &str) {
    record(ledger, gate, reason);
    if require {
        panic!("QUARTO_REQUIRE_TEX=1: gate `{gate}` is required but closed: {reason}");
    }
}

/// The gate for a test that needs `tools`: `Some(engine_dir)` to run (the directory is `None`
/// when the engines are on `PATH`), or `None` after ledgering a `tex-gate` skip.
///
/// [`tex_gate`] already panics under `QUARTO_REQUIRE_TEX=1`, so the skip here happens only
/// when the variable is unset; the ledger still records it, so CI's allowlist can refuse it.
pub fn tex_gate_or_skip(tools: &[Tool]) -> Option<Option<PathBuf>> {
    gate_or_skip(
        tex_gate(tools),
        ledger_from_env().as_deref(),
        crate::tex_gate::require_tex_from_env(),
    )
}

/// [`tex_gate_or_skip`] over an already-evaluated gate, an explicit ledger and `require` flag.
pub fn gate_or_skip(
    gate: TexGate,
    ledger: Option<&Path>,
    require: bool,
) -> Option<Option<PathBuf>> {
    match gate {
        TexGate::Run { engine_dir, .. } => Some(engine_dir),
        TexGate::Skip { reason } => {
            skip_tex_with(ledger, require, "tex-gate", &reason);
            None
        }
    }
}

/// The gate for a test that needs `typst`: `true` to run, `false` after ledgering a
/// `typst-gate` skip.
///
/// [`crate::typst_gate::typst_gate`] already panics under `QUARTO_REQUIRE_TYPST=1`, so the
/// skip here happens only when the variable is unset; the ledger still records it.
pub fn typst_gate_or_skip() -> bool {
    match crate::typst_gate::typst_gate() {
        crate::typst_gate::TypstGate::Run => true,
        crate::typst_gate::TypstGate::Skip { reason } => {
            record(ledger_from_env().as_deref(), "typst-gate", &reason);
            false
        }
    }
}

/// Append `gate=<gate> <reason>` to `ledger`, if there is one.
///
/// A `gate` that is empty or holds whitespace or `=` would break the token, so it panics even
/// when there is no ledger. The whole line goes out in one `write` on a file opened for
/// append, which is atomic on Linux and macOS (*inferred*, not measured on a network
/// filesystem). A ledger that cannot be written is an error: a skip that never lands would let
/// CI pass on a skip it should have refused.
pub fn record(ledger: Option<&Path>, gate: &str, reason: &str) {
    assert!(
        !gate.is_empty()
            && gate
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
        "skip gate id {gate:?} must be non-empty ASCII letters, digits, `-` or `_`"
    );
    let Some(ledger) = ledger else { return };
    let reason = reason.lines().collect::<Vec<_>>().join(" ");
    let line = format!("gate={gate} {reason}\n");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(ledger)
        .unwrap_or_else(|e| panic!("open skip ledger {}: {e}", ledger.display()));
    file.write_all(line.as_bytes())
        .unwrap_or_else(|e| panic!("write skip ledger {}: {e}", ledger.display()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(p: &Path) -> Vec<String> {
        std::fs::read_to_string(p)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn record_appends_one_line_per_call_starting_with_the_gate_token() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join("ledger");
        record(Some(&ledger), "tex-engine", "no xelatex in /usr/bin");
        record(Some(&ledger), "network", "github.com:443 unreachable");
        assert_eq!(
            lines(&ledger),
            [
                "gate=tex-engine no xelatex in /usr/bin",
                "gate=network github.com:443 unreachable"
            ]
        );
    }

    #[test]
    fn a_multiline_reason_stays_on_one_line() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join("ledger");
        record(Some(&ledger), "x", "first\nsecond\r\nthird");
        assert_eq!(lines(&ledger), ["gate=x first second third"]);
    }

    #[test]
    fn no_ledger_writes_nothing_and_does_not_panic() {
        record(None, "x", "y");
        skip_tex_with(None, false, "x", "y");
    }

    #[test]
    fn skip_tex_without_require_ledgers_and_returns() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join("ledger");
        skip_tex_with(Some(&ledger), false, "tex-engine", "missing");
        assert_eq!(lines(&ledger), ["gate=tex-engine missing"]);
    }

    #[test]
    fn skip_tex_under_require_writes_its_ledger_line_before_it_fails() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join("ledger");
        let result = std::panic::catch_unwind(|| {
            skip_tex_with(Some(&ledger), true, "tex-engine", "missing");
        });
        let msg = *result
            .expect_err("must panic under require")
            .downcast::<String>()
            .unwrap();
        assert!(msg.contains("tex-engine"), "{msg}");
        assert_eq!(lines(&ledger), ["gate=tex-engine missing"]);
    }

    #[test]
    fn skip_network_without_require_ledgers_the_network_gate_and_returns() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join("ledger");
        skip_network_with(Some(&ledger), false, "network gate: QUARTO_NO_NETWORK=1");
        assert_eq!(
            lines(&ledger),
            ["gate=network network gate: QUARTO_NO_NETWORK=1"]
        );
    }

    /// The network has its own flag: `QUARTO_REQUIRE_TEX=1` alone never fails a network skip
    /// (bd-eo2yetnp), so the `require` passed here is `QUARTO_REQUIRE_NETWORK`'s.
    #[test]
    fn skip_network_under_require_writes_its_ledger_line_before_it_fails() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join("ledger");
        let result = std::panic::catch_unwind(|| {
            skip_network_with(
                Some(&ledger),
                true,
                "mirror.example.org:443 is not reachable",
            );
        });
        let msg = *result
            .expect_err("must panic under require")
            .downcast::<String>()
            .unwrap();
        assert!(msg.contains("QUARTO_REQUIRE_NETWORK=1"), "{msg}");
        assert_eq!(
            lines(&ledger),
            ["gate=network mirror.example.org:443 is not reachable"]
        );
    }

    #[test]
    fn a_gate_id_that_could_break_the_token_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join("ledger");
        for bad in ["", "has space", "a=b", "new\nline"] {
            let r = std::panic::catch_unwind(|| record(Some(&ledger), bad, "r"));
            assert!(r.is_err(), "gate {bad:?} must be rejected");
        }
        assert!(lines(&ledger).is_empty());
    }

    #[test]
    fn concurrent_appends_stay_whole_lines() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join("ledger");
        let handles: Vec<_> = (0..8)
            .map(|t| {
                let ledger = ledger.clone();
                std::thread::spawn(move || {
                    for i in 0..50 {
                        record(
                            Some(&ledger),
                            "g",
                            &format!("thread {t} line {i} {}", "x".repeat(200)),
                        );
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let got = lines(&ledger);
        assert_eq!(got.len(), 400);
        assert!(
            got.iter()
                .all(|l| l.starts_with("gate=g thread ") && l.ends_with('x'))
        );
    }

    #[test]
    fn a_run_gate_runs_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join("ledger");
        let gate = TexGate::Run {
            engine_dir: Some(PathBuf::from("/engines")),
            warnings: Vec::new(),
        };
        assert_eq!(
            gate_or_skip(gate, Some(&ledger), false),
            Some(Some(PathBuf::from("/engines")))
        );
        let on_path = TexGate::Run {
            engine_dir: None,
            warnings: Vec::new(),
        };
        assert_eq!(gate_or_skip(on_path, Some(&ledger), false), Some(None));
        assert!(lines(&ledger).is_empty());
    }

    #[test]
    fn a_skip_gate_ledgers_the_tex_gate_id_with_its_reason() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join("ledger");
        let gate = TexGate::Skip {
            reason: "xelatex not found".into(),
        };
        assert_eq!(gate_or_skip(gate, Some(&ledger), false), None);
        assert_eq!(lines(&ledger), ["gate=tex-gate xelatex not found"]);
    }

    #[test]
    fn a_skip_gate_under_require_fails_after_ledgering() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join("ledger");
        let result = std::panic::catch_unwind(|| {
            let gate = TexGate::Skip {
                reason: "xelatex not found".into(),
            };
            gate_or_skip(gate, Some(&ledger), true)
        });
        assert!(result.is_err());
        assert_eq!(lines(&ledger), ["gate=tex-gate xelatex not found"]);
    }
}
