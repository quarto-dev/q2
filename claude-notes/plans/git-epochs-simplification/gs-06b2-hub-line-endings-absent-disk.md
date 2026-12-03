---
title: 'GS-6b-2: Hub: line endings, the absent-disk rule, and the sparse-checkout round trip'
date: 2026-12-01
description: Folds line endings in the hub's baseline comparison and in disk_is_blob (swapping in GS-2's disk_eq_synced), keeps an absent working copy from being read as an edit or a deletion, pins that a blob that changes while the file is absent gives row 5 on its return, and pins the skip-worktree and sparse-checkout behavior.
status: done
depends-on: [gs-6b1, gs-19b]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-6b2"
files: ["crates/quarto-hub/tests/integration/git_epochs.rs", "crates/quarto-hub/src/git_epochs.rs", "crates/quarto-hub/src/watch.rs", "crates/quarto-hub/src/sync.rs"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-6b-1](gs-06b1-hub-relabel-rows.md), [GS-19b](gs-19b-gate-triggers-rust.md) · **Branch:** `gs/6b2-hub-line-endings-absent-disk`.
**Split from the earlier GS-6b** (decision AH).

## Goal

The line-ending variants of the baseline comparison (RF6, decision K) and the absent-disk rule (RF5, decision J), with
the sparse-checkout round trip of decision S. After this plan the hub's decision and its backstop both compare the
disk with the checkpoint through one function.

## Tests first

All in `crates/quarto-hub/tests/integration/git_epochs.rs`.

- **Line endings under `core.autocrlf=true` (RF6).** A recipe that leaves the disk CRLF, equal to the blob after
  normalization, while the checkpoint holds LF text, with the blob unchanged: build the repository with the rig
  (`core.autocrlf=false`, LF text, synced), then `git config core.autocrlf true` and run
  `git checkout-index -f -u -- a.qmd`, which rewrites the clean, unedited file from the index with CRLF line endings
  and refreshes the index (the index stat changes, so the gate's index trigger sees it; GS-19b). Sleep 1.5 s of real time, then run `sync_all` (the backstop sits in the sync) and settle. The sleep is needed because
  `git checkout-index` has just rewritten the file and `skip_file` (`git_epochs.rs` near lines 1134 to 1147) skips a file
  whose mtime is under 500 ms old when the gate closed within 2 s, which would hide the backstop and make the test pass
  for the wrong reason. With this sequence, before the fix the checkpoint hash (LF) differs from the raw hash of the
  CRLF disk, so the backstop requests a decision and row 2 records `discarded` for an unedited file; after the fix
  `disk_eq_synced` is true and no decision and no `discarded` record appear. **Fails** before the fix.
- **A line-ending-only edit is an ordinary edit.** The hub's ordinary sync still compares the raw hash and merges CRLF
  text into the document, which is existing behavior and stays (decision W): a line-ending-only edit on disk reaches
  the document as an ordinary edit (row 1 or no candidate, never a discard). Record in "Notes from the run" that
  nothing in the hub folds line endings except `disk_eq_synced` and `disk_is_blob`. Scenario files keep a
  `git config core.autocrlf false` step; `Rig` sets `core.autocrlf=false` locally, and CI's Windows image defaults to
  true.
- **`disk_is_blob` folds both ways.** `disk_is_blob` (`git_epochs.rs` near lines 162 to 171) normalizes only a CRLF
  disk against an LF blob; the contract compares text after CRLF normalization on **both** sides, so a CRLF blob (a
  file committed with CRLF under `autocrlf=false`) with an LF disk must also be equal. Test first: a CRLF blob and an
  LF disk are `diskEqBlob` (a unit test of `disk_is_blob`, which is a private `fn` in `crates/quarto-hub/src/git_epochs.rs`: add a
  `#[cfg(test)] mod tests` at the bottom of that file, which has none today, rather than widening the function's
  visibility; and a rewrite that checks out the CRLF blob over an LF
  checkpoint gives row 5, not row 6). **Fails** today.
- **Pinning test, absent disk (RF5).** Delete a tracked file's working copy during a quiet window; assert the doc
  text and the pointer are unchanged, the file is not a candidate (`-` in the row log), and its attachment is
  untouched. This passes today (a read failure already `continue`s at `git_epochs.rs` near lines 631 to 637), so it
  pins behavior and has no "see it fail" step.
- **A blob that changes while the file is absent (decision AU), pinning.** `git sparse-checkout set --no-cone` a
  directory that excludes `a.qmd` (the file leaves the disk), `git switch other` where `a.qmd` has different text
  (the file stays absent; the decision skips it and keeps its attachment), then `git sparse-checkout disable` (the
  file returns with the new blob's text). Assert the returning file is **row 5** (an arrival that flips or attaches),
  not row 2, and no `discarded` is recorded. It passes after GS-6a-1, whose per-file blob keeps `blobChanged` true for
  the skipped file; it pins that nobody reintroduces a wholesale blob replacement.
- **Skip-worktree and sparse checkout (decision S, F-2).** The hub's watcher surfaces only `Modified` events
  (`server.rs` near line 2370; `watch.rs` has no deletion event) and the periodic sync skips a file that is missing
  (`sync.rs` near lines 914 to 938), so the hub has no delete path to guard. Assert instead that deleting a file marked
  `skip-worktree` (`git update-index --skip-worktree`), and deleting an unmarked file, change neither the document nor
  the pointer. A `git sparse-checkout set --no-cone dir/` then `disable` round trip changes no pointer, the files stay
  absent while it is set, and a returning file takes row 2 **only when its document differed from the blob when the
  sparse checkout was set** (the owner records `discarded`; the accepted gap in the contract); a clean, synced file
  returns with disk, checkpoint, and blob all equal and is not a candidate, so assert no decision for it. The hub's
  only consumer of the absence is the absent-disk rule; GS-19b's `skip_worktree` has no hub consumer and the
  extension's [GS-13b](gs-13b-clone-backstop-sparse.md) is the one that uses it. Leave the call in the probe for
  GS-13b's twin and record in "Notes from the run" that the hub does not call it.

## Checklist

- [x] Tests first, as above; see the failing ones fail and label the pinning ones.
- [x] Enable and run `fixtures/scenarios/blob-changed-while-skipped.json` (GS-1) in the hub interpreter: remove its entry
  from GS-5's skip list. It is the scenario form of the "blob that changes while the file is absent" pinning test above and
  expects a flipped pointer and row 5 at the returning file's decision.
- [x] Swap the hub's comparison to `quarto_git_epochs::baseline::disk_eq_synced(&disk, kind, &checkpoint_hash)`
  (GS-2: the text as read, with CRLF folded to LF, and with LF expanded to CRLF; binary by hash) in both places that
  GS-6a-1 and GS-6a-2 left on a raw hash comparison: the per-candidate `disk_eq_synced` in `switch`, and the
  differs-from-the-checkpoint test of the backstop in `impl SyncGate for GitEpochs`. Remove the comments that name this
  plan.
- [x] `disk_is_blob` tries the disk text as read, with CRLF folded to LF, and with LF expanded to CRLF, each against the
  blob id (`blob_id`), so both directions compare equal.
- [x] The candidate selection skips a file whose working copy is absent (its row is `-` and its attachment is
  untouched), and the read failure keeps the "ordinary sync" fallback.
- [x] Gate: `cargo clippy -p quarto-hub --all-targets -- -D warnings` and `cargo nextest run -p quarto-hub`, plus the
  Windows cross-check. Flag the `autocrlf=true` test and the sparse-checkout tests for GS-28.

## Out of scope

Re-evaluation and the attachment's use in repair (GS-7), the status route shape (GS-8), the discard message (GS-10),
deleting the old code (GS-22).

## Notes from the run

- **Failing first.** `a_crlf_rewrite_of_a_clean_file_is_not_a_discard` (a decision was requested for an unedited
  file), `a_line_ending_only_edit_is_an_ordinary_edit_never_a_discard` (the CRLF disk matched the blob but not the
  raw checkpoint hash, so the backstop recorded a `discarded` row), and the `disk_is_blob` unit test (LF disk,
  CRLF blob) failed before the fix and pass after it. Pinning tests, passing from the start: the absent working copy,
  the blob that changes while the file is absent (row 5 on return), and the skip-worktree and sparse-checkout round
  trip.
- **Recipe change.** `git checkout-index -f -u -- a.qmd` leaves an up-to-date file alone (git 2.55), so the CRLF
  test removes the file first; the rewrite then comes from the index with CRLF endings.
- **Where line endings fold.** Nothing in the hub folds line endings except `disk_eq_synced` (the decision and the
  backstop) and `disk_is_blob`; the ordinary sync still compares the raw hash (decision W).
- **Absent disk.** The candidate loop already `continue`s on a read failure, so no code change was needed there.
- **`skip_worktree`.** The hub does not call the probe's `skip_worktree`; GS-13b's twin does.
- **Scenario runner.** `blob-changed-while-skipped.json` is enabled and its `SKIP_LIST` is gone. The hub decides at
  the settle after a git step, where the scenario puts `rows` and `pointer` on the next `sync`, so a `sync` step now
  keeps the row log and the pointer baseline of the step before it.
- **For GS-28.** The `autocrlf=true` test and the sparse-checkout tests need a Windows run. The Windows clippy
  cross-check does not build here: `aws-lc-sys` fails to compile for `x86_64-pc-windows-msvc` from macOS.
- **End to end.** There is no CLI surface: the tests drive a real hub over a real git repository (`Rig`), and the
  decisions, rows and disk contents were asserted, not inferred.

## Clears

GS-7 and GS-8 can start, and GS-10 can start once GS-8 is also done. GS-22 still waits for GS-7, GS-8, and GS-10.
