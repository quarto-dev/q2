---
title: 'GS-22: Rust cleanup: remove classify, retire, held, step 2a and 2b, the sidecar retired map, and the unused startup module'
date: 2026-12-01
description: Deletes everything in the Rust crate and the hub that the per-file decision replaced, once the hub no longer reaches it (classify, retire, held, arrive, the Rust startup module and its test), and updates the Rust tests.
status: done
depends-on: [gs-6b2, gs-7, gs-8, gs-10]
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-22"
files: ["crates/quarto-hub/src/sync.rs", "ts-packages/quarto-git-epochs/fixtures/vocabulary.json", "crates/quarto-git-epochs/tests/integration/scenarios.rs"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-6b-2](gs-06b2-hub-line-endings-absent-disk.md), [GS-7](gs-07-hub-reevaluation.md) (which migrates the
re-evaluation path off the old `arrive`, so nothing reaches it), [GS-8](gs-08-status-route.md),
[GS-10](gs-10-hub-discard-message.md) · **Branch:** `gs/22-rust-cleanup`.

## Goal

Nothing in the hub calls the old code any more. Remove it and its readers, per the epic's
[removal inventory](../2026-11-30-git-epochs-simplification.md#removal-inventory). The sidecar stays at `version: 1`,
because nothing has been pushed. The fixtures and goldens stay until [GS-24](gs-24-fixtures-cleanup.md), because the
TypeScript side still reads them.

## Checklist

- [x] Re-grep each removed name before deleting it (`retired`, `plan_retire`, `classify`, `re_baseline`,
  `retire_create_flip`, `stay_live`, `retired_by_other`, `held`, `disk_differs_from_synced`, `discarded`, `step`,
  `startup_decision`) and list any reader not in the inventory in "Notes from the run". `classify` also names an
  unrelated `quarto_project_files::discovery::classify` (near `git_epochs.rs` lines 174 and 648): leave it alone.
- [x] `quarto-git-epochs`: delete `classify.rs` and remove `pub mod classify;` from `src/lib.rs` (and update the
  module list in the crate's doc comment there, which names `classify`, `arrival`, `startup`, and the others); remove
  `plan_retire`, the retired checks in `canonical`, `plan_repair`, and re-evaluation, and the `retired` view in
  `registry.rs` and `registry/doc.rs` (readers still ignore a `retired` map in an old sidecar); `arrive` itself goes in
  the deletion item below; remove the controller's held set (`GateState.held`,
  `Decision.held`, and `Controller.held`, near `controller.rs` lines 53, 62, and 95, and every use of the field, near
  lines 116, 149, 200, 209, 221, and 341) and `disk_differs_from_synced`
  from `ControllerOptions` (line 21); remove `plan_repair` (the repair is `plan_repair_attached` now) and the `plan_move_forward` wrapper that GS-2
  kept over `plan_relabel` (re-grep its callers first; the hub calls `plan_relabel` since GS-6b-1).
  **Delete `src/startup.rs` and `pub mod startup;`** (decision BA): the hub runs no startup decision and nothing outside
  the crate calls `startup_decision`; the extension's `startupInputs` is TypeScript only. **Leave `reset`, `retired`,
  and `held` in `vocabulary.rs`**: the vocabulary test asserts exact equality with `vocabulary.json`, which the
  TypeScript side still reads until GS-24 removes the names from both languages and the JSON in one commit.
- [x] `quarto-hub`: remove the `ReBaseline`, `StayLive`, and retire branches of `arrive_one`, the `retired_by_other`
  computation, and the retired checks in `reevaluate`; remove `Decision.held` readers (GS-6a-1 already dropped
  `SwitchInput.held`, so `rg 'held'` in `git_epochs.rs` should find only comments afterward). The sidecar `retired`
  map is created in production by `quarto-git-epochs/src/registry/doc.rs` near line 18 (the `Retire` op's `expect` is
  near line 82), not in `index.rs`: its only `index.rs` creation is a test helper near line 1210 (the module starts
  near line 589) with the test near lines 1304 to 1321, so change `doc.rs` for the production map and `index.rs` for the
  test helper and its test; `crates/quarto-hub/src/sync.rs` drops `retired: vec![]` (near lines 1489 and 1495).
- [x] `Peer` is defined in `classify.rs` (near lines 13 to 17, with `ChangedFile`, `Verdict`, and `ClassifyInput`) and is
  used by `arrival.rs` (line 4), `decide.rs` and `arrival_case` (GS-2: both inputs carry `peer: Peer`), the integration
  test `tests/integration/arrival.rs` (near line 5), and the hub's `git_epochs.rs` (the import near line 27). Deleting
  `classify.rs` must not take it along: **move `Peer` into `arrival.rs`** (it stays an input of `decide` and
  `arrival_case`) and update the imports; delete `ChangedFile`, `Verdict`, and `ClassifyInput`. Write the move in "Notes
  from the run".
- [x] Rust tests: update `crates/quarto-git-epochs/tests/integration/{classify,scenarios,arrival,registry,golden,controller,startup,main}.rs`:
  delete `classify.rs` and `startup.rs` (the `startup_decision` tests go with the function) and their `pub mod` lines
  in `main.rs` (`classify` near line 4); `scenarios.rs` runs through `decide` only (GS-2's `decide_replay.rs` already
  does; remove the old classifier loop); `controller.rs` drops its held tests near lines 166 and 233 to 263 and every use
  of `disk_differs_from_synced`; and the hub's `git_epochs.rs` tests that asserted retire (near lines 743 to 773 and
  902 to 961; GS-6a-1 may already have rewritten some of them). In `golden.rs`, **stop asserting `retired` for every
  golden except the tolerance golden**: drop the `read_retired` call and the `retired` expectation for the goldens that
  lose their map, and keep the one sidecar golden whose `retired` map readers must ignore (GS-24 regenerates the
  goldens and strips `retired` from the manifest).
- [x] `arrive`, `ArrivalStep`, and the three actions (`re-baseline`, `retire-create-flip`, `stay-live`) are deleted here.
  Both hub callers have moved to `arrival_case` by now: the decision path in GS-6a-3, and the re-evaluation path
  (`reevaluate` and `switch(force)`) in GS-7; re-grep to confirm that nothing still calls `arrive`, and stop and ask if
  something does. There must be exactly one arrival function when this plan ends, and `Verdict` has no user.
- [x] The Rust fixture tests skip the rows whose op or action the crate no longer has (the retire, 2a, 2b, and
  `classify` rows), through one skip list with a comment naming GS-24, which deletes the rows and the list. The
  TypeScript side may land first or second; neither order may leave a suite red.
- [x] Gate: `cargo clippy -p quarto-git-epochs -p quarto-hub --all-targets -- -D warnings`,
  `cargo nextest run -p quarto-git-epochs -p quarto-hub`, and the Windows cross-check.

## Out of scope

The shared fixture data (GS-24), the TypeScript side (GS-23a and GS-23b).

## Notes from the run

Run by lane A (workspace-5), 2026-12-03.

**Re-grep result.** Every removed name had readers only inside the inventory. Outside it: the hub's `Done.step` is the
disk guard's row-6 label, not an arrival step, so it stays. By the time this plan ran, the hub source had no reader of
`retired`, `held`, `classify`, or `arrive` (GS-6 and GS-7 had moved them); the remaining hub edits were the `Peer`
import, the dead `ArrivalAction` arm, two `retired: vec![]` test literals in `sync.rs`, and the `index.rs` test helper.
`quarto_project_files::discovery::classify` was left alone.

**`Peer` move.** `Peer` now lives in `quarto-git-epochs/src/arrival.rs`; `decide.rs`, the integration tests, and the hub's
`git_epochs.rs` import it from there. `ChangedFile`, `Verdict`, and `ClassifyInput` are deleted with `classify.rs`.

**One arrival function.** `arrive`, `ArrivalInput`, `ArrivalOutput`, `ArrivalStep`, and the actions `re-baseline`,
`retire-create-flip`, and `stay-live` are gone; `arrival_case` is the only one. `DetachAndAsk` stays in `ArrivalAction`
(not in the plan's list of three); the hub's match still names it as unreachable.

**Registry.** `RegistryView.retired`, `RegistryOp::Retire`, `plan_retire`, `plan_repair`, `plan_move_forward`,
`doc::read_retired`, `doc::retire`, and `doc::move_forward` are removed. `create_sidecar` writes no `retired` map and
`apply_in` no longer expects one, so a hub reading a sidecar without it no longer panics. The sidecar stays at
`version: 1`. Test helpers: `doc::relabel` replaces `doc::move_forward`; `doc::repair` now calls `plan_repair_attached`
(same result on an empty registry, which is the only case its golden test uses).

**Controller.** `ControllerOptions.disk_differs_from_synced`, `GateState.held`, `Decision.held`, and `Controller.held`
are removed.

**Skips (GS-24 deletes them).** `registry.rs` `shared_fixture_rows` skips the `retire` op, the `repair` op (the old
`plan_repair` skipped a doc registered on any blob; `registry-attach.json` covers `plan_repair_attached`), and every row
whose start state has a `retired` entry. All of that is one function, `retired_era_row`. The `arrival.json`,
`classify.json`, `startup.json`, and `startup-decide.json` rows have no Rust reader any more (their tests are deleted),
so they need no skip list. `vocabulary.rs` still lists `reset`, `retired`, and `held` for the vocabulary test.

**Golden tolerance.** `golden.rs` no longer asserts `retired` for the sidecar goldens. `a_retired_map_in_an_older_sidecar_is_ignored`
keeps `from-rust-registry-ops.bin` (its map is non-empty) and asserts the entries read as the manifest says. The
committed `.bin` must not be regenerated before GS-24.

**Tests.** Deleted: `classify.rs`, `startup.rs`, the `arrival.rs` fixture loop and its retire tests, the scenario classifier
loop (`scenarios.rs` keeps the jj detection test; `decide_replay.rs` already replays the scenarios), the controller held test,
and in the hub the retire half of the "better canonical doc" test. `arrival.rs` keeps the two CRLF tests, now on
`arrival_case`. The hub's negative `retired` assertions are dropped. The `index.rs` test that raced a `retired` put against a
delete now races an `entries` put against a delete (NUL keys and ints still round-trip).

**Gates.** `cargo clippy -p quarto-git-epochs -p quarto-hub --all-targets -- -D warnings`: clean.
`cargo nextest run -p quarto-git-epochs -p quarto-hub`: 692 passed, 0 skipped (git-epochs 90 of them). `cargo xtask lint`:
clean. Windows cross-check: clean for `quarto-git-epochs`; `quarto-hub` cannot cross-check from macOS (`aws-lc-sys` builds C
for the target), so a Windows user can run `cargo clippy -p quarto-hub --all-targets -- -D warnings` natively.

**End to end.** No user-visible behavior changed (deletion of code no hub path reaches). The hub integration suite drives
the real hub against real git repositories (`quarto-hub::integration git_epochs::*` and `scenario::every_hub_scenario_runs`,
all passing); the output was read from the nextest log. No binary run was made.

**Snapshots.** None added, modified, or removed.

## Clears

GS-24 waits for this plan and GS-23b. [GS-23a](gs-23a-extension-cleanup.md) also waits for this plan: it stops the TypeScript side from
creating a sidecar `retired` map, and the hub must first stop panicking on a sidecar that has none (the `expect` in
`registry/doc.rs`).
