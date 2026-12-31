/*
 * smoke_all.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Integration tests for smoke-all document tests.
 *
 * This test harness automatically discovers all .qmd files in the smoke-all/
 * directory and runs their embedded test specifications via quarto-test.
 *
 * The corpus runs as SHARDS tests (`smoke_all::shard_00` ...), which nextest
 * runs as separate, parallel processes. As one test it rendered every fixture
 * in turn and took 17 minutes on Linux CI and 26 on macOS, which set the wall
 * time of the whole suite (bd-8b1jz41m).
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

/// How many tests the corpus is split into. Changing it only moves fixtures
/// between shards; the `shards!` list below must name this many tests.
const SHARDS: usize = 16;

/// Split the fixtures into [`SHARDS`] groups of about the same size, and
/// return the group with index `shard`.
///
/// Fixtures are assigned a unit at a time. A unit is the project root for a
/// fixture inside a project, so that one shard renders the project once and
/// checks all of its files against that render ([`ProjectRenderCache`]), and
/// no two processes write the same `_site/`. Any other fixture is a unit of
/// its own: its outputs are named after its own stem.
///
/// Units go, largest first, to the shard that holds the fewest fixtures so
/// far (a hash put a 86-fixture project and 34 others in one shard, which
/// then ran three times as long as the rest). The result depends only on the
/// corpus, so every shard process computes the same split.
fn fixtures_of_shard(
    shard: usize,
    test_files: &[PathBuf],
    projects: &HashMap<PathBuf, Vec<PathBuf>>,
) -> Vec<PathBuf> {
    let mut units: std::collections::BTreeMap<&Path, Vec<&PathBuf>> = Default::default();
    for path in test_files {
        let unit = projects
            .iter()
            .find_map(|(root, files)| files.contains(path).then_some(root.as_path()))
            .unwrap_or(path);
        units.entry(unit).or_default().push(path);
    }
    // Largest first; the BTreeMap order (by path) breaks ties.
    let mut units: Vec<_> = units.into_iter().collect();
    units.sort_by_key(|(_, files)| std::cmp::Reverse(files.len()));

    let mut shards: Vec<Vec<PathBuf>> = vec![Vec::new(); SHARDS];
    for (_, files) in units {
        let smallest = (0..SHARDS)
            .min_by_key(|&i| shards[i].len())
            .expect("SHARDS is not zero");
        shards[smallest].extend(files.into_iter().cloned());
    }
    let mut mine = std::mem::take(&mut shards[shard]);
    mine.sort();
    mine
}

macro_rules! shards {
    ($($name:ident = $index:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                run_shard($index);
            }
        )*

        /// The shards partition the corpus: each fixture is in exactly one, and
        /// the fixtures of a project stay together.
        #[test]
        fn shards_partition_the_fixtures_and_keep_projects_together() {
            let files: Vec<PathBuf> = (0..100)
                .map(|i| PathBuf::from(format!("single/{i:03}.qmd")))
                .chain((0..30).map(|i| PathBuf::from(format!("site/{i:02}.qmd"))))
                .collect();
            let projects = HashMap::from([(PathBuf::from("site"), files[100..].to_vec())]);
            let shards: Vec<Vec<PathBuf>> = (0..SHARDS)
                .map(|shard| fixtures_of_shard(shard, &files, &projects))
                .collect();

            let mut all: Vec<PathBuf> = shards.iter().flatten().cloned().collect();
            all.sort();
            let mut expected = files.clone();
            expected.sort();
            assert_eq!(all, expected);

            let with_site: Vec<&Vec<PathBuf>> = shards
                .iter()
                .filter(|shard| shard.iter().any(|f| f.starts_with("site")))
                .collect();
            assert_eq!(with_site.len(), 1);
            assert_eq!(with_site[0].len(), 30, "the project shares its shard with nothing");
            for shard in shards.iter().filter(|shard| !shard.iter().any(|f| f.starts_with("site"))) {
                assert!((6..=7).contains(&shard.len()), "{} fixtures", shard.len());
            }
        }

        /// Every shard index below [`SHARDS`] has a test, so no fixture is left out.
        #[test]
        fn every_shard_has_a_test() {
            let mut indexes: Vec<usize> = vec![$($index),*];
            indexes.sort_unstable();
            assert_eq!(indexes, (0..SHARDS).collect::<Vec<_>>());
        }
    };
}

shards!(
    shard_00 = 0,
    shard_01 = 1,
    shard_02 = 2,
    shard_03 = 3,
    shard_04 = 4,
    shard_05 = 5,
    shard_06 = 6,
    shard_07 = 7,
    shard_08 = 8,
    shard_09 = 9,
    shard_10 = 10,
    shard_11 = 11,
    shard_12 = 12,
    shard_13 = 13,
    shard_14 = 14,
    shard_15 = 15,
);

/// Run one shard of the smoke-all tests.
///
/// Walks the smoke-all/ directory tree, finds all .qmd files, and runs the
/// ones that belong to shard `shard` through the quarto-test infrastructure.
/// All failures are collected and reported together.
fn run_shard(shard: usize) {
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

    let total = test_files.len();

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

    // Keep this shard's fixtures. Discovery above ran over the whole corpus,
    // because a fixture's unit is known only once its project is.
    let test_files = fixtures_of_shard(shard, &test_files, &projects);
    eprintln!(
        "Running {} of {total} smoke-all tests (shard {shard} of {SHARDS})...\n",
        test_files.len()
    );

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
