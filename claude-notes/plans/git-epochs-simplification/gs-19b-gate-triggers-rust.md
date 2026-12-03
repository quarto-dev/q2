---
title: 'GS-19b: Gate triggers in the Rust probe and controller (decision S)'
date: 2026-12-01
description: 'Adds the second spike''s gate changes to the Rust probe and controller: the git index stat as a trigger, SQUASH_MSG as a marker, a skip-worktree query, and Controller::request_decision, gated by the hub and preview suites whose timing the triggers change.'
status: done
depends-on: []
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-19b"
files: ["crates/quarto-git-epochs/src/probe.rs", "crates/quarto-hub/tests/integration/git_epochs.rs", "crates/quarto-preview/tests/integration/git_status.rs", "crates/quarto-git-epochs/tests/integration/probe_real_repo.rs"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** nothing ·
**Branch:** `gs/19b-gate-triggers-rust`. **Split from the earlier GS-19** (decision AH): participation is
[GS-19a](gs-19a-participation-rust.md). **GS-19a and GS-19b run in parallel and both edit
`crates/quarto-git-epochs/src/probe.rs` and `controller.rs`** (this plan: `CheapState`, `STATE_MARKERS`, `resolved()`,
`observe`, `seen_sig`, and the new `request_decision`; GS-19a: `ls_tree`, `filter_attributes`, `TreeListing`, and the
`Decision` literal in `tick`). Whichever lands second rebases over the other.

## Goal

[The contract](../../designs/git-epoch-registry-contract.md#discards-that-leave-no-reflog-entry) adds three triggers to the
probe and the controller, and the backstop needs a fourth thing: a way to ask the controller for a decision.
GS-6a-1, GS-6a-2, and GS-6b-2 wait for this plan. [GS-20b](gs-20b-gate-triggers-ts.md) is the TypeScript twin.

## Tests first

All in `crates/quarto-git-epochs/tests/integration/` (extend `probe_real_repo.rs` and `controller.rs`):

- Probe: in a temp repo, `git restore a.qmd`, `git checkout -- a.qmd`, `git stash pop`, and
  `git sparse-checkout set` each change the size or mtime that `cheap_state` reports for the index, while `git fetch`
  and `git stash drop` do not. Fails first because `CheapState` has no index field. In a linked worktree the stat is the
  worktree's own index (`rev-parse --git-path index`). The index tests separate their git commands by more than one
  filesystem timestamp tick (coarse mtimes) by sleeping 1.1 s between commands; no new dependency (`filetime` is not a
  dev-dependency of this crate, whose dev-dependencies are `tempfile` only, and `File::set_modified` is the standard
  library's alternative if a test needs to backdate).
- Hub and preview, the decisions the index trigger adds (they are untested today, and the gate's timing now depends on
  them): a `git add` of an unrelated new file, and a `git status` after the mtime of a tracked file was changed (so git
  refreshes and rewrites the index; set it with `File::set_modified`, and sleep 1.1 s before the command), each change
  the index stat, so the gate goes `pending` and decides after the quiet window. In `crates/quarto-hub/tests/integration/git_epochs.rs`
  assert that after `Rig::settle` the decision is quiet: no decision record, the pointer of every file and the
  document text unchanged, and the ordinary sync still runs afterward (a doc edit reaches the disk). In
  `crates/quarto-preview/tests/integration/git_status.rs` assert the same through the route: `pending` is true after the
  command and false after the quiet window, and `decisions` gains no entry. These pass once the trigger exists and fail
  before only if a quiet decision wrongly records; they pin that the new trigger does not make the hub or the preview
  record or flip anything.
- Controller, with the existing `FakeProbe` (`controller.rs`, near line 26): with no reflog change and no marker, a
  changed index stat closes the gate, and the decision follows after the quiet window.
- Probe: `git merge --squash other` leaves `SQUASH_MSG`, which `cheap_state` reports as a held state marker until the
  closing commit. **`MERGE_MSG` alone (after `cherry-pick -n`) does not hold the gate.** That second assertion is a
  pinning test: it passes before and after, because `MERGE_MSG` was never in `STATE_MARKERS`; it guards against
  someone adding it, and is labeled so in the test name.
- Probe: `skip_worktree(paths)` reports the file for one marked by hand (`git update-index --skip-worktree`) and for
  every file `git sparse-checkout set --no-cone dir/` removes. Fails first because the method is a `todo!()` stub.
- Controller: `Controller::request_decision(now_ms)` closes the gate and yields a decision after the quiet window, as
  for any other trigger. Fails first because the method is a `todo!()` stub.

## Checklist

- [x] Tests first, as above; see them fail.
- [x] `crates/quarto-git-epochs/src/probe.rs`: `CheapState` (near line 49) gains `pub index: Option<ReflogStat>` (the
  same size and mtime pair; the type's name is historical, and a doc comment says so). Resolve the index path in
  `resolved()` (near line 273) with the markers: add `index` **before** `logs/HEAD` in the `names` list, because
  `reflog_path: paths[names.len() - 1]` reads the last entry, and fix that index arithmetic. `cheap_state` (near line
  438) stats it with the same helper as the reflog. `STATE_MARKERS` (`[&str; 7]`, near line 129) becomes
  `[&str; 8]` with `SQUASH_MSG` added.
- [x] `probe.rs`: `pub fn skip_worktree(&self, paths: &[String]) -> Result<BTreeSet<String>, ProbeError>`, an
  inherent method of `SubprocessProbe` (not on `ControllerProbe`: the hub never calls it, see GS-6b-2). One
  `git ls-files -v -- <paths>` call (plumbing, `GIT_OPTIONAL_LOCKS=0` like every probe call), returning the paths whose
  status letter is `S`.
- [x] `controller.rs`: the controller compares the index stat as it compares the reflog signature. `seen_sig:
  Option<ReflogStat>` (near line 91) becomes a private `Sig { reflog: Option<ReflogStat>, index:
  Option<ReflogStat> }` that derives `PartialEq`, and `observe` (near line 157) returns it. Every site that assigns
  `seen_sig` changes: `observe` near line 190, `baseline` near line 236, and `tick` near line 350. The `CheapState`
  literal in the controller tests' `FakeProbe::cheap_state` (`tests/integration/controller.rs` near line 74) needs
  `..Default::default()` for the new field (`CheapState` derives `Default`) beside `markers` and `reflog`; to drive the
  index test, `Inner` (near line 20) gains `index: Option<ReflogStat>`, `None` in `FakeProbe::new`, which `cheap_state`
  returns. `probe.rs` near line 466 builds the real one.
- [x] `controller.rs`: `pub fn request_decision(&mut self, now_ms: u64)`. The controller enters the pending state today
  only from markers, the reflog signature, or a HEAD change (near lines 166 to 187 and 289 to 300). The new method
  does nothing when the controller is off or not initialized, and otherwise calls `self.enter_pending(now_ms)`
  (near line 142), which sets `pending`, `pending_since`, and `quiet_since`. It takes `now_ms` because every
  controller entry point takes the explicit clock. GS-6a-2's backstop calls it through a hub wrapper.
- [x] Gate: `cargo clippy -p quarto-git-epochs -p quarto-hub -p quarto-preview --all-targets -- -D warnings` and
  `cargo nextest run -p quarto-git-epochs -p quarto-hub -p quarto-preview`, plus the Windows cross-check. The hub
  and preview suites are in the gate because the index trigger and the `SQUASH_MSG` marker change gate timing for
  them (for example `crates/quarto-preview/tests/integration/git_status.rs`, near lines 150 to 215, polls for
  `pending` and `paused`). The sparse-checkout and `git restore` cases need only `git`; the second spike ran them on
  Linux, macOS, and Windows with identical results, so GS-28 only re-runs them.

## Out of scope

Participation attributes (GS-19a), the TypeScript probe (GS-20b), and any hub use of `skip_worktree` (none exists; see
GS-6b-2).

## Notes from the run

- The `todo!()` stubs the plan mentions did not exist in the tree; the tests were written against temporary stubs and
  failed for the expected reasons (8 failures), then the implementation made all pass.
- `Sig` is built by `Sig::of(&CheapState)` and wrapped in `Option` so `seen_sig` keeps its initial `None`.
- `skip_worktree` uses `ls-files -v -z` and reads records whose status letter is `S`.
- Hub and preview tests added: `an_index_rewrite_that_changes_no_file_decides_quietly` and
  `an_index_rewrite_goes_pending_then_decides_without_a_decision_entry`.
- **Timing change in an existing hub test:** `reset_hard_retires_the_edited_doc_and_flips_to_a_fresh_one` runs
  `git stash pop`, which now rewrites the index and holds sync until the gate decides. The test now calls
  `rig.settle()` before its post-pop `sync_all`. This is the expected effect of the index trigger.
- Gate: clippy for `quarto-git-epochs`, `quarto-hub`, `quarto-preview` (host) and `quarto-git-epochs` (Windows target)
  clean; `cargo nextest run` on the three crates: 1050 passed, 1 skipped. No snapshots.
- End to end: no user-visible CLI surface; the real-repo probe tests and the hub and preview integration suites drive
  real git. Output inspected via the test results.

## Clears

[GS-6a-1](gs-06a1-hub-decision-wiring.md), [GS-6a-2](gs-06a2-hub-backstop-and-merge.md), and
[GS-6b-2](gs-06b2-hub-line-endings-absent-disk.md) wait for this plan. GS-25a waits for it with GS-11, GS-19a, and GS-24.
