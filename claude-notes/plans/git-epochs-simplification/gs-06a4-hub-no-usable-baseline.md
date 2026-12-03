---
title: 'GS-6a-4: Hub: a checkpoint that is not usable (decisions H and U)'
date: 2026-12-02
description: Makes the hub treat a checkpoint whose heads are missing from the document's history as no usable baseline, keeps a ReadOnly checkpoint that pairs the current heads with the disk hash usable, and pins both with a tamper test over the persisted sync state (adds Rig::restart_after).
status: done
depends-on: [gs-6a3]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-6a4"
files: ["crates/quarto-hub/tests/integration/git_epochs.rs", "crates/quarto-hub/src/sync_state.rs", "crates/quarto-hub/src/sync.rs"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-6a-3](gs-06a3-hub-arrival-case.md) · **Branch:** `gs/6a4-hub-no-usable-baseline`. **Split from GS-6a-1**
(decision AS): [GS-6a-1](gs-06a1-hub-decision-wiring.md) treats a file with no checkpoint as having no usable baseline;
this plan adds the second way a baseline is unusable and the test that plants it. The hub chain GS-6a-1 to GS-6b-2 shares
`git_epochs.rs` and its test file, so the plans run one after another.

## Goal

[The contract](../../designs/git-epoch-registry-contract.md#last-synced-baseline) (Checks before use) says that the hub
checks only that the checkpoint's heads exist in the document's history, under both policies, and never hashes the text
at the heads. A checkpoint that fails the check is no usable baseline, with the same rule as a missing one: row 5 when
the disk equals the blob, row 6 otherwise, and the decision never merges the disk into the document (decisions H, U,
and AK).

## Tests first

All in `crates/quarto-hub/tests/integration/git_epochs.rs`.

- **The test seam.** `Rig::restart` calls `ctx.shutdown()` and then starts the new hub in one call (`restart_with`,
  near lines 121 to 136), so a test has no moment between the stop and the start. Checked while writing this plan:
  `HubContext::shutdown` only stops the samod repo (`context.rs` near lines 712 to 714) and writes no sync state, the
  rig's data directory is the hub directory (`StorageManager::new_with_data_dir`), so the persisted state is
  `<data>/sync-state.json` (`sync_state.rs` near lines 48 and 75; `SyncState::save` writes it from sync passes,
  `sync.rs` near lines 661 and 1019, and from `switch`, `git_epochs.rs` near line 794), and `HubContext::new` reads it
  back (`context.rs` near line 449). `HubContext::sync_state_mutex` is `pub(crate)` and not reachable from an
  integration test, so the file is the only handle. Add `Rig::restart_after(&mut self, edit: impl FnOnce(&Path))` (`Rig` lives in `tests/integration/support.rs` since GS-5),
  which runs `edit(&self.data)` after `shutdown()` and before the new start, then parks and starts as `restart_with`
  does.
- **Decision U (tamper).** `Rig::build` ends with `sync_all` (near line 96), which persists `<data>/sync-state.json`
  with a checkpoint for every readable file, so the file exists by the time the test holds the rig. **Never edit the
  checkpoint before that first sync** (a state planted earlier is overwritten by `build`'s own `sync_all`); the test
  plants it only inside `restart_after`, which runs after the rig exists. `restart_after` plants checkpoint heads that are
  not in the document's history: in `<data>/sync-state.json` (`{"documents": {<doc id>: {"last_sync_heads": [..],
  "last_sync_content_hash": ".."}}}`, `sync_state.rs` near lines 17 to 36) replace the file's `last_sync_heads` with one
  valid 64-hex-digit string that no change has (for example `"ab"` repeated 32 times), and **leave the content hash
  unchanged**. That matters: the startup sync and every later sync then take the early exit at `sync.rs` lines 168
  to 171 (the invalid heads fall back to the current heads, so `heads_unchanged`, and the disk hash equals the
  checkpoint's, so `fs_unchanged`), and never reach the ordinary sync's own fallback fork (lines 194 to 200), which
  would merge the disk and hide what the decision does. (For the row 6 case the disk is dirty by the time of the
switch, so the test must not call `sync_all` between the restart and the switch: the periodic sync is off in the
rig, and the ordinary fallback would otherwise run first.) A `git switch` then decides the file as row 5 when the disk
  equals the blob and as row 6 otherwise, and the decision never merges the disk into the document (assert the
  document text and its heads are unchanged by the decision for the row 6 file). Match the document's key in the
  JSON by stripping the `automerge:` prefix from `Rig::doc_id`. Fails first because GS-6a-1 treats a present
  checkpoint as usable.
- **`ReadOnly`.** Under `ReadOnly`, a file whose document is ahead of the disk has a checkpoint that pairs the
  current heads with the disk hash (`sync.rs` near lines 282 to 291), so the text at the heads does not hash to the
  checkpoint. Assert that it is still a usable baseline (it is not row 5 or 6 because of the check). Passes before
  and after: a pinning test, named so.
- **Pinning test.** A valid checkpoint (heads in the history) stays usable, so a clean unedited file is not a candidate
  and an author edit is row 1.

## Checklist

- [x] Tests first, as above; see the tamper test fail.
- [x] The check. A checkpoint is usable when every head resolves in the document's history, with the lookup the sync
  already uses (`doc.get_change_by_hash`, `sync.rs` near line 155), under both policies; the hash is never compared with
  the text at the heads. It needs a `DocHandle` for **every candidate that has a checkpoint**: reuse GS-6a-2's
  `cur_handles` map (fetched before the `ss_mutex` guard) and evaluate
  `h.with_document(|d| heads.iter().all(|x| d.get_change_by_hash(x).is_some()))` on the heads from
  `ss.get_heads(doc_id)`. A candidate whose document cannot be fetched, whose checkpoint is missing, or whose checkpoint
  fails the check has no usable baseline: `blob_changed` true, `disk_eq_synced` false, `plain_commits` false, exactly
  as GS-6a-1 does for a missing checkpoint.
- [x] The hub's ordinary sync keeps its own fallback for an invalid checkpoint (`sync.rs` near lines 150 to 157 forks at
  the current heads, with the disk as the winner). That is existing behavior and an accepted gap in the contract,
  because skipping the merge would let the next write-back overwrite the user's disk edit; the decision never takes
  it. Do not change it, and write one line in "Notes from the run" saying so.
- [x] Gate: `cargo clippy -p quarto-hub --all-targets -- -D warnings` and `cargo nextest run -p quarto-hub`, plus the
  Windows cross-check from `.claude/rules/cross-platform.md` (the tamper test edits a JSON file; use `std::fs`, no
  platform API).

## Out of scope

The no-checkpoint rule (GS-6a-1), the backstop and the row 2 merge (GS-6a-2), arrival (GS-6a-3), the relabel rows
(GS-6b-1), line endings (GS-6b-2).

## Notes from the run

- The hub's ordinary sync keeps its own fallback for an invalid checkpoint (`sync.rs` forks at the current heads with
  the disk as the winner). That is existing behavior and an accepted gap in the contract; the decision never takes it.
- **Decided:** the plan's tamper test (a branch switch) cannot tell a missing baseline from a valid one, because a
  switch to a changed blob is row 5 or 6 with a valid checkpoint too. The tests use the discard scenario instead
  (`reset --hard` after a synced browser edit): row 2 (clean) and row 1 (author edit) with a valid checkpoint, row 5
  and row 6 once `restart_after` plants unknown heads. The tamper test fails before the check (row 2, not 5).
- **Decided:** the candidate documents' handles are fetched before the decision loop (not after it), so the check can
  read their history; the same map serves the row 2 merge.
- Gate: `cargo clippy -p quarto-hub --all-targets -- -D warnings` and `cargo nextest run -p quarto-hub` (577 passed).
  The Windows cross-check could not run: `aws-lc-sys` needs a C cross toolchain. The new code uses `std::fs` only.
- End to end: no user-visible CLI surface; the hub integration tests drive a real `HubContext` over a real git repo.

## Clears

[GS-6b-1](gs-06b1-hub-relabel-rows.md) can start.
