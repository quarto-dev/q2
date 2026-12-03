---
title: 'GS-12d: Extension: recovery after an unclean start (the clean flag, suspect, pending resolution, and the look-back)'
date: 2026-12-02
description: 'Restores an attachment from a version 2 record entry, resolves a persisted write intent against the disk and validates it before adopting it, marks every file suspect after a start whose record says clean is false, and adds the recent-state look-back (the current heads and the last 50 changes) to a plain reconcile of a suspect file only (never to a merge with a message), with the kill-and-restart tests, the store-flush-window test, and the steady-state stash regression (P2).'
status: done
depends-on: [gs-12c]
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-12d"
files: ["vscode-sync-experiment/src/core/clone/recovery.test.ts", "vscode-sync-experiment/src/core/clone/clone-sync.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-12c](gs-12c-merge-disk-at-baseline.md) (`reconcile`, `mergeDisk`, the intent write, and the record cost) ·
**Branch:** `gs/12d-unclean-start-recovery`.

## Goal

Decisions AP and AW, [design note](../../designs/git-epochs-one-attachment-reconcile.md) sections 1.4 and 1.5. A kill
can leave the disk and the record disagreeing: the write intent (`pending`) is persisted before each document-to-disk
write, and the look-back for a disk that equals an earlier document state runs **only** for a file marked `suspect`
after an unclean start, and only in a plain `reconcile` (decision BH: a `mergeDisk` with a `message`, the owner's row 2,
skips it; the look-back guards the peer's own interrupted write, which the write intent already makes exact). In steady
state a disk that returns to an earlier text is a deletion: an owner's `git stash`,
`git restore`, or `git checkout <rev> -- file` merges at the baseline as a deletion, which the always-on guard of the
earlier GS-12c would have swallowed and then written back (defect P2). This plan owns the steady-state rule (a disk revert after a merged edit deletes); [GS-17a](gs-17a-owner-column.md) owns the discard marker. The loader that restores attachments is `Attachments.restore`, this plan's.

**Accepted gaps** (the contract lists them). A user's external undo-and-save made while the extension was down, on a
suspect file, reads as the peer's own earlier state: the look-back matches it, merges nothing, and step 6 writes the
document's text back over the undone text (decision BH). The look-back also searches a **prefix list** of states, and
when concurrent changes interleave, the forked state `H'` of an interrupted merge may not be one of them; the look-back
then misses it and the disk merges at the baseline (rare; the prefix list stays).

## New names

```ts
// vscode-sync-experiment/src/core/clone/recovery.ts (new)
/** The heads of the current document, then the heads after each of the last `n` changes, newest first (at most n + 1 entries). `UrlHeads`: the hex of the metadata is encoded once, here. */
export function recentHeads(handle: DocHandle<FileDoc>, n: number): UrlHeads[];
/** The first of `recentHeads(handle, limit)` whose text key equals the disk's baseline key, or null. Stops after `budgetMs` (logged). */
export function lookBack(handle: DocHandle<FileDoc>, disk: DiskContent, o: { limit: number; budgetMs: number; log: (l: string) => void }): UrlHeads | null;
/** The restart table of design note 1.4. */
export function resolvePending(
  a: { baseline: Pair | null; pending: Pair | null },
  diskKey: string | null,        // diskBaselineKey of the disk, null when absent
  usable: (p: Pair) => boolean,  // the heads are in the document's history and the text at them hashes to the key
): { baseline: Pair | null; suspect: boolean };
// attachments.ts (GS-12a's class), new:
Attachments.restore(rel: string, entry: RecordEntry, handle: DocHandle<FileDoc>, o: { diskKey: string | null; clean: boolean }): Promise<void>;
// constructor: `new Attachments(host, records, writer, writeHooks?)` (GS-12c added `writer`); `writeWithIntent` calls the hooks
// a test seam beside the other clone options, passed through `CloneSync` to the `Attachments` constructor and reaching the
// engine through GS-12a's `makeCloneEnv` spread of `options.clone`:
//   SyncOptions.clone.writeHooks?: { beforeDiskWrite?(rel: string): Promise<void>; afterDiskWrite?(rel: string): Promise<void> }
```

**`recentHeads`.** The heads of a prefix of the history are not just the last change's hash when branches are
concurrent. `A.getChangesMetaSince(doc, [])` returns every change's metadata (`hash`, `deps`, `time`, `message`) in
causal order, so the heads after change `i` are computed incrementally (a set: remove the change's `deps`, add its
`hash`), starting from the state after the first `len - n` changes. The newest entry is the current heads. Each state's
text then comes from `handle.view(heads)` (`docKeyAt` from GS-12a), at a cost proportional to the history, so the cost is
capped twice: at most `limit + 1 = 51` states and `budgetMs = 2000` per file (a file whose look-back is cut off is treated
as no match, with a log line). The look-back runs for a suspect file only, so the steady-state cost is zero. **Measure**
it once on a document with 5,001 changes and report it in "Notes from the run" (the spike measured only the metadata call).

**`resolvePending`** (design note 1.4, the table):

| The disk's key equals | Result |
|---|---|
| `pending.key`, and `usable(pending)` | The write landed: `baseline = pending`, `suspect = false` for this purpose |
| `pending.key`, but `pending` is not usable | The store lost the changes behind `pending` (decision BJ): drop `pending` and leave the file with **no usable baseline** (`baseline = null`, `suspect = true`), as the contract says |
| `baseline.key` | The write never happened: drop `pending`, keep the baseline |
| Neither (or the disk is absent) | Drop `pending`, keep the baseline, `suspect = true` |

An entry with no `pending` returns the baseline unchanged. The validation in the first two rows is the BJ fix: a kill
between the record write and the document store's flush leaves heads in the record that the store lacks, and adopting
such a `pending` would make the baseline unusable. A rejected `pending` leaves `baseline = null`: the old baseline is not
kept, because the store that lost the `pending` heads may have lost changes behind the old baseline too. The file then
takes the no-baseline path (an ungated pass skips it, an ordinary `reconcile` merges at the current state, a decision
takes row 5 or 6), and the lost change comes back from the sync server. The window itself is an accepted gap: the peer does not flush the store before every baseline commit (that would add a
disk write per reconcile write); it flushes at `dispose()`. An owner whose baseline heads the store lacks has an unusable
baseline and may take row 6, a new document and a pointer flip for all followers, and no text is lost. `restore` builds the attachment from the record entry with
`handle`, `state` from the entry, `bufferStale = false`, `noticed = false`; it checks the baseline before use (the heads
are in the history, and the text at the heads hashes to the key: `usableBaseline` of GS-12a; a failed check sets
`baseline = null`); it calls `resolvePending` with the same check as `usable`; and it sets `suspect = !o.clean ||
resolved.suspect`. The unclean flag is `record.clean === false`; `dispose()` writes `true` (GS-12a). `restore` runs in
`attach()`'s order: set the attachment in the map, call `host.switchTo(rel, handle, { writeDisk: false })`, which
untracks any old handle and tracks this one (GS-12a's `AttachHost` has no separate `track`; `switchTo` is the track
path, and it binds an open buffer), and then bind. A restored attachment that skipped `switchTo` would have no document
listener and no binding.

**In `reconcile`** (GS-12c's rule), step 3 is: when `a.suspect`, no `message` was passed (decision BH), `a.baseline !=
null`, and the disk differs from the baseline's text, `heads = lookBack(...)`; on a match `setBaseline(key(D), heads, D)`
and **nothing is merged** (the disk is an earlier state of the document, so the write that would have updated it never
landed); the pass continues to step 6, which writes the document's text over the stale disk. A `mergeDisk` with a
`message` (the owner's row 2, after an unclean start) skips the look-back: the look-back would find the stashed-away text
among the recent states, merge nothing, and let step 6 write the document back over git's clean tree, which undoes the
discard. A file with `baseline == null` keeps the accepted fallback of GS-12c.

**When `suspect` clears.** `a.suspect` is cleared at the end of the **first completed `reconcile` pass** for the file,
match or not, so every later pass in the run follows the steady-state rule; at `attach()`, because an attach seeds a
fresh baseline from the disk; and at `detach()`. A decision-called `mergeDisk` does **not** count as the first pass: it
either skipped the look-back (a `message`) or never ran it (the decision's defaults), so the flag survives until a plain
`reconcile` has run.

The two hooks of `writeHooks` (`beforeDiskWrite` and `afterDiskWrite`) are called by `Attachments.writeWithIntent`, around
the write of step 6 and the write of `attach(write: true)`; they reach `Attachments` through its constructor, which
`CloneSync` fills from `SyncOptions.clone.writeHooks`. A test can then kill the process between the intent and the write,
and between the write and the commit.

## Tests first

In `vscode-sync-experiment/src/core/clone/recovery.test.ts` and `kill-restart.test.ts` with `makeCloneEnv`, `flushStore()`,
`kill()`, `holdStoreWrites()`, and `dropStoreWrites()` (GS-12a), and `writeHooks` (see them fail: the module does not exist):

1. `resolvePending`: one test per row of the table, plus an absent disk and an entry with no `pending`.
2. `recentHeads` on a document with concurrent branches: the heads after a prefix equal `handle.heads()` of a replay of
   that prefix; the first entry is the current heads; `n` larger than the history returns the whole history.
3. **The look-back runs only for a suspect file, and only for a plain `reconcile`.** A document "abc", a merged disk edit
   to "abcX", then the disk written back to "abc" (an owner's `git stash`): in steady state (a clean run) the file is
   not suspect, the disk change merges at the baseline, the deletion applies, and the document ends "abc" (the regression
   P2 of the design note; the earlier always-on guard would have left "abcX" and written it back). The same disk after an
   unclean start (record `clean: false`) and a plain `reconcile`: the look-back finds the earlier state "abc" among the
   last changes, merges nothing, and the document keeps "abcX", which step 6 writes back to the disk. `suspect` is
   cleared after the first completed `reconcile` pass: a second revert in the same run is a deletion.
3b. **The owner's row 2 after an unclean start** (decision BH). The same document and disk with record `clean: false`,
   and the owner's decision runs `mergeDisk(rel, { message })` for the stash. The look-back is skipped, the stashed-away
   text is deleted from the document with the `message` on the change, and `reconcile` step 6 writes **no stale text
   back** over git's clean tree: the disk ends "abc" and the document ends "abc". The decision-called `mergeDisk` leaves
   `suspect` set until a plain `reconcile` completes (assert the flag).
4. **The bound is 50 changes** (the accepted gap in the contract): a matching earlier state 50 changes back is found, and one
   at 51 is not, so the merge runs (and may double the edit). The test pins the boundary so nobody widens it by accident.
5. **Kills (P7), each restarting without doubling or losing text**, with `flushStore()` before the kill in cases (a) to (d), so that the
   document store is as the process left it (case (e) is the exception). **A kill inside a hook** is a hook that never resolves (`() => new
   Promise(() => {})`, after it signals the test that it ran) followed by `env.kill()`; the `reconcile` awaiting the hook
   stays suspended in the abandoned engine, and `abort()` (which persists nothing) leaves the record as the intent wrote
   it: (a) between the intent and the write (`beforeDiskWrite` never resolves): the record
   has `pending`, the disk is unchanged, and the restart drops `pending` (the disk key equals `baseline.key`) and the end-
   of-startup reconcile writes the text once; (b) between the write and the commit (`afterDiskWrite` never resolves): the disk
   key equals `pending.key`, the restart adopts it as the baseline and **skips the merge**: forking at the old baseline
   and applying "abcX" gives "abcXX" (reproduced in the review), and here the text stays "abcX"; (c) between a user's disk
   edit and its reconcile (no `pending`): the restart marks the file suspect, the look-back finds no earlier state equal
   to the edit, and the edit merges once at the baseline; (d) a disk that equals neither key: `pending` is dropped and the
   file is suspect; (e) **the kill beats the store** (decision BJ): the kill lands after the record write and before the
   document store's flush, so the record's baseline and `pending` heads are heads the restarted store lacks. The test uses
   GS-12a's seam, in its order: `env.flushStore()` (to keep the earlier state) and then `env.dropStoreWrites()` **before** the remote edit that produces the intent (automerge-repo's
   save delay makes a later switch unreliable), the `afterDiskWrite` hook to stop after the write, then `env.kill()` (which
   does not flush). After the restart (no `flushStore()` in between) the file's baseline is `null` (the `pending` heads
   are not in the store, so `resolvePending` returns the second row of its table, not an adopted `pending`), and no token
   is lost or doubled once the sync server has delivered the change again (wait for the document text, then the disk).
6. `restore` with a baseline whose heads are in no document (a record written by hand): the baseline is `null` after
   `restore`; the file then takes the accepted fallback or the decision's row 5 or 6 (here assert `baseline` only).
7. A dirty buffer on a file that the startup reconcile wrote: the attachment exists before the buffer binds, so `diskRewritten` is true at bind time. The test depends only on GS-12a's `noteDiskRewritten` body in `CloneSync`'s adapter (it sets `diskRewritten`) and reads that field; `bufferStale` is GS-13c-2a's and is not asserted here.
8. `clean`: a clean record (`dispose()` before the restart) marks nothing suspect; `kill()` marks every restored attachment, because `restore` receives `clean: false` for each (no bulk helper exists). **A kill between the flush and the flag leaves `clean: false`** (the `dispose()` order, which GS-12a owns and this plan pins): call `env.holdStoreWrites()` (GS-12a), edit a document so a save is queued, call `dispose()` without awaiting it, then `env.sync.abort()`, release the held writes, and await the old `dispose()`: the record on disk says `clean: false` (`RecordQueue.kill()` dropped the late write, and the flush had not finished when the process died). A reversed order (flag first, then flush) fails this test.
9. `suspect` clears after the first completed plain `reconcile`, at `attach()`, and at `detach()`; a decision-called `mergeDisk` does not clear it.
10. `restore` goes through `host.switchTo`: a restored file has its document listener (a remote edit reaches the disk through `reconcile`), and an open buffer for it binds to the restored handle.

## Checklist

- [x] Write tests 1 to 10 (including 3b) and see them fail.
- [x] `src/core/clone/recovery.ts`: `recentHeads`, `lookBack`, `resolvePending` as above. Import `A` from the same entry
  that `origination/originate.ts` uses (`@automerge/automerge`), and encode and decode hex heads with `encodeHeads` and
  `decodeHeads` from `@automerge/automerge-repo/slim` in this file only (the extension imports only `/slim`); the
  first test fails if the wasm module instances disagree.
- [x] `attachments.ts`: `restore` (set the attachment, `host.switchTo`, bind; `resolvePending` with the `usable` check), the
  `writeHooks` constructor parameter, and the clearing of `suspect` at `attach()` and `detach()`; `reconcile.ts`: the
  step 3 look-back (plain `reconcile` only) and the clearing of `suspect` at the end of the first completed pass. No
  `markAllSuspect` exists: `restore` sets the flag from `clean`.
- [x] **Minimal wiring so the kill tests can restart.** `startupAttach` (`clone-sync.ts` near line 260) calls
  `attachments.restore(rel, record.files[rel], handle, { diskKey, clean: record.clean })` (then `this.clone.reconcile(rel, { ungated: true })`, so that tests 5(a) to 5(c) are buildable; GS-16 may replace the wiring) instead of `attach` when the
  record has an entry whose `doc` equals the canonical document, and `start()` reads `record.clean` once. `restore` runs in this order: set the attachment, **then** `host.switchTo` (the track path), **then** bind, and the reconcile's write calls `host.noteDiskRewritten(rel)`. The whole startup
  order (write `clean: false` first, load each document, decide for every participating file, then `reconcile`, then the
  gate) is [GS-16](gs-16-extension-startup.md)'s.
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck.

## Out of scope

The startup order and the startup decision for every participating file (GS-16); the hub (no write intent and no `clean`
flag there: design note section 3); mirror mode (GS-12e).

## Notes from the run

- **Look-back cost.** On a document with 5,001 changes (one `updateText` each), `recentHeads(handle, 50)` took 27 ms
  (51 states) and a full look-back that finds no match took 62 ms, well inside the 2,000 ms budget.
- **Gate.** `vitest run` in `vscode-sync-experiment`: 58 files, 578 passed, 1 skipped; `npm run typecheck` clean.
  `arrival.test.ts` "step 5" failed once under the full-suite load and passed 3 of 3 alone and in the following full run
  (flaky, not caused by this plan: it does not touch the look-back or restore paths).
- **Decided (left open by the plan).** `suspect` clears only for completed passes (`merged`, `unchanged`,
  `skipped-equal`, `merged-at-current`), not for `inapplicable`, `backstop`, or `no-baseline`, which do not run the
  step-3 rule. The look-back runs when the `reconcile` pass calls `merge` with `guard: true`; `mergeDisk` (guard false)
  never runs it, which covers both the message case (decision BH) and the decision defaults. A look-back match returns
  `outcome: 'unchanged'` with the matched heads. `restore` also sets the file inert unless its state is `attached`.
  The unit tests (1 to 4, 6, 9) were seen failing before the implementation; the kill-and-restart tests (5, 7, 8, 10)
  were written alongside the wiring and pass on first run.
- **End to end.** No user-visible CLI surface: the kill-and-restart tests drive `ProjectSync` through `makeCloneEnv` with
  real git and a real hub, restarting on the same folder. Test 7 is asserted inside 5(a) (`diskRewritten` after the
  startup write). I inspected the observed document and disk texts in each case, not only the absence of errors.

## Clears

[GS-16](gs-16-extension-startup.md) and [GS-23a](gs-23a-extension-cleanup.md) wait on this plan with their other
predecessors.
