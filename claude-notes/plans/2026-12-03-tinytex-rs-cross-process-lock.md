---
title: 'A cross-process tlmgr lock in tinytex-rs, released and pulled into q2'
date: 2026-12-03
description: 'Add an advisory file lock behind the tinytex-rs install lock, release it as v0.2.1, and bump q2 to it, so concurrent q2 processes stop losing each other''s tlmgr installs.'
status: draft  # nothing below is done yet; Gordon asked for this plan on 2026-12-03
---

## Overview

The `tinytex-rs` crate (repository `posit-dev/tinytex-rs`, ours) serializes `tlmgr` installs, updates, format rebuilds, removals, and even the read-only `info` and `search` calls with one `std::sync::Mutex` per distribution root (`src/lock.rs`, decision D26). A `Mutex` lives in one process's memory. nextest runs every test in its own process, and a `q2 preview` plus a `q2 render` are two processes, so each believes it holds the only lock and the calls are not serialized at all.

`tlmgr` does not protect itself. On 2026-12-03 I measured this in a disposable copy of the TinyTeX 2026 tree (made with `cargo xtask tex-sandbox`, deleted afterward; the real tree under `~/Library/TinyTeX` was never written to):

- Eight concurrent `tlmgr install` processes, each for a different missing package (`dingbat`, `bbding`, `manfnt`, `wasysym`, `cmbright`, `nowidow`, `fancybox`, `boxedminipage`), with three loops of `tlmgr info` running beside them: all eight exited 0, but only one (`bbding`) was recorded as installed. The other seven were lost updates: their files were copied in, and `texlive.tlpdb` does not know about them.
- A second round with seven packages: all exited 0, one recorded.
- One install logged `open(.../tlpkg/texlive.tlpdb.tmp) failed, not copying: No such file or directory`. `tlmgr` writes the database through one fixed temporary name, so concurrent runs overwrite one another's work.
- Neither round left `texlive.tlpdb` unparseable. The corrupt file seen in CI (below) is probably the rarer and worse case of the same collision. That is not proven.

This closes the question in strand `bd-sgmdpjrw` ("whether tlmgr guards against concurrent writers is unverified (assumed not)"): it does not guard.

The failure that motivated this: run 47138974063 (commit `9251c6ac4`, macOS leg) failed 10 tests in `quarto` and `quarto-core`, all with `tlmgr` exit status 25 and

```
First directive needs to be 'name', not logue-ctan /fonts/urw/base35 at .../tinytex-sandbox.VbEnpu/tlpkg/TeXLive/TLPOBJ.pm line 106, <TMP> line 13474.
```

`catalogue-ctan` appears as `logue-ctan`: a record spliced by two writers. The sandbox was created at 15:56 and the first failing test ran at 16:38, so whether the file was bad at copy time or damaged by a test race is not known. The lock fixes the second cause only. The checklist below includes a check that separates the two.

This plan also touches real users: two renders at once, or a preview plus a render, hit the same race on any installation.

### What this plan does not fix

These failed in the same run and have other causes (tracked in `2026-12-01-tex-ci-run-46798416876-fixes.md`):

- Windows `tex_engines` tectonic tests: `cannot write format file texput.fmt ... Access is denied`. That is tectonic's own cache, not `tlmgr`.
- Windows `tex_matrix::index_builds_with_makeindex` and `margin_citations_build_under_each_cite_method`: "LaTeX compilation failed" with no log shown yet.
- Ubuntu `quarto-preview` `tex_pdf::the_pdf_route_returns_a_real_tex_pdf_built_in_place`: 422, "TeX engine failed", log not shown.
- The Windows skip-ledger failure: `gate=jupyter` is not on the allowlist.

## Rules for whoever executes this

- Never write to the real TeX trees. `~/Library/TinyTeX` is TeX Live 2026; `~/Library/TinyTeX-2025` is the backup. Run any `tlmgr` experiment only in a disposable copy (`cargo xtask tex-sandbox`, or `scripts/tex-sandbox.sh` in `tinytex-rs`). Delete the copy by its exact path, after confirming its `DISPOSABLE_TINYTEX` marker.
- Fix test-first (the repo rule): write the cross-process tests, watch them fail, then implement.
- Ask Gordon before every push, to `posit-dev/tinytex-rs` or to q2, and before creating or pushing a tag. After any q2 push, `git ls-remote origin feature/tex-output` must equal `git rev-parse HEAD`. Do not silence `git push`.
- The `tinytex-rs` clone is `external-sources/tinytex-rs` in the main checkout (`/Users/gordon/src/q2/external-sources/tinytex-rs`). It is a working checkout shared with other sessions: check `git branch --show-current` and `git status` before editing. It is on `ci/pin-mirror`; branch off `origin/main` instead.
- Stage explicit paths only.
- q2 side: work in `/Users/gordon/src/q2/.worktrees/workspace-2` on `feature/tex-output`. Dispatch one three-runner CI run per push, never more.
- rig 0.11.1 at `~/.local/bin/rig` is the only rig to use.
- Do not run the workspace `nextest` unprompted; run the tests for the crates you touch.
- Render each note you edit with `q2 render --strict <file>`, never the whole directory.
- `claude-notes/plans/CURRENT.md` points at the TeX CI fixes plan, which this plan serves. Leave the symlink alone unless Gordon says otherwise.

## Checklist

### Phase 1: tests first, in `tinytex-rs`

- [x] Branch off `origin/main` (commit `673b993`, tag `v0.2.0`), for example `feature/cross-process-lock`.
- [x] Add integration tests in `tests/integration/tlmgr_lock.rs` (or a sibling file) that run the lock across processes. The portable way: the test re-executes its own binary (`std::env::current_exe()`, selected by an environment variable) as a child that takes the lock through the public `Tlmgr` API with an `Exec` that logs `start` and `end` lines to a shared file around a short sleep. The parent starts N children and asserts that no two `start`/`end` intervals overlap.
- [x] A killed holder releases the lock: start a child that takes the lock and sleeps, kill it, then check that a second process acquires the lock within a short bound.
- [x] A waiter that is interrupted (`Exec::interrupted` turns true) returns `Interrupted` instead of waiting forever.
- [x] The recheck under the lock works across processes: two processes both ask to install the same package; the second finds it installed and runs no second `tlmgr install`.
- [x] A distribution whose root is read-only (the lock file cannot be created) still works, in-process only, and the test says so.
- [x] Run the new tests; confirm they fail for the right reason (overlapping intervals), then continue.

### Phase 2: the lock, in `tinytex-rs`

- [x] Implement the file lock behind `InstallGuard` (`src/lock.rs`); see Design. No API signature changes.
- [x] `cargo clippy --all-targets -- -D warnings` and `cargo nextest run` in the crate; also `cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings` (type-check only; q2's cross-platform rules apply here too).
- [x] The acceptance experiment (below): 8 of 8 recorded with the lock, where the old code recorded 1 of 8.
- [x] Update `docs/design.md` (the paragraph that says "a cross-process advisory file lock can replace it later", and decision D26) and the module comment in `src/lock.rs`. Add a `CHANGELOG.md` entry for 0.2.1: under Fixed, concurrent processes no longer lose each other's `tlmgr` installs.
- [x] Add a note to strand `bd-sgmdpjrw` with the measurements above; close it when v0.2.1 is in q2.

### Phase 3: try it in q2 CI before tagging

A published tag must not move, so test an untagged commit first.

- [x] Ask Gordon, then push the `tinytex-rs` branch to `posit-dev/tinytex-rs`. A git dependency can only name a commit reachable from a pushed ref.
- [x] In q2 `Cargo.toml` (line 105, `tinytex = { git = ..., tag = "v0.2.0" }`), temporarily use `rev = "<sha of the pushed commit>"` in place of `tag`. Refresh `Cargo.lock` (`cargo update -p tinytex`).
- [x] Run the tests that use the crate: `cargo nextest run -p quarto-core -p quarto-test -p xtask` filtered to the TeX tests, plus `cargo xtask lint` and `cargo clippy -p quarto-core -p quarto-test -p xtask --all-targets -- -D warnings`.
- [x] Ask Gordon, push, confirm `git ls-remote` equals `git rev-parse HEAD`, and dispatch one filtered three-runner run (the recipe is under Details).
- [x] Read the result: the macOS leg must show no `First directive needs to be 'name'` and no `tlmgr` exit 25. If the file was bad at copy time rather than damaged by a race, that error will remain; see the sandbox check below. The Windows leg must still build (a held handle at the tree root must not break a Windows install).

### Phase 4: release `tinytex-rs` v0.2.1

- [x] Follow the repository's release convention (v0.2.0 was cut after a changelog-only commit that split 0.1.0 from 0.2.0 in `CHANGELOG.md`; read `git log v0.1.0..v0.2.0` and `docs/` for anything else the tag needs). Set the CHANGELOG heading to `0.2.1`.
- [x] Ask Gordon, merge the branch to `main` (or open a PR if that is how this repository takes changes), and push.
- [x] Ask Gordon, then create and push the annotated tag `v0.2.1` on the merged commit. Check `git ls-remote --tags origin v0.2.1`.

### Phase 5: pull v0.2.1 into q2

- [x] In q2 `Cargo.toml`, set `tinytex = { git = "https://github.com/posit-dev/tinytex-rs", tag = "v0.2.1" }`. Refresh `Cargo.lock`; the resolved commit must equal the tag's commit.
- [x] Re-run the Phase 3 test, lint, and clippy commands.
- [x] Ask Gordon, push, confirm the remote tip, and dispatch one filtered three-runner run.
- [x] If the three legs are green apart from the failures listed under "What this plan does not fix", record the results (see Phase 6). (Done 2026-12-05: all three legs green by run 47534994563 and 47477558811.)

### Phase 6: record

- [x] Add a section to `2026-12-01-tex-ci-run-46798416876-fixes.md` for runs 46901919129, 46944549649, 46978845889, 46992675139, 47104865586, 47138974063, and the final run, and tick its remaining Verification items.
- [x] Record the results in the testing plan's Phase 8 and the run-order session log, both under `claude-notes/plans/2026-11-18-tex-output-epic/` (the run-order file is `2026-11-30-tinytex-plans-run-order.md`). Tick the robustness plan's Phase 8 only if ubuntu, macOS, and Windows are all green.
- [x] `q2 render --strict` each edited note, then commit.
- [x] Close `bd-sgmdpjrw` with `braid close`.

## Details

### Design

- Use `std::fs::File::lock` and `try_lock` (stable since Rust 1.89; the crate's `rust-version` is 1.94). No new dependency. `fd-lock`, named in the strand, is not needed. Check `std::fs::TryLockError` for the exact `WouldBlock` variant.
- Two layers, always taken in the same order: the existing in-process `Mutex` first, then the file lock. The `Mutex` also guards the in-memory flags (`update_done`, `too_old`, the `texlive.tlpdb` stamp), which already notice a change made by another process.
- `InstallGuard` holds both, so the existing call sites and the "recheck under the lock" logic in `install` stay as they are. Drop releases both.
- Wait by polling `try_lock` every few milliseconds and checking `Exec::interrupted()`, as the in-process wait does now. A cancelled render must stop waiting.
- Where the lock file lives: **at the distribution root** (for example `<root>/.tinytex-rs.lock`), not under `tlpkg/`. `tlmgr update --self` replaces files under `tlpkg/`, and on Windows an open handle inside a directory blocks renaming it (see `.claude/rules/cross-platform.md`, "File handles and directory rename/delete"). The root is never renamed. Verify on the Windows leg. This replaces my earlier idea of `tlpkg/`.
- Use the registry key the crate already computes (`key_of`): the canonical root, or the canonical `bin_dir` when the root is unknown. A system install with no known root has no obvious place for a lock file; fall back to in-process only, and say so in a `tracing` or `log` message if the crate has one.
- If the lock file cannot be created or opened (a read-only tree), fall back to in-process locking only. A tree that is read-only cannot be written by `tlmgr install` either, so the fallback does not hide the bug.
- Rust opens files with close-on-exec, so a child `tlmgr` does not inherit the lock handle. Check this holds for the file you open.
- The lock is advisory. A person running `tlmgr` by hand ignores it.
- Not in scope: locking compiles (D26 deliberately does not), or shared locks for readers. Both are later options.
- The lock file is harmless inside a copied sandbox: a lock belongs to an open handle, not to the file's contents. Confirm that `xtask tex-sandbox` and its `COMPLETE`/`DISPOSABLE_TINYTEX` checks still pass with the extra file at the root.

### Acceptance experiment

This repeats the measurement above, but through the crate's own command-line front end, which uses the lock:

1. Make a disposable copy: `cargo xtask tex-sandbox` in q2 (prints `TINYTEX_DIR=<copy>`), or `scripts/tex-sandbox.sh` in `tinytex-rs`.
2. List packages that are not installed in the copy: `<copy>/bin/universal-darwin/tlmgr info --only-installed --data installed <name>` prints `tlmgr: package <name> not locally!` for a missing one. On 2026-12-03 the missing ones were `dingbat`, `bbding`, `manfnt`, `wasysym`, `cmbright`, `nowidow`, `fancybox`, and `boxedminipage`.
3. Start one `tinytex tlmgr install <name>` per package at the same instant (background jobs and `wait`), plus a few `info` loops. `tinytex` is the binary of the crate's `cli` feature; set `TINYTEX_DIR` to the copy.
4. Check every package: `tlmgr info --only-installed --data installed <name>` must print `1` for all eight, and the database must parse (every record starts with `name <package>` after a blank line).
5. Before the lock, the same experiment recorded 1 of 8. Delete the copy by its exact path, after checking its `DISPOSABLE_TINYTEX` marker.

### Separating "bad at copy time" from "damaged by a race"

If the macOS error persists after the lock, the sandbox's `texlive.tlpdb` was probably bad when it was copied. A cheap diagnostic in `.github/workflows/test-suite.yml`: right after `cargo xtask tex-sandbox`, check that the source and the copy have the same `tlpkg/texlive.tlpdb` checksum, and that every record starts with `name`. Add it only if the error persists.

### The CI recipe

The filtered three-runner run:

```
gh workflow run test-suite.yml --ref feature/tex-output \
  -f 'runners=["ubuntu-latest","macos-latest","windows-latest"]' \
  -f 'filter=package(quarto-test) | test(/(^|::)tex_|tex_compile|latex|unledgered|skip_ledger|jupyter_pdf|knitr_pdf/)'
```

- The newest run appears a few seconds after dispatch; match it by `headSha` in `gh run list --workflow test-suite.yml --branch feature/tex-output`.
- A Windows leg takes 50 to 95 minutes, macOS about 75, ubuntu about 20.
- Job logs: `gh api repos/quarto-dev/q2/actions/jobs/<id>/logs | tr -d '\r' | sed 's/\x1b\[[0-9;]*m//g'`. The per-job endpoint answers 404 intermittently, and for a short while after a job ends. The run-level archive is reliable: `gh api repos/quarto-dev/q2/actions/runs/<run>/logs > logs.zip`, then unzip.
- On macOS, `biber --version` fails (`dyld: Symbol not found: _dup3`, plk/biber#581). The setup step warns, and the biblatex tests ledger a `biber-broken-macos` skip, which `.github/skip-ledger-allowlist.txt` permits. That is expected, not a failure. Remove it when plk/biber#581 is fixed.
- On Windows, TeX Live now ships biber 2.24 (r81398). The setup step's pinned-beta swap only runs if `biber --version` fails, so it should do nothing; check the log for `replaced TeX Live's broken biber`.

### State when this plan was written

- q2 `feature/tex-output` is pushed at `9251c6ac4`; `git ls-remote` matched local `HEAD`.
- `tinytex-rs`: `origin/main` is `673b993`, which is tag `v0.2.0`; nothing has landed since.
- q2 pins it at `Cargo.toml:105` by `tag = "v0.2.0"`; `Cargo.lock` resolves that to `673b993acd74bf7afb56f25b3ed290cf0ecd0575`.
- The last CI run (47138974063, on `9251c6ac4`) was red on all three legs; its causes are listed above and in the overview.

## Results (2026-12-04)

Phases 1 to 4 are done, and Phase 5 is done except its last item. Phase 6 is recorded except the run on the tag.

- **What landed.** `tinytex-rs` PR 9, rebase-merged to `main` (tip `13aefc0`; the commits were `f248511` tests, `eed3f3d` lock, `13aefc0` docs and changelog, a rebase of `7489a52`, `8e28a15`, `28399a7`; the tree equals the tested `28399a7`). Tag `v0.2.1` (annotated) on `13aefc0`. q2 pins `tag = "v0.2.1"` (`839450026`, pushed), with only the `tinytex` line of `Cargo.lock` changed (`cargo update -p tinytex` also reshuffled two unrelated `syn` entries, so the lock was edited by hand and checked with `cargo metadata --locked`).
- **The acceptance experiment, corrected.** The old code recorded 3 of 8, not 1 of 8, in the disposable copy, and two installs exited 1; with the lock, 8 of 8 recorded and `texlive.tlpdb` parsed (348 records). The 1 of 8 in the overview was the 2026-12-03 measurement.
- **Phase 3 read.** Run 47201891987 (`41032c762`, rev `28399a7`): macOS 787 of 787, no `First directive needs to be 'name'`, no `tlmgr` exit 25. Ubuntu passed. Windows built with the lock file at the tree root, and failed one unrelated test (see the fixes plan).
- **Windows runtime.** `tinytex-rs` CI `windows-latest` ran all 440 tests, including the five cross-process tests, green. The q2 filter does not include them, so q2 CI never exercised the lock on Windows.
- **Not done in this plan.** The three-runner run on the tag pin (47246776962) is unread, so Phase 5's last item and Phase 6's first item stay open for whoever reads it. Robustness Phase 8 is not ticked: Windows is red because of `ecrm1000`, a different failure. The `tex_matrix` Windows failures, the `biber` skip, and the other out-of-scope items are unchanged.

