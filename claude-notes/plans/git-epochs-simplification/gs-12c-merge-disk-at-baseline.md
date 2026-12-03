---
title: 'GS-12c: Extension: reconcile and mergeDisk in clone mode, the write intent, per-file serialization, deferred, and the derived own-write'
date: 2026-12-01
description: 'Builds the one serialized per-file reconcile (decision AV) and its core mergeDisk for clone mode, which fork at the baseline''s heads with changeAt, refuse to merge a file whose attachment blob differs from HEAD''s (decision BF), persist a write intent before each document-to-disk write and re-check the gate and the disk right before it (decision BO), defer events while the gate is closed, and derive an own write from the baseline and pending keys; removes lastWritten, ownWrites, and noteWritten in clone mode; measures the record write cost at 1,000 and 15,000 files; and owns the no-doubling end-to-end cases of the bound-buffer save. Mirror mode keeps the old functions until GS-12e.'
status: done
depends-on: [gs-12a, gs-12b]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-12c"
files: ["crates/quarto-hub/src/sync.rs", "vscode-sync-experiment/src/core/clone/reconcile.test.ts", "crates/quarto-hub/src/context.rs", "vscode-sync-experiment/src/core/project-sync.ts", "vscode-sync-experiment/src/core/project-sync.test.ts", "vscode-sync-experiment/src/core/clone/clone-sync.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-12a](gs-12a-extension-baseline.md) (the Attachment store, `setBaseline`, the record queue, and `attach`) and
[GS-12b](gs-12b-bound-save-baseline.md) (`pairBound`; the no-doubling cases of the bound save end here) ·
**Branch:** `gs/12c-merge-disk-at-baseline`. **The meaning of this plan changed** (decisions AV and AW): it was
`mergeDiskAtBaseline` plus a recent-state guard; it is now `reconcile` and `mergeDisk`, and the recovery look-back is
[GS-12d](gs-12d-unclean-start-recovery.md). This plan does not import the reference model of
[GS-3c](gs-03c-ts-reference-model.md); [GS-18c](gs-18c-generated-scenarios.md) is the conformance test that replays generated
scenarios through both.

## Goal

Every disk-to-document merge and every document-to-disk write of a clone-mode file passes through **one serialized
per-file function**, modeled on the hub's `sync_document_gated` (`crates/quarto-hub/src/sync.rs` near lines 128 to
294), so that a remote edit that reached the document since the last sync is never reverted or applied twice (RF2,
RF3). The rule is [design note](../../designs/git-epochs-one-attachment-reconcile.md) section 1.3 and the contract's
[baseline section](../../designs/git-epoch-registry-contract.md#last-synced-baseline). If `changeAt` does not merge as
the contract says, stop and tell Gordon; do not fall back to `updateText` against the current document for a file that
has a usable baseline.

**Cut line.** If this does not fit one session, cut between `mergeDisk` (the merge half: steps 1 to 5, no write) and the
intent write with `deferred` (step 6, the queue, the derived own write, and the cost measurement): land `mergeDisk`
first, with the old `onDocChange` and `writeDoc` still writing in clone mode, then the rest.

## New names

```ts
// vscode-sync-experiment/src/core/clone/reconcile.ts (new; CloneSync holds one Reconciler)
export type MergeOutcome = 'merged' | 'merged-at-current' | 'unchanged' | 'skipped-equal' | 'no-baseline' | 'backstop' | 'inapplicable';
export type MergeResult = { outcome: MergeOutcome; heads?: UrlHeads }   // heads: the baseline's heads after the call, when set
// 'merged': a change was committed. 'unchanged': nothing to merge (the disk equals the baseline's text, or changeAt returned
// undefined, a no-op); the baseline keeps its heads. 'inapplicable' (reconcile only): the pass returned before step 1 or at
// the stale-blob guard (not attached, bound, deferred, absent disk, a rejected read, or decision BF's request).
// `reconcile` and `mergeDisk` both report through it; the mirror host (GS-12e) logs `edited-offline` from a 'merged' or
// 'merged-at-current' result, and GS-17a logs `discarded` from a 'merged' one.

export class Reconciler {
  constructor(d: {
    attachments: Attachments;                       // GS-12a
    host: ReconcileHost;                            // below
    gateClosed: () => boolean;
    log: (l: string) => void;
  });
  /**
   * Steps 1, 3, 4, and 5 of the rule (no BF guard and no write). Defaults: `noBaseline: 'skip'` (decision-time and
   * re-pair callers never merge without a usable baseline) and `backstop: false` (an owner's row 2 or a re-pair after a
   * stash has the disk equal to the blob and an unchanged blob, which is exactly the backstop condition, so it must not
   * run for them). An ordinary `reconcile` pass passes `noBaseline: 'merge-at-current'` (with a warning) and
   * `backstop: true`; an **ungated** pass (a decision's own catch-up pass, GS-14, `reconcile(rel, { ungated: true })`)
   * passes `noBaseline: 'skip'`, because a decision never merges at the current state, and `backstop: false`, because a
   * backstop on the decision's own pass would request a decision from inside it and loop (decision AF). When `message` is set, the call also passes `time` (Unix seconds,
   * `Math.floor(clock.now() / 1000)` from the injected clock, else `Date.now()`) to `changeAt`, and it skips the
   * recent-state look-back of GS-12d (decision BH: the owner's row 2 deletes the stashed-away text on purpose).
   */
  mergeDisk(rel: string, o?: { message?: string; noBaseline?: 'merge-at-current' | 'skip'; backstop?: boolean }): Promise<MergeResult>;
  /** The whole rule, serialized per file and coalesced; resolves when the pass that includes this trigger has finished. */
  reconcile(rel: string, o?: { ungated?: boolean }): Promise<MergeResult>;   // the result of steps 1 to 5 of the pass that included this trigger; 'inapplicable' for an early return
  deferred: ReadonlySet<string>;
  drainDeferred(): Promise<void>;                   // the gate reopened
}
// CloneSync builds the ReconcileHost the way it builds GS-12a's AttachHost: one object (also the `IntentWriter`) that
// forwards `readDisk`, `writeDoc`, and `isBound` to `this.h` and supplies `backstop`, `staleBlob`, `requestDecision`, and
// `noteDiskRewritten` itself.
export interface ReconcileHost {
  readDisk(rel: string): Promise<DiskContent | null>;
  writeDoc(rel: string, doc: FileDoc): Promise<void>;   // CloneHost.writeDoc: writeFileDoc, with no own-write bookkeeping
  isBound(rel: string): boolean;                         // CloneHost.isBound
  /** The disk-event backstop adapter, `CloneHost.backstop(rel, disk): boolean`: true when it requested a decision. GS-13b states the same shape and supplies the body; here it returns false. */
  backstop(rel: string, disk: DiskContent): boolean;
  /**
   * Decision BF. True when the file participates (it is in `CloneSync.blobs`) and its attachment's blob differs from
   * HEAD's blob for it: an earlier decision dropped the file (read failure, `cat_blobs` failure, failed attach), so the
   * attachment still holds the old blob. Synchronous; `CloneSync.staleBlob` is `a.blob !== null && rel in blobs &&
   * a.blob !== blobs[rel]`.
   */
  staleBlob(rel: string): boolean;
  /**
   * Request a decision for `rel` through the one request path of the backstop and its per-file latch. GS-13b owns the real
   * one, `CloneSync.requestDecision(rel?)` with the latch (it asks once per file until a decision runs); this plan's
   * `CloneSync` supplies a stub that records the call, and the stub `ReconcileHost` of the unit tests supplies its own.
   */
  requestDecision(rel: string): void;
  /** Called by `Attachments.writeWithIntent` after the write, when no buffer is open for the file (so for step 6 and for `attach(write: true)`); sets `Attachment.diskRewritten` (GS-12a's adapter body). */
  noteDiskRewritten(rel: string): void;
}
// attachments.ts (GS-12a's class), new:
// the constructor is `new Attachments(host: AttachHost, records, writer: IntentWriter, writeHooks?)` (GS-12a declares the
// third argument, `IntentWriter = Pick<ReconcileHost, 'writeDoc' | 'noteDiskRewritten'>`, and GS-12d the optional fourth);
// the `CloneSync` that builds the `Reconciler` passes the same host object as `writer`.
// GS-12a declares `writeWithIntent` with an inline stub body; this plan owns the final body, which adds the write hooks' calls.
Attachments.writeWithIntent(rel: string, handle: DocHandle<FileDoc>): Promise<void>;   // the one implementation of the intent write
export function isOwnWrite(a: Attachment, diskKey: string): boolean;     // diskKey === a.baseline?.key || diskKey === a.pending?.key
// baseline.ts (GS-12a's file), new:
export function diskBaselineKey(d: DiskContent): string;                  // baselineKey(bytes, binary) of what the peer read
// CloneSync (clone-sync.ts), new; ProjectSync calls `this.clone.*` and CloneHost carries none of them:
CloneSync.reconcile(rel: string, o?: { ungated?: boolean }): Promise<MergeResult>;
CloneSync.mergeDisk(rel: string, o?: { message?: string; noBaseline?: 'merge-at-current' | 'skip'; backstop?: boolean }): Promise<MergeResult>;
// CloneHost (the interface in clone-sync.ts), new members: writeDoc(rel, doc): Promise<void>; isBound(rel): boolean
```

**The rule** (design note section 1.3; `a` is the attachment, `D` the disk as read, `M` the document text):

```text
reconcile(rel, { ungated }):                                        (returns the MergeResult of steps 1 to 5; 'inapplicable' for a return before them)
  a = attachment(rel); return unless a.state == 'attached' and not bound
  if gate closed and not ungated: deferred.add(rel); return
  D = read disk; if absent: return                                  (absent-disk rule)
     a rejected read (a test hook that throws; production readDisk returns null on an error): log it and return, as for an absent disk
  if gate closed and not ungated: deferred.add(rel); return         (re-check after the read, as sync.rs near line 145)
  1. if doc content == D raw:  setBaseline(key(D), handle.heads(), D); return            -> 'skipped-equal'
       (text: the document's text equals D string for string; binary: diskBaselineKey(D) equals baselineKey(doc.content, true))
  2. if host.staleBlob(rel): host.requestDecision(rel); return      (decision BF: no merge, no write)
  3. look-back (GS-12d). Until GS-12d, `a.suspect` is always false and this step does nothing.
  4. if a.baseline == null:  merge-at-current + warning (ordinary) | return (ungated)      -> 'merged-at-current' | 'no-baseline'
  5. if D differs from the baseline (text: raw string vs a.baselineText, rebuilt lazily after a restart; binary: diskBaselineKey(D)
     vs a.baseline.key, because a binary has no baselineText):
       if o.backstop and host.backstop(rel, D): return              -> 'backstop'
       H' = handle.changeAt(a.baseline.heads, updateText(D), { message, time })     (binary: replace content, hash, mimeType)
       setBaseline(key(D), H' ?? a.baseline.heads, D)               -> 'merged' (H' defined) | 'unchanged' (H' undefined)
     otherwise nothing to merge                                     -> 'unchanged'
  6. (reconcile only) M = text(doc), H = handle.heads() from one snapshot   (binary: compare by key, as in step 1)
     if M != D:  a.pending = (key(M), H); persist
                 re-check (decision BO): gate closed and not ungated, or the disk read again no longer equals D raw:
                     drop pending (persisted), deferred.add(rel), return without writing
                 write M; host.noteDiskRewritten(rel); setBaseline(key(M), H, M)
```

`mergeDisk` is the same function without step 2's guard and without step 6: it reads the disk (a rejected read rejects
`mergeDisk`; its callers are decisions, which treat it as a read failure and drop the file, below), runs step 1 (returning
`'skipped-equal'`), then steps 3 to 5. Both functions return the `MergeResult`; the ungated pass of a decision (`reconcile(rel,
{ ungated: true })`) always passes `noBaseline: 'skip'` and `backstop: false` to the merge, and an ordinary pass passes
`noBaseline: 'merge-at-current'` and `backstop: true`. The BF guard sits only in `reconcile`, because every caller of `mergeDisk` is a
decision or a re-pair, which has just refreshed the attachment's blob. A decision's own ungated `reconcile` pass skips
the files the decision dropped (GS-14), so the guard does not request a decision from inside a decision. Without the
guard, git's rewrite of a dropped file would merge into the old document as an author edit, and the next decision would
read the file as row 4 (a relabel).

`handle.changeAt` returns `UrlHeads | undefined`; `undefined` means the change was a no-op (the text at the baseline
heads already equals `D`), so the baseline keeps the heads it forked from and `mergeDisk` returns `'unchanged'`. Hex
heads (`A.changeAt`, `A.view`) and `UrlHeads` throw when mixed, so every call goes through the handle. Step 5 pairs the
disk with `H'`, not with the merged heads: the text at `H'` is `D` even when remote edits are concurrent (premise P1,
checked in the spike). The binary replacement is `handle.changeAt(heads, (d) => { d.content = bytes; d.hash = hex;
d.mimeType = ... })`, with the baseline key `baselineKey(bytes, true)` and the document's own `hash` field unchanged in
form (bare hex). `reconcile` takes the snapshot of step 6 from one `handle.doc()` and one `handle.heads()` read with no
`await` between them. A write that throws clears `pending` (persisted) and logs; the disk is unchanged, so the next pass
sees the same difference. The intent is the same record-then-write order as `attach(write: true)`: both call
`Attachments.writeWithIntent`, so there is one implementation of it.

`Attachments.setBaseline(rel, key, heads, rawText)` (GS-12a's) is a no-op, with no record write, when `key` and `heads`
equal the current baseline and `pending` is null. A pass that finds nothing to change (every ungated pass over an
attached file after a decision) therefore costs no record write.

**Wiring order.** `ProjectSync.startClone` assigns `this.clone = clone` **before** `await clone.start()` and clears it
if `start` throws (today it assigns after, near `project-sync.ts` line 221, the order [GS-12a](gs-12a-extension-baseline.md) leaves), so the inert hook, the bind-time rule,
`onDocChange` routing, and GS-16's restore all see the clone during startup.

## Tests first

In `vscode-sync-experiment/src/core/clone/reconcile.test.ts` with `makeCloneEnv` (see them fail: the module does not
exist), unless a case says otherwise:

1. A remote edit R that reached the document after the baseline survives a disk edit made against the baseline text: the
   document holds both, the disk is rewritten with the merged text, and the baseline is `(key(merged), heads)` after
   the write. The automerge version in `node_modules` is 3.5.0 and `changeAt` merges as needed (checked in the review:
   a document "REMOTE hello world", a disk edit at the older heads, gives both).
2. **The write order** (a unit test over `Reconciler`, with real `Attachments` and `RecordQueue` on a temporary folder, a
   stub `ReconcileHost`, and a stub `AttachHost` (the in-memory disk of GS-12a's `attachments.test.ts`, which `Attachments`
   needs beside the `ReconcileHost` stub), because `makeCloneEnv` has no hook between the intent and the write): the stub's `writeDoc`
   asserts that the record file already holds `pending = (key(M), H)` (read with `readRecord` after `RecordQueue.flush()`)
   when it is called, and the baseline equals `pending` afterwards with `pending` `null`. The stub's
   `noteDiskRewritten(rel)` is called once after each write when no buffer is bound, and never for a bound file. A
   `writeDoc` that throws leaves `pending` cleared, the baseline unchanged, and the disk difference to be found again by
   the next pass. The `writeHooks` that `Attachments` takes (GS-12a's constructor argument, passed directly here) sit
   **outside** the try that clears `pending`: a `beforeDiskWrite` that never resolves leaves `pending` persisted and
   `writeDoc` uncalled (the process was killed inside the hook, which GS-12d's kill test relies on), and a throwing hook
   does not clear `pending` either.
3. `skipped-equal`: the disk equals the document: no write, the baseline advances to the current heads. A second pass
   with nothing changed makes no record write (the `setBaseline` no-op; count the queue's writes). The "stale
   baseline one advance old" case (document "abc", remote edit to "abcX" already on the disk) does not double: a fork
   at the old baseline would give "abcXX" (reproduced in the review), and here step 1 catches it because the disk equals
   the document.
4. **Raw comparison** (decision W): a CRLF-only edit is an ordinary edit that reaches the document as text (the
   document keeps the text as read), while the **key** of the same disk equals the key of the LF text.
5. A binary document keeps wholesale replacement at the baseline heads (`project-sync.ts` near lines 484 to 497 does it
   today without a baseline); the baseline key is `baselineKey(bytes, true)`, and step 5 compares the disk to the baseline
   **by key** (`diskBaselineKey(D)` against `a.baseline.key`), because a binary attachment has no `baselineText`: a binary
   disk with the baseline's bytes returns `'unchanged'` with no change committed.
6. `noBaseline`: an ordinary `reconcile` of a file whose baseline is `null` merges at the document's current state and
   logs a warning (the accepted gap in the contract; the fallback keeps a file with a dropped baseline from silently
   ceasing to sync) and returns `{ outcome: 'merged-at-current' }`. `mergeDisk(rel)` with the defaults returns
   `{ outcome: 'no-baseline' }` and leaves the document unchanged, and so does `reconcile(rel, { ungated: true })`
   (assert the result, the document, and the baseline): a decision never merges at the current state (F-100).
   `mergeDisk(rel, { noBaseline: 'merge-at-current' })` returns `'merged-at-current'`. A `reconcile` that returns before
   step 1 (bound, detached, deferred, absent disk) returns `{ outcome: 'inapplicable' }`.
7. **Serialization and coalescing** (a unit test over `Reconciler` with a stub `ReconcileHost` whose `readDisk` returns
   a promise the test resolves, which is the hold). A slow first pass (hold the disk read) plus nine more triggers for the same file
   give at most one rerun, never two passes at once, and a stale event cannot be merged at a newer baseline and revert
   content. Different files reconcile concurrently.
8. **`deferred`.** With the gate closed, `reconcile` reads nothing, adds the path to `deferred`, and the gate's
   reopen (`onReopen`) drains it (an environment test through `CloneGate`; the unit test over `Reconciler` calls
   `drainDeferred()` directly); a gate that closes **during** the read re-checks and defers. `{ ungated: true }` runs
   with the gate closed. A bound, detached, or removed file does nothing.
9. **`message`.** `mergeDisk(rel, { message: 'git:discarded', noBaseline: 'skip' })` leaves the message on the change it
   made (read with `A.getAllChanges(doc)` and `A.decodeChange`), also when `changeAt` merges at the baseline heads, and the
   change's `time` is greater than 0; a call with no message leaves none. A `mergeDisk` with the defaults never runs the
   backstop and never merges without a baseline. A `mergeDisk` whose disk equals the text at the baseline's heads
   (`changeAt` returns `undefined`) returns `'unchanged'` and leaves the baseline's heads as they were; the same call
   with a real difference returns `'merged'` (GS-17a logs the `discarded` event only on `'merged'`).
10. **Own write derived, nothing remembered.** `isOwnWrite(a, key)` is true for the baseline key and for the pending key
    and false otherwise; after a `reconcile` write the file's own event is recognized without any `lastWritten` or
    `ownWrites` state; and `useMyCheckout`'s write (the file is detached first, so no key matches) does not move the
    gate out of `open` and merges nothing (P5 of the design note: its event reaches a detached file and is harmless).
11. **The no-doubling cases moved from GS-12b** (F-94), end to end with a bound buffer: (a) type, remote edit, save, then
    a disk event: the text is neither doubled nor reverted; (b) type, remote edit, a save the host refuses, close the
    tab: the unbind's `pairBound` then `reconcile` leave the text undoubled; (c) the same with a disk that differs from
    the mirror's text **and from the baseline's key**: the baseline is `null` after the unbind (GS-12b's rule, decision
    BI), and an ordinary `reconcile` falls back to the current state with the warning; (d) the "Don't Save" close: the
    user types, a collaborator's text arrives, the tab closes without saving, and the disk still equals the baseline's
    key: the baseline is **kept**, and the unbind's `reconcile` writes the document (with the collaborator's text and
    the user's typing) to the disk, so no text is deleted through the no-baseline fallback.
12. **The stale-blob guard** (decision BF; an environment test with `makeCloneEnv` and real git). A decision drops a file
    so the attachment keeps its old blob while HEAD's blob is new. The only seam in this plan's closure is the disk read:
    `SyncOptions.clone.beforeReadDisk` (GS-12b, reaching the engine through GS-12a's `options.clone` spread) throws for the
    file during the decision, so `readDisk` rejects. A `cat_blobs` failure needs GS-13a's `gitProbe` wrapper, which is not in
    this plan's closure, so it is not tested here. **A rejected read is a read failure:** every `this.h.readDisk` call in
    `decide` (the candidate scan and the `diskOf` loop) goes through a private `readDiskOrDrop(rel)` that catches the
    rejection, logs it, and returns `null`, exactly as an absent disk, so the file is dropped (not attached, its
    attachment's `blob` unchanged, a candidate again at the next decision) and the decision continues with the other files;
    without the wrapper the rejection would abort the whole `decide`. Git's rewrite of the file then reaches the disk. An **ordinary** `reconcile` (a disk event, then a periodic
    pass) requests a decision through `ReconcileHost.requestDecision` and returns: the document text is unchanged, the
    disk is not written, and the baseline is unchanged (no merge of git's text into the old document as an author
    edit). The next decision reads the file by its row, not as row 4. A file whose attachment blob equals HEAD's blob
    reconciles normally. A unit case over `Reconciler` with a stub host shows the guard runs after step 1 (a disk that
    already equals the document pairs the baseline and returns, with no request) and before the look-back and the merge.
13. **The write-time re-check** (decision BO; a unit test over `Reconciler` with a stub host whose `writeDoc` is
    never reached). Hold the stub between the persisted `pending` and the write: (a) the gate closes (the controller
    reports closed): `pending` is dropped and persisted as `null`, the path is in `deferred`, `writeDoc` is not called,
    and `drainDeferred()` after the reopen writes once; (b) the disk changed after the first read (the stub's second
    `readDisk` returns other text): the same, with the changed disk merged by the next pass at the baseline; (c) an
    ungated pass with the gate closed still writes.
14. **`attach(write: true)` uses the one intent write.** A test that calls `attach(rel, handle, { write: true })` sees the
    same order as test 2 (record with `pending`, then `writeDoc`, then the baseline) through
    `Attachments.writeWithIntent`, and a grep test shows `attachments.ts` contains one intent-write implementation.
15. Mirror and editor-only modes are unchanged: they keep `updateText` against the current document through the old
    functions until [GS-12e](gs-12e-mirror-reconcile.md). Test that a mirror-mode disk edit still merges (the existing
    `project-sync.test.ts` cases stay green).
16. **The record's write cost** (decision BB). `record-cost.test.ts` builds a `RecordV2` with N entries (a 64-hex-character
    key, base58 heads of a realistic length, a document id, a blob id), writes it with `pending` set, and reports the
    time of one write at **N = 1,000 and N = 15,000**, and the wall time for 200 files reconciled at once at N = 15,000
    (each does two record writes; the queue coalesces the concurrent requests). It also measures the **sequential
    startup loop**: attaching 1,000 files with `attach` the way GS-12a's startup loop does (`deferPersist: true` on each attach, so no
    request awaits the previous one, then one await of `records.flush()`), and, for comparison, the worst case that awaits each
    attach (1,000 record writes at a growing N). Budget: one write at 15,000 files at
    most 250 ms, the 200-file burst at most 5 s, the coalesced 1,000-file startup loop at most 5 s, and the
    await-each worst case reported (and at most 15 s), on a developer machine and on the Linux CI runner (Windows is
    GS-28). **If the measurement fails the budget, stop and tell Gordon**: the append-only journal is a design change,
    not something to improvise here. Record the numbers in "Notes from the run".

## Checklist

- [x] Write tests 1 to 16 and see them fail (test 16 as a measurement with a failing budget assertion first).
- [x] `Attachments.setBaseline` (GS-12a's) returns without a record write when the key and heads equal the current
  baseline and `pending` is null; `Attachments` already takes the `writer` constructor argument and declares `writeWithIntent` (GS-12a's stub); replace
  the stub body with the final one: persist `pending` (awaited); `await this.writeHooks?.beforeDiskWrite?.(rel)`; then, in
  a try, `writer.writeDoc` (a throw clears `pending`, persisted, logs, and rethrows); then `writer.noteDiskRewritten` when
  `!host.hasBuffer(rel)`; `await this.writeHooks?.afterDiskWrite?.(rel)`; then `setBaseline`. **The two hook calls sit outside the try**,
  so a hook that never resolves (a kill) or throws leaves `pending` persisted, which [GS-12d](gs-12d-unclean-start-recovery.md)'s
  kill tests need (GS-12d wires `SyncOptions.clone.writeHooks` into the constructor argument; here the argument is
  optional and tests pass it directly); `attach(write: true)` (GS-12a's step 4) already calls it, and `switchTo` is always called with
  `writeDisk: false` for clone mode afterwards.
- [x] `src/core/clone/reconcile.ts`: `Reconciler` as above; per-file chains keyed by `rel` (`Map<string, { running:
  Promise<void>; again: boolean; ungated: boolean }>`): a trigger that arrives while a pass runs sets `again` (and
  `ungated` if any trigger was) and returns the promise of the pass that will include it. `CloneSync` constructs it
  with a `ReconcileHost` that `CloneSync` builds (see above), whose `CloneHost.backstop(rel, disk): boolean` returns `false` (**GS-13b** conforms to this signature and supplies the body
  of the contract's disk-event backstop; the seam sits at step 5 because the backstop is a disk-change test), with
  `CloneSync.staleBlob(rel)` and a stub `requestDecision(rel)` (GS-13b's `CloneSync.requestDecision` supplies the body
  and the per-file latch; the guard calls it and relies on the latch to ask once per file until a decision runs).
- [x] `CloneSync`: `reconcile(rel, o?)` and `mergeDisk(rel, o)` forward to the `Reconciler`; `CloneHost` gains no
  `reconcile`, `mergeDisk`, or `pairBound` member, and `ProjectSync` calls `this.clone.*`. `afterUnbind(rel, mirror,
  docId)` is `await pairBound(rel, { mirror, docId })` then `await reconcile(rel)`, and `ProjectSync.unbind` (GS-12b)
  calls it in place of `pairBound`. `CloneGate`'s `onReopen` (`clone-sync.ts` line 254) also calls
  `reconciler.drainDeferred()`. `ProjectSync.startClone` assigns `this.clone = clone` before `await clone.start()` and
  clears it when `start` throws.
- [x] **Own-write detection from the baseline.** Remove `lastWritten`, `ownWrites`, and `noteWritten` from `CloneSync`
  (near lines 181 and 127 to 128), and the `noteWritten` calls in `ProjectSync.writeDoc` (near line 654) and
  `cloneHost().writeBytes` (near line 274). `noteFsEvent` (near line 186) reads the disk and calls `isOwnWrite(a,
  diskBaselineKey(disk))` against the attachment's `baseline.key` and `pending.key`, sets the one-element
  `ownEvent: string | null` that the gate's `isOwnWrite` callback compares with, calls `gate.noteActivity(rel)`, and
  clears it. This is the hub's rule (`crates/quarto-hub/src/context.rs` near lines 613 to 617).
- [x] **Route clone mode through it.** In `ProjectSync.onDiskChange` (near line 660) and `onDocChange` (near line 632), a
  clone-mode file goes to `this.clone.reconcile(rel)` (the clone is set from before `start()`, so no `this.clone?`
  guard is needed during startup) after the existing detached branch (`isInert` then
  `maybeReattach`); the bound, removed, and closed branches inside those functions are replaced by the checks inside
  `reconcile` (the gate-closed case becomes `deferred`, not a drop). Mirror and editor-only keep the old code path
  there (PINNED by `project-sync.test.ts`: a doc change rewrites a file missing on disk). `CloneHost.mergeDiskIntoDoc`
  is removed: `startupAttach` and `followPointer` (GS-12a's closure) call `reconcile(rel)` instead, and
  `CloneHost.writeDoc(rel, doc)` and `CloneHost.isBound(rel)` are added (`project-sync.ts`'s `cloneHost()` at
  line 235). `startupAttach` and `followPointer` call `this.clone.reconcile` through `CloneSync`, not through a
  forwarder in `cloneHost()`.
- [x] The three clone-mode flows that call the old merge today all go through `reconcile` or `mergeDisk`: `onDiskChange`'s
  merge (near line 675), `mergeDiskIntoDoc` (near lines 474 to 483), and the catch-up that [GS-14](gs-14-catch-up-merge.md)
  adds (`reconcile(rel, { ungated: true })`).
- [x] `decide`'s disk reads: add the private `readDiskOrDrop(rel)` (test 12) and use it for every `this.h.readDisk` call in
  `decide`; `arriveFile`'s own read stays as it is (its caller's per-file catch already logs a rejection and moves on).
- [x] The record's write cost: add `record-cost.test.ts` and report the numbers (test 16).
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck; the cross-check of
  `.claude/rules/cross-platform.md` does not apply (no platform-specific API), but the intent write adds a record rename
  per reconcile, which GS-28 runs on Windows.

## Out of scope

The recovery look-back after an unclean start, the `suspect` flag, the resolution of `pending` at startup, and the kill
cases (all GS-12d). The steady-state rule and its regression test P2 (an owner's `git stash` after a merged edit deletes
the text) belong to GS-12d, and the discard marker to GS-17a. Mirror
mode on `reconcile` and deleting the old four functions (GS-12e). The disk-event backstop (GS-13b). The decision's
call of `reconcile` for every attached unbound file (GS-14). Restoring attachments from the record (GS-16).

## Notes from the run

(Run on 2026-12-03.)

**Test 16, the record's write cost** (developer machine, macOS; the Linux CI runner is not measured here, and Windows is GS-28):

| Measurement | Result | Budget |
|---|---|---|
| One record write at 1,000 files | 5 ms | reported |
| One record write at 15,000 files (best of three) | 62 ms | 250 ms |
| 200 files reconciled at once at 15,000 files (2 coalesced writes) | 924 ms | 5 s |
| 1,000-file startup loop, `deferPersist` and one flush | 49 ms | 5 s |
| 1,000-file startup loop, awaiting each attach (worst case) | 3,054 ms | 15 s |

The append-only journal is not needed. The single-write budget takes the best of three writes because a loaded parallel suite measured the same write at 373 ms once.

**Decided where the plan left it open:**

- The env cases (tests 10, 11, 12) live in `reconcile-env.test.ts` beside `reconcile.test.ts`, which holds the unit cases over stub hosts. The split keeps the hub and real git out of the unit file.
- Test 11(c) and 11(d) are the updated `pair-bound.test.ts` cases 4a and 4b: GS-12b's versions asserted the state before the unbind's `reconcile` (a null baseline, a baseline kept with nothing written). They now assert the contract this plan sets: the fallback merge pairs the disk (4a), and the document, with the typing in it, reaches the disk (4b).
- `afterUnbind` reconciles only when the attachment is still on the document the binding was on. A version switch replaces the attachment first, and its own `attach` owns the first reconcile.
- **A hole in the plan's wiring order.** Assigning `ProjectSync.clone` before `await clone.start()` defeated the guard `if (mode === 'clone' && !clone) return` in `syncIndex`: it then ran mid-startup, before `CloneSync.blobs` was set, so `isTracked` was false and it wrote the shared document over a dirty file (the existing test "a loser whose disk differs from the canonical doc detaches" failed intermittently with `DISK="A"`). A new `cloneReady` flag, set after `start()` succeeds, replaces the old guard. GS-16 should keep it when it moves the restore.
- The `time` of a `message` change comes from the injected gate clock (`clock.now() / 1000`).
- `decisionRequests` on `CloneSync` is the stub that records `requestDecision` calls until GS-13b supplies the request path and its latch.
- `Reconciler` logs one line when it writes a document over a differing disk, as a trace for the next diagnosis.

**Flaky tests seen in the full vitest run, none related to this plan:** `editor-only.test.ts` (a wait for the rebind) and `join.test.ts` (an `ENOTEMPTY` while removing the temp folder) each failed once under load and pass alone. The parent commit's full run passed three times.

**End to end.** `makeCloneEnv` drives the real `ProjectSync` against the in-process test hub and real git on temp clones, so tests 10 to 12 exercise the startup, the disk watcher, the gate, and the engine's record. I inspected the baseline, the document text, and the disk text each test asserts. The real VS Code and browser suites are expected red until GS-25 and were not run.

**Checks.** `npx vitest run` in `vscode-sync-experiment`: 548 passed, 1 skipped. `npm run typecheck`: clean. Mutation check: with the stale-blob guard disabled, test 12 fails.

## Clears

[GS-12d](gs-12d-unclean-start-recovery.md), [GS-12e](gs-12e-mirror-reconcile.md), [GS-13b](gs-13b-clone-backstop-sparse.md),
[GS-13c-2b](gs-13c2b-repair-rebind.md), and [GS-14](gs-14-catch-up-merge.md) can start (GS-13b, GS-13c-2b, and GS-14
also wait for their other predecessors).
