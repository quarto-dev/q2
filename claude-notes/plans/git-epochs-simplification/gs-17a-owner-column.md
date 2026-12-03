---
title: 'GS-17a: Extension owner: the owner harness, row 6 flips (R2), the row 2 discard marker, and the origination record'
date: 2026-12-01
description: Builds the extension-owner test harness, then makes an extension-originated project's owner create a document from the disk text and flip the pointer at row 6 through attach(gen null), merge a row 2 discard with the git:discarded change message through mergeDisk, and write the version 2 startup record at origination (including each file's baseline), so the first start does not see a project with no record.
status: done
depends-on: [gs-14]
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-17a"
files: ["vscode-sync-experiment/src/core/clone/clone-harness.ts", "vscode-sync-experiment/src/core/clone/clone-sync.ts", "vscode-sync-experiment/src/core/project-sync.ts", "vscode-sync-experiment/src/core/origination/owner-writer.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-14](gs-14-catch-up-merge.md) (the decision calls `reconcile` ungated for every attached unbound file; the stash test
needs it, because file events are dropped while the gate is closed, defect V3) · **Branch:** `gs/17a-owner-column`.
**Split from the earlier GS-17** (decision AH): the subscription and display on the follower surfaces are
[GS-17b](gs-17b-follower-subscriptions.md). Through GS-14 this plan can use GS-1 (the `DISCARD_CHANGE_MESSAGE`
constant), GS-3a (`baselineKey`), GS-3b, GS-12a (`attach`, `detach`, the version 2 record), GS-12b, GS-12c (`mergeDisk`),
and GS-13a (`CloneSyncOptions.role`, `decide`, `lastRows`). It does not wait for GS-9: the marker is set here and shown
by GS-11 and GS-17b.

**Cut line.** This is the largest plan of the owner and follower group. If it does not fit one session, cut after the
row 2 item (checklist item 5) and move the origination record (item 6; item 7 is the gate) to a session of its own; nothing else in
the plan depends on the record. GS-16's first-start test reads the record, so GS-16 still waits for this whole plan.

## Goal

The extension folder that originated a project owns the pointer. At row 6 it creates a document from the disk text,
attaches the file to it unregistered, and flips the pointer, as the hub does (R2). A row 2 discard merges into the same
document as an ordinary edit carrying the change message `git:discarded`, so followers announce it
([contract, Discard marker](../../designs/git-epoch-registry-contract.md#discard-marker), decision AX); there is no
ephemeral message and no broadcast. Also, `originate` (`origination/originate.ts`) registers every file at its HEAD blob
with generation 0 and writes no startup record (no `writeRecord` anywhere but `clone-sync.ts`), so the first start sees
no record and under GS-16 would create a second document for every file.

**The owner column before this plan.** GS-13a adds `CloneSyncOptions.role` (default `'clone'`) and nothing passes
`'owner'` until this plan. An owner folder therefore runs the clone column in the interim: its row 2 detaches the file
with `NOTICE_STOPPED_SYNCING`, and its row 6 detaches and asks. No earlier test runs an owner, and the clone column for
an owner is not reachable by any test before this plan's harness exists.

## Tests first

All in `vscode-sync-experiment/src/core/clone/` (a new `owner-column.test.ts`) unless noted. Each fails today for the
reason given.

1. **The harness** (first, because every later test uses it): `makeCloneEnv(hub, files, { owner: true })` returns an
   environment whose `ProjectSync` has the owner role. Test: with `owner: true`, the decision after `git switch -m side`
   over a dirty `a.qmd` (the branch `side` changes `a.qmd`; row 6, the one decision of this plan that flips a file)
   writes the index's `files[path]` through the real `OwnerPointerWriter` (`env.pointerOf(rel)` changes); without the option,
   `ownerPointerWriter()` returns `NOOP_POINTER_WRITER` and the pointer stays. Fails: the option does not exist.
2. **`isOwner()`**: the folder whose `ownerId` equals the index's `owner` key is the owner and gets the owner column; a
   second clone with the same user (another folder id) is not. Fails: no such helper.
3. **R2, row 6**: an owner whose dirty checkout reaches row 6 creates a document from the disk text and flips the
   pointer; the new document is unregistered. Assert: `env.pointerOf(rel)` is the new document; the attachment is
   `{ blob: <HEAD blob>, gen: null, state: 'attached' }` with a baseline (`key` of the disk text, `heads` of the created
   document), and no registry key exists for the new document. A second decision with the same state, even a bare
   `git add`, is neither row 5 nor row 6 again and creates no second document (without a baseline the owner would
   create and flip on every decision, defect V2). Run the same case with a dirty editor buffer whose text differs from
   the disk: the new document holds the **disk** text, not the buffer's (decision BB: row 6 and Create take the disk
   text), and the baseline still exists. A clone peer (role `'clone'`) at the same state creates no document, detaches,
   and asks. Fails: the owner column does not exist.
4. **Row 2, unbound file**: `git stash` on a synced, unbound, dirty file merges the deletion into the **same**
   document (same document id, text equal to the disk). Capture `before = A.getHeads(handle.doc())` and assert that
   `A.getChangesMetaSince(handle.doc(), before)` holds exactly one change, whose `message` is `DISCARD_CHANGE_MESSAGE`
   and whose `time` is greater than 0 (`mergeDisk` passes `time` itself when a message is set, GS-12c). Assert that `events.jsonl` has one `discarded` line for the
   path. An ordinary edit merged at row 1 carries message `null`. A clone peer (not the owner) at the same state
   detaches and writes no marker. Fails: the owner's row 2 does not exist.
5. **The marker on a steady-state revert** (the deletion rule itself, P2, is owned and tested by GS-12d; this plan
   owns the marker): the document holds "abc"; a disk edit to "abcX"
   merges at row 1; the owner then runs `git stash`, so the disk returns to "abc". The decision's row 2 merges the
   deletion (the document ends "abc") and the change carries the marker. Without the rule, a guard that skips a disk
   equal to an earlier text would leave "abcX" and later write it back over the stash. Fails today for the same
   reason as test 4.
6. **Origination record** (`origination/originate.test.ts`): after `originate` on a git folder, the version 2 record
   holds `head` (the selection's HEAD), `clean: true`, and one `files` entry per shared file: `doc` (the index's
   `files[path]`), `blob` (the HEAD blob, also for a dirty file), `gen: 0`, `state: 'attached'`, and a `baseline` whose
   `key` is `baselineKey` of the bytes the document was created from and whose `heads` are the created document's heads
   (this is the baseline assertion that GS-20a deliberately does not make). The record is written after the repo flush:
   the test passes `OriginateInput.makeRepo` (the seam added below) a `Repo` whose storage adapter is wrapped to log
   each `save`, and asserts that every created document's save was logged before the record file appeared (decision BJ). A file with a `filter` or `ident` attribute
   (GS-20a leaves its `blob` off the `PublishFile`) has `blob: null`, `gen: null`, and still has a baseline, because the
   extension keeps a baseline for every file it syncs (decision AE). A plain folder (mirror mode) writes no record. The
   first start in GS-16 reads this record; here assert only its contents. Fails: `originate` writes no record.

## Checklist

- [x] **The owner harness (F-109)**, in `vscode-sync-experiment/src/core/clone/clone-harness.ts`. `makeCloneEnv` builds a
  clone today (`meta.ownerId` unset, no `owner` key in the index, `ownerPointerWriter()` returns the no-op writer) and
  `HeadlessOwner` is a doc-level fake. Add:
  - `EnvOptions.owner?: boolean`. When true, before `sync.start()`: pick `ownerId = 'owner-' + randomUUID()`, call
    `await other.setOwner(ownerId)`, and rewrite the clone's `project.json` with `writeProjectMeta(clone, { ...meta, ownerId })`.
    Do not pass `pointer` unless the caller gave one, so `ProjectSync.ownerPointerWriter()` returns a real
    `OwnerPointerWriter` (`core/origination/owner-writer.ts`). `restart()` rebuilds the `ProjectSync` the same way.
  - `OtherPeer.setOwner(ownerId: string): Promise<void>`: `this.index.change((d) => void ((d as { owner?: string }).owner = ownerId))`, then `await this.flush()`.
  - `OtherPeer.pointer(path: string): string | undefined`: the document id the index lists at `path` as this peer sees it
    (`asString(this.index.doc()?.files[path])`, undefined when absent).
  - `CloneEnv.ownerId?: string` and `CloneEnv.pointerOf(rel: string): string | undefined`, a thin wrapper of
    `other.pointer(rel)` (tests poll it with `waitFor`, since the pointer reaches the other peer through the hub).
  GS-4's `expect.pointer` ("checked only when the harness has an owner") reads `pointerOf`; GS-15, GS-16, and GS-18b
  reuse the harness. Test 1 pins it.
- [x] **`isOwner()` (F-110).** In `ProjectSync` (`project-sync.ts`), extract the comparison that `ownerPointerWriter()`
  makes today (near line 229: `this.meta.ownerId` set, the index has an `owner` key, and `asString(owner) ===
  this.meta.ownerId`) into `private isOwner(): boolean`, use it in `ownerPointerWriter()`, and pass
  `role: this.isOwner() ? 'owner' : 'clone'` where `startClone()` (near line 199) builds the `CloneSync`
  (`CloneSyncOptions.role` comes from GS-13a, which never passes `'owner'`). `originate` constructs no `CloneSync`, so
  neither it nor the extension entry passes the role. This plan alone adds `isOwner()`; GS-17b (which waits for this
  plan) reuses it for its owner-off switch.
- [x] **Row 6 through `attach` (`decide()`).** Row 6 is a branch of `decide()`'s per-file dispatch (GS-13a), not of `enact`.
  In the owner column, the row 6 branch creates the document from the **disk text**
  (`CloneHost.createDoc(rel, disk)`, which GS-12a makes read the disk, never a dirty buffer) and calls
  `this.h.attach(rel, fresh, { blob: headBlob, gen: null, write: false })`. `attach` replaces every field of the
  attachment at once, so whatever the file had for its previous document cannot survive, and its step 4 records the
  baseline because the document was created from the disk. The pointer batch gets a flip to the new document
  (`owner-writer.ts` carries it), and the event is `seeded`.
- [x] Widen `CloneEvent` (`clone-sync.ts` near line 49, an `Extract` of `EventKind`: `switched`, `detached`,
  `reattached`, `held`, `reset`, `retired`, `moved-forward`) with `seeded` and `discarded`. `ProjectSync.logEvent`
  (near line 382) takes `CloneEvent` and needs no other change. (GS-23a later removes `held`, `reset`, and `retired`.)
- [x] **Row 2 through `mergeDisk`.** Row 2 is a branch of `decide()`'s per-file dispatch (GS-13a), not of `enact`. In the
  owner column, the row 2 branch for an unbound file calls
  `const r = await this.mergeDisk(rel, { message: DISCARD_CHANGE_MESSAGE })` (`CloneSync.mergeDisk`; GS-12c pins
  `mergeDisk(rel, o?: { message?, noBaseline?: 'merge-at-current' | 'skip', backstop?: boolean }): Promise<MergeResult>`
  with `MergeResult = { outcome: MergeOutcome; heads?: UrlHeads }` and `MergeOutcome = 'merged' | 'merged-at-current' |
  'unchanged' | 'skipped-equal' | 'no-baseline' | 'backstop'` (GS-12c owns the list); the call uses the defaults
  `noBaseline: 'skip'` and `backstop: false`, and a `message` also passes `time` and skips the recent-state look-back
  (decision BH); it is the core of `reconcile`; `DISCARD_CHANGE_MESSAGE` is exported from the shared package by GS-1). It forks at the baseline's heads with
  `handle.changeAt(heads, fn, { message })`, as the contract's recipe says, so the deletion is an ordinary edit at the
  baseline, never a recent-state skip. When `r.outcome === 'merged'` (a change was committed), log one `discarded` event
  for the path, and only then; `'unchanged'` (`changeAt` returned `undefined`, a no-op) and `'skipped-equal'` make no change and no
  event; `'no-baseline'` is logged and the file is left for the next decision. The decision's later
  `reconcile(rel, { ungated: true })` for every attached unbound file the decision did not drop (GS-14) then finds the disk equal to the document
  and writes nothing. There is no send step: no `sendDiscarded`, no `CloneHost` broadcast, no `Presence` message.
  `owner-writer.ts` is not involved at row 2, because the owner writes no pointer change there. The bound-file case is
  GS-15's (it calls the same `mergeDisk` with the same message).
- [x] `origination/originate.ts`: add the test seam `OriginateInput.makeRepo?: (dir: string) => Repo` (default
  `(dir) => makeRepo(dir, null)`, which is what `buildOffline` calls near line 87 today), so a test can hand `buildOffline`
  a `Repo` over a wrapped `NodeFSStorageAdapter`. `originate` passes its input through unchanged.
- [x] `origination/originate.ts` (`buildOffline`, near lines 80 to 135) writes the version 2 record for a git
  selection. After creating each document, take `heads = handle.heads()` (a `UrlHeads`) and
  `key = baselineKey(bytes, f.binary)` (`@quarto/quarto-git-epochs/baseline`, GS-3a; the bytes are the ones the document
  was created from, so the disk equals the document by construction). Call GS-12a's `writeRecord(dir, { head:
  selection.head, clean: true, files })` with, per file, `{ doc, blob: f.blob ?? null, gen: f.blob ? 0 : null, state:
  'attached', baseline: { key, heads }, pending: null }`. Skip the record when `selection.head` is null or the
  selection is not git. Write it right after the `await repo.flush()` that `buildOffline` already ends with (near line
  134), so the recorded heads are in the document store before the record names them (decision BJ). An interruption
  between the flush and the record write leaves a bound folder with no record; the first start then reads it as no
  record (GS-16), a narrow window that costs a second document only for a dirty file (row 6). The sidecar entries (`entries[registryKey(f.path, f.blob, doc)] = 0`, near line 117)
  keep their rule: a file with no `blob` gets none.
- [x] **Re-enable the owner test** `core/origination/owner-writer.test.ts` near line 191 ("reset --hard after a browser
  edit makes a new doc from disk, retires the old entry, and re-points in one change"), which GS-13a skips with
  `it.skip` and a comment naming this plan, because an owner runs the clone column until this plan. Rewrite it for the
  new behavior: the owner's row 2 (the `reset --hard` over a synced, unbound, dirty file) is an ordinary edit that merges
  the deletion into the **same** document with the `git:discarded` marker (R2), so the pointer does not change, no new
  document exists, and no entry is retired; the row 6 flip is covered by test 3. Remove the `it.skip` and the comment.
  GS-23a's removal list does not delete this test.
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck (`tsc --noEmit`, `-p e2e`, `-p demo`).

## Out of scope

A kill between the `await repo.flush()` and the record write leaves a bound folder with no record. GS-16 reads that as no
record (row 5 for a clean file, row 6 for a dirty one), a narrow window that the contract lists with its accepted gaps
(decision BJ); `originate` does not close it.

The subscription and display on follower surfaces (GS-17b), the browsers' display (GS-11), the hub's marker (GS-10),
the owner's row 2 for a bound buffer (GS-15), and the startup restore from this record (GS-16). A JavaScript owner's
marker reaching a real hub's followers is not measured here: GS-17b's live check and GS-25c's scene cover it.

## Notes from the run

Decided (left open by the plan):

- `CloneState` gained a diagnostic `role` field so test 2 can assert the column; nothing else reads it.
- Row 2 for the owner skips a file with a bound buffer (`h.isBound`), since the bound case is GS-15's; only unbound files take `mergeDisk`.
- `seedRow` re-reads the disk immediately before `createDoc` (decision BB: the disk text, never a buffer), falling back to the decision's read when the file vanished.
- `ScenarioExpect.pointer` is a per-path map in the shared fixtures (the runner's type said a bare string, so its check had never run); the runner now types it as a map and checks it only when the harness has an owner (`env.ownerId`), and starts an owner env when a scenario lists the `owner` peer.
- `originate` writes the record only for a git selection with a `head`; `pending` is `null`.

End-to-end evidence (vitest drives the real `ProjectSync` over real git repositories and a test hub; no browser or VS Code run):
`npx vitest run src/core/clone/owner-column.test.ts src/core/origination/originate.test.ts src/core/origination/owner-writer.test.ts` ->
owner `git switch -m side` over a dirty file creates an unregistered document from the disk, the other peer's index lists it at the path; `git stash` merges one change with message `git:discarded` into the same document and `events.jsonl` has one `discarded` line; the record file after `originate` holds `head`, `clean: true`, and per-file `doc/blob/gen 0/attached/baseline`. Output inspected. Full suite: 62 files, 625 passed, 1 skipped; `tsc --noEmit` for the package, `-p e2e`, `-p demo` clean; `cargo xtask lint` clean.

Snapshots: none.

## Clears

[GS-15](gs-15-keystrokes-during-pause.md) can start once GS-13c-2b and GS-14 are also done.
[GS-17b](gs-17b-follower-subscriptions.md) also waits for this plan (`isOwner()` and the owner harness). [GS-16](gs-16-extension-startup.md) also waits for this plan (its first-start test reads the record `originate`
writes), and so does [GS-18b](gs-18b-extension-reevaluation.md) (its V2 test needs the row 6 document this plan creates
and the owner harness), with GS-13c-1 and GS-16. GS-23a waits for it with GS-9, GS-12d, GS-12e, GS-13c-2c, GS-14,
GS-15, GS-16, GS-17b, GS-18b, and GS-22.
