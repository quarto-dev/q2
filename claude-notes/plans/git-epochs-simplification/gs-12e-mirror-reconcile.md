---
title: 'GS-12e: Extension: mirror mode on reconcile and attachments, and the old four functions deleted'
date: 2026-12-02
description: 'Moves mirror mode onto the Attachments store and the Reconciler that clone mode uses (mode-neutral: attachments with blob null, gen null, and no baseline, no pairBound, no gate, an absent file is written rather than skipped, every merge at the current document through noBaseline merge-at-current, and the edited-offline event logged from the MergeResult), then deletes mergeDiskIntoDoc, onDocChange, onDiskChange, and writeDoc, so the extension has one disk-to-document merge path; changes the mirror tests that pin the old paths.'
status: done
depends-on: [gs-12c]
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-12e"
files: ["vscode-sync-experiment/src/core/mirror-reconcile.test.ts", "vscode-sync-experiment/src/core/project-sync.ts", "vscode-sync-experiment/src/core/project-sync.test.ts", "claude-notes/plans/quarto-rules-scss-audit-investigation/img.png", "vscode-sync-experiment/src/core/editor-only.test.ts", "vscode-sync-experiment/src/core/clone/record.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-12c](gs-12c-merge-disk-at-baseline.md) (`Reconciler`, `mergeDisk`, and the clone-mode routing; GS-12a's store comes
with it) · **Branch:** `gs/12e-mirror-reconcile`.

## Goal

Decision AZ ([design note](../../designs/git-epochs-one-attachment-reconcile.md) section 5, "Mirror and editor-only").
After GS-12c, clone mode merges and writes through `reconcile`, and mirror mode still runs the old four functions in
`project-sync.ts`: `mergeDiskIntoDoc` (near line 474), `onDocChange` (near line 632), `writeDoc` (near line 652), and
`onDiskChange` (near line 660). Leaving them for mirrors would keep two merge paths, which is what this redesign removes
(settled question 1). This plan runs mirror mode on the same `Attachments` and `Reconciler`, and deletes the old
functions **only after** both modes use `reconcile`. Editor-only mode writes no disk, has no attachments, and keeps
`EditorGate` and the binding's `reconcile()` unchanged.

## Mode-neutral differences

The `Reconciler` (GS-12c) gains two constructor options, and `Attachments` (GS-12a, whose constructor already ends with
`writeHooks?`) gains a fifth argument, so one rule serves both modes:

```ts
// reconcile.ts, added to the Reconciler's constructor argument
mode: { absentDisk: 'skip' | 'write'; warnNoBaseline: boolean }
// clone: { absentDisk: 'skip', warnNoBaseline: true };  mirror: { absentDisk: 'write', warnNoBaseline: false }
// attachments.ts, a fifth constructor argument
o?: { baselines: boolean }       // default true; a mirror passes { baselines: false }: setBaseline is a no-op and `baseline` stays null
```

`absentDisk: 'write'` is a branch before step 1 of the rule: when the disk file is absent, `reconcile` **writes** the
document instead of returning:

```text
D = read disk
if D is absent:
  if mode.absentDisk == 'skip': return                                  (clone: sparse checkout, RF5)
  Attachments.writeWithIntent(rel, handle); return                      (mirror: a missing file is written; its setBaseline is a no-op)
```

This keeps the behavior that `project-sync.test.ts` pins at "rewrites a
file that is missing on disk when its doc changes" (the code comment near `project-sync.ts` line 630 says "PINNED"). A
mirror has no gate, so `gateClosed` is `() => false` and nothing is ever deferred; its attachments have `blob: null` and
`gen: null`, and **`baseline: null` always** (decision BV): `Attachments` is built with `{ baselines: false }`, so neither
`attach`, step 1, nor step 6 records one, and a mirror has no `pairBound`. Every mirror merge therefore calls `reconcile`'s
ordinary pass with `noBaseline: 'merge-at-current'` (and `backstop: true`, which a mirror host answers with `false`), the
silent (`warnNoBaseline: false`) fallback that reproduces today's `updateText` against the current document. There is no
fork at a stale baseline, so a mirror with an open buffer cannot double the text the binding already carried into the
document (test 8); step 1 (disk equals document) is what recognizes the echo of its own write.
`reconcile` and `mergeDisk` report their outcome through `MergeResult` (GS-12c): the mirror logs the `edited-offline` event
from it. `reconcileDisk` (the startup pass, near line 459) calls `reconcile(rel)` and logs `edited-offline` for the file when
the result is `'merged'` or `'merged-at-current'`; this keeps the two assertions at `project-sync.test.ts` near lines 144
and 147 (`a.qmd` and `img.png`) passing. The live dispatchers (below) do not log it, as today's `onDiskChange` does not.
Every mirror attachment is `attached`, never `detached`, and the mirror's host answers `staleBlob` with `false`, so the
stale-blob guard (decision BF) and the write-time gate re-check (decision BO, whose gate is `() => false`) never fire.
The disk-equality re-check of decision BO still runs before a mirror's write.
`Attachments` depends on an interface rather than the class so that a mirror writes no record:

```ts
// record.ts
export interface RecordSink { request(): Promise<void>; flush(): Promise<void>; kill(): void }   // RecordQueue implements it
export const NO_RECORDS: RecordSink;                                                              // mirror: resolves at once, writes nothing
```

## Tests first

In `vscode-sync-experiment/src/core/mirror-reconcile.test.ts` and in `project-sync.test.ts` (see them fail where noted):

1. **A mirror disk edit merges at the baseline.** A remote edit R reached the document after the last sync; the user's disk
   edit E was made against the older text. The document ends with both and the disk is rewritten with the merged text.
   **Fails today:** `onDiskChange` runs `updateText` against the current document and reverts R.
2. The existing pinned cases still pass **through `reconcile`**: "writes a changed (unbound) file into its doc, and ignores
   the echo of its own write" (near line 218 of `project-sync.test.ts`: the echo is `skipped-equal`, with no `lastWritten`
   state), "rewrites a file that is missing on disk when its doc changes" (near line 323: `absentDisk: 'write'`),
   "overwrites the disk file when an index entry changes its doc id" (near line 312: the swap writes through
   `attach(write: true)`), and "folds offline disk edits into the docs, removes entries for missing files, adds new
   files" (near line 126: `reconcileDisk` calls `reconcile`). Change each only as far as the path it pins moved: the
   assertions on document and disk text stay.
3. `prefers the open buffer text over the disk text for a created file` (near line 201) stays as it is: the mirror's
   `createFromDisk` is unchanged (only clone mode's `createDoc` takes the disk text, GS-12a).
4. A mirror writes no `.quarto-hub/git-epochs.json`, and a mirror attachment has `blob === null`, `gen === null`, and
   `baseline === null` after `attach`, after a `skipped-equal` pass, and after a step 6 write (`ProjectSync.attachmentOf`
   reads the mirror's store as it reads the clone's).
5. A binary file's disk event in a mirror now replaces the document's content at the baseline, as the startup merge does;
   today `onDiskChange` returns for a non-text document. This is a behavior change that Gordon confirmed on
   2026-12-02 (decision BS): the last writer wins for a binary file. Its first expression is `reconcile` step 5 for a
   binary document, and the test asserts the document's content equals the new bytes and the disk is untouched.
5a. **A binary disk event with unchanged bytes produces no document change.** `touch` a binary file in a mirror (new
   modification time, same bytes): the baseline key compares bytes, so `reconcile` returns at step 1 and the
   document's heads do not change. It guards decision BS against churn from timestamp-only events.
6. Editor-only mode: no `Attachments` and no `Reconciler` exist (`editor-only.test.ts` stays green, unchanged).
7. A grep test (a vitest case that reads `project-sync.ts`): it contains none of the four deleted function names.
8. **A mirror with an open buffer that saves, closes, and then gets a disk event does not double.** In a mirror (the setup
   of `project-sync.test.ts` near line 163): open the buffer for `a.qmd` on `A\n` so it binds, `host.buffers.type(abs,
   'A typed\n')`, then a remote edit through the seeder's handle (`h.change`, as that test does) appending `remote\n`, and wait
   until the buffer shows it; `host.buffers.save(abs)` (GS-12b's `save`, which writes the buffer text to the disk and fires
   the watcher), `host.buffers.close(abs)`, then an external disk edit that appends `ext\n` to the saved text with the
   watcher's `change` event. The hub's document ends `A typed\nremote\next\n`, with `typed`, `remote`, and `ext` each
   once, and the mirror attachment's baseline is `null` throughout. It fails if a mirror keeps a baseline from before the
   typing, because a fork there applies the typing a second time.
9. The mirror's `edited-offline` event comes from the `MergeResult`: the two assertions of `project-sync.test.ts` near lines
   144 and 147 stay green, and a live disk edit (no startup pass) logs none.

## Checklist

- [x] Record the confirmation (decision BS, Gordon, 2026-12-02): mirrors merge binary disk events, so a disk change to
  a binary file replaces the shared document's content (the last writer wins), where today `onDiskChange` ignores it.
  The dispatcher keeps no early return for non-text documents. The user guide ([GS-26](gs-26-docs.md)) states the
  behavior.
- [x] Write tests 1 to 9 and 5a and see them fail (test 7 fails until the deletion; tests 1 and 8 fail today or without the
  null-baseline rule).
- [x] `reconcile.ts`: the `mode` option and the absent-disk branch (`absentDisk: 'write'`); `record.ts`: `RecordSink` and
  `NO_RECORDS`; `attachments.ts`: depend on `RecordSink` and take the fifth argument `{ baselines: false }`, under which
  `setBaseline` returns at once.
- [x] **The mirror host.** `ProjectSync` has no methods of its own that implement `AttachHost` or `ReconcileHost`: the
  clone's members are inline in `cloneHost()` (`project-sync.ts` lines 235 to 290). Add a named method `mirrorHost()` that
  returns one object (built once) that implements `AttachHost` (GS-12a), `ReconcileHost` (GS-12c), and `IntentWriter`, with exactly
  these members, under the names and signatures those plans declare: `switchTo(rel, handle, { writeDisk })` (the track path:
  untrack the old handle, send `moved`, track the new one; the same body as the clone's), `readDisk` (shared with
  `cloneHost()`; extract it to a private method both use), `markBufferStale` (a no-op: a mirror never goes inert),
  `noteDiskRewritten` (a no-op, since nothing reads `diskRewritten` in a mirror), `isDeciding` (`false`), `hasBuffer`
  (`this.host.buffers.getText(abs) !== null`), `writeDoc(rel, doc: FileDoc)` (`writeFileDoc(this.root, rel, doc)`), `isBound`
  (`ProjectSync.isBound`), `backstop` (returns `false`), `staleBlob` (returns `false`), `requestDecision` (a no-op), and
  `setInert` (until GS-23a removes it from `AttachHost`).
- [x] `ProjectSync` (mirror mode only): construct `Attachments` (`new Attachments(this.mirrorHost(), NO_RECORDS, this.mirrorHost(), undefined, { baselines: false })`: host, no records, the mirror host as the
  `IntentWriter`, no write hooks, and no baselines) and a `Reconciler` (host: `this.mirrorHost()`, mode `{ absentDisk: 'write', warnNoBaseline: false }`). `ProjectSync.attachmentOf` reads this store in a mirror and `CloneSync`'s in a clone. Every place that tracks a handle in mirror mode attaches it: the `start()` loop
  (near lines 112 to 117, before `reconcileDisk`), `syncIndex`'s new entries (near lines 534 to 538, `write: true`),
  `rebind` (near lines 618 to 628, the swap, `write: true`), and `createFromDisk` (near line 700, `write: false`). A helper
  `attachMirror(rel, handle, { write })` calls `attachments.attach(rel, handle, { blob: null, gen: null, write })`, and
  `track`/`untrack` keep registering listeners and bindings for every mode (`handles` stays: editor-only has no
  attachments).
- [x] Route mirror events to `reconcile`: `reconcileDisk` (near line 459) calls `reconciler.reconcile(rel)` in place of
  `mergeDiskIntoDoc` and logs `edited-offline` from the returned `MergeResult` (above); the doc-change listener installed by `track` (near line 343) and the watcher's change callback
  (near line 154) call `reconcile` for clone and mirror alike. The two entry points keep the checks that are not part of
  the rule and become thin dispatchers named `dispatchDocChange(rel)` and `dispatchDiskChange(abs)` (they hold the clone's
  detached branch, `isInert` then `maybeReattach`, and the `writesDisk` and `isBound` tests). Each dispatcher routes to
  `this.clone.reconcile(rel)` when `this.clone` is set (always in clone mode, because GS-12c assigns it before `start()`)
  and to the mirror's `Reconciler` otherwise.
- [x] **Delete the old four functions** (`mergeDiskIntoDoc`, `onDocChange`, `onDiskChange`, `writeDoc`) and every
  remaining caller: `CloneHost.writeDoc` (GS-12c) becomes `writeFileDoc(this.root, rel, doc)` in `cloneHost()`; the
  `switchTo` body and `rebind` no longer call a `writeDoc`. Remove the stale "PINNED by project-sync.test.ts, gated by
  GE-10" comment at the old `onDocChange` and put its sentence on the `absentDisk: 'write'` option.
- [x] Update the three pinned tests of test 2 only as far as the moved path requires, and say which in "Notes from the
  run".
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck, plus the e2e specs that run a mirror
  (`vscode-sync-experiment/e2e`) if the environment has them (say in "Notes from the run" whether they ran).

## Out of scope

Persisting mirror baselines (a mirror keeps them in memory; a persistent hub or a mirror record is out of scope, decision
BB). Clone-mode recovery (GS-12d). Removing `switchTo`, `setInert`, `snapshot`, and the old catch-up (GS-23a).

## Notes from the run

Gate: `npx vitest run` in `vscode-sync-experiment` (57 files, 561 passed, 1 skipped) and `npm run typecheck`. The
Playwright e2e specs (`vscode-sync-experiment/e2e`) did **not** run: they need a VS Code host and are expected red until
GS-25a to GS-25c. Eight new tests are in `src/core/mirror-reconcile.test.ts`; before the change, four failed (the
attachment shape, the binary event, test 8's baseline assertion, and the grep test).

Decided where the plan left a conflict (each is a deviation from the text above, for the owner to confirm):

- **A mirror's document change writes; it does not run the merge.** With no baseline (decision BV), `merge-at-current` on
  a document change would merge the older disk text into the document and revert the change that just arrived. So the
  mirror's doc-change dispatcher calls `reconcile(rel, { writeOnly: true })` (step 6 and the absent-file branch only).
  Disk events call the full `reconcile`. The queue coalesces: a batch holds `writeOnly` only while every trigger is one.
- **Test 1 cannot hold as written.** It needs a baseline to fork at the older text, which BV forbids and test 8 depends
  on. It is replaced by "a disk edit merges at the current state and the disk is left alone", plus a test that a hub edit
  reaches the disk and is not reverted. A mirror still loses the user's disk edit E when R overwrites the file before the
  watcher reports E, as today.
- **`absentDisk: 'write'` applies to document changes only.** A disk event for an absent file could race the file's
  deletion and would resurrect it, so the branch needs `writeOnly`.
- **`reconcileDisk` calls `mergeDisk`, not `reconcile`.** `reconcile` skips a file whose buffer is bound, and the old
  startup merge did not. `mergeDisk` with `noBaseline: 'merge-at-current'` returns the `MergeResult` the log uses.
- **Mirror tracking goes through `attach`.** `attachMirror` replaces `track` in the start loop, `syncIndex`, `rebind`, and
  `createFromDisk`; `switchTo` (via the shared `switchTrack`) does the untrack and track, so the store entry exists before
  the first document-change event. `untrack` marks a mirror attachment `removed` only when it still holds that handle.
- **Pending is cleared without a record.** With `baselines: false`, `setBaseline` sets `pending = null` and returns.
- The pinned tests of test 2 needed no change: they pass as they are.

Watch: the document's `hash` field. The reconciler's binary merge writes `diskBaselineKey` (`sha256:<hex>`), where
`createFromDisk` and the old startup merge wrote plain hex. A mirror binary edit now carries the prefixed form. The
content bytes are right; if the hub client reads `hash`, normalize it in `Reconciler.change`.

## Clears

[GS-23a](gs-23a-extension-cleanup.md) waits on this plan with its other predecessors.
