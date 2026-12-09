/*
 * tests/integration/call_test_cli.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * `q2 call test`: the text output, and the JSON report written by
 * `--json <report>`.
 */

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const Q2_BIN: &str = env!("CARGO_BIN_EXE_q2");

const PASSING: &str = "---\n_quarto:\n  tests:\n    html:\n      ensureFileRegexMatches:\n        - [\"<p>\"]\n---\n\nbody\n";

fn write(dir: &Path, name: &str, content: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, content).unwrap();
    path
}

fn call_test(dir: &Path, args: &[&str]) -> Output {
    Command::new(Q2_BIN)
        .current_dir(dir)
        .args(["call", "test"])
        .args(args)
        .output()
        .unwrap()
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn read_report(path: &Path) -> Value {
    let content = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("report {} not written: {e}", path.display()));
    serde_json::from_str(&content).unwrap_or_else(|e| panic!("report is not JSON: {e}\n{content}"))
}

#[test]
fn json_report_is_written_and_parses() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "ok.qmd", PASSING);

    let output = call_test(dir.path(), &["--json", "report.json", "ok.qmd"]);
    assert!(output.status.success(), "{}", text(&output));

    let report = read_report(&dir.path().join("report.json"));
    assert_eq!(report["version"], 1);
    let file = &report["files"][0];
    assert_eq!(file["path"], "ok.qmd");
    assert_eq!(file["status"], "passed");
    let spec = &file["specs"][0];
    assert_eq!(spec["format"], "html");
    assert_eq!(spec["render"]["ok"], true);
    let first = &spec["assertions"][0];
    assert_eq!(first["kind"], "ensureFileRegexMatches");
    assert_eq!(first["status"], "passed");
    assert_eq!(first["positive"], 1);
    assert_eq!(first["negative"], 0);
    assert_eq!(report["summary"]["passed"], 1);
}

#[test]
fn unknown_kind_is_unsupported_and_the_exit_code_fails() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        "unk.qmd",
        "---\n_quarto:\n  tests:\n    html:\n      ensureFileRegexMatches:\n        - [\"<p>\"]\n      ensureHtmlElementCount: 3\n---\n\nbody\n",
    );

    let output = call_test(dir.path(), &["--json", "report.json", "unk.qmd"]);
    assert!(!output.status.success(), "{}", text(&output));

    let report = read_report(&dir.path().join("report.json"));
    let file = &report["files"][0];
    assert_eq!(file["status"], "failed");
    let assertions = file["specs"][0]["assertions"].as_array().unwrap();
    let find = |kind: &str| assertions.iter().find(|a| a["kind"] == kind).unwrap();
    assert_eq!(find("ensureFileRegexMatches")["status"], "passed");
    assert_eq!(find("ensureHtmlElementCount")["status"], "unsupported");
}

#[test]
fn lua_print_does_not_corrupt_the_report() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        "noisy.lua",
        "print('{\"x\":')\nio.write('{\"y\":')\nprint('NOISY-FILTER-RAN')\n",
    );
    write(
        dir.path(),
        "noisy.qmd",
        "---\nfilters:\n  - noisy.lua\n_quarto:\n  tests:\n    html:\n      noErrors: true\n---\n\nbody\n",
    );

    let output = call_test(dir.path(), &["--json", "report.json", "noisy.qmd"]);
    assert!(output.status.success(), "{}", text(&output));
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("NOISY-FILTER-RAN"),
        "the filter's print must reach stdout: {}",
        text(&output)
    );
    let report = read_report(&dir.path().join("report.json"));
    assert_eq!(report["files"][0]["status"], "passed");
}

#[test]
fn usage_error_leaves_an_existing_report() {
    let dir = TempDir::new().unwrap();
    let report = write(dir.path(), "r.json", "{\"stale\":true}");

    let output = call_test(dir.path(), &["--json", "r.json"]);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(
        report.exists(),
        "a usage error must not touch the file named by --json"
    );
}

#[test]
fn missing_path_removes_a_stale_report() {
    let dir = TempDir::new().unwrap();
    let report = write(dir.path(), "report.json", "{\"stale\": true}");

    let output = call_test(dir.path(), &["--json", "report.json", "nope.qmd"]);
    assert!(!output.status.success());
    assert!(
        text(&output).contains("File not found: nope.qmd"),
        "{}",
        text(&output)
    );
    assert!(!report.exists(), "the stale report must be gone");
}

#[test]
fn json_without_a_value_is_a_usage_error() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "ok.qmd", PASSING);

    let output = call_test(dir.path(), &["ok.qmd", "--json"]);
    assert!(!output.status.success());
    let message = text(&output);
    assert!(message.contains("--json"), "{message}");
    assert!(!message.contains("File not found"), "{message}");
}

#[test]
fn json_report_path_must_end_in_json() {
    let dir = TempDir::new().unwrap();
    let a = write(dir.path(), "a.qmd", PASSING);
    write(dir.path(), "b.qmd", PASSING);

    let output = call_test(dir.path(), &["--json", "a.qmd", "b.qmd"]);
    assert!(!output.status.success(), "{}", text(&output));
    let message = text(&output);
    assert!(message.contains("a.qmd"), "{message}");
    assert!(message.contains("--json"), "{message}");
    assert!(a.exists(), "a.qmd must not be removed");
    assert_eq!(std::fs::read_to_string(&a).unwrap(), PASSING);
}

#[test]
fn report_in_a_missing_directory_fails() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "ok.qmd", PASSING);

    let output = call_test(dir.path(), &["--json", "no-such-dir/report.json", "ok.qmd"]);
    assert!(!output.status.success());
    assert!(
        text(&output).contains("no-such-dir"),
        "the message must name the report path: {}",
        text(&output)
    );
    assert!(
        !String::from_utf8_lossy(&output.stdout).contains("Running tests"),
        "no test may run: {}",
        text(&output)
    );
}

#[test]
fn text_output_is_unchanged_without_json() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "ok.qmd", PASSING);

    let output = call_test(dir.path(), &["ok.qmd"]);
    assert!(output.status.success(), "{}", text(&output));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Results: 1 passed, 0 failed, 0 skipped"),
        "{stdout}"
    );
}
