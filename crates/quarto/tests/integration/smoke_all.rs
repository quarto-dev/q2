/*
 * smoke_all.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Integration tests for smoke-all document tests.
 *
 * This test harness automatically discovers all .qmd files in the smoke-all/
 * directory and runs their embedded test specifications via quarto-test.
 */

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use quarto_core::project::ProjectContext;
use quarto_system_runtime::NativeRuntime;
use quarto_test::{ProjectRenderCache, TestResult, run_test_file_with_project_cache_retrying};
use walkdir::WalkDir;

/// The wall clock as `HH:MM:SS` UTC. `nextest` shows a test's captured output only when it ends, so
/// the log's own timestamps are all the end of the run; this is the time a fixture finished.
fn utc_clock() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!(
        "{:02}:{:02}:{:02}Z",
        (secs / 3600) % 24,
        (secs / 60) % 60,
        secs % 60
    )
}

/// Run all smoke-all tests by discovering .qmd files in the smoke-all directory.
///
/// This test walks the smoke-all/ directory tree, finds all .qmd files,
/// and runs each one through the quarto-test infrastructure. All failures
/// are collected and reported together.
#[test]
fn smoke_all() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let smoke_all_dir = Path::new(manifest_dir).join("tests/smoke-all");

    if !smoke_all_dir.exists() {
        panic!("smoke-all directory not found: {}", smoke_all_dir.display());
    }

    // Serve `http://*.quarto-test.invalid/` fixture URLs from disk so no
    // fixture depends on the real network.
    crate::smoke_all_remote::install(Path::new(manifest_dir).join("tests/smoke-all-remote"));

    // Discover all .qmd files
    let mut test_files: Vec<_> = WalkDir::new(&smoke_all_dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "qmd"))
        .map(|e| e.path().to_path_buf())
        .collect();

    // Sort for deterministic ordering
    test_files.sort();

    // Optional filter: SMOKE_FILTER=kbd runs only fixtures whose path contains "kbd"
    if let Ok(filter) = std::env::var("SMOKE_FILTER") {
        test_files.retain(|p| {
            p.strip_prefix(&smoke_all_dir)
                .unwrap_or(p)
                .to_string_lossy()
                .contains(&filter)
        });
    }

    if test_files.is_empty() {
        panic!(
            "No .qmd files found in smoke-all directory: {}",
            smoke_all_dir.display()
        );
    }

    eprintln!("Running {} smoke-all tests...\n", test_files.len());

    let runtime = NativeRuntime::new();
    let mut projects: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    let mut discovery_failures: HashMap<PathBuf, String> = HashMap::new();
    for path in &test_files {
        // `ProjectContext::discover` also provides the canonical project root
        // for no-project fixtures (a single-file pseudo-project).
        match ProjectContext::discover(path, &runtime) {
            Ok(project) if !project.is_single_file => {
                projects.entry(project.dir).or_default().push(path.clone());
            }
            Ok(_) => {}
            Err(error) => {
                discovery_failures.insert(path.clone(), error.to_string());
            }
        }
    }

    let mut project_cache = ProjectRenderCache::default();
    let mut passed = 0;
    let mut skipped = 0;
    let mut expected_failures = 0;
    // Documents that passed only on a retry: reported, never absorbed (the way nextest shows FLAKY).
    let mut flaky: Vec<(String, String)> = Vec::new();
    let mut failures: Vec<(String, String)> = Vec::new();

    for path in &test_files {
        // Get relative path for display
        let rel_path = path
            .strip_prefix(&smoke_all_dir)
            .unwrap_or(path)
            .display()
            .to_string();

        if let Some(error) = discovery_failures.get(path) {
            let detail = format!("    project discovery failed: {error}");
            eprintln!("  ✗ {}\n{}", rel_path, detail);
            failures.push((rel_path, detail));
            continue;
        }
        let project_root = projects
            .iter()
            .find_map(|(root, files)| files.contains(path).then_some(root.as_path()));
        let started = std::time::Instant::now();
        let (result, retried) =
            run_test_file_with_project_cache_retrying(path, project_root, &mut project_cache);
        if let Some(retried) = &retried {
            let outcome = if retried.recovered {
                "passed on retry"
            } else {
                "failed again on retry"
            };
            eprintln!(
                "  ↻ {rel_path}: {outcome} after {}\n{}",
                retried.reason.label(),
                retried.first_failure
            );
            if retried.recovered {
                flaky.push((rel_path.clone(), retried.reason.label().to_string()));
            }
        }
        // Where a fixture's time went, and when it ended, so a failure can be set beside the
        // other tests' timestamps (a TeX failure caused by a neighbor shows up this way).
        let stamp = format!("[{} {:.1}s]", utc_clock(), started.elapsed().as_secs_f32());
        match result {
            Ok(TestResult::Pass) => {
                eprintln!("  {stamp} ✓ {}", rel_path);
                passed += 1;
            }
            Ok(TestResult::PassSkippingFormats(skipped_formats)) => {
                eprintln!("  {stamp} ✓ {}", rel_path);
                for skipped_format in &skipped_formats {
                    eprintln!(
                        "      ⊘ {} (skipped: {})",
                        skipped_format.format, skipped_format.reason
                    );
                }
                passed += 1;
            }
            Ok(TestResult::ExpectedFailure {
                expected,
                skipped: skipped_formats,
            }) => {
                for detail in &expected {
                    eprintln!(
                        "  {stamp} ~ {} [{}] expected failure: {}",
                        rel_path, detail.format, detail.reason
                    );
                }
                for skipped_format in &skipped_formats {
                    eprintln!(
                        "      ⊘ {} (skipped: {})",
                        skipped_format.format, skipped_format.reason
                    );
                }
                expected_failures += 1;
            }
            Ok(TestResult::Skipped(reason)) => {
                eprintln!("  {stamp} ⊘ {} (skipped: {})", rel_path, reason);
                skipped += 1;
            }
            Ok(TestResult::Fail(test_failures)) => {
                let messages: Vec<String> = test_failures
                    .iter()
                    .map(|f| format!("    {} [{}]: {}", f.format, f.assertion, f.message))
                    .collect();
                let detail = messages.join("\n");
                eprintln!("  {stamp} ✗ {}\n{}", rel_path, detail);
                failures.push((rel_path, detail));
            }
            Err(e) => {
                let detail = format!("    error: {}", e);
                eprintln!("  {stamp} ✗ {}\n{}", rel_path, detail);
                failures.push((rel_path, detail));
            }
        }
    }

    eprintln!();
    eprintln!(
        "Results: {} passed, {} skipped, {} expected failures, {} failed, {} flaky (passed on retry)",
        passed,
        skipped,
        expected_failures,
        failures.len(),
        flaky.len()
    );
    for (path, reason) in &flaky {
        eprintln!("  FLAKY {path}: {reason}");
    }

    if !failures.is_empty() {
        eprintln!("\nFailures:");
        for (path, detail) in &failures {
            eprintln!("\n  {}:\n{}", path, detail);
        }
        panic!(
            "{} smoke-all test(s) failed (see output above)",
            failures.len()
        );
    }
}
