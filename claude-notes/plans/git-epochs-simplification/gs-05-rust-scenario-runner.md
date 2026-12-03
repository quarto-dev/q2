---
title: 'GS-5: The Rust scenario interpreter over the hub rig'
date: 2026-12-01
description: Plays the shared JSON scenario step lists through the hub's integration-test rig and checks document text, disk text, and the pointer (and ignores expect.rows until GS-6a-1 adds the row log), so each hub-side fix plan can add its scenario.
status: done
depends-on: [gs-1]
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-5"
files: ["crates/quarto-hub/tests/integration/git_epochs.rs", "crates/quarto-hub/tests/integration/support.rs"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-1](gs-01-fixtures.md) ·
**Branch:** `gs/5-rust-scenario-runner`.

## Goal

`Rig` in `crates/quarto-hub/tests/integration/git_epochs.rs` (struct at line 41) is the fixture struct for the hub's
git-epochs tests: a real in-process `HubContext` (watcher off) over a temp git repository. It already has `git`,
`write`, `read`, `settle`, `doc_id`, `text`, and `edit_doc`, and the V1b hub patch is written with them. The
interpreter maps the scenario step kinds onto those helpers.

## Tests first

A hub test, `every_hub_scenario_runs` in the new `scenario` module, that loads every scenario declaring `hub` in
`peers`, starting with `fixtures/scenarios/runner-smoke.json` (GS-1 added it, and [GS-4](gs-04-ts-scenario-runner.md)
uses it too). It fails first because the interpreter is a `todo!()` stub.

The test also counts scenarios it skips because they contain an **extension-only step** (`restart`, `kill`, and the
buffer steps GS-1's schema marks as extension-only; decision BT): the hub has no restart harness, no storage wrapper, and
no buffers, so the interpreter skips such a scenario as a whole, with a reason that names the step kind. A second test
asserts that the skipped count equals the number of scenario files whose steps include an extension-only kind (computed
from the files, not hard-coded), so a scenario cannot be skipped by accident and a new extension-only scenario shows up
in the count.

The test keeps a **named skip list** for scenarios that expect behavior later plans deliver. At GS-5 time it holds
`blob-changed-while-skipped.json` (it expects `pointer: flipped` and a row 5 that only GS-6a-1 and GS-6b-2 deliver;
[GS-6b-2](gs-06b2-hub-line-endings-absent-disk.md) removes the entry and runs it). Each entry names its enabling plan.

## Checklist

- [x] Test first, as above. Stub the interpreter's functions with `todo!()` so the crate's single `integration`
  binary keeps compiling, and see the test fail.
- [x] **Move `Rig` into `support.rs`.** `Rig` is a private struct in `git_epochs.rs` (line 41; fields `ctx`, `dir`,
  `data`, `policy`, `_project`, `_data`), with the free helpers `git` (line 26), `config` (line 50), `text_of` (line
  223), `find` (line 230), and `unreachable_doc_id` (line 239). Move the struct, its `impl` (`new`, `build`, `start`,
  `restart`, `restart_with`, `git`, `write`, `read`, `settle`, `doc_id`, `handle`, `text`, `edit_doc`, `sidecar`, `view`,
  `entry_for`, `index_changes_since`, `index_heads`, `blob_of`) and those five free helpers into
  `crates/quarto-hub/tests/integration/support.rs`, and make each of them `pub` (a `pub` item in a `pub mod` is exempt
  from `dead_code`, which `.claude/rules/cross-platform.md` explains; `pub(crate)` would warn on Windows for a helper
  only some callers use). `git_epochs.rs` imports them with `use super::support::{Rig, ..}`; the constants `A` and `B`,
  `two_files`, `make_other_branch`, and `BOTH` stay in `git_epochs.rs`. Do this as **its own commit** before the
  interpreter and note the move in the commit message, because GS-6a-1, GS-6a-2, GS-6a-3, GS-6a-4, GS-6b-1, GS-6b-2,
  GS-7, and GS-10 also edit that test file. Check the `../` paths and `include_str!` uses in the moved code
  (`.claude/rules/integration-tests.md`); the helpers use none today.
- [x] **`Rig::adopt`.** `Rig::build` creates its own `TempDir` and runs `git init`, so the interpreter needs a
  constructor for a repository that already exists: `pub async fn adopt(project: TempDir, policy: DiskWritePolicy) ->
  Rig`. It takes the `TempDir` (so `_project` keeps it alive), canonicalizes its path into `dir`, creates the `_data`
  `TempDir` and `data`, starts the hub with `Rig::start(.., GitTracking::Track)`, and runs `rig.ctx.sync_all().await`
  as `build` does (near line 96). Refactor `build` to run its git setup and then call `adopt`, so the two share the
  start-up path.
- [x] **Setup boundary.** Every scenario begins with `git init`, config, a write, and a commit, and the hub must start
  after the first commit (an unborn repository is off, and files get documents at startup). `Rig::build(files=[],
  commit=true)` would fail on an empty commit. The interpreter runs the steps up to and including the first commit
  with plain git in a fresh `TempDir`, then calls `Rig::adopt` with it. A
  `write` step is a filesystem write only and fires no event of its own (the old runners treated it as "synced at
  once"), so a scenario says `sync` wherever an expectation depends on the checkpoint.
- [x] A `scenario` module in `crates/quarto-hub/tests/integration/` (`pub mod scenario;` in `main.rs`,
  alphabetized): `git` to `Rig::git`, `write` and `remove` to the filesystem, `docEdit` to `Rig::edit_doc`,
  `expect.doc` to `Rig::text`, `expect.disk` to `Rig::read`, and `expect.pointer` to the index (`Rig::doc_id`, which
  reads `ctx.index().get_file`). `expect.pointer: "flipped"` means the file's pointer differs from its value before the
  step (the interpreter records `Rig::doc_id` before running each step); `"same"` means it is equal. `Rig::settle()` runs after each step.
- [x] The steps of decision R: `sync` (the wait past the 500 ms mtime skip, plus two full syncs, as the V1b patch
  does; `Rig::settle` only ticks the git controller and is not enough), and `peerRegister` and `peerRelabel` (apply a
  sidecar change as a foreign peer with `regdoc::apply_in`, as the V2 repro does; resolve `at`, `from`, and `to` with
  `git rev-parse <rev>:<path>`). A `peerRegister` with `doc: "current"` registers the hub's own document for the path
  at the generation the step names, or at `registry::next_generation(view, path)` when it names none; `doc: "new"`
  creates a foreign document (`repo.create`) and registers that.
- [x] `expect.doc` and `expect.disk` compare text after CRLF normalization, as the TypeScript interpreter does.
- [x] Steps tagged `peer: clone` are skipped as steps, because the hub rescans the disk every 5 s and has no buffers.
  A scenario with an **untagged** extension-only step (a kind GS-1's schema lists as extension-only: `restart`, `kill`,
  and the buffer kinds `bufferOpen`, `bufferType`, `bufferSave`, revert, overwrite, and close, plus `fsEvent`) is skipped
  **as a whole**, with the reason recorded, because the hub cannot play the step and a half-played scenario would pass
  for the wrong reason. The second test above asserts the count of such scenarios.
- [x] **`expect.rows` is ignored in this plan**, with a comment that names GS-6a-1. The hub has nothing to read the
  rows from until [GS-6a-1](gs-06a1-hub-decision-wiring.md) adds the test-only row log to `GitTestHooks` and the
  interpreter assertion that reads it; a step carrying `expect.rows` is otherwise played as written, and its
  `doc`, `disk`, and `pointer` expectations are still checked. [GS-8](gs-08-status-route.md) leaves that log in
  place (the decision ring has no record for rows 1 and `-`).
- [x] Gate: `cargo clippy -p quarto-hub --all-targets -- -D warnings`, `cargo nextest run -p quarto-hub -E
  'binary(integration) & (test(scenario::) | test(git_epochs::))'` (the form of `.claude/rules/integration-tests.md`: the
  new tests live in the `scenario` module, so a bare `git_epochs` filter would not select them), and the Windows
  cross-check.
  `Rig::dir` is `canonicalize()`d, which gives a `\\?\` verbatim path on Windows; any path that leaves the process
  keeps forward-slash keys.

## Out of scope

Individual defect scenarios: GS-6a-1, GS-6b-1, GS-6b-2, and GS-7 add theirs. The `expect.rows` assertion
(GS-6a-1).

## Notes from the run

- Decided: scenarios run under `DiskWritePolicy::WriteBack`; `sync` sleeps 700 ms, then runs `sync_all` twice; `fsEvent` is a
  no-op on the hub (no watcher; the next `sync` reads the disk); `peerRelabel` deletes the `from` key and puts the `to`
  key, with the generation kept unless another document already holds the target blob (then `next_generation`), as
  decision AD says; `Rig::adopt` shares a private `adopt_with` with `build` (which also takes the tracking mode).
- The pointer baseline is every `(path, doc id)` in the index before the step; `same` and `flipped` apply to all of them.
- At GS-5 time no hub scenario contains an extension-only step, so the skipped count is 0; the test computes it from the
  files and will count a future one.
- Windows cross-check (`--target x86_64-pc-windows-msvc`) could not run here: the `aws-lc-sys` build script's C
  compile fails for that target on this machine. The host clippy is clean; a Windows user can run
  `cargo clippy -p quarto-hub --all-targets -- -D warnings`.
- End to end: `cargo nextest run -p quarto-hub -E 'binary(integration) & (test(scenario::) | test(git_epochs::))'` ->
  33 passed; `runner-smoke.json` ran (doc and disk both `"one\ntwo\nthree\n"` after the second `sync`), inspected via the
  assertions in `scenario::every_hub_scenario_runs`.


## Clears

[GS-6a-1](gs-06a1-hub-decision-wiring.md) can start once GS-2, GS-19a, and GS-19b are also done.
