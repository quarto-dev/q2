---
title: 'GS-12a: Extension: the Attachment store, attach() and its mutators, the version 2 record, the serialized queue, kill(), and every attach site'
date: 2026-12-01
description: 'Replaces the extension''s parallel per-file containers with one Attachment per synced file built by one attach() (decision AU), pins and persists the version 2 record (clean, pending, files) through a serialized queue, adds the harness kill() and flushStore(), migrates every current switchTo caller to attach with a defined blob and generation, creates documents from the disk text, records a detached file with nothing shared (`doc: null`) through `detachNoDoc`, and holds the attach-blob lifecycle table. The baseline-aware reconcile and mergeDisk are GS-12c.'
status: done
depends-on: [gs-3b]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-12a"
files: ["vscode-sync-experiment/src/core/project-sync.ts", "vscode-sync-experiment/src/core/clone/record.ts", "vscode-sync-experiment/src/core/clone/clone-modes.test.ts", "vscode-sync-experiment/src/core/clone/record.test.ts", "vscode-sync-experiment/src/core/test-support.ts", "vscode-sync-experiment/src/core/clone/clone-sync.ts", "vscode-sync-experiment/src/core/no-vscode.test.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-3b](gs-03b-ts-pure-core.md)
(the `RecordV2` type, and through [GS-3a](gs-03a-ts-baseline-key.md) the `./baseline` export) · **Branch:**
`gs/12a-extension-baseline`. **Split from the earlier GS-12** (decision Q); the save of a bound buffer is
[GS-12b](gs-12b-bound-save-baseline.md), the merge and write path is [GS-12c](gs-12c-merge-disk-at-baseline.md), and the
earlier GS-18a (the attach-blob lifecycle) is merged into this plan (decision BC).

## Goal

The extension keeps per-file state in parallel containers: `blobs`, `detached`, `superseded`, `removed`, `genOf`,
`snapshot`, `ownWrites`, and `lastWritten` in `CloneSync` (`clone/clone-sync.ts` near lines 119 to 128), and `handles`
in `ProjectSync` (`project-sync.ts` near line 80). Decision AU replaces the per-file ones with **one
`Attachment` per synced file, built by one `attach()`**, as [the design note](../../designs/git-epochs-one-attachment-reconcile.md)
sections 1.1 and 1.2 specify. This plan builds the store, the mutators, the version 2 record
([contract](../../designs/git-epoch-registry-contract.md#startup)), the persistence queue, and the test harness
`kill()`, and moves every site that attaches a file onto `attach()`, so that every arrival, in all its forms, ends in
one call with a defined `blob` and `gen` (F-111). If recording the heads proves hard, stop and tell Gordon; do not fall
back to `mergeDiskIntoDoc`.

**Cut line.** This is the largest plan on the extension lane. If it does not fit one session, cut between **part A**
(the `makeCloneEnv` option spread, the store, `record.ts`, the queue, the kill seam, the old-`startupDecision` adapter, and
tests 1 to 6, 11, 13, 14, and 15: the "Part A" checklist) and **part B** (the call-site migration, `createDoc` from the
disk text, the derived `detached`/`removed`/`genOf`, and tests 7 to 10 and 12: the "Part B" checklist). Part A is one
commit on the branch and part B a second session on the same branch; do not merge between them. The cut is a stopping
point, not a green landing (an accepted exception to the green-suite rule, decision BZ): the version 2 record's `files` come from the store, which only part B fills, so a restart
between the two parts finds an empty `files` and arrives every file, and the restart cases of `clone-modes.test.ts`
(near lines 119 to 155) stay red until part B ends. Report where it ended in "Notes from the run" rather than leaving a
call site half-migrated.

## New names (file and signature)

```ts
// vscode-sync-experiment/src/core/clone/attachments.ts (new)
export type Heads = UrlHeads;                         // from '@automerge/automerge-repo/slim'; never hex heads
export interface Pair { key: string; heads: UrlHeads }
export interface Attachment {
  doc: string | null;                                  // null only in state 'detached' (decision BQ)
  blob: string | null; gen: number | null;
  state: 'attached' | 'detached' | 'removed';
  baseline: Pair | null; pending: Pair | null;
  handle?: DocHandle<FileDoc>;                         // memory only from here down; absent exactly when `doc` is null
  baselineText?: string; bufferStale: boolean; noticed: boolean; suspect: boolean;
  diskRewritten: boolean;                              // git, or this peer's own reconcile/attach/restore, rewrote the file while no buffer was bound
}
export interface AttachHost {                          // the slice of CloneHost the store needs
  /**
   * The track path: untracks the old handle (sending `moved` on it), tracks the new one, and binds an open buffer
   * inert from birth. `AttachHost` has no separate `track`; `attach` and GS-12d's `restore` (which calls
   * `host.switchTo(rel, handle, { writeDisk: false })`) both go through this member. `attach` always passes `writeDisk: false`.
   */
  switchTo(rel: string, handle: DocHandle<FileDoc>, o: { writeDisk: boolean }): Promise<void>;
  readDisk(rel: string): Promise<DiskContent | null>;
  markBufferStale(rel: string): void;                  // new on CloneHost; the body is GS-13c-2a's (a no-op stub here)
  noteDiskRewritten(rel: string): void;                // supplied by CloneSync's adapter (it owns the attachments): sets `diskRewritten = true` on the live attachment, and does nothing when none exists
  hasBuffer(rel: string): boolean;                     // new on CloneHost: a buffer is open for the file (`this.host.buffers.getText(abs) !== null`); true before the binding exists, unlike `ReconcileHost.isBound`
  isDeciding(): boolean;                               // not a CloneHost member: the adapter below supplies it from CloneSync's private `deciding` (GS-16 widens it to include `startingUp`)
  setInert(rel: string, inert: boolean): void;         // survives only until GS-23a removes it; `inert()` (GS-13c-2a) is the end-state hook
}
/** The one intent write (decision AV). The object that implements `ReconcileHost` (GS-12c, built in CloneSync) supplies it. */
export type IntentWriter = {
  writeDoc(rel: string, doc: FileDoc): Promise<void>;   // CloneHost.writeDoc: `writeFileDoc`, no own-write bookkeeping
  noteDiskRewritten(rel: string): void;                 // the CloneSync adapter's body above
};
export interface WriteHooks {                          // test seam, GS-12d: `SyncOptions.clone.writeHooks`
  beforeDiskWrite?(rel: string): Promise<void>;
  afterDiskWrite?(rel: string): Promise<void>;
}
// CloneSync's constructor builds the AttachHost it hands to `Attachments`: an object that forwards `switchTo`, `readDisk`,
// `markBufferStale`, `hasBuffer`, and `setInert` to `this.h` (the CloneHost that `ProjectSync.cloneHost()` returns) and
// supplies `isDeciding: () => this.deciding` and `noteDiskRewritten` itself, because only CloneSync owns the attachments
// and the `deciding` flag. The IntentWriter is `{ writeDoc: this.h.writeDoc, noteDiskRewritten: <the adapter's> }`.
export class Attachments {
  constructor(host: AttachHost, records: RecordQueue, writer: IntentWriter, writeHooks?: WriteHooks);   // `deciding` is `host.isDeciding()`; `writeHooks` is GS-12d's
  get(rel: string): Attachment | undefined;
  paths(): string[];
  attach(rel: string, handle: DocHandle<FileDoc>, a: { blob: string | null; gen: number | null; write: boolean; deferPersist?: boolean }): Promise<void>;
  /** The one implementation of the intent write: persist `pending = (key(doc text), heads)` (awaited), `writer.writeDoc`, `writer.noteDiskRewritten` when `!host.hasBuffer(rel)`, then `setBaseline`. GS-12c owns the final body (it adds the write hooks' calls via GS-12d); here a stub does the same intent write inline so this plan is green alone. */
  writeWithIntent(rel: string, handle: DocHandle<FileDoc>): Promise<void>;
  detach(rel: string): Promise<void>;
  /** Decision BQ: record `rel` as decided at `blob` with nothing shared to attach to: `doc: null`, no handle, `gen: null`, `state: 'detached'`, `baseline: null`, `pending: null`, `noticed` as given (default false). Replaces any existing attachment whole, persists (awaited). */
  detachNoDoc(rel: string, blob: string): Promise<void>;
  relabeled(rel: string, blob: string, gen: number | null): Promise<void>;   // changes only `blob` and `gen`, never `state` or `baseline`
  markRemoved(rel: string): Promise<void>;
  setBaseline(rel: string, key: string, heads: UrlHeads, rawText?: string): Promise<void>;   // a no-op (no record write) when key and heads equal the current baseline and `pending` is null
  pairIfEqual(rel: string): Promise<boolean>;          // the disk equals the document at its current heads: setBaseline
  toRecord(): Record<string, RecordEntry>;             // RecordEntry from GS-3b
}

// vscode-sync-experiment/src/core/clone/baseline.ts (new)
export function usableBaseline(a: Attachment): boolean;                    // heads in history, text at heads hashes to key
export function docKeyAt(handle: DocHandle<FileDoc>, heads: UrlHeads): string | null;
export function docTextAt(handle: DocHandle<FileDoc>, heads: UrlHeads): string | null;

// vscode-sync-experiment/src/core/clone/record.ts
export type EpochRecord = RecordV2 & { version: 2 };
export class RecordQueue {
  constructor(root: string, snapshot: () => RecordV2 | null, log: (l: string) => void);   // a null snapshot (no decided head yet) writes nothing
  request(): Promise<void>;     // serialized; resolves when a write that includes the state at call time has finished
  flush(): Promise<void>;
  readonly writes: number;      // count of completed record writes (test measurement)
  kill(): void;                 // drop queued writes and refuse new ones (the test-only abrupt stop)
}

// ProjectSync / CloneSync (test and later-plan accessors)
ProjectSync.attachmentOf(rel: string): Omit<Attachment, 'handle'> | undefined;
ProjectSync.flushStore(): Promise<void>;     // Repo.flush(), test only
ProjectSync.abort(): Promise<void>;          // test only: calls CloneSync.abort(); no persist, no `clean: true`, no Repo.shutdown()
CloneSync.abort(): void;
SyncOptions.storageWrap?: (a: StorageAdapterInterface) => StorageAdapterInterface;   // handed to makeRepo(root, syncServer, storageWrap); the harness's kill seam
// clone-harness.ts: CloneEnv.kill(), CloneEnv.flushStore(), CloneEnv.dropStoreWrites() (the wrapper starts dropping saves and
// removes now), and CloneEnv.holdStoreWrites(): () => void (saves wait until the returned function is called)
```

`attach()` follows the design note's section 1.2 exactly. In order: (1) set the new `Attachment` in the map, so every
flag set below lands on the live object; (2) call `host.noteDiskRewritten(rel)` when `host.isDeciding() || write` and
`!host.hasBuffer(rel)`, then `host.markBufferStale(rel)` unconditionally (the body decides, and the body, with the
`inert()` hook that reads `bufferStale`, is [GS-13c-2a](gs-13c2a-inert-binding.md); until then the stub does nothing).
`noteDiskRewritten` has a real body here, in `CloneSync`'s adapter: `const a = this.attachments.get(rel); if (a) a.diskRewritten = true;`
(it must not throw when no attachment exists yet), so [GS-12d](gs-12d-unclean-start-recovery.md)'s test 7 needs nothing later: a VS Code buffer restored dirty
binds **after** `startClone` returns (the `buffers.openPaths().forEach(bind)` loop in `project-sync.ts`), so
GS-13c-2a evaluates `bufferStale = diskRewritten && isDirty(rel)` at bind time and then clears the field;
`writeWithIntent` (GS-12c) and `restore` (GS-12d) call it too; (3) when the document differs from the current one,
`host.switchTo` sends `moved` on the old document, untracks it, and tracks the new one (today's `switchTo` body, so the
binding is inert from birth); (4) when `write`, call `writeWithIntent(rel, handle)`: it persists `pending = (key of the document text, its heads)`,
**awaits** that persist (it precedes a disk write, so `deferPersist` never defers it), then calls `writer.writeDoc`
([GS-12c](gs-12c-merge-disk-at-baseline.md) owns the final body of `writeWithIntent`, the one intent-write
implementation; until then the stub here does the same write inline); (5) read the disk, and when it equals the document's text at the current heads, `setBaseline(rel,
key(disk), handle.heads(), rawText)`, which clears `pending`, otherwise `baseline = null`; (6) `state = 'attached'`,
`noticed = false`, `setInert(rel, false)`, persist. `blob` and `gen` are required, so a call site cannot omit the
registration or the blob. The key is `baselineKey(bytes, binary)` from `@quarto/quarto-git-epochs/baseline`
(GS-3a), with `binary` from the document kind, never from sniffing; a binary document keeps its bare-hex `hash` field
(`createDoc` stores `hash: disk.key`, `project-sync.ts` near line 256) and the baseline key is stored beside it.
**Awaited persists cost a record write each**: step 6's persist awaits by default (decision AI), so a startup that
attaches N files one after another would write the record N times. The startup loop therefore passes `deferPersist:
true`, which skips only step 6's await (the request is still queued, and the queue coalesces the requests that arrive
while a write runs), and awaits `records.flush()` **once** after the loop. Test 12 pins the count; every other
sequential loop that attaches many files ([GS-12c](gs-12c-merge-disk-at-baseline.md)'s cost measurement and
[GS-16](gs-16-extension-startup.md)'s restore) passes `deferPersist: true` too.
`detach` sets `state = 'detached'`, `gen = null`, `baseline = null`, keeps `blob`, and calls `host.setInert(rel, true)`; a clone's row 6 detach then calls `relabeled(rel, headBlob, null)`.
`relabeled` changes only `blob` and `gen`; `markRemoved` sets `state = 'removed'`. `detachNoDoc(rel, blob)` (decision BQ)
creates the record for a file that a clone peer's row 6 decided when no canonical document was registered at HEAD's
blob, or the five-second wait for it ended with the document unavailable: it replaces any existing attachment with one
in state `detached` whose `doc` is `null`, with no handle, `blob` set, `gen`, `baseline`, and `pending` `null`, and calls
no `switchTo` and no `setInert` (nothing is tracked, and no binding exists; `attachmentInert` is still true for the
entry because its state is `detached`). A later `attach(rel, canonical, ...)` (the user's "Adopt shared version")
replaces it whole like any other attachment. Every mutator persists through the queue
and awaits it before returning (decision AI).

## Tests first

All in `vscode-sync-experiment/src/core/clone/` (`heads` are `UrlHeads`, the base58 form that `handle.heads()`,
`handle.view`, and `handle.changeAt` take, never the hex of `A.getHeads`). Items 1 to 6 are unit tests of
`Attachments` with a stub `AttachHost` (an in-memory disk), real `Repo` handles, and a `RecordQueue` over a temp
directory (new `attachments.test.ts`); the rest use `makeCloneEnv`.

1. `attach` with `write: false` on a document equal to the disk leaves `baseline = (key(disk), handle.heads())` and
   no `pending`; on a differing disk it leaves `baseline = null`. Fails: the module does not exist.
2. `attach` with `write: true` persists `pending` **before** the write (the stub writer's `writeDoc` reads the record
   from the queue's last write and asserts `files[rel].pending` is set), then the baseline equals the written key
   and `pending` is `null`.
3. `attach` over an existing attachment replaces it whole (new `doc`, `blob`, `gen`; `baseline` and `pending` reset),
   so a field of the previous document never survives the swap.
4. `detach`, `relabeled`, and `markRemoved` change only the fields named above and persist each time; `setBaseline`
   with heads that are not in the document's history is refused (it throws), and the assertion `docKeyAt(handle,
   heads) === key` holds for the current heads (checked always) and for older heads (checked in the tests, and in
   the extension only under `QUARTO_HUB_DEBUG`, since `handle.view` costs time proportional to the history).
5. `usableBaseline` is false when the text at the baseline heads does not hash to the key and when the heads are not
   in the history (`A.hasHeads(doc, decodeHeads(heads))`: the record holds `UrlHeads` and `A.hasHeads` takes the hex
   form, so convert on the way in with `decodeHeads` (and back with `encodeHeads`), imported from
   `@automerge/automerge-repo/slim`, which re-exports them; the extension imports only `/slim`; one place in `baseline.ts`);
   it is true after `setBaseline`. A CRLF disk text and the same text with LF give the same key, and a text file whose
   bytes contain a NUL is keyed as text (the document kind decides).
6. Record round trip (`record.test.ts`, replacing the version 1 cases near lines 24 and 34, which pin `version: 1`,
   the `blobs` field, and a foreign version 9, and moving the EPERM and EBUSY cases near lines 41 to 69 to the version 2
   shape: their `writeRecord(dir, { head, blobs: {} })` calls become `{ clean: false, head, files: {} }` and their
   assertions stay): `writeRecord` then `readRecord` returns `{ version: 2, clean, head,
   files }` with `UrlHeads`, `pending`, and `state` intact; a version 1 record and a corrupt file read as `null`; a record
   with one entry that lacks `doc`, and one with an `attached` entry whose `doc` is `null`, reads back without those
   entries; a `detached` entry with `doc: null` round-trips. Two `request()` calls in quick succession leave the later state on
   disk even when the first write is slow (a delayed earlier write cannot overwrite a later one), and `request()`
   does not resolve before a write that includes its state has finished. After `kill()`, `request()` writes nothing.
   See them fail.
7. **Every site leaves the fields the lifecycle table gives** (below), one test per row, each asserting
   `attachmentOf(rel)` (`blob`, `gen`, `state`, `baseline`) and the record read back with `readRecord` after
   `RecordQueue.flush()` (through `ProjectSync.flushStore()`): Create (`create-from-disk`), `wait-5s-then-create`, Attach, Join (the disk is written, and the
   baseline is the written key), `fork-then-attach`, `create-from-content-no-history`, `detach-and-ask` with and
   without an existing handle, a startup attach, `adopt`, `maybeReattach`, `useMyCheckout`, a relabel (after an
   owner's commit the attachment's `blob` is the new blob and its `gen` equals the generation the registry holds for
   the key), and `followPointer` tracking an untracked file that already exists on the disk. The seed pairs only a
   disk that **equals** the document; test the differing case at `startupAttach` and `followPointer`: `baseline` is
   `null` after `attach`, and the old merge that those two sites still call (replaced in GS-12c) is followed by
   `pairIfEqual`, so a baseline exists and the disk edit is in the document.
8. **A dropped file is decided again** (F-98): a participating file whose arrival is skipped (its disk file is
   absent) keeps its previous `blob` (or has none) and is a candidate at the next decision, instead of being recorded
   as decided by a wholesale replacement of the tree. Fails today: `decide` writes `this.blobs = tree` before the
   files are applied (near line 365).
9. **`createDoc` takes the disk text** (design note section 1.2): with a dirty buffer on `a.qmd` whose text differs
   from the disk, an arrival that creates a document (use `sideBranch`, as `clone-modes.test.ts` does) yields a document
   whose text is the **disk** text, and the attachment has a baseline (the dirty-buffer rule already says the typing
   reaches neither document). Fails today: `createDoc` prefers `buffers.getText(...)`
   (`project-sync.ts` near line 257), so the baseline is `null`.
10. **A kill without a clean shutdown.** The existing startup tests all call `dispose()` first
    (`clone-modes.test.ts` near lines 119 to 155), so none covers a kill. With the harness's new `kill()`, right
    after a remote edit was written to disk and after `flushStore()`: the record on disk holds the attachment's
    baseline as the write recorded it (`files[path].baseline` equals `attachmentOf(path).baseline` before the kill),
    and `clean` is `false`. A second case writes a record whose `baseline.heads` name a change that exists in no
    document, restarts, and asserts `usableBaseline` is false for that file (the restart restores attachments in
    GS-16; here the unit test is on `usableBaseline` with the fabricated record read through `readRecord`). The
    end-to-end no-doubling cases are GS-12c's and GS-12d's.
11. `dispose()` writes `clean: true`; a run that is not disposed leaves `clean: false`. **The order is flush, then the
    flag**: call `env.holdStoreWrites()`, edit a document so a save is queued, call `dispose()` without awaiting it, and
    assert the record on disk still says `clean: false` while the save is held (the flush has not finished); call the release
    function and await `dispose()`: the record says `clean: true`. A `clean: true` written before the flush would leave a
    record that claims a clean shutdown while the store lacks the heads.
12. **A startup attaches N files with a constant number of record writes.** Start a clone over 20 files and read
    `RecordQueue.writes`: it stays at or below a small constant (for example 3), not 20. Fails if the startup loop awaits
    each attach's persist.
13. **`kill()` can beat the store (decision BJ).** automerge-repo saves with a short delay, so a plain kill does not
    reliably lose a change; the test switches the storage wrapper before the edit it wants lost. (a) Call
    `env.dropStoreWrites()`, then edit a document through `other.edit`, wait until the clone's document has the edit, then
    `kill()`: after the restart the new repo's storage lacks that change. (b) Edit, wait, `flushStore()`, then
    `dropStoreWrites()` and `kill()`: the restarted storage has the change. (c) `abort()` does not call `Repo.shutdown()`
    (`vi.spyOn(Repo.prototype, 'shutdown')` is never called) and writes no `clean: true`. This proves the harness can
    produce a kill that beats the store, which [GS-12d](gs-12d-unclean-start-recovery.md) and
    [GS-16](gs-16-extension-startup.md) use. Case (c) fails while `abort()` calls `Repo.shutdown()` (a shutdown through
    the dropping wrapper would hide the loss in (a), so (c) is the check on the call itself).
14. **`detachNoDoc` records a file with nothing to attach to** (decision BQ; a unit test of `Attachments` with the stub
    host, in `attachments.test.ts`). After `detachNoDoc(rel, blob)`: `attachmentOf(rel)` has `doc === null`, `state ===
    'detached'`, `blob` as given, `gen === null`, `baseline === null`, `pending === null`, and no handle; the stub host
    saw no `switchTo` and no `setInert`; the record read back through `RecordQueue.flush()` and `readRecord` holds the
    entry with `doc: null`; `toRecord()` includes it. Calling it over an existing attached entry replaces that entry
    whole (no field of the old document survives). A later `attach(rel, handle, ...)` replaces it with a normal
    attached entry. Fails: the method does not exist.
15. **`makeCloneEnv` passes `options.clone` through.** `EnvOptions.options.clone.probe` set to a wrapper that counts
    `headSha()` calls is called by the started engine, in the first run and after `restart()`. Fails today: both
    `new ProjectSync` calls build `clone: { clock, pointer }` and drop the rest of `options.clone`.

## Checklist

Part A.

- [x] **First change: `makeCloneEnv` passes `options.clone` through** (`clone/clone-harness.ts`, the `new ProjectSync` calls
  near lines 120 and 148, in the constructor path and in `restart()`). Both build `clone: { clock, pointer: opts.pointer,
  ...opts.options?.clone }`, so `beforeReadDisk` (GS-12b), `writeHooks` (GS-12d), and the failure seams of GS-13a reach
  the engine. The same spread keeps `storageWrap` (below) a top-level `SyncOptions` field that the harness composes with its
  own wrapper. Test 15 first.
- [x] Write tests 1 to 6, 11, 13, and 14, see them fail.
- [x] `src/core/clone/baseline.ts`: `docKeyAt`, `docTextAt` (through `handle.view(heads)`; a binary document's key is
  `baselineKey(content, true)`), and `usableBaseline`. Keep `{heads, text}` per file in memory (`baselineText`) so the
  comparison in GS-12c uses the current text when the baseline heads equal the current heads, and rebuild it with
  `docTextAt` only after a restart. Never call `handle.history()` (its documentation calls it unusably slow); check
  "heads in the history" with `A.hasHeads`.
- [x] `src/core/clone/record.ts`: the version 2 record (`{ version: 2, clean, head, files }`, `RecordV2` from GS-3b with
  `UrlHeads` cast in this file only). `readRecord` validates the shape and returns `null` for any other version (a
  version 1 record is no record) and for a malformed record; it drops a corrupt entry (GS-3b's `isValidEntry`: a
  null or missing `doc` in any state but `detached`), so that file has no entry and is decided as new. An entry with
  `doc: null` in state `detached` is valid and reads back as written. `writeRecord` sorts the keys. Add `RecordQueue` (one per
  project): `request()` chains onto the previous write, takes its snapshot (`() => RecordV2`) **when it runs**, so an
  older write cannot overwrite a newer one, and coalesces requests that arrive while a write is running into one
  rerun. The write itself is the existing temp-and-rename, which renames a **file**, never a directory, and
  already retries `EPERM` and `EBUSY` (near lines 31 to 56); the rule about handles across a directory rename does
  not apply. Today `persist()` runs only at the end of startup, after decisions, on adopt and reattach, and at
  dispose; a debounce would leave a baseline older than the document store after a kill.
- [x] `src/core/clone/attachments.ts`: `Attachments` as above, and `src/core/clone/clone-sync.ts` constructs it with the
  `AttachHost` adapter described under "New names" (`isDeciding: () => this.deciding`; `CloneHost` gains no `isDeciding`),
  the `IntentWriter` (`CloneHost`'s `writeDoc` and `noteDiskRewritten`), and no write hooks. `CloneSync.persist()`
  becomes `await this.records.request()` (it is near line 676; `dispose()` is the method near line 684), and the snapshot is
  `{ head: this.decidedHead, clean: this.clean, files: attachments.toRecord() }`. **`decidedHead`** is the HEAD of the
  last *completed* decision (set at the end of `decide()` and of startup), not the `this.head` that `decide()`
  assigns before any file is applied (near line 364): the old code persisted the new head and blobs during a decision
  before files were applied (F-98), and the per-file `blob` now carries that truth. `clean` is `false` while running
  and `true` after the final persist of `dispose()`; the explicit "write `false` at start" and the use of the
  previous run's flag are [GS-16](gs-16-extension-startup.md) and [GS-12d](gs-12d-unclean-start-recovery.md). **A null
  `decidedHead` means the queue does not write**: `decidedHead` starts `null` and the snapshot callback returns
  `null`, so no record is written before a head exists. Startup seeds `decidedHead` from the record it read (its `head`)
  before the first write, so the first persist never replaces a good record with one that has no head. When GS-16 writes
  `clean: false` at start, it rewrites the old entries with the flag flipped, **never an empty `files` map**: an empty
  map would erase every baseline before the first decision.
- [x] **The kill seam, `dispose()` order, and the harness `kill()`, `flushStore()`, and `dropStoreWrites()`** (F-99,
  decision BJ). `ProjectSync.abort()` is a test-only stop with the semantics of a process kill: it calls
  `CloneSync.abort()`, which stops the gate (clearing its timers), unsubscribes the registry, calls `RecordQueue.kill()` so
  the queue drops further writes, persists nothing, and writes no `clean: true`; `ProjectSync.abort()` also stops the
  watcher, the buffers, and the follower, disconnects the network (`this.repo.networkSubsystem.disconnect()`, so the
  abandoned repo holds no live socket and cannot keep syncing as a ghost peer), and **abandons the repo without flushing
  it**. It must not call `Repo.shutdown()`, which flushes the document store, because a kill that the store has already
  survived cannot reproduce decision BJ's window (a record whose heads the store lacks). To make later storage writes
  lost, `SyncOptions.storageWrap` (above) is passed to `makeRepo(root, syncServer, storageWrap)` (`repo.ts`), which wraps its
  `NodeFSStorageAdapter`; the harness supplies a wrapper (a class delegating every `StorageAdapterInterface` method)
  whose `save` and `remove` become no-ops once its flag flips, or wait on a promise while writes are held
  (`CloneEnv.holdStoreWrites()` returns the release function; GS-12d's clean-flag test uses it). `CloneEnv.dropStoreWrites()` flips the current engine's
  flag, and `CloneEnv.kill()` flips it **before** it calls `abort()`, then builds a new `ProjectSync` with a fresh
  wrapper on the same folder and starts it, as `restart()` does near lines 145 to 151. A test that needs a kill that beats
  the store calls `dropStoreWrites()` before the edit it wants lost (test 13), because automerge-repo's short save delay
  makes a plain kill unreliable. `flushStore()` is `await this.repo.flush()`; the tests that assert the record call it
  first. **`dispose()` order**: `CloneSync.dispose()` stops the gate and the registry, then `await this.h.repo.flush()`,
  and only then sets `clean = true` and awaits the final record write (`request()` then `flush()`); today's `dispose()`
  persists with no flush before it, and `ProjectSync.dispose()` (near line 180) calls `clone.dispose()` first. GS-12d's
  tests pin the order (test 11 here pins it too). The fake host cannot unregister callbacks:
  `FakeWatcher.dispose()` clears every callback (so the old `ProjectSync` stops hearing events), but
  `FakeBufferHost.dispose()` is empty (`test-support.ts` near line 120) and its `opens` and `closes` arrays keep the
  killed engine's `bind` callbacks, so change it to clear both arrays, as `restart()` also needs.
- [x] **The old `startupDecision` adapter** (Part A, so the code compiles and the extension starts against the version 2
  record): `start()` (`clone-sync.ts` near line 229) passes the old `startupDecision` an adapter built from the version 2
  record, `{ head, blobs: { path: files[path].blob }, detached: [paths with state 'detached'] }`, until
  [GS-16](gs-16-extension-startup.md) replaces the call. `record.test.ts` moves to the version 2 shape here (test 6), and
  `clone-modes.test.ts` near line 154 (`readRecord(e.clone))?.detached`, which the version 2 record no longer has and which
  fails the typecheck from this part on) becomes `(await readRecord(e.clone))?.files['a.qmd']?.state` equal to
  `'detached'`; it passes once part B persists the state.
- [x] Extend `no-vscode.test.ts` to scan `core/clone/` as well as `core/*.ts` (it reads only the top level today),
  because this plan adds the first new files under `core/clone/` that the rule must cover.

Part B.

- [x] Write tests 7 to 10 and 12, see them fail.
- [x] **`CloneHost`** gains `hasBuffer(rel)` (this plan owns it and `noteDiskRewritten`; the latter lives in the
  `CloneSync` adapter, not on `CloneHost`)
  (`this.host.buffers.getText(this.absOf(rel)) !== null`: open, not merely bound), `writeDoc(rel, doc)`
  (`writeFileDoc(this.root, rel, doc)`, the `IntentWriter` member), and a stub `markBufferStale(rel)`
  (`project-sync.ts`'s `cloneHost()` near line 235, an inline object literal). `ProjectSync.startClone` still assigns
  `this.clone = clone` after `await clone.start()` (near line 221); [GS-12c](gs-12c-merge-disk-at-baseline.md) moves the
  assignment before it. `createDoc` from the disk text is owned by this plan (the code change and test 9); GS-13a keeps only a regression assertion.
  `createDoc` (near line 254) builds a text document from `disk.text`, never from `buffers.getText`. `switchTo` stays as
  the host's swap primitive (and `AttachHost.switchTo`/`setInert` stay) and its only caller is `Attachments.attach`; [GS-23a](gs-23a-extension-cleanup.md)
  inlines `switchTo` into `Attachments.attach` and removes `setInert` from `AttachHost`, `attach`, and `detach` for clone and mirror hosts.
- [x] **The handle has one source.** `Attachment.handle` is the handle that clone code reads for a synced file
  (decisions, `reconcile`, `restore`), and `attach` assigns it from the handle it hands to `host.switchTo`. The handle
  is absent exactly when `doc` is `null` (state `detached`, decision BQ): code that reads `a.handle` first checks
  `a.state !== 'detached'` or `a.doc !== null`, and every `reconcile`, `mergeDisk`, and binding path already skips a
  detached attachment.
  `ProjectSync.handles` stays in this plan: it is the tracking map of every mode (editor-only and hub-attached
  projects have no `Attachment`) and the follower, `bind`, and the disk handlers read it, so `track` and `untrack`
  keep writing it. The two never disagree for a clone file, and test 7 asserts that `attachmentOf(rel)`'s document id
  equals `handles.get(rel)?.documentId` after every site (a `doc: null` entry has no handle in either). `CloneHost.handleOf` keeps reading `handles` until a later
  plan changes it.
- [x] **Startup attaches with one record flush.** The startup loops (`startupAttach`, and the arrivals of `start()`)
  pass `deferPersist: true` and `await this.records.flush()` once when the loop ends (test 12).
- [x] **Derive the old per-file sets from the attachment**, and delete them: `detached` and `removed` become
  `state === 'detached'` and `state === 'removed'` (`isInert`, `mayWriteDisk`, `isRemoved`, `state()` in
  `CloneState.detached`, and `decide`'s `removedNow` loop, which calls `markRemoved`), and `genOf` becomes
  `attachment.gen`: `onSidecarSwitched` and `reevaluate` (`clone-sync.ts` near lines 617 and 642) look the generation up by
  **path**, `this.attachments.get(rel)?.gen ?? 0` (today's `this.genOf.get(h.documentId)` is keyed by document id, and the
  `?? 0` is the value they use today); the guard `gen !== null` is [GS-18b](gs-18b-extension-reevaluation.md)'s. `superseded`, `snapshot`, `ownWrites`, and
  `lastWritten` stay until GS-23a and GS-12c respectively. `CloneSync.blobs` (the participating tree at the last
  decision, no longer persisted) stays for `isTracked`, `adopt`, `maybeReattach`, `useMyCheckout`, and `decide`'s tree
  scan, but **the candidate test reads the attachment**: `decide` adds a file when `attachments.get(rel)?.blob !==
  tree[rel]` (near line 337), and the relabel branch reads `oldBlob` from the attachment. GS-13a rewrites `decide`.
- [x] **Migrate every current `switchTo` caller** to `attach` or a mutator, per the lifecycle table. Old callers, for
  reference: `startupAttach` (near lines 260 to 274), `enact`'s five registering branches (near lines 474 to 536),
  `adopt` (near line 570), and `maybeReattach` (near line 592); plus `ProjectSync.followPointer`
  (`project-sync.ts` near lines 279 to 286), which calls `track` directly: it receives CloneSync's closure as a second
  parameter, `followPointer(untracked, attach: (rel, handle) => Promise<void>)`, and the closure calls
  `attachments.attach(rel, handle, { blob: null, gen: null, write: false })`, then the old merge and `pairIfEqual`.
  The `startupDecision` adapter is part A's (above).
- [x] `ProjectSync.attachmentOf` and `cloneState()`: add `attachmentOf(rel)` returning the attachment without its
  handle; no change to `CloneState` (GS-13a adds `lastRows`).
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck, after `npm run build` in
  `ts-packages/quarto-git-epochs` (the extension resolves `./baseline` through `dist/`).

## The attach-blob lifecycle (merged from GS-18a)

Decision P: repair follows the attach blob only while it still equals the peer's HEAD blob, so the blob, the doc, and
the generation of an attachment must be right at every site. Each row is one test of item 7. Line numbers are today's
(`clone/clone-sync.ts` unless stated).

| Site | Today | Call after this plan | Fields afterward |
|---|---|---|---|
| Create (`create-from-disk`, `wait-5s-then-create`) | `enact` near lines 488 to 501 | register at `nextGeneration`, then `attach(rel, fresh, { blob, gen, write: false })` | `blob` = HEAD blob, `gen` = the registered one, baseline from the disk |
| Create with a retire (`retire-create-flip`) | near lines 474 to 487 (an old arrival step that GS-13a removes) | the same call after `registry.retire` | as Create |
| Attach (`attach-silently`) and Join (`join-with-notice`) | near lines 502 to 513 | `attach(rel, canonHandle, { blob, gen: canon.gen, write: action === 'join-with-notice' })` | Join writes the document through the intent, so the baseline is the written key |
| `ordinary-sync` (a case collision) | near lines 466 to 467: returns before any attach | unchanged in this plan (it writes no blob and calls no attach). After GS-13a: `relabeled(rel, blob, a.gen)`, so the file stays in ordinary sync with no registry write and its `blob` equals HEAD's, because a stale `blob` would make decision BF's guard request a decision at every sync | after GS-13a: `blob` = HEAD blob; `gen`, `state`, and `baseline` unchanged |
| `stay-live` and `re-baseline` (arrival step 2a) | near lines 468 to 473: `superseded.add`, `attachedClean` | unchanged in this plan (they write no blob and call no attach). `arrivalCase` (GS-3b) has no step 2a rows, so after GS-13a `enact` never reaches them: a file attached to the canonical document at a new blob is decided by rows 3 and 4 and ends in `relabeled(rel, newBlob, gen)` (the Relabel row), and a retired-by-other document no longer exists | after GS-13a: none; GS-13a deletes the two branches |
| `fork-then-attach`, `create-from-content-no-history` | near lines 514 to 529 | register at `nextGeneration`, then `attach(rel, forked, { blob, gen, write: false })` | `gen` = the registered one |
| `detach-and-ask` | near lines 530 to 536 | when the file has no handle and a canonical one loaded: `attach(rel, canonHandle, { blob, gen: canon.gen, write: false })`; then `detach(rel)` | `state = 'detached'`, `gen = null`, `baseline = null`, `blob` kept |
| A startup arrival | `start()` near lines 203 to 245, through `arriveFile` | as the branches above | as the branches above |
| A startup attach | `startupAttach` near line 260 | `attach(rel, handle, { blob, gen: canon.gen, write: false })`; `detach(rel)` when it stays detached; otherwise the old merge, then `pairIfEqual` | restored from the record in GS-16 |
| `adopt` | near line 556 | `attach(rel, handle, { blob: this.blobs[rel], gen: canon.gen, write: true })` | `noticed = false`, baseline from the written bytes |
| `maybeReattach` | near line 582 | `attach(rel, handle, { blob, gen: canon.gen, write: false })` | `noticed = false` |
| `useMyCheckout` | near line 599 | `writeBytes`, then `detach(rel)` (no intent: it writes the blob's bytes, not a document) | detached |
| A relabel | `decide` near lines 376 to 382 (`moveForward`) | `relabeled(rel, newBlob, gen)` (never touching `state` or `baseline`) with `gen` read from the registry view after the move (`entries` at `(path, newBlob, doc)`); GS-13a reads the generation that `relabel` returns | `blob` and `gen` move together; the baseline is untouched; a later repair never registers the key at a lower generation than the established one |
| `followPointer` | `project-sync.ts` near line 279 | `attach(rel, handle, { blob: null, gen: null, write: false })` | not participating: `blob = null`, but it has a baseline (decision AE) |
| Leaving a document for another | `switchTo` near `project-sync.ts` line 243 | `attach` replaces the whole attachment | no field of the old document survives; another peer's relabel of the old document cannot cause a repair of a key this peer no longer holds |
| A whole-project rebind | `rebindFolder` (`clone/rebind.ts` near line 46) removes the record | nothing (the process stops; the next start reads no record) | the record is absent |
| A clone's row 6 with nothing shared (decision BQ) | GS-13a | `detachNoDoc(rel, headBlob)` when no canonical document is registered at HEAD's blob or the five-second wait ended unavailable; when a canonical document loads, the `detach-and-ask` row above applies instead | `doc = null`, no handle, `state = 'detached'`, `blob` = HEAD blob, `gen = null`, `baseline = null`; restored by GS-16 without a document load |
| An owner's row 6, and origination | GS-17a | `attach(rel, fresh, { blob, gen: null, write: false })`; `originate` writes the version 2 record | GS-17a asserts them |
| A sidecar replaced | `onSidecarSwitched` near line 612 | nothing here | [GS-18b](gs-18b-extension-reevaluation.md) owns the repair guard and this case |

## Out of scope

The save of a bound buffer (GS-12b); the baseline-aware merge, `reconcile`, `mergeDisk`, and the intent write outside
`attach` (GS-12c); the recovery look-back and the `suspect` flag (GS-12d); restoring attachments from the record at
startup (GS-16: until then the old `startupDecision` runs through the adapter and the in-memory baseline is rebuilt by
`attach`); using the baseline in decisions (GS-13a); the inert hook that reads `bufferStale` (GS-13c-2a); the repair
guard (GS-18b); removing `switchTo`, `setInert`, `snapshot`, and `superseded` (GS-23a).

## Notes from the run

Both parts ran in one session on `plan/gs-gs-12a`; there was no cut. Evidence: `npx vitest run src` in
`vscode-sync-experiment` passes 380 tests (the baseline before this plan was 343), `tsc --noEmit` passes for the main,
`e2e`, and `demo` projects, and `ts-packages/quarto-git-epochs` was rebuilt first. Test 9 was confirmed to fail against
the old `createDoc` (buffer text preferred). The extension is not user-visible here (no end-to-end binary run: the
suite drives the real `ProjectSync` and `CloneSync` over a test hub and real git repositories).

Decided where the plan left it open:

- `CloneHost.writeDoc` delegates to `ProjectSync.writeDoc` (which records the written key through `noteWritten`), not
  to bare `writeFileDoc`: `lastWritten` and `ownWrites` stay until GS-12c, and without the bookkeeping a `join` write
  restarts the gate's quiet window as if the user had typed.
- `followPointer` gets one closure from `CloneSync` that does attach, the old merge, then `pairIfEqual`, because
  `ProjectSync.clone` is assigned only after `clone.start()` returns (GS-12c moves that assignment).
- `detach-and-ask` and `useMyCheckout` on a file with no attachment call `detachNoDoc(rel, blob)`, so a file the old
  code put in the `detached` set is still recorded as detached.
- `decide`'s candidate test is `attachment.blob !== tree[rel] || state === 'removed'`: a removed file keeps its old
  blob, so the extra clause keeps the old behavior for a file that comes back with the same blob.
- `re-baseline` (`attachedClean`) sets `state = 'attached'` on a detached attachment in place; GS-13a deletes the branch.
- Tests 7 to 13 and 15 are in `clone-modes.test.ts`; test 10 reads the record before `kill()`, because the harness
  `kill()` immediately starts the replacement engine, which rewrites the record.
- Test 12's bound is 4 record writes for 20 files.
- Tests and implementation for parts A and B were written in one pass for the unit tests (`attachments.test.ts`,
  `record.test.ts`), so those were not watched failing first; the engine-level tests 7 to 13 and 15 ran after the
  migration, and test 9 was checked against the old code.


## Clears

[GS-12b](gs-12b-bound-save-baseline.md) and [GS-12c](gs-12c-merge-disk-at-baseline.md) can start. GS-13a also waits
for it.
