---
title: 'Ten dev-loop speedups for q2'
date: 2026-12-29
description: 'Ten changes to the build, the test suite and CI that shorten the edit-build-test loop, each with the measurements behind it.'
status: in-progress  # items 1, 2 and 9 have draft PRs; see Progress
braid:
  strand: bd-9jqnvxww
---

## Overview

A survey of where build, test and CI time goes, and ten changes that would
shorten the loop. Nothing here is implemented. We will go through the items one
at a time; each gets its own strand (and its own plan file where it needs one)
when we start it.

## Checklist

- [x] Step 0: local baseline (numbers under Progress)
- [ ] 1. Stop `-D warnings` from invalidating the build cache (draft PR #1825, bd-9w4pilob)
- [ ] 2. Split `smoke_all` into parallel tests (draft PR #1824, bd-8b1jz41m)
- [x] 3. Revisit `opt-level = "s"` in the `dev` profile (measured; not worth changing, see Progress)
- [ ] 4. Cut debuginfo and cap `target/` growth (debuginfo: draft PR #1828, bd-27hjdmal; growth cap not started)
- [ ] 5. Break up `quarto-core`
- [ ] 6. A quick test tier and a change-aware verify
- [ ] 7. Build the WASM module once per CI run
- [ ] 8. Archive the test build and shard the Rust suite in CI (measurement only: draft PR #1827)
- [ ] 9. Fix the stalling tree-sitter setup step (draft PR #1823, bd-dgzie42w)
- [ ] 10. Make test and build time visible, with a budget (reporting half: draft PR #1826, bd-2fgbsov5)
- [ ] 11. Give `-p <crate>` builds the same features as `--workspace` builds (found during the work; local experiment branch `chore/workspace-hack`, no PR)

## Progress

Work started 2026-12-29. Each item is a branch off `main` with its own draft PR, so its CI run measures that change alone. None is merged.

### Step 0: local baseline

Measured on this machine (macOS, 18 cores, 128 GB) at `main` 3a591b3c9, from an empty `target/`.

- `cargo build --workspace`: 143 s wall, 2,159 CPU-seconds. The longest units are `typst-library` (65 s), `quarto-core` (60 s), `cranelift-codegen` (59 s), the `aws-lc-sys` build script (56 s) and `pampa` (48 s).
- Building the test targets on top of that (`cargo nextest run --workspace --no-run`): 237 s wall.
- `cargo nextest run --workspace`: 530 s for 22,977 tests. `smoke_all::smoke_all` alone ran 391 s.
- `target/` after both: 13 GB for the build, more with tests.

So a local cold start costs about 15 minutes, and more than a third of it was one test. Local compile time is much less of a problem than it is in CI, where the same build takes 12 to 22 minutes on 4 cores.

### Item 9 (PR #1823)

The cause was not the tree-sitter download. The workflows fetched the 32-bit CLI (`tree-sitter-linux-x86`), which needs `gcc-multilib` to compile a grammar, and apt took up to 230 s per package to fetch it from the Azure mirror. The x64 CLI needs no extra packages. With the change the Linux Lint job ran in 4m45s.

### Item 1 (PR #1825)

The pinned cargo supports `build.warnings`, so `CARGO_BUILD_WARNINGS=deny` replaces `RUSTFLAGS="-D warnings"` in xtask and in `test-suite.yml`. Verified: a deny-warnings build after a plain build compiles 0 units (0.39 s), a real warning still fails the build, and the workspace is clean under the setting for clippy and for the test targets. Clippy arguments (`-- -D warnings`) also force a recheck, so they were dropped as well.

### Item 2 (PR #1824)

`smoke_all` is now 16 tests, `smoke_all::shard_00` to `shard_15`. A project\'s fixtures stay in one shard. Locally the smoke-all fixtures went from 391 s to 48 s, and the full suite from 530 s to 261 s, with all tests passing in three runs.

The knitr corpus tests were left alone: they already run their fixtures in parallel inside the test, so splitting them gains nothing.

### Item 2 in CI: no gain on one runner

The shard PR\'s Ubuntu job ran its tests in 1,567 s; the same day\'s unchanged run (PR #1823) took 1,561 s. Both equal the tests\' summed time (6,246 s and 6,223 s) divided by the runner\'s 4 cores. The CI suite is CPU-bound, so the shards only help where there are spare cores, which is every developer machine and no hosted runner. CI needs more runners (item 8) or less work.

CI was also slow and noisy that day: the unchanged run took 1,561 s for the tests against 1,166 s on main a few hours earlier. Compare runs from the same hour only.

### Item 8, measured (PR #1827)

Three `--partition hash:N/3` jobs on Ubuntu, each building for itself, on top of the shards:

- Test phases: 400 s, 646 s and 249 s, against 1,561 s for the single job that day.
- Whole jobs: 24, 33 and 22 minutes, against 47 minutes.
- Build per partition: 10 to 15 minutes, so about three times the compile minutes.

The slow partition holds a knitr corpus test (356 s). Partitions balanced by time, and a shared `cargo nextest archive` so only one job compiles, are the next steps if this direction is wanted. The job names change (`Run test suite (ubuntu-latest, 1/3)`), which matters for required checks and for `scripts/red-main`.

### Items 3 and 4, measured

Each configuration: empty target directory, cold build of all test targets, then the full suite. Same commit (the shard branch), same machine, back to back.

- Baseline (`opt-level = "s"`, full debuginfo): build 298 s, tests 261 s, `target/` 22 GB after the build and 35 GB after the tests.
- Debuginfo `line-tables-only`, none for dependencies: build 236 s, tests 260 s, `target/` 15 GB and 24 GB. This is PR #1828.
- `opt-level = 0` for workspace crates, dependencies at `"s"`: build 209 s, tests 279 s, and `pampa::integration test_nesting_depth_limit::deepest_accepted_document_parses` overflows its stack. The nesting limit is calibrated for optimized frames.
- `opt-level = 1` for workspace crates: build 300 s. No gain.

So item 3 is closed without a change: level 1 saves nothing, and level 0 saves 89 s of a cold build, costs 18 s on every test run and breaks a parser guarantee. After a one-line edit to `quarto-core`, rebuilding every test target took 26 to 32 s in all configurations, so the edit loop is not where local time goes.

- `opt-level = 0` for everything, dependencies included: build 155 s, tests 341 s, same stack overflow.

In CI the 12 to 22 minute build is 86 workspace units; dependencies come from the cache. Most of that time is the last few units (`quarto-core` and the two large integration binaries) on 4 cores. Item 5 is the lever there, not the profile.

### Found along the way

- A hung child process can stall the whole suite. During one experiment `biber --version` (the first step of a TeX fixture) never got past process launch on macOS, the smoke-all shard waiting on it ran for 12 minutes, and the exclusive TeX tests queued behind it, so nothing else started until the process was killed. The probe has no timeout, and nextest has none by default; the existing `slow-timeout` overrides cover only the `tex_*` modules.

- A build with `-p <crate>` and a build with `--workspace` resolve features differently; this became item 11 below.
- `opt-level = "s"` in the `dev` profile dates from 2025-08-29, when the wasm crates were workspace members. They are excluded now and have their own profiles, so the setting only reaches native builds and the two `cargo test --target wasm32-unknown-unknown` commands in the WASM Tests job.
- The WASM build already has a content-addressed cache with shared restore and save actions. The duplicate builds in item 7 happen because the jobs that need it live in four separate workflows and all miss the cache at the same moment after a Rust change. Fixing that means one workflow that builds first and calls the others, which is a larger change than the plan assumed.

### State at the end of the 2026-12-29 session

- Draft PRs, none merged: #1823 (item 9), #1824 (item 2), #1825 (item 1), #1826 (item 10, reporting), #1827 (item 8, measurement only), #1828 (item 4, debuginfo).
- Local only: this plan\'s branch `chore/dev-loop-speedups-plan`, the experiment branch `chore/workspace-hack`, and one follow-up commit on `ci/test-timing-summary` (a log line). The SSH agent lost its keys partway through, so they could not be pushed.
- Not started: items 5, 6 and 7, the growth cap of item 4, and the budget half of item 10.
- Suggested next: decide on #1828 and on item 11; then item 8 as a real change (one build job, a `cargo nextest archive`, partitions balanced by time), since that is where the CI minutes are.

## Where the time goes today

CI numbers come from Test Suite run 52574866989 (main, 2026-12-29) and the 12 most recent green runs.
Local numbers come from `room-1/q2/target`; this checkout has no `target/`, so I measured no local build times.

- A push to main takes 60–70 min to go green; a PR takes 45–50 min (Ubuntu only).
- Ubuntu test job: 12m18s compiling (dependency cache warm), then 19m26s running 23,063 tests.
- macOS test job: 21m48s compiling, then 36m31s running tests.
- `room-1/q2/target` is 213 GB: 110 GB `incremental/`, 97 GB `deps/`, and 17 copies of `libquarto_core.rlib` at 285 MB each.

## Step 0: local baseline (before any change)

- Run `cargo build --timings` and `cargo nextest run --workspace` cold and warm on this machine, and time a one-line edit in `quarto-core` and in `pampa`.
- Every item below is then re-measured against those numbers; items 1, 3, 4 and 5 rest on a hypothesis until this is done.

## 1. Stop `-D warnings` from invalidating the build cache

- Data: `verify.rs:224` sets `RUSTFLAGS="-D warnings"`; plain `cargo build` / `cargo nextest` do not. Cargo fingerprints on RUSTFLAGS, so each switch between the two rebuilds all 1,151 packages.
- Data: the 17 `libquarto_core` copies in room-1 fit this, but I have not confirmed RUSTFLAGS is the cause (feature sets and profiles also create copies).
- Change: deny warnings without touching RUSTFLAGS, via the cargo setting `build.warnings = "deny"` (unstable; the toolchain is already a pinned nightly) or a second target dir for verify.
- Expected: `verify --skip-hub-build` after a normal build recompiles nothing.

## 2. Split `smoke_all` and the knitr corpus tests into per-fixture tests

- Data: `smoke_all::smoke_all` is one test looping serially over 681 fixtures: 1,008 s on Ubuntu, 1,540 s on macOS. The whole Ubuntu test phase is 1,166 s, so this one test sets the wall time.
- Data: the two `knitr_corpus_control` tests take 376 s and 386 s (582 s and 605 s on macOS). These three tests are 1,770 of 4,643 CPU-seconds.
- Change: generate one nextest-visible test per fixture (or per project group, to keep `ProjectRenderCache`), with nextest groups for the engine fixtures.
- Expected: test wall time falls toward CPU-time / cores, and one failing fixture can be rerun alone instead of through `SMOKE_FILTER`.
- Risk: fixtures that share a project render or an engine daemon need grouping; flaky retries move from the custom loop to nextest.

## 3. Revisit `opt-level = "s"` in `[profile.dev]`

- Data: `Cargo.toml:359` sets it for every native debug build to work around a wasm-pack "too many locals" error. The `ci` profile inherits it ("optimized + debuginfo" in the CI log).
- Data: with dependencies cached, CI still spends 12–22 min compiling workspace crates.
- Change: scope the setting to the wasm build (env or `--config` in the wasm build script) and try opt-level 0 or 1 for native workspace crates, keeping dependencies optimized.
- Risk: unoptimized tests run slower. Decide on the measured sum of compile + test time, not compile alone.

## 4. Cut debuginfo and cap `target/` growth

- Data: `dev` uses full debuginfo; the `ci` profile already uses `line-tables-only` with none for dependencies. room-1 holds 213 GB, and `deps/` has so many entries that a shell glob over it fails.
- Change: `debug = "line-tables-only"` for workspace crates and `debug = false` for dependencies in `dev`; add a size check and sweep to `/rebuild-seed`, since `seed-target` clones whatever the seed holds.
- Expected: faster links of the large test binaries and less disk I/O; panic backtraces keep file and line.

## 5. Break up `quarto-core`

- Data: 375,607 lines in 519 source files with 7,406 inline tests, plus 122,806 lines of integration tests in one binary. Any edit recompiles the crate and relinks everything downstream (`quarto`, `quarto-preview`, `xtask`, the wasm client).
- Change: use the Step 0 timings to pick 2–3 leaf subsystems (candidates: `engine/`, `presenter/`, TeX, `transforms/`) and extract them into crates; move their integration tests with them.
- Largest effort on the list; plan it as its own epic after items 1–4 show what remains.

## 6. A quick test tier and a change-aware verify

- Data: 34 tests over 10 s account for 2,296 of 4,643 CPU-seconds; `quarto-core` (2,370 s) and `quarto` (1,688 s) account for 87%.
- Data: `verify` has 15 steps and only whole-step skip flags; AGENTS.md leaves scoping to hand-picked `-p` commands.
- Change: a nextest `quick` profile that leaves out the slow corpus tests, and `cargo xtask verify --changed` that maps the git diff to affected crates (reverse dependencies from `cargo metadata`) and to the TS steps that apply.
- Expected: a pre-commit check in a few minutes that still catches breaks in dependent crates.

## 7. Build the WASM module once per CI run

- Data: "Build WASM" runs separately in at least four jobs per push: 620 s and 837 s in TS Test Suite, 519 s and 664 s in Hub-Client E2E. The cache is keyed on all inputs, so any Rust change misses in every job.
- Change: one job builds it and uploads an artifact; the TS, E2E, local-editor and SPA jobs download it.
- Expected: about 10 min off each of those jobs; TS Test Suite drops from 20–27 min to about 10.

## 8. Archive the test build and shard the Rust suite in CI

- Data: tests total 4,643 CPU-seconds on Ubuntu and 6,563 on macOS, on one runner each.
- Change: `cargo nextest archive` once per OS, then run 3–4 `--partition` shards from the archive.
- Depends on item 2; without it one shard still carries the 17-minute test.
- Expected: Ubuntu test phase under 10 min, and macOS becomes cheap enough to run on PRs again.

## 9. Fix the stalling tree-sitter setup step

- Data: "Set up tree-sitter CLI (Linux)" normally takes 12 s, but took 516 s and 1,469 s in two of the last 11 runs. The step runs `apt-get update`, installs `gcc-multilib` and downloads a release binary with no timeout.
- Change: cache the binary (or use `cargo xtask ts-test`), drop or bound the apt step, and add a step timeout.
- Expected: removes a random 8–24 min from the Lint job.

## 10. Make test and build time visible, with a budget

- Data: `claude-notes/instructions/testing.md` says native smoke-all takes about 1 s; it takes 17–26 min. Nothing reports per-test or per-crate time, so regressions go unnoticed.
- Change: emit nextest JUnit and `cargo --timings` from CI, post the 20 slowest tests and crates in the job summary, and fail a PR that adds a test over a set limit without an allowlist entry.
- Also correct the stale timing claims in the testing docs.

## 11. Give `-p <crate>` builds the same features as `--workspace` builds

- Data: cargo unifies features over the packages being built. Compared with `cargo build --workspace` (from `--unit-graph`), `cargo build -p quarto-core` builds 54 of its 696 units with fewer features, and `-p pampa` 69 of 268. The differing units sit low in the graph (`proc-macro2`, `libc`, `serde_json`, `hashbrown`, `clap`, `pampa` itself), so nearly everything above them is compiled twice.
- Data: building the `-p quarto` test targets right after a full workspace test build recompiled 12 workspace crates and took 75 s.
- Why it matters: AGENTS.md tells every session to run `cargo nextest run -p <crate>` first and the workspace build or `verify` later. Each switch pays this, and `target/` keeps both sets. With RUSTFLAGS (item 1) it explains the 17 copies of `libquarto_core.rlib` in room-1.
- Change: a workspace-hack crate maintained by `cargo hakari`, so every workspace crate sees the unified feature set whichever packages are selected. The wasm crates are outside the workspace and build `pampa` without default features, so the hack must be limited to native platforms (hakari\'s `platforms` setting) and checked against the wasm builds.
- Measured, without the hack: after a full workspace test build, `cargo nextest run -p quarto-core --no-run` compiled 180 units in 117 s, `-p pampa` after it compiled 152 units in 45 s, and `target/` grew from 32 GB to 42 GB.
- Measured, with a hakari hack limited to the five native platforms (branch `chore/workspace-hack`, 67 files, an 807-line generated manifest): the same two commands compiled 4 units in 86 s and 1 unit in 21 s. Adopting it rebuilt 695 units once, because the hack also unifies features across platforms.
- What is left: three workspace crates still differ between the two builds, because other members switch their features on: `pampa` (`default`, `template-fs`, `terminal-support`), `quarto-core` (`clap`, from `quarto`) and `quarto-math` (`spec-gen`, from `xtask`). hakari does not unify workspace-internal features, so `quarto-core` itself is still compiled twice, and that is most of the remaining 86 s. Closing the gap means deciding that native builds of those crates always carry those features.
- Cheaper alternative: change the guidance to `cargo nextest run --workspace -E 'package(<crate>)'`, which keeps one feature set but builds every test binary.

## Suggested order

- First: Step 0, then 1, 9 and 4 (small, low risk).
- Next: 2, then 8 and 7 (the largest CI gains).
- Then: 3 and 6, each decided on measurements.
- Last: 5 and 10.
