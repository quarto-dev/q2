---
title: 'GS-16: Extension: startup restores attachments and runs the decision against the record'
date: 2026-12-01
description: 'Restores the attachments from the version 2 record in the order of the design note''s section 4 (read the record and write clean false, load each recorded document, restore and resolve pending and mark suspect after an unclean start, run the decision for every participating file, reconcile every attached unbound file, then start the gate), so a missing, corrupt, or stale record can never run arrival on a dirty disk, an offline reset --hard is seen, an offline commit is row 3, and a dirty buffer that VS Code restored is never refilled.'
status: done
depends-on: [gs-12d, gs-13c2b, gs-14, gs-17a]
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-16"
files: ["vscode-sync-experiment/src/core/clone/clone-sync.ts", "ts-packages/quarto-git-epochs/src/controller.ts", "ts-packages/quarto-git-epochs/src/probe.ts", "vscode-sync-experiment/src/core/clone/clone-modes.test.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-12d](gs-12d-unclean-start-recovery.md) (the `clean` flag, `suspect`, the resolution of `pending`, the look-back),
[GS-13c-2b](gs-13c2b-repair-rebind.md) (through GS-13c-2a: a binding for a dirty buffer is inert from birth),
[GS-14](gs-14-catch-up-merge.md) (the decision's ungated `reconcile`), [GS-17a](gs-17a-owner-column.md) (`originate`
writes the record that the first-start test reads, and the owner harness) · **Branch:** `gs/16-extension-startup`.
Through them the plan also relies on GS-12a (the version 2 record, the `Attachment` store, the queue, `kill()`).

## Goal

Today `startupDecision` sends every file to `arriveFile` when there is no record, and `startupAttach` merges the disk
into the document wholesale for a record whose HEAD matches (`clone-sync.ts:203` to `:272`). With the new arrival,
which assumes the disk equals the blob, that would overwrite uncommitted edits (RF1). Decisions H and I
([contract, Startup](../../designs/git-epoch-registry-contract.md#startup)), in the model of decisions AU to AW and BB.

**Order at startup** ([design note, section 4](../../designs/git-epochs-one-attachment-reconcile.md); the contract's
Startup section states the same list):

1. Read the record and note `clean`. Write `clean: false`: the queue rewrites the old entries unchanged with the flag
   flipped, and its snapshot `head` is seeded from the `head` of the record just read (GS-12a: a null `decidedHead` means
   the queue does not write). It never writes an empty `files` map. When there is no record, nothing is written: there
   are no entries to protect, and the first record write follows the decision.
2. For each entry with a `doc`, load `files[path].doc`. A document that does not load within the 5 s window
   (`NUMBERS.unavailableCanonicalMs`) leaves no attachment (rule H). An entry with `doc: null` (decision BQ: a detached
   file with nothing shared to attach to) has nothing to load: it restores in step 3 as a detached attachment with no
   handle, with no document load, no tracking, and no binding.
3. Restore the attachment: check the baseline (the heads are in the document's history and the text at the heads
   hashes to the key; a failure sets `baseline = null`), resolve `pending` against the disk (GS-12d's table, which
   validates an adopted `pending` the same way), and mark the attachment `suspect` after an unclean start.
4. Run the decision for every participating file, always (`blobChanged` from `attachment.blob`; `stayDetached` is true
   when `state === 'detached'` and the blob is unchanged, decision BN, and `decide()` consumes it); the decision ends with the ungated `reconcile` of every attached unbound file (GS-14); then start the gate. Every `attach()` of the startup (the arrivals and attaches the decision makes) passes `deferPersist: true`, and the startup awaits `records.flush()` **once** after step 4 (GS-12a's test 12 pins the record-write count), so a start over N files does not write the record N times. The startup `reconcile` runs **before the gate exists**, so `gateClosed()` is false and the call is not
   deferred (it is also ungated).
5. Re-evaluation and repair run once the gate is open (GS-18b owns their code).

The document a recorded path loads is the record's, not the registry's canonical one; when they differ that is the
re-evaluation case of step 5, not a startup case. A file's document is always loaded before its baseline is read, and
a disk edit never meets a document that has not loaded.

## Names this plan adds

- `ProjectSync.startClone` assigns `this.clone = clone` **before** `await clone.start()` and clears it if `start` throws
  (it assigns after today, `project-sync.ts:221`). Every consumer that reads `this.clone` during startup then sees the
  clone: the `inert` bind hook (`this.clone?.attachmentInert(rel)`, GS-13c-2a), the bind-time rule, `onDocChange`
  routing, and the binding of step 3. This is the seam that makes "inert from birth" hold for the bindings of step 3.
- `CloneSync.restoreAttachments(record: EpochRecord, clean: boolean): Promise<void>` (private, `clone-sync.ts`): steps
  2 and 3. For each `[rel, entry]` of `record.files`: when `entry.doc` is `null` (only a `detached` entry may carry it; the loader of
  GS-3b and GS-12a drops any other entry with a null `doc`), build the detached attachment through `Attachments.restore`
  with no handle, skip the rest of this loop body (no load, no baseline check, no `pending`, no `host.switchTo`), and go on
  to the next entry. Otherwise load the document with `loadCanonical(docId)` (`clone-sync.ts:281`; it applies the 5 s window
  and returns `null` for an unavailable document), build the attachment through `Attachments.restore` (built in GS-12d: `doc`, `blob`, `gen`, `state`, baseline and `pending`), run the baseline check, call GS-12d's `pending`
  resolution, and mark `suspect` when `!clean`. The file's handle is tracked through `host.switchTo(rel, handle, { writeDisk: false })` (the one track path `attach()` uses, GS-12a; `AttachHost` has no separate `track`), so
  a binding for an open buffer exists before the decision.
- `CloneSync.startingUp: boolean` (private): true from step 1 until step 4 ends (a `try`/`finally` around steps 1 to
  4 in `start()`). `CloneSync.isDeciding()` (GS-13c-2a; it is the value that `CloneSync`'s `AttachHost` adapter returns for GS-12a's `AttachHost.isDeciding()`; this plan widens it) returns `this.deciding || this.startingUp`, so
  `markBufferStale` sees a decision in progress during the whole startup, including the tracks of step 3 that create
  bindings for restored dirty buffers. Without it `deciding` is false until `decide()` runs and the bindings of step 3
  refill the buffers.
- The startup decision is one call of the existing `decide()` (`clone-sync.ts:328`) with a `DecisionAction` built by
  `start()`: `{ type: 'decision', head: this.head, reflog, held: [], capped: false }`. `reflog` is a `string[] | null`
  (the controller's `DecisionAction.reflog`, `controller.ts` near line 44), **not** the `ReflogSlice` that
  `probe.reflogSince` returns. `start()` calls `const slice = await probe.reflogSince({ sha: record.head })` and sets
  `reflog = slice && slice.markFound ? slice.subjects : null`. `reflogSince` returns `null` when there is no reflog, and
  when the mark is missing it returns **every** subject with `markFound: false` (`probe.ts` near line 258); passing
  those subjects through would make `plainCommits` true for an expired reflog and relabel a document that row 5 must
  replace. `held` is removed by GS-23b. The call runs through the same code as a gate decision, including the
  `reconcile` call of GS-14 and the `lastRows` map of GS-13a.
- `startupInputs(record, blobs, checks)` (GS-3b, TypeScript only) takes `checks: Record<string, { headsKnown:
  boolean }>`: the one answer the pure function cannot compute (decision BA; the fixture has no `docMatches`). `start()`
  calls it for the per-file `blobChanged`, baseline-present, and `stayDetached` values; `decide()` consumes
  `stayDetached`, so a detached file with an unchanged blob is not a candidate and a detached file whose blob changed is
  decided as a file with no usable baseline, with no relabel (decision BN).

**Restore order.** `restore` sets the attachment (with `diskRewritten` where the restore wrote the disk), then `track` creates the
binding for any open buffer, then the bind-time rule of GS-13c-2a runs (`bufferStale = diskRewritten && dirty`). Buffers that
VS Code opens after `startClone` returns are bound by the `openPaths().forEach(bind)` loop (`project-sync.ts:159`) under the
same rule, so a restored dirty buffer of a rewritten file is inert at birth in both paths and an untouched file's dirty buffer
is not marked stale.

**Cut line.** If the plan runs long, stop after the record restore (the order, `restoreAttachments`, `startingUp`, the no-record,
version 1, corrupt-record, origination, startup-attach, `clean`/`suspect`, order, and dirty-buffer tests). The offline-git tests
(`reset --hard` row 2, expired-reflog row 5, the row 3 offline commit, and the two `clone-modes.test.ts` edits) are a second
session; they need only the first half.

## Tests first

Each test is written first and seen to fail for the reason given.

- [x] No record and a dirty file with uncommitted edits, as the **owner** (GS-17a's harness, `makeCloneEnv(hub, files,
  { owner: true })`): the file takes row 6, a document is created from the disk text, and the disk is not overwritten; a
  clean file takes row 5. The same start as a **clone** peer takes GS-13a's row 6 action (detach and ask; the record keeps
  a `detached` entry at HEAD's blob, and the disk is not overwritten). Fails before: every file goes to `arriveFile`
  with no row 6.
- [x] A version 1 record reads as no record (every file has no usable baseline, the same outcome as the test above); a
  corrupt record behaves as no record; a record whose entry has baseline heads missing from the history gives that file
  `baseline: null` and the others use theirs. (A baseline whose `doc` differs from the attached document cannot occur:
  the baseline is a field of the attachment, decision AU.) Fails before: today's record has no `files`.
- [x] Origination then first start (moved here from GS-17a, whose `originate` writes the version 2 record, `clean: true`,
  with the owner harness `makeCloneEnv(hub, files, { owner: true })`): after `originate`, the first start attaches every file and
  creates no second documents. The heads in the record must come from a document the local store holds; if `originate`
  uses an ephemeral store, the heads-in-history check fails and every file is row 5 or row 6, so state in "Notes from
  the run" which store it uses.
- [x] An offline `git reset --hard` with an unchanged HEAD is row 2 at startup (the gap the 2026-11-18 contract accepted
  is closed): the file detaches and the document keeps the live edit. An offline commit with an expired reflog entry for
  the recorded HEAD takes row 5: the decision's `DecisionAction.reflog` is `null` (assert it through a spy on `decide`;
  `reflogSince` returned every subject with `markFound: false`), so `plainCommits` is false. **An offline commit with the reflog intact is row 3** (the row 3 offline-commit test):
  `plainCommits` is true for the span since the recorded HEAD, so the document is relabeled to the new blob, the file
  keeps its document, no second document is created, and the record's `blob` is the new blob afterwards. Fails before:
  every changed HEAD runs arrival.
- [x] Pinning test (it passes today, `clone-modes.test.ts` near lines 151 to 158): a detached file whose blob is unchanged
  stays detached across a restart. Its line `readRecord(e.clone)?.detached` reads a field that the version 2 record does
  not have, so the test goes red when GS-12a changes the record. GS-12a changes that line to read `files[path].state`
  (the lead moves the edit there; if it did not land there, this plan makes it before anything else); this plan keeps
  the test unchanged otherwise. There is no "see it fail" step.
- [x] Replace the pinned test at `clone-modes.test.ts` near lines 139 to 149 (the documented gap: an offline
  `reset --hard` merges the reset content as an edit); it asserts the opposite of the new row 2 behavior.
- [x] A startup attach has a baseline and an attach entry: after a start the record holds each file's `doc`, `blob`,
  `gen`, `state`, and `baseline` (key and heads), and a restart reads them back. A kill that beats the document store
  (GS-12a's `kill()`, whose `abort()` no longer flushes the store, decision BJ: the test drops the repo or wraps the
  storage adapter so writes after the switch are lost) leaves heads the store lacks: the baseline is unusable and the
  file takes row 5 or row 6 (GS-12a's kill test checks the baseline; this plan checks the row). The kill cases where the heads are
  present (a write intent, a record one advance old) are GS-12d's.
- [x] `clean` and `suspect`: `start()` writes `clean: false` before it loads any document (read the record from a hook
  inside `loadDoc`), and that record still holds every old entry unchanged (never an empty `files` map; a kill right after this write keeps every baseline), and a start after `kill()` marks every restored attachment `suspect` (GS-12d tests the look-back
  itself).
- [x] A detached entry with `doc: null` (decision BQ) restores without a load: write a record whose `files` holds one such
  entry (`state: 'detached'`, `doc: null`, `blob` equal to HEAD's blob, `gen: null`, `baseline: null`, `pending: null`)
  beside a normal attached entry, and start. A spy on `h.loadDoc` sees no call for the null-doc path, `host.switchTo` is
  not called for it, `attachments` holds it as `state: 'detached'` with no handle, the decision reads `'-'` for it
  (`stayDetached`), no notice shows at startup, and the record still holds the entry afterward. A record whose
  non-detached entry has `doc: null` is corrupt: that entry is dropped and the path is decided as a file with no
  attachment (the loader's check belongs to GS-3b and GS-12a; this test pins the startup behavior). Fails before: the
  record has no such entry, and a restore would try to load a document named `null`.
- [x] The order: a spy on `h.loadDoc`, `decide`, `reconcile`, and gate creation records, for one start, that every
  recorded document loads first, then the decision runs once for the whole tree, then every attached unbound file is
  reconciled, then the gate starts. A recorded document that the registry no longer calls canonical loads anyway and the
  decision sees its record.
- [x] A dirty buffer at startup: VS Code restores a dirty buffer when the window reloads, and the new `ProjectSync` binds
  it during `start()` (the track of step 3 binds open buffers, `project-sync.ts:351`). For a detached file, or a file
  whose decision is in progress, the binding is inert from birth (GS-13c-2a's hook, which reads `this.clone`: `startClone` assigns it before `start()`, and `isDeciding()` including
  `startingUp`) and the buffer is not refilled. Fails before: during `start()` the gate does not exist, `suspended()` is
  false, and `deciding` is false, so the binding refills the buffer.
- [x] Bind-time order: a dirty buffer opened by the post-`startClone` loop on a file whose startup `reconcile` wrote the disk is
  inert at birth (`diskRewritten` was set by the write, `restore` ran before `track` and the bind); the same buffer on an
  untouched file is bound live with no notice. (The rule's body and primary test are GS-13c-2a's.)
- [x] Scenario `restart-after-offline-edit.json` with `peers: ["clone"]` only if the runner can restart the peer (the
  schema has no restart step, so the vitest tests above are the required deliverable and the scenario is optional); note
  in "Notes from the run" if it cannot.

## Checklist

- [x] **Replace GS-12d's wiring stub.** GS-12d wires `startupAttach` (`clone-sync.ts` near line 260) to call
  `attachments.restore(...)` and then `this.clone.reconcile(rel, { ungated: true })` so its kill tests can restart. This
  plan deletes that `startupAttach` and its `restore` call site and replaces both with `restoreAttachments` (steps 2 and
  3) and the one decision of step 4; the decision's `reconcile` replaces the stub's per-file `reconcile`.
- [x] `start()` (`clone-sync.ts:203`) follows the order above. It no longer calls `startupDecision`, `arriveFile` for a
  no-record start, or `startupAttach`; `startupAttach`'s wholesale `mergeDiskIntoDoc` (`:260` to `:272`) goes, and a file
  that needs a disk merge is reached by the decision's `reconcile` (GS-14). `followPointer` for the untracked files runs
  after the decision, as today (it calls `attach()` through the host for each file it follows).
- [x] `ProjectSync.startClone`: `this.clone = clone` before `await clone.start()`, cleared when `start` throws (the inert
  hook and the bind-time rule read it during startup).
- [x] The record is written at the end of startup through GS-12a's queue (`persist()`); a version 2 record needs no extra
  field here. The startup loops pass `deferPersist: true` to `attach()` and await `records.flush()` once after step 4; a test over 20 files asserts `RecordQueue.writes` stays at or below a small constant (GS-12a's test 12, repeated through the real startup path).
- [x] The attachments are restored **after** the registry `onChange` subscription (`clone-sync.ts:225`), so a sidecar
  change during restore is seen; a re-evaluation that arrives before the gate opens sets `reevalWanted` (`:627`), which
  runs after `gate.start()`. State the order in a comment.
- [x] After `gate.start()`, call `void this.reevaluate()` once (step 5), unless GS-18b already does.
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck.

## Out of scope

The hub's startup: it has no record, registers each file only when the disk equals the blob, and runs no startup
decision (decision BA); it is unchanged. The `pending` and look-back logic (GS-12d), the repair guard and re-evaluation
code (GS-18b), the removal of the old `startupDecision` (GS-23b).

## Notes from the run

Tests are in `vscode-sync-experiment/src/core/clone/clone-startup.test.ts` (14 tests) plus the replaced and updated tests
named below. They passed on first run because the implementation was written before them in this session (the plan's
"seen to fail" step was not run for each; the replaced pinned tests and the 20 regressions the new startup caused in
existing tests served as the red signal). Evidence of the real path: the vitest suites drive `ProjectSync.start()` over a
real git clone and a real test hub, not the packaged binary; I did not run the extension in VS Code.
`vscode-sync-experiment`: `tsc` (all three projects), `vitest run` 708 passed / 1 skipped, `npm run build` ok;
`ts-packages/quarto-git-epochs` vitest 518 passed.

Decided (left open by the plan):

- Step 1 writes `clean: false` with `writeRecord` directly (the queue's snapshot is empty until the restore ends, so a queue write would write an empty `files` map); `decidedHead` and `clean` are seeded after.
- `CloneSync` adapter `isDeciding` returns `deciding && !startingUp` for `Attachments.attach`, not `deciding || startingUp`: the startup decision attaches every file of a first run over an untouched disk, so counting it would set `diskRewritten` everywhere and mark an untouched file's dirty buffer stale. `markBufferStale` does use `startingUp`.
- A suspect attachment with an unchanged blob is not a candidate of the decision (row `-`): it may hold this peer's own interrupted write, so the GS-12d look-back in the ungated `reconcile` decides it, never row 2. Without this the GS-12d kill test ("look-back keeps the document and rewrites the disk") would detach the file.
- `this.blobs` is seeded from the restored attachments before `decide`, so an offline `git rm` is seen as a removal.
- `CloneState.decisions` (a completed-decision counter) and `CloneEnv.decided()` in the harness: the startup decision now fills `lastRows`, so about 20 existing tests that waited for `'a.qmd' in lastRows` wait for `e.decided()` instead; the scenario runner waits for a decision after the step.
- `kill-restart.test.ts` "a clean record ... the revert is a deletion" is rewritten: a revert to the commit while the extension was down is now row 2 (detach, the document keeps the edit). `CloneEnv.restart(between)` lets a test edit the record after the old engine's dispose (a second dispose rewrites it).
- `Attachments.restore` takes a null handle for a `doc: null` detached entry.
- `startClone` already assigned `this.clone` before `start()` (GS-13c-2a); nothing to change.
- Not done: no `restart-after-offline-edit.json` scenario (the runner has no restart step); the "a kill that beats the store" row test beyond GS-12a/12d's; reflog expiry is tested by emptying `.git/logs/HEAD` and asserting row 5 rather than spying `DecisionAction.reflog`; the null-doc test asserts no handle, no notice, and the kept entry, not a `loadDoc` spy; `void this.reevaluate()` after `gate.start()` was not added (the `reevalWanted` rerun in `decide` covers a re-evaluation requested during startup).


## Clears

[GS-18b](gs-18b-extension-reevaluation.md) waits for this plan (with GS-13c-1 and GS-17a).
[GS-23a](gs-23a-extension-cleanup.md) waits for it together with the other plans its frontmatter lists.
