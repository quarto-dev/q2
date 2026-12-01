---
title: 'GS-10: Hub: the owner''s row 2 merge carries the git:discarded change message'
date: 2026-12-01
description: Threads an optional change message and time through sync_document_gated and sync_binary_document_gated so the hub's row 2 merge commits with the constant git:discarded (decision AX), tests that the merged change carries it (also after save and load, and that a row 1 change does not), and adds a golden document saved by Rust and read by a JavaScript test; no ciborium, no ephemeral message.
status: todo
depends-on: [gs-6b2, gs-8]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-10"
files: ["crates/quarto-hub/tests/integration/git_epochs.rs", "ts-packages/quarto-git-epochs/src/discard-golden.test.ts", "crates/quarto-hub/src/sync.rs", "ts-packages/quarto-git-epochs/fixtures/vocabulary.json", "ts-packages/quarto-git-epochs/src/vocabulary.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-6b-2](gs-06b2-hub-line-endings-absent-disk.md), [GS-8](gs-08-status-route.md) (both change the hub's decision recording,
decision Z) · **Branch:** `gs/10-hub-discard-message`. This plan does not wait for GS-9: the constant comes from GS-1,
and nothing here shows a notice.

## Goal

Decision AX replaces the ephemeral `discarded` message (decisions E, Y, and AB) with a change message. The owner's row 2
merge commits with `DISCARD_CHANGE_MESSAGE = "git:discarded"` (the constant GS-1 added to `vocabulary.json`,
`vocabulary.rs`, and `vocabulary.ts`) and a time, so followers learn of the discard with the deletion itself and the
message cannot arrive before, after, or without it. GS-6a-2 moved the row 2 merge inside the decision through an
ungated sync (`GitEpochs::sync_in_decision`), so this plan's one hub call site is that helper. The hub sends no
ephemeral message, adds no `ciborium`, no `DocHandle::broadcast`, no in-process duplex observer, and no
`discarded-cbor.json`.

## Tests first

- **The merged change carries the message** (`crates/quarto-hub/tests/integration/git_epochs.rs`). `git stash` on a
  synced dirty file: after the decision, `Rig::handle(doc).with_document(|d| d.get_changes(&heads_before))` holds one
  change whose `message()` (an `Option<&String>`) maps through `.map(String::as_str)` to `Some("git:discarded")` and
  whose `timestamp()` is within 60 s of the test's clock in
  seconds. The same assertion on a document that went through `d.save()` and `Automerge::load` (the message survives
  save and load). A `git restore` of a tracked `.png` carries it through `sync_binary_document_gated` too. Fail first
  because no plan sets a message.
- **Nothing else carries it.** A row 1 edit (an author edit synced by ordinary sync), a row 3 relabel's pre-sync, and
  a second sync after the discard add changes whose `message()` is `None` (`message().is_none()`) or add no change at all. A row 2 whose
  document already equals the disk text makes no change, hence no marker (a merge that changes nothing produces no
  change and no notice).
- **Time.** Verified in the automerge 0.12.0 source (`src/transaction/inner.rs`: `time` starts at 0 and is set only
  from `CommitOptions::time`): a Rust transaction leaves `time` at 0 unless `with_time` is called, so the test asserts a
  non-zero `timestamp()`. The JavaScript read in seconds is confirmed by the golden test below.
- **The golden document** (see the checklist): a Rust test writes `fixtures/discard-marker/hub-row2.bin` (the saved
  document after a row 2 merge) and `hub-row2.json` (`{ "message": "git:discarded", "time": <seconds> }`) when
  `UPDATE_GOLDEN=1` is set, and otherwise asserts that the committed file loads and carries the message; a JavaScript
  test in `ts-packages/quarto-git-epochs/src/discard-golden.test.ts` loads the `.bin` with `@automerge/automerge`,
  reads `A.getChangesMetaSince(doc, [])`, and asserts exactly one change with `message === 'git:discarded'` and
  `time` equal to the JSON's seconds (this is the second half of P3b: JavaScript reads the time in Unix seconds). It
  does not import `discardMarkers` from GS-9, which is outside this plan's closure.

## Checklist

- [ ] Tests first, as above; see the Rust ones fail.
- [ ] `crates/quarto-hub/src/sync.rs`: a public `CommitInfo` and a trailing parameter on both gated syncs:

  ```rust
  /// Optional metadata for the change an ordinary sync commits (only the owner's row 2 merge sets it).
  #[derive(Clone, Debug, Default)]
  pub struct CommitInfo { pub message: Option<String>, pub time: Option<i64> /* Unix seconds */ }

  pub fn sync_document_gated(doc_handle: &DocHandle, file_path: &Path, sync_state: &mut SyncState,
      policy: DiskWritePolicy, gate: &dyn SyncGate, commit: Option<&CommitInfo>) -> Result<SyncResult>
  pub fn sync_binary_document_gated(/* same, same trailing parameter */) -> Result<SyncResult>
  ```

  A private `fn commit_options(commit: Option<&CommitInfo>) -> automerge::transaction::CommitOptions` starts from
  `CommitOptions::default()` and applies `with_message` and `with_time` when present. In the text sync the fork's
  transaction (`forked.transact`, `sync.rs` line 216) becomes `forked.transact_with(|_| commit_options(commit), |tx|
  ..)`; the `fork()` fallback at lines 193 to 200 produces the same `forked`, so it keeps the message with no further
  change. In the binary sync the document's own transaction (`doc.transact`, line 445) becomes `transact_with`. The
  callers (`sync_document`, `sync_binary_document`, and `sync_document_auto_gated`, lines 124, 359, 531, 554, and 556) pass
  `None`, and nothing else in the crate calls the `_gated` functions.
- [ ] `GitEpochs::sync_in_decision` (GS-6a-2) gains `commit: Option<&CommitInfo>` and now calls
  `sync_document_gated(.., &NoGate, commit)` and `sync_binary_document_gated(.., &NoGate, commit)` (the ungated entry
  points `sync_document` and `sync_binary_document` have no commit argument, so GS-6a-2's calls are re-pointed); the row 2 call
  passes `Some(&CommitInfo { message: Some(DISCARD_CHANGE_MESSAGE.to_string()), time: Some(<now in seconds>) })`
  (`DISCARD_CHANGE_MESSAGE` from `quarto_git_epochs::vocabulary`, GS-1), and the row 3 call passes `None`.
- [ ] The golden files and the JavaScript test, as above, in a new directory
  `ts-packages/quarto-git-epochs/fixtures/discard-marker/` (not in `fixtures/golden/`: the golden manifest test requires
  a registry entry for every `.bin` there). Add `ts-packages/quarto-git-epochs/fixtures/discard-marker/*.bin binary`
  to the root `.gitattributes` beside GS-1's pin of `golden/*.bin`. Run the Rust test once with `UPDATE_GOLDEN=1` to
  write the two files and commit them.
- [ ] **The read-then-write gap stays (decision BO, F-137).** `sync_document_gated` reads the file, asks the gate, then
  merges and writes, so a git rewrite between the read and the write can still be overwritten. This plan adds a
  parameter to the sync and does not close the gap; it is pre-existing and accepted for the hub (git's write window is
  milliseconds; the 500 ms `skip_file` guard and the second gate check are the mitigation). Add one comment on
  `sync_document_gated` saying so.
- [ ] A clone peer that is not the owner sends nothing (GS-17a covers the extension; the hub is always the owner under
  `--git track`, so there is no hub-side assertion to add).
- [ ] Gate: `cargo clippy -p quarto-hub --all-targets -- -D warnings`, `cargo nextest run -p quarto-hub`, and
  `npx vitest run src/discard-golden.test.ts` in `ts-packages/quarto-git-epochs`.

## Out of scope

Displaying the notice (GS-11 for browsers, GS-17b for mirror, editor-only, and clone folders), the extension owner's
message (GS-17a), and the receiver recipe (GS-9).

## Notes from the run

(Filled in when the plan runs. The Rust side of `time` is verified in the automerge 0.12.0 source; record what the
JavaScript read of `time` in the golden test gave.)

## Clears

GS-22 waits for this plan together with GS-6b-2, GS-7, and GS-8.
