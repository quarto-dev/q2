---
title: 'GS-6a-2: Hub: the row 2 merge inside the decision, the replaced early return, and the disk-event backstop (F-1)'
date: 2026-12-01
description: Makes the hub merge each row 2 discard inside the decision through an ungated sync, runs a decision for every candidate even when the reflog is empty, and adds the disk-event backstop (a default-bodied SyncGate method, a per-file latch, and a hub request_decision wrapper), so git restore reaches row 2 without looping; also logs the missing-reflog line at startup.
status: done
depends-on: [gs-6a1, gs-19b]
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-6a2"
files: ["crates/quarto-hub/tests/integration/git_epochs.rs", "crates/quarto-hub/src/sync.rs"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-6a-1](gs-06a1-hub-decision-wiring.md), [GS-19b](gs-19b-gate-triggers-rust.md) (the index stat and
`Controller::request_decision`) · **Branch:** `gs/6a2-hub-backstop-and-merge`.

## Goal

Two things that [GS-6a-1](gs-06a1-hub-decision-wiring.md) leaves open. First, `git restore` and `git checkout -- file`
must reach row 2 (F-1). Second, the owner's row 2 deletion must be in the document before the notice goes out (decision
AF). A backstop built on state alone would loop: after the decision opens the gate, the next sync finds the same state
(blob unchanged, disk equals the blob, disk differs from the checkpoint), requests another decision, and skips the
merge, so the deletion never merges and a `discarded` record is written every cycle. Two things cure it. The decision
merges the row 2 file itself ([the contract](../../designs/git-epoch-registry-contract.md#discards-that-leave-no-reflog-entry)),
and a per-file latch lets the ordinary merge proceed when a decision has already run for the same checkpoint without
advancing it (the paths in `switch` that drop a file without merging it). The latch **stays** under the attachment
design (decision AU fixes the blob of a dropped file, not the repeat of a backstop request).

## Tests first

All in `crates/quarto-hub/tests/integration/git_epochs.rs`; each fails first for the reason given.

**Real-time sleeps before an ordinary sync.** `skip_file` (`git_epochs.rs` near lines 1134 to 1147) skips a file when
the gate closed within the last 2 s and the file's mtime is under 500 ms old, so a `sync_all` right after a decision
silently skips a file that git or the test just wrote, and the assertion then passes or fails for the wrong reason. Every
test below that runs an ordinary sync (`Rig`'s `ctx.sync_all()`) after a decision or a write sleeps about 1.5 s of real
time first (`tokio::time::sleep(Duration::from_millis(1_500))`, as the V1b patch does). The fake clock of `git_tick_at`
does not advance `skip_file`'s real-time reads.

**New test seams (all in `GitTestHooks`, test-only, additive).** `decisions_requested: AtomicUsize`, incremented in
`GitEpochs::request_decision` (the observable for "exactly one decision was requested"; the controller's own triggers
do not count); `fail_cat_blobs: AtomicBool` (the `cat_blobs` call in `switch` returns an error, which takes the
`cands.clear()` path, near lines 694 to 698); `missing_blob: Mutex<Option<Box<dyn Fn(&str) -> bool + Send>>>` (for a
path it returns true for, `switch` leaves `blob_found` false, the path near lines 869 to 871); and `no_sidecar:
AtomicBool` (`switch` behaves as if `self.sidecar()` were `None`, the path near lines 586 to 590, which no test can
reach otherwise because the rig creates the sidecar at startup). `fail_read` and `fail_attach` already exist.

- **F-1 (decision S).** Port `git-epochs-simplification-repros/hub-f1-restore.patch` (deleted at the closeout; in git history) by hand (the patch appends at the
  end of the file and will not apply after GS-6a-1 appended its tests; do not run `git apply`) and rename the test to
  describe behavior. It runs `git stash` (the control), `git restore a.qmd`, and `git checkout -- a.qmd` on a synced
  dirty file and asserts that a decision was recorded (it sleeps 1.5 s before each `sync_all`, as above). The restore cases fail today ("no decision ran"). Extend it to
  assert the row 2 outcome: the same document, exactly one `discarded` record, and the deletion in the document text
  after one sync.
- **The backstop alone.** Overwrite `a.qmd` with the blob's text using `std::fs::write` and no git command, so the
  index is untouched, sleep 1.5 s (the write is fresh), then sync. The backstop requests a decision, the decision is row 2, the deletion merges once,
  and a second sync adds no further decision record. (The rig builds a concrete `SubprocessProbe`, so "disable the
  index trigger in the rig" is not available; this test needs no seam.) Fails: nothing requests the decision.
- **No loop after a successful decision.** After a row 2 decision, ten further sync ticks record no new decision.
- **No loop when the decision does not merge the file.** The backstop skips the merge and asks for a decision, and
  these paths of `switch` drop a file without merging it, each with its seam: the early return when there is no sidecar
  (near lines 586 to 590; `no_sidecar`), a read failure that `continue`s (near lines 631 to 637; `fail_read`),
  `cands.clear()` after a `cat_blobs` failure (near lines 694 to 698; `fail_cat_blobs`), `blob_found == false` (near
  lines 869 to 871, which makes `arrive_one` return an error; `missing_blob`), and a failed attach (near lines 862 to
  868; `fail_attach`). For each path: install the seam, restore a clean file's text with `std::fs::write`, sleep 1.5 s
  (above), sync until the decision has run, then sync ten more times with the seam still installed and assert that
  `decisions_requested` grew by one and no further decision record appeared, and that a later edit by a collaborator
  still reaches the disk. Fail: the backstop requests a decision every cycle.
- **A stale-blob file is not merged by ordinary sync (decision BF, F-131).** Make a decision drop `a.qmd` while the
  branch rewrites it (`GitTestHooks.fail_read`, as in GS-6a-1's dropped-file test), so the attachment keeps its old
  blob while HEAD's blob moved. **Order matters:** install `fail_read` only for the duration of the decision (it makes
  `read_disk` fail, and `sync_document_gated` reads the file through the gate at `sync.rs` near line 138, so a hook that
  is still installed makes the ordinary sync fail with a read error before it reaches the guard). Remove the hook after the
  decision, sleep 1.5 s (above), then run one ordinary sync and assert that the document text does not change, the disk
  text does not change, and `decisions_requested` grew by exactly one. Run ten more syncs and assert that it grew no
  further (the latch holds). Trigger a decision (a `git add` of an unrelated new file) and assert row 5 for the file.
  **Fails** without the guard: the sync merges git's rewrite into the old document as an author edit. A second case
  with `fail_attach`, which does not fail the ordinary sync's read, so it stays installed until the final decision.
  This is GS-6a-1's ignored twin test (the tick between the failed and the repeated decision); remove its `#[ignore]`
  here and extend it with the ten-sync assertion.
- **First sync.** A clean file with no checkpoint yet never requests a decision. The precondition needs
  GS-6a-1's `GitTestHooks.forget_checkpoint` seam at a second drain point, which **this plan adds**: `HubContext::sync_all`
  (`context.rs` near line 755), right after it takes the sync-state lock, calls a new
  `GitEpochs::drain_forgotten_checkpoints(&self, ss: &mut SyncState, index_files: &HashMap<String, String>)` (the same
  removal as the `switch` drain, shared), so a test pushes the path and then calls `sync_all`.
- **A binary file.** Restoring a tracked `.png` (binary files participate; `kind_of`, `git_epochs.rs` near lines 173
  to 190) records one `discarded`, merges the restored bytes, and advances the checkpoint.
- **The sync happens inside the decision, in order.** The ordering log `GitTestHooks.events` shows `sync:<path>` for
  the row 2 file and precedes the decision's `discarded` record (a row 2 file writes neither `index` nor `registry`; the
  event is added with the sync helper below, and [GS-6b-1](gs-06b1-hub-relabel-rows.md) reuses it for row 3, where it
  precedes the `registry` event).
- **The missing-reflog startup line** (the contract's accepted gap: one line at startup when the repository keeps no
  reflog). Build a repository with `core.logAllRefUpdates` set to false **before** its first commit (use
  `Rig::build(.., commit = false)`, set the config, commit by hand, then `Rig::restart`), and assert through the
  tracing capture in `support.rs` that startup logs one line saying that a plain commit is not recognized without a
  reflog. Fails: no plan logged it.

## Checklist

**Cut line.** If the session runs short, stop after the `sync_in_decision` helper and the early-return replacement (the
row 2 merge, its tests, and the missing-reflog line) and leave the backstop (the `SyncGate` method, the latch, the
wrapper, and the F-1, backstop, no-loop, and first-sync tests) for a second session.

- [x] Tests first, as above; see them fail.
- [x] **Row 2 documents are fetched.** `switch` fetches the current document (`c.cur`, near line 628) of every candidate
  with `find_doc(repo, id, wait)` before taking the `ss_mutex` guard, into `cur_handles: HashMap<String, DocHandle>`
  (the existing `handles` map, near lines 740 to 754, holds only canonical documents for arrival candidates, so row 2
  documents are not in it). [GS-6a-4](gs-06a4-hub-no-usable-baseline.md) reuses `cur_handles` for its heads check.
- [x] **The sync helper.** A private `GitEpochs::sync_in_decision(&self, ss: &mut SyncState, h: &DocHandle, c: &Cand,
  policy: DiskWritePolicy) -> Result<SyncResult>`: `sync_document(h, &abs, ss, policy)` for `Kind::Text` and
  `sync_binary_document(h, &abs, ss, policy)` for `Kind::Binary` (the ungated entry points, `sync.rs` near lines 118
  and 353, which pass `&NoGate`: the decision holds `deciding`, so a gate-passing call would return `Skipped` through
  `closed_after_read`, near lines 145 to 147 and 380). [GS-10](gs-10-hub-discard-message.md) re-points this call to
  `sync_document_gated(.., &NoGate, commit)` and `sync_binary_document_gated(.., &NoGate, commit)`, because the
  ungated entry points have no commit argument. Then `self.event(format!("sync:{}", c.path))`. Row 2 calls it for each row 2 file under the
  `ss_mutex` guard that GS-6a-1 restructured to cover every row. The document to merge is the one the index lists for
  the path (`c.cur`), which is the document the file is attached to; the registry's canonical document at that blob may
  be another one. The sync advances the checkpoint to the merged heads and the disk hash, the decision records the
  event, and the change message that marks the discard is [GS-10](gs-10-hub-discard-message.md)'s (it edits this
  helper's call).
- [x] **Replace the early return** for a decision with no reflog entry and no blob change (`apply_decision`, near line
  507; GS-6a-1 computed it from the attachments): a decision runs `decide` for every candidate even when the reflog is
  empty and no blob changed (rows 1 and 2 apply). The index-triggered `git restore` produces exactly that decision.
  `switch` keeps the removal computation from GS-19a and the attachments' `forget` calls from GS-6a-1.
- [x] **The backstop, the `SyncGate` change (F-85).** The trait (`crates/quarto-hub/src/sync.rs:60`) gains one
  default-bodied method beside `closed_after_read` (line 68), which is **kept unchanged**:

  ```rust
  /// Called right after `closed_after_read` returned false, with the bytes just read (for text,
  /// `fs_content.as_bytes()`) and the checkpoint's content hash if one exists. Returning `true` skips the
  /// file with no change to the doc or the disk. The hub uses it for the disk-event backstop.
  fn backstop_after_read(&self, _path: &Path, _disk: &[u8], _checkpoint_hash: Option<&str>) -> bool {
      false
  }
  ```

  Both gated syncs call it, at the existing call sites of `closed_after_read` (`sync_document_gated`, line 145;
  `sync_binary_document_gated`, line 380): `if gate.closed_after_read(path) || gate.backstop_after_read(path,
  <bytes>, sync_state.get_content_hash(&doc_id)) { return Ok(SyncResult::Skipped); }`. `NoGate` and every other
  implementer inherit the default. The contract says the backstop runs "in `closed_after_read`"; it runs in this
  sibling, at the same position, so no existing implementer's signature changes.
- [x] **The backstop, the hub implementation** in `impl SyncGate for GitEpochs` (`git_epochs.rs` near line 1121). It
  **asks `gate_closed()` first** (`deciding` is part of it): while a decision is in progress or the gate is already
  closed it returns "skip" without requesting anything, so one event never schedules a second, empty decision. Then
  the test: the file has an attachment, the checkpoint exists, `disk_is_blob(disk, &attachment.blob)` (the attachment's
  `blob` is the blob at which a row was last applied, which equals HEAD's blob for any file a decision has handled,
  so "blob unchanged" is implied; no subprocess), and the disk differs from the checkpoint (a raw hash comparison,
  `hash_of(kind_of(rel), disk) != checkpoint_hash`). When true, and when the per-file latch does not already hold this
  checkpoint, it records `(path, checkpoint hash)` in the latch, calls `self.request_decision()`, and returns `true`
  (skip the merge). When the latch already holds the same checkpoint (a decision ran and left the file unmerged), it
  returns `false` and the ordinary merge proceeds. A new checkpoint hash replaces the latch entry the next time the
  backstop fires. The latch is `backstop_latch: Mutex<HashMap<String, String>>` on `GitEpochs`.
- [x] **The stale-blob guard, in the same hook (decision BF).** A file with an attachment whose `blob` differs from
  HEAD's blob must not be merged or written by ordinary sync, because git's rewrite would merge into the old document
  as an author edit and the next decision would read it as row 4. The hub keeps no tree set of its own, so the guard
  reads a small cache, `head_blobs: Mutex<BTreeMap<String, String>>` on `GitEpochs`: the tree the last decision read
  (`d.tracked` in `apply_decision`, near line 501; `startup` fills it from its `ls_tree`). It is a cache for this
  guard, not attachment state: it is never read by `decide`, and a file with no attachment is not participating, so
  the guard never fires for it. In `backstop_after_read`, after the `gate_closed()` check and **before** the backstop
  test: when `attachment(path)` exists, `head_blobs` has the path, and the two blobs differ, request a decision through
  the latch and return `true`. The latch entry for this case is `stale:<head blob>` (the backstop's own entries hold
  the checkpoint hash), so the request fires once per HEAD blob and later ticks return `true` without requesting; the
  file is decided at the next trigger (an index change or the 5 s tick) and is never merged meanwhile. The decision's
  own syncs (`sync_in_decision`) use `NoGate`, so they are not blocked.
- [x] **The hub wrapper:** `pub(crate) fn request_decision(&self)` on `GitEpochs`, calling
  `self.controller.lock().unwrap().request_decision(now_ms())` (GS-19b's method).
- [x] **The read-then-write gap is pre-existing and accepted (decision BO, F-137).** `sync_document_gated` reads the
  file, asks `closed_after_read`, then merges and writes; git can rewrite the file between the read and the write. The
  extension's `reconcile` closes the same gap with a re-check (GS-12c); the hub does not, and this plan adds no code
  for it. The mitigation stays as it is: git's write window is milliseconds, `skip_file` (500 ms mtime guard) leaves a
  freshly rewritten file for the next tick, and the second gate check after the read remains. Say so in "Notes from the
  run".
- [x] **Locks.** The backstop takes the controller mutex (through `gate_closed`, which takes only that mutex and atomics,
  near lines 293 to 301), then the `attachments` mutex, then the latch mutex, and **never nests two of them**, and it
  never takes `ss_mutex`, because its callers hold it and `switch` takes it with `.await`; there is no lock inversion.
  The stale-blob guard adds the `head_blobs` mutex to the same rule: it is taken alone, after the attachment read.
  Write down in "Notes from the run" that a gate closed by the backstop may wait about 5 s plus the 1 s quiet window
  for its decision.
- [x] **The missing-reflog startup line.** In `GitEpochs::startup` (near line 358), when
  `self.probe.cheap_state().reflog` is `None`, log one `info!` line that the repository keeps no reflog, so a plain
  commit is detected only at the next trigger and relabeled as a rewrite. (`ControllerProbe::cheap_state` makes no
  subprocess call.)
- [x] **Line endings in the interim.** Until [GS-6b-2](gs-06b2-hub-line-endings-absent-disk.md) folds them, the
  comparison of the disk with the checkpoint is a raw hash comparison, so a rewrite that changes only line endings under
  `core.autocrlf=true` can request a decision and record `discarded` spuriously. This plan keeps the variants out (they
  are GS-6b-2's, with their own test), its tests set `core.autocrlf=false` (the rig already does, and scenario files keep
  the explicit step), and the gap is closed when GS-6b-2 lands. Record that in "Notes from the run".
- [x] Gate: `cargo clippy -p quarto-hub --all-targets -- -D warnings` and `cargo nextest run -p quarto-hub`, plus the
  Windows cross-check. The tests that wait past the 500 ms mtime skip use real sleeps; keep them as short as the
  existing ones and note them for GS-28.

## Out of scope

The relabel rules (GS-6b-1), line endings and the absent-disk rule (GS-6b-2), the discard change message (GS-10),
re-evaluation (GS-7), deleting the old code (GS-22).

## Notes from the run

- **Decided (left open by the plan).** `cur_handles` holds the documents of every candidate that has a `cur`, not only row 2 files (GS-6a-4 reuses it). A row 2 merge that fails (document unavailable, sync error) logs a warning, writes no `discarded` record, and leaves the file to the ordinary sync; the latch then lets the ordinary merge proceed. The `sync:<path>` event is logged after the merge call whether or not it succeeded.
- **Decided.** `backstop_after_read` returns `true` (skip) whenever `gate_closed()` is true, without requesting. The latch key for the stale-blob guard is `stale:<head blob>`; `request_once` returns false when the latch already holds the key, so the ordinary merge proceeds for the checkpoint case and the guard path returns `true` regardless.
- **Decided.** The `head_blobs` cache is filled at startup (`ls_tree`) and replaced by `d.tracked` at the start of `apply_decision`; a re-evaluation does not touch it.
- **Observed.** With the `fail_attach` and `missing_blob` seams the row 2 decision still merges the file, because a row 2 file never reaches `arrive_one`; those cases of the no-loop test pass through the merge, not the latch. The latch is exercised by `no_sidecar`, `fail_read` and `fail_cat_blobs`. With `fail_read` the discard is first seen after the hook is removed (the ordinary sync's read fails too), so that case removes the hook before the collaborator edit.
- **Observed.** `git restore logo.png` on a binary file did not need the backstop (the controller's index trigger already requested the decision), so the binary test asserts the `discarded` count and the merged bytes, not `decisions_requested`.
- **Read-then-write gap (decision BO, F-137).** Pre-existing and accepted: `sync_document_gated` reads, asks the gate, then merges and writes, and git can rewrite the file in between. The hub adds no re-check (the extension's `reconcile` has one, GS-12c). The 500 ms mtime guard of `skip_file` and the second gate check cover it in practice.
- **Locks.** The backstop takes the controller mutex (through `gate_closed`), then `attachments`, then `head_blobs`, then `backstop_latch`, one at a time and never nested, and never `ss_mutex`. A gate closed by the backstop can wait about 5 s plus the 1 s quiet window for its decision.
- **Line endings in the interim.** The backstop compares the disk with the checkpoint by raw hash, so a rewrite that only changes line endings under `core.autocrlf=true` can request a decision and record `discarded` spuriously until GS-6b-2 lands. The tests use `core.autocrlf=false`.
- **Real sleeps (for GS-28).** The new tests sleep 1.5 s before an ordinary sync that follows a write or decision (`past_the_mtime_skip`) and 20 ms in the ten-tick loops.
- **Windows cross-check.** `cargo clippy -p quarto-hub --all-targets --target x86_64-pc-windows-msvc` cannot run on this machine: `aws-lc-sys` compiles C for the target and fails here. The host clippy is clean; a Windows user should run the native check.
- **Test change.** The ignored `ordinary_sync_leaves_a_dropped_file_alone` is un-ignored and now passes; the full two-cause version is `a_stale_blob_file_is_not_merged_by_ordinary_sync`. The F-1 patch was ported by hand into `a_discard_by_restore_or_checkout_reaches_row_2_and_merges_the_deletion`. (The old end-of-file F-1 test of GS-6a-1 was never added, so nothing was replaced.)
- **End to end.** Hub-level integration tests drive a real `HubContext` over a real git repository (`git restore`, `git checkout --`, `git stash`, `reset --hard`, plain overwrite), through `sync_all` and the controller ticks. I did not run `q2 preview` or a browser; no user-visible CLI surface changed.

## Clears

[GS-6a-3](gs-06a3-hub-arrival-case.md) can start.
