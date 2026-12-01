---
title: 'Git epochs: one attachment per file, one reconcile, and the discard marker on the change'
date: 2026-12-02
description: 'Design for the adopted simplifier proposals 1, 2, 3, and 6: a single Attachment record per synced file built by one attach function, one serialized reconcile per file with a persisted write intent, the recent-state look-back limited to an unclean start, and the owner discard announced by an Automerge change message. Lists what each contract section keeps, changes, or removes, and the fate of the plans.'
status: approved
---

**Amends:** [the contract](git-epoch-registry-contract.md) and
[the simplification epic](../plans/2026-11-30-git-epochs-simplification.md). Decisions A to AT stand except where a
line below says **CHALLENGES**. Proposals 4 (relabel, then re-evaluate) and 5 (owner backstop without a requested
decision) are deferred, so `arriveIfCanonicalElsewhere`, `requestDecision`, and the hub's per-file latch stay as planned.

**Provenance.** Drafted by the simplifier agent from a read of the notes and the code, then checked in part. The
change-message spike (section 1.6) ran on 2026-12-02 and passed, except for one step that was not run: a live sync from
samod to automerge-repo. It is inferred to work, and GS-17b and GS-25a check it. The premises in section 8 that are
not marked as checked are still to verify.

## 1. The model

### 1.1 State: one Attachment per synced file (extension)

Today the extension keeps per-file state in parallel containers: `blobs`, `detached`, `superseded`, `removed`,
`genOf`, `snapshot`, `ownWrites`, `lastWritten` (`vscode-sync-experiment/src/core/clone/clone-sync.ts:119-128`) and
`handles` (`project-sync.ts:80`). The plans add a baselines map, an attach map, a `noticed` set, and a second inert
flag. They are replaced by one map, `path -> Attachment`:

```ts
interface Attachment {
  doc: string | null;             // the document this path is attached to; null only in state 'detached' (decision BQ)
  blob: string | null;            // blob at which a row was last applied to this path; null: not participating
  gen: number | null;             // generation of the registry key (path, blob, doc) this peer holds; null: unregistered
  state: 'attached' | 'detached' | 'removed';
  baseline: { key: string; heads: UrlHeads } | null;   // null: no usable baseline
  pending: { key: string; heads: UrlHeads } | null;    // write intent, section 1.4
  // in memory only:
  handle?: DocHandle<FileDoc>;    // absent only when doc is null
  baselineText?: string;          // raw text at baseline.heads, for the raw comparison (decision W)
  bufferStale: boolean;           // a dirty buffer met a rewrite: the binding is inert until the buffer is clean
  diskRewritten: boolean;         // git or this peer rewrote the file while no buffer was bound (decision BD)
  noticed: boolean;               // NOTICE_DETACHED already shown (decision O)
  suspect: boolean;               // unclean start, not reconciled yet (section 1.5)
}
```

Derived, no longer stored:

| Old state | Now |
|---|---|
| `blobs[path]` | `attachment.blob` |
| attach map `{blob, doc, gen}` | `blob`, `doc`, `gen`; "has an attach blob" is `gen !== null` |
| `detached` set, `removed` set | `state` |
| `genOf` (keyed by document) | `gen` |
| `superseded` | removed with retire (GS-23a) |
| `snapshot`, held set | removed (GS-23a) |
| `lastWritten`, `ownWrites`, `noteWritten` | an own write is `key(disk) === baseline.key` or `pending.key` |
| detach inert flag and dirty inert flag | `state === 'detached'` or `bufferStale` |
| `docMatches`, the persisted-entry check | the baseline and the registration live inside the attachment that names the document |

### 1.2 Transitions: one `attach()`

`CloneHost.switchTo(rel, handle, { writeDisk })` (`project-sync.ts:243-252`) becomes the only function that creates or
replaces an attachment:

```ts
attach(rel, handle, a: { blob: string | null; gen: number | null; write: boolean }): Promise<void>
```

1. Set the new Attachment in the map, so the flag in step 2 lands on the live object.
2. `markBufferStale(rel)`, called unconditionally: its body decides whether the buffer is stale (dirty, during a
   decision). The call comes **before** `track()` binds, so a new binding is inert from birth.
3. When the document differs from the current one: send `moved` on the old document, untrack it, and track the new one
   (the binding starts inert when the flag is set).
4. When `write`: write the document to disk through the intent write of section 1.4.
5. Read the disk. When it equals the document's text at the current heads, `baseline = (key(disk), heads)`; otherwise
   `baseline = null` (the next reconcile handles it).
6. `state = 'attached'`, `noticed = false`, persist.

The fields are required, so a call site cannot omit the registration or the blob. Four small mutators cover the
rest. Each persists the record:

- `detach(rel)`: `state = 'detached'`, `gen = null`, `baseline = null`.
- `detachNoDoc(rel, blob)`: creates the attachment for a file that has none and nothing shared to attach to:
  `doc = null`, no handle, `blob` set, `gen = null`, `state = 'detached'`, `baseline = null`, `pending = null`. A clone
  peer's row 6 uses it when no document is registered at HEAD's blob or the canonical document does not load
  (decision BQ).
- `relabeled(rel, blob, gen)`: sets `blob` and `gen`.
- `markRemoved(rel)`: `state = 'removed'`.

The startup loader (section 4) is the only other producer of attachments, and it follows the same order: set the
attachment, then track, then bind.

**`createDoc` must create from the disk text.** Today it prefers the buffer text
(`project-sync.ts:257`: `this.host.buffers.getText(this.absOf(rel)) ?? disk.text`). With a dirty buffer the new document would then differ
from the disk, step 4 would leave no baseline, and an owner's row 6 would repeat at the next decision (defect V2).
The dirty-buffer rule already says the typing reaches neither document.

### 1.3 The single reconcile rule (unbound files)

One function replaces `mergeDiskIntoDoc` (`project-sync.ts:474`), `onDocChange` (`:632`), `writeDoc` (`:652`),
`onDiskChange` (`:660`), and the catch-up. It is modeled on the hub's `sync_document_gated`
(`crates/quarto-hub/src/sync.rs:128-294`), runs serialized per file, and coalesces triggers that arrive while it runs
into one rerun.

```text
reconcile(rel, { ungated, noBaseline, backstop }):
  a = attachment(rel); return unless a.state == 'attached' and rel has no bound buffer
  if gate closed and not ungated: deferred.add(rel); return
  D = read disk; if absent: return                     (absent-disk rule)
  if gate closed and not ungated: deferred.add(rel); return   (re-check after the read, as sync.rs:145)
  1. if text(doc) == D raw:  setBaseline(key(D), heads); return
  2. if staleBlob(rel):  request a decision; return    (attachment blob differs from HEAD's, decision BF)
  3. if a.suspect and no message:  look-back (section 1.5)
  4. if a.baseline == null:  merge at the current state with a warning   (noBaseline 'merge-at-current')
                             or return 'no-baseline'                    (noBaseline 'skip')
  5. if D differs raw from a.baselineText:               (the disk changed)
       backstop test (contract, unchanged; only when backstop is true): may request a decision and return
       H' = handle.changeAt(a.baseline.heads, updateText(D))   (binary: replace the content)
       setBaseline(key(D), H')
  6. M = text(doc), H = heads
     if M != D:  a.pending = (key(M), H); persist
                 re-check: run the gate check() again and re-read the disk;
                 if the gate closed or the disk no longer equals D: drop pending, deferred.add(rel); return
                 write M; setBaseline(key(M), H)
```

`setBaseline` clears `pending`, stores `baselineText`, and persists synchronously (decision AI). It is a no-op, with
no record write, when the key and heads equal the current baseline and `pending` is null.

**The stale-blob guard (step 2, decision BF).** A decision that drops a file (read failure, `cat_blobs` failure, or
failed attach) leaves the attachment at its old blob. Git has rewritten that file, so merging its text into the old
document would record git's rewrite as an author edit, and the next decision would read the result as row 4
(relabel). For a participating file whose attachment blob differs from HEAD's blob (the tree the last decision read),
ordinary sync therefore requests a decision through the existing request path and its per-file latch, and returns
without merging or writing. The host answers through a synchronous `ReconcileHost.staleBlob(rel)`. The decision's
ungated `reconcile` pass skips the files the decision dropped, for the same reason.

**The write-time re-check (step 6, decision BO).** The gate can close, or git can write the file, between the first
read and the disk write. After persisting `pending` and immediately before the write, `reconcile` runs the
synchronous gate check again and re-reads the disk. When the gate closed or the disk no longer equals D, it drops
`pending`, records the file as deferred, and does not write. The hub's `sync_document_gated` has the same
read-then-write gap and no such re-check. That gap is pre-existing and accepted: git's write window is
milliseconds, and the `skip_file` 500 ms guard and the second gate check remain the mitigation.

**`mergeDisk`.** `mergeDisk(rel, { message?, noBaseline?, backstop? })` runs steps 1, 3, 4, and 5 (never the
stale-blob guard) and resolves to a `MergeResult`, an object `{ outcome, heads? }` whose `outcome` is
`'skipped-equal'`, `'unchanged'` (`changeAt` returned `undefined`), `'merged'` (a change was committed),
`'merged-at-current'`, `'no-baseline'`, or `'backstop'`. The defaults are `noBaseline: 'skip'` and `backstop: false`; an ordinary `reconcile` passes
`'merge-at-current'` and `true`, and the decision's ungated pass passes `'skip'` and `false`. A `message` (the owner's row 2, section 1.6) also sets the change time and skips the look-back. The two
bound-file cases in section 5 call it.

**Callers.**

- A disk event and a document change event.
- The end of startup.
- An unbind.
- The decision, which calls `reconcile(rel, { ungated: true, noBaseline: 'skip', backstop: false })` for every
  attached unbound file that it did not drop, after its per-file actions. That call is the former catch-up. It passes
  `backstop: false` because the decision answers a backstop request, so a backstop on its own pass would request
  another decision and loop (decision AF); only an ordinary `reconcile` passes `backstop: true` and
  `noBaseline: 'merge-at-current'`.
- The gate reopen, for `deferred`.

**The single baseline update rule.** The baseline is set to `(key(X), H)` only when the peer has just observed that
the disk bytes `X` equal the document's text at heads `H`, through `setBaseline`, which asserts it. There are three
observers:

1. `attach()` step 5.
2. `reconcile` steps 1, 5, and 6.
3. `pairBound(rel)` for a bound file: when the disk text equals the binding mirror's text, the baseline is
   `(key, mirror.heads)`; when a bound buffer unbinds and they differ, the baseline becomes `null` only when key(disk)
   differs from the baseline's key. When the disk is unchanged since the baseline, a fork at the baseline is a no-op,
   so the doubling that a `null` baseline prevents cannot occur. The baseline stays, and the `reconcile` that follows
   the unbind writes the document to the disk (the typing is already in the document, decision V). A "Don't Save"
   close therefore does not delete collaborators' text through the no-baseline fallback.

`pairBound` runs at a save event, after a splice, at unbind, and at the end of re-pair. These replace the seven update
points of decision AG and the unbind re-pair of decision AI:

| Old update point | Observer |
|---|---|
| A write, a merge | `reconcile` |
| First contact, in all its forms | `attach()` |
| A bound save, a clean buffer after a splice, the unbind re-pair | `pairBound` |

Step 3 pairs the disk with `H'`, the heads `changeAt` returns for the forked change, not with the merged heads: the
text at `H'` is the disk text even when remote edits are concurrent (premise P1).

### 1.4 Write intent (decision AP, amended)

Before every document-to-disk write the peer persists `pending = (key of the text to write, its heads)`, then writes,
then commits the baseline and clears `pending`. Both record writes go through the serialized queue of GS-12a.
`reconcile` is serialized and coalescing, so a burst of remote changes costs one write pair per pass, not one per
change.

At restart, the peer validates a `pending` entry before adopting it: its heads must be in the document's history, and
the text at those heads must hash to its key. An entry that fails validation is dropped and the file is `suspect`. A
valid entry is resolved against the disk before any decision:

| The disk's key equals | Result |
|---|---|
| `pending.key` | The write landed: `baseline = pending` |
| `baseline.key` | The write never happened: drop `pending` |
| Neither | Drop `pending`; the file is `suspect` |

This is not the alternative decision AP rejected (the record written before the disk write, replacing the baseline):
the old baseline is kept beside the intent, so a kill before the write does not look like a row 2 discard.

**The store-flush window (decision BJ).** The record write and the document store's flush are separate. A kill
between them leaves record heads that the store lacks, so the baseline fails its startup check and is unusable, and an
owner can then take row 6 (a new document and a pointer flip for all followers). No text is lost. The peer does not
flush the store before every baseline commit, because that adds a disk write to every reconcile write; it flushes at
dispose. This is an accepted gap.

`dispose()` runs `repo.flush()` first and then writes the final record with `clean: true`, so a kill between the two
leaves `clean: false` and the next start takes the look-back.

### 1.5 Recovery look-back, only after an unclean start

The record carries `clean`: `false` is written at start, `true` at dispose (after the flush, section 1.4). A start that reads `clean: false` marks
every attachment `suspect`. In `reconcile` step 3, for a suspect file whose disk differs from its baseline, the peer
searches the current heads and the heads after each of the last 50 changes for a state whose text equals the disk. On
a match the baseline becomes that state and nothing is merged. `suspect` is then cleared, match or not.

The look-back guards the peer's own interrupted write, which the write intent already makes exact, so it runs only for
a plain `reconcile` of a suspect file. `mergeDisk` with a `message` (the owner's row 2) skips it. After an unclean
start the look-back would find the text that the owner's discard removed among the recent states and merge nothing,
and `reconcile` step 6 would then write the document back over git's clean tree. Two limits are accepted. The prefix
list of states can miss the forked state `H'` when concurrent changes interleave, which is rare. And a user's external
undo-and-save while the extension was down, on a suspect file, reads as the peer's own state, so `reconcile` writes
the undone text back.

In steady state the look-back never runs. So a disk that returns to an earlier text (an owner's `git stash` or
`git restore`, `git checkout <rev> -- file`, an external undo) is a disk change and merges at the baseline as a
deletion. The always-on guard of GS-12c would have skipped it and later written the discarded text back.

A file with `baseline == null` and a disk that differs from the document keeps the accepted fallback: merge at the
current state and log a warning (`noBaseline: 'merge-at-current'`).

### 1.6 The discard marker

**CHALLENGES DECISIONS E, Y, and AB** (mechanism only). The owner's row 2 merge commits with the change message
`DISCARD_CHANGE_MESSAGE = "git:discarded"`, a constant in the shared package, mirrored in Rust, and listed in
`vocabulary.json`. The ephemeral `discarded` message, its CBOR encoding, and its per-sender receive window are not
built.

**Measured** (spike, 2026-12-02: `@automerge/automerge` 3.5.0, `automerge-repo` 2.6.0-alpha.5, Rust `automerge`
0.12.0 as the hub pins it, samod 0.16.0). The message survives `change`, `changeAt`, `handle.change(fn, { message })`,
`handle.changeAt(heads, fn, { message })`, merge, `save` and `load`, and a fork-then-merge, in both languages. A
Rust-saved document with the message loads in JavaScript. A receiver reads it with `getChangesMetaSince(doc, seen)`,
which returns `message`, `actor`, `time` (Unix seconds), and `hash` per new change, at about 0.3 ms per call on a
5,001-change document, independent of the delta size. **Not measured:** a live sync from samod to automerge-repo. Sync
ships whole change bytes, so it should work; GS-17b and GS-25a check it.

**Who sets it.** Only the two owner row 2 merges, and nothing else:

- **Hub.** The ungated row 2 sync inside the decision. The fork's transaction becomes
  `forked.transact_with(|_| CommitOptions::default().with_message(DISCARD_CHANGE_MESSAGE).with_time(now_secs), ...)`
  (`crates/quarto-hub/src/sync.rs:213-220`; the `fork()` fallback at `:193-200` keeps the message too). The binary
  sync takes the same option.
- **Extension owner.** `mergeDisk(rel, { message })` at row 2, for an unbound file (inside the decision's reconcile)
  and for a bound file (section 5), through `handle.changeAt(heads, fn, { message })`.

Ordinary reconcile, row 1, a clone peer, and a follower never set it. A peer that makes the same deletion in its own
transaction carries no marker, which is right: only the owner's discard is announced.

**What the marker is.** It sits on the change that deletes the text, so it cannot arrive before, after, or without
the deletion. The contract's "after the deletion has merged" and its warning about ordering are no longer needed. A
merge that changes nothing produces no change and therefore no notice. A discard cannot be separated from its message,
and the marker stays in the document's history.

**Receivers.** The list is the contract's: `hub-client` (also the editor of `q2 preview --ui editor`), mirror and
editor-only folders, and a clone peer. The read-only viewer is not a receiver (decision AR). A peer with the owner
role does not run the receiver. A project has one owner, so a marker that any other peer sees came from the owner, and
the notice texts ("The project owner discarded ...") need no name. The change's actor is not used: it is an Automerge
actor id, not a peer id, and like the old payload `peerId` it is not verified.

**Recipe**, one per document handle the surface holds:

```ts
let seen = A.getHeads(handle.doc());          // at load: history before this point is never announced
handle.on('change', ({ doc }) => {
  for (const m of A.getChangesMetaSince(doc, seen)) {
    if (m.message === DISCARD_CHANGE_MESSAGE && fresh(m.time)) aggregator.note(handle.documentId, m.hash);
  }
  seen = A.getHeads(doc);
});
```

Rules:

1. **Strict comparison.** `message` is `null` on ordinary changes; compare with `===` against the constant.
2. **A fresh load announces nothing.** `seen` starts at the heads the handle had when the surface first held it. The
   marker stays in the history forever, so this keeps a page load, a new mirror, or a follower swap to a document that
   holds an old discard silent. After a flip, the new handle gets its own `seen` at its loaded heads.
3. **A reconnect announces once, as an aggregate, unless the marker is old.** Changes that arrive after a
   disconnection pass through the same handler, and the follower's text changes at that moment, so the notice
   explains what it sees. All markers of one burst fall in one aggregator window and give one notice. `fresh(time)`
   drops a marker whose `time` is more than 24 hours behind the receiver's clock, so a cached copy opened weeks later
   does not announce history. A `time` of 0 or absent counts as fresh. The cutoff is far above plausible clock skew;
   its value is open question 4.
4. **Aggregation.** The aggregator of GS-9 keeps its 300 ms quiet interval and injected clock, and deduplicates by
   `(document id, change hash)`. A folder, which holds every document, shows `NOTICE_OWNER_DISCARDED` with a count; a
   browser, which listens on the documents it shows, usually shows the single-file form. The texts are unchanged.
5. **Cost.** `getChangesMetaSince` runs on every change event with no filter.

**Unchanged.** The hub's `discarded` decision record and the extension's `events.jsonl` line stay the durable trace.
The accepted gap that an author's manual undo followed by an unrelated commit can trigger the notice is unchanged
(decision E's wording).

**Fallback.** Only if the live samod-to-automerge-repo check fails: the ephemeral discard design. Its full spec is in
git: run `git show fc2d353f0^:claude-notes/designs/git-epoch-registry-contract.md` and read the "Presence messages"
and "Discard marker" sections of the ninth pass.

## 2. Contract sections: kept, changed, removed

| Section, item | Fate | Reason |
|---|---|---|
| **Last-synced baseline:** definition (key and heads), `baselineKey`, the document kind decides binary (T) | Kept | |
| Hub: the checkpoint is the baseline; line-ending variants (K) | Kept | |
| Extension: update points 1 to 5 and the unbind re-pair | Changed | One rule, three observers (1.3); an unbind sets `null` only when the disk differs from the baseline (BI) |
| A save advances only when the mirror equals the saved text (V) | Kept | It is `pairBound`'s condition |
| Persist synchronously after each advance (AI) | Kept; one more write per document-to-disk write | The intent (1.4) |
| A baseline for every synced file, participating or not (AE); binary replaces | Kept | `blob: null` for a file that does not participate |
| Raw comparison in ordinary sync, folded key in the decision (W) | Kept | `baselineText` |
| Checks before use (U): heads in history, text at heads hashes to key | Kept | Run by the startup loader and by `setBaseline`'s assertion |
| "A baseline whose `doc` is not the attached document is unusable" | Removed | Cannot occur: the baseline is a field of the attachment |
| **Gate and controller:** markers, quiet window, cap, index trigger, subprocess hygiene | Kept | |
| Own-write detection | Changed | Derived from the baseline or pending key, as the hub does (`context.rs:613-617`) |
| Events while the gate is closed | Changed | Recorded in `deferred` and reconciled at reopen, not dropped |
| **The decision:** inputs, candidates, the six rows, row order, relabel (AD), row 4 (N), jj, `ReadOnly` | Kept | |
| `stayDetached` input; a detached file with an unchanged blob is not a candidate (row `-`); a detached file with a changed blob is decided like a file with no usable baseline, and rows 3 and 4 never apply to it | Added (BN) | Without it, `detach()` nulls the baseline, so a clean detached file takes row 2 again at every decision and a detached peer's own commit relabels the shared document. The hub has no detached state and passes `false` |
| A file the decision dropped "is decided again" | Changed (BF) | Ordinary sync does not merge or write it meanwhile |
| `blobChanged`: "differs from its blob id at the previous decision" | Changed | Differs from `attachment.blob`, the blob at which a row was last applied to this path. Both peers replace the map wholesale today (`git_epochs.rs:835`, `clone-sync.ts:364`), so a file the decision skipped is later read as row 2 |
| Absent-disk rule, skip-worktree delete check | Kept | An absent file's attachment is untouched, so a blob change is still seen when it returns |
| Owner row 2 (A, AC, AF, AJ): ordinary edit, merged inside the decision, at the baseline's heads | Kept | `mergeDisk` |
| Clone row 2, reattach, failed reattach (F, O) | Kept | |
| Clone row 6 "detach and ask" | Changed (BQ) | A detached entry may have `doc: null` when no document exists to attach to, so the file always has an entry and the notice shows once |
| Disk-event backstop; requests a decision | Kept | It sits in `reconcile` step 5; a bound file tests it at the disk event. The condition (blob unchanged, disk equals blob, disk differs from baseline) is unchanged for an unbound file; a bound file adds one more (the disk text differs from the binding's mirror text, decision BY), so a save that types back to HEAD's text does not detach the file |
| Ordinary sync of a file whose attachment blob differs from HEAD's blob | Added (BF) | Requests a decision through the latch and returns, without a merge or a write: `reconcile` step 2, and the hub's ordinary path of `sync_document_gated` |
| "The backstop runs after the own-write echo check" (GS-13b) | Removed | An own write equals the baseline or pending key, so it never reaches step 5 |
| **Arrival:** Create, Attach, Join, disk guard (AQ), unavailable, fork rule, case collision, binary | Kept | Each ends in `attach()` |
| **Registry operations:** register, canonical, next generation, relabel, needs re-evaluation | Kept | |
| Attach blob and its lifecycle at named sites | Changed | The fields `blob` and `gen`; every site goes through `attach`, `detach`, or `relabeled` |
| Repair (G, P): key gone, still attached, attach blob equals HEAD blob; gate open | Kept | Condition: `gen !== null`, the key `(path, blob, doc)` is gone, and `blob` equals HEAD's blob |
| **Re-evaluation** | Kept | |
| **After a decision:** steps 1 to 3, 6, 7 | Kept | |
| Step 4, catch-up (extension only, U) | Changed | The decision calls `reconcile` ungated for every attached unbound file. Same coverage and cost; it also writes a remote edit that arrived during the pause |
| Step 4, recent-state guard (AP) | Changed | Unclean start and plain `reconcile` only; `mergeDisk` with a `message` skips it (BH); own writes are exact through the intent (1.4) |
| Step 5, buffers: pause, splice at the mirror's heads, dirty-buffer rule, inert, five clean checks (AA, AC, AJ, AO) | Kept | Inert is derived (section 5) |
| Leaving inert: re-pair by merging the disk first (AO, AJ) | Changed (BG) | The re-pair splices the buffer text into the document at the mirror's heads, then `pairBound` (section 5) |
| **Startup:** the decision always runs; rule H | Kept | |
| Record shape | Changed | Section 4 |
| "The document it would attach to loads first" (GS-16) | Changed | The record's document loads; a different canonical document is the re-evaluation case |
| Hub: no record, startup registration | Kept | |
| **Follower surfaces:** swap, notices, moved message, status route, vocabulary | Kept | |
| Discarded presence message, CBOR encoding, receive window with sender dedup, delivery and ordering notes | Removed | Replaced by the change message `git:discarded` on the owner's row 2 merge (1.6); measured |
| Receivers of the discard notice; the viewer is not one (AR); notice texts | Kept | The receiver reads change metadata on the handles it already holds |
| **Accepted gaps:** "A kill followed by more than 50 changes" | Changed | Applies only to an unclean start, and not to the peer's own writes |
| The window between the record write and the store flush | Added (BJ) | Section 1.4 |
| An external undo-and-save while the extension was down, on a suspect file | Added (BH) | Read as the peer's own state (1.5) |
| Mirrors merge binary disk events | Added (GS-12e, confirmed: BS) | Before, a mirror's `onDiskChange` ignored non-text documents; now `reconcile` replaces a binary document's content, last writer wins; unchanged bytes change nothing |
| A kill between `originate`'s `repo.flush()` and its record write | Added | A bound folder with no record: a clean file takes row 5, a dirty one row 6, and a dirty owner creates a second document |
| The hub's read-then-write gap | Added (BO) | Pre-existing (1.3) |
| "The discard notice is best effort" | Changed | Delivered with the edit, also after a reconnect (within 24 hours); a fresh load or a late joiner still sees nothing |
| "A file that returns from a sparse checkout ... looks like a discard" | Kept for an unchanged blob | A blob that changed while the file was absent is now row 5 or row 6 |
| "Ordinary sync without a baseline (extension)" | Kept | |
| Every other gap | Kept | |

## 3. The Rust hub

**Attachment.** `last_tracked: BTreeMap<String, String>` and `generations: HashMap<String, i64>`
(`git_epochs.rs:139-140`) become one map, `path -> HubAttachment { doc, blob, generation: Option<i64> }`. The
baseline stays the sync checkpoint in `SyncState`, keyed by document id, unchanged.

**Blob per applied row.** `blob` is set when a row is applied to that path, never wholesale. The three wholesale
writes go: `git_epochs.rs:515`, `:588`, and `:835`. A file dropped by a read failure (`:631-637`), a `cat_blobs`
failure (`:693-698`), a missing blob (`:869-871`), or a failed attach (`:861-867`) keeps its old blob and is decided again. Ordinary sync does not merge or write it meanwhile (decision BF).

**Removals and additions.** A removal is an attachment (or an indexed file with no attachment) whose path is not in the decision's unfiltered tree, carried as `Decision.tree_paths`; a file that gained a filter attribute is still in that tree, so it is not removed and its attachment stays (it syncs as an ordinary file and no decision acts on it). A new
file is a tree path with no attachment.

**Startup registration** (`:384-406`) creates the attachment for every index-listed tracked file: `generation: Some`
when it registers or finds the key, `None` for a dirty file.

**Repair** (`reevaluate`, `:532-571`) reads the attachment instead of `generations` and `tracked`.

**Relabel** sets `blob` and `generation` together, which is the "generations map after a relabel" item of GS-6b-1.

**Stale-blob guard (decision BF).** The ordinary path of `sync_document_gated` does what `reconcile` step 2 does: next to
the backstop, for a participating file whose attachment blob differs from HEAD's blob, it requests a decision
through the per-file latch and returns without merging or writing. It reads a `head_blobs` cache (path to HEAD blob),
which the decision's tracked list and the startup `ls_tree` fill, so the check is synchronous; the cache is not
attachment state (GS-6a-2 owns it). The hub passes `stayDetached: false` for every
row of its `decide` input, because it has no detached state. It never calls `skip_worktree`.

**Unchanged:** `sync_document`, the backstop (a sibling method `backstop_after_read`, called right after `closed_after_read`), the per-file latch of GS-6a-2 (a blob-unchanged
file that a decision drops still needs it), `skip_file`, and the absence of a write intent and a `clean` flag (see
open question 5). The read-then-write gap of `sync_document_gated` stays as it is (decision BO, section 1.3).

**Discard marker.** `sync_document_gated` and `sync_binary_document_gated` take an optional change message and time.
The row 2 call inside the decision passes `DISCARD_CHANGE_MESSAGE` and the current time in Unix seconds; every other
caller passes none. `ciborium`, `DocHandle::broadcast`, the in-process duplex observer, and `discarded-cbor.json` are
not added.

**Dead twin.** The Rust `startup` module has no caller outside its crate (a search for `startup_decision` under
`crates/` outside `quarto-git-epochs` finds nothing) and the hub runs no startup decision. GS-2 does not add
`startup_inputs`; GS-22 deletes `startup.rs` and its test. In the Rust `decide` module, GS-2 adds `plan_relabel` and
`plan_repair_attached`, and keeps `plan_move_forward` as a thin wrapper over `plan_relabel`; GS-22 deletes that wrapper
and `plan_repair`.

## 4. The record and startup (extension)

The record on disk is version 1 (`clone/record.ts:13`, fields `head`, `blobs`, `detached`). The planned version 2
shape never shipped, so this shape takes the number 2:

```json
{
  "version": 2,
  "clean": false,
  "head": "<sha>",
  "files": {
    "<path>": {
      "doc": "<document id, or null in state detached>",
      "blob": "<blob id or null>",
      "gen": 0,
      "state": "attached",
      "baseline": { "key": "sha256:...", "heads": ["..."] },
      "pending": null
    }
  }
}
```

| Planned field | Fate |
|---|---|
| `blobs` | `files[path].blob` |
| `baselines[path].{key, heads, doc}` | `files[path].baseline`; `doc` is the attachment's |
| `attach[path].{blob, doc, gen}` | `files[path].{blob, doc, gen}`; `doc` is `null` only in state `detached` (decision BQ) |
| `detached` | `files[path].state` |
| `genOf` (memory) | `gen` |
| `docMatches` (startup fixture) | Removed |

A participating file with no entry (never attached, or absent from the disk) has no usable baseline and is decided
by rule H when it appears. A version 1 record reads as no record.

**Startup order.**

1. Read the record and note `clean`. Write `clean: false`.
2. For each entry with a non-null `doc`, load it. A document that does not load within the 5 s window leaves no
   attachment (rule H). An entry with `doc: null` loads nothing: it restores as a detached attachment with no handle.
   The loader drops an entry whose `doc` is null in any other state as corrupt.
3. Restore the attachment: check that the baseline's heads are in the history and that the text at the heads hashes
   to the key (else `baseline = null`; a record write that beat the document store's flush ends here, 1.4); validate
   and resolve `pending` (1.4); mark `suspect` after an unclean start.
4. Run the decision for every participating file (`blobChanged` from `attachment.blob`; `stayDetached` true when
   `state` is `detached` and the blob is unchanged),
   then `reconcile` for every attached unbound file, then start the gate.
5. Re-evaluation and repair run once the gate is open, as today.

`startupAttach`'s wholesale merge (`clone-sync.ts:260-272`) goes. `originate` writes a version 2 record with one
`files` entry per shared file: its HEAD blob, generation 0, a baseline when the disk equals the created document, and
`clean: true`.

The pure `startupInputs` is TypeScript only. Its fixture rows carry `doc` (`null` only in state `detached`) and `headsKnown`, and no `docMatches`. The `decide`
fixture rows carry `stayDetached` (default false), with rows for a detached file whose blob is unchanged, a detached
file whose blob changed, and a clean detached file at a second decision.

## 5. The six rows and the buffer rules in the model

The inputs are per file: `blobChanged = !a || a.blob !== headBlob`; `stayDetached = a.state === 'detached' &&
!blobChanged` (the rule startup already used); the others are as in the contract. A detached file with an unchanged
blob is not a candidate, so its row is `-`. A detached file with a changed blob is decided like a file with no usable
baseline, and rows 3 and 4 never apply to it. A file whose action fails or is skipped keeps its attachment unchanged.

| Row | Owner | Clone peer |
|---|---|---|
| 1 | No field changes; `reconcile` | Same |
| 2 | `mergeDisk(rel, { message: DISCARD_CHANGE_MESSAGE })`, then `reconcile`. Hub: the ungated sync with the message | `detach(rel)`; `NOTICE_STOPPED_SYNCING` |
| 3 | Registry relabel; `relabeled(rel, newBlob, gen)`; `reconcile` (hub: sync, then relabel) | Same |
| 4 | Relabel and `relabeled`, or arrive when `arriveIfCanonicalElsewhere` and another document is canonical | Same |
| 5 | Arrival ends in `attach(rel, handle, { blob, gen, write: case is Join })`; flip | Same, no flip |
| 6 | Create from the disk text; `attach(rel, fresh, { blob, gen: null, write: false })`; flip; `seeded` | When a canonical document is registered at `headBlob` and loads: `attach` it, then `detach(rel)`. Otherwise `detachNoDoc(rel, headBlob)`. Then `NOTICE_DETACHED` once (decision BQ) |

A clone peer's row 6 file has an entry either way, and `stayDetached` keeps the next decision quiet: that entry is
what stops the notice from repeating. Re-evaluation watches the registry for an entry with `doc: null`: when the key
`(path, blob)` appears, it shows the detach notice with "Adopt shared version" once, and the entry keeps `doc: null`
until the user adopts.

Reattach and "Adopt shared version" are `attach(rel, canonical, { blob, gen, write: adopt })`.
"Use my checkout instead" writes the blob and calls `detach`.

**Bound files.**

- `reconcile` returns at once for a bound file (decision V).
- The gate pauses the binding. Step 5 of the decision splices at the mirror's heads as planned, then `pairBound`.

**Inert binding.** `BufferBinding.setInert` (`host.ts:34`) and the planned second flag become one bind hook,
`inert(): boolean`, beside `suspended` (`host.ts:44`); the second flag exists only until GS-23a removes `setInert`.
The hook returns true when `a.state` is `detached` or `a.bufferStale`.
`TextBindingCore.start()` calls `applyRemote()` (`text-binding.ts:92-95`), which already returns while inert
(`:123`). Because `attach()` sets `bufferStale` before `track()` binds, a binding is inert from birth with no
constructor argument.

**Setting `bufferStale`.** `attach()` sets it during a decision under a dirty buffer. An owner's row 2 on a bound
file sets it when the buffer is dirty after `mergeDisk`. For a buffer that binds later (VS Code restores a dirty buffer
after `startClone` returns), the rule is decision BD: git, or the peer's own reconcile, attach, or restore, sets
`diskRewritten` when it rewrites a file while no buffer is bound, and at bind time
`bufferStale = diskRewritten && buffer is dirty`; the flag then clears. A dirty buffer on an untouched file stays live.

**Owner row 2, bound file.** `mergeDisk(rel, { message })` forks at the baseline's heads and sets the baseline to
`(key(disk), H')`, which is true even though the document also holds unsaved typing. Then the mirror is reset, and
the dirty-buffer rule applies.

**Leaving inert, re-pair (decision BG).** The five checks of decision AO stay. A clean buffer equals the disk by
definition, so at leave-inert the buffer text is the user's truth. When the host reports the buffer clean: clear
`bufferStale`; splice the difference between the buffer text and the binding mirror's text into the document at the
mirror's heads, exactly as for an ordinary local edit (the mirror keeps the text and heads the buffer last agreed
with, because it was reset at the owner's row 2 or when the binding went inert); apply the document's remote changes
to the buffer and set the mirror (`resetBuffer`, awaited); then `pairBound`. The re-pair does
not call `mergeDisk`. The baseline that an owner's row 2 writes (`H'`) cannot contain typing that the document already
holds, so a disk merge at that baseline would insert the saved text a second time: the user types T, the owner stashes,
the user clicks Overwrite, and T appears twice. The splice is the primitive of GS-13c-2b (`TextBindingCore.splice()`
with `CloneHost.spliceBuffer`), and the buffer reset is `CloneHost.resetBuffer`, awaited before `pairBound` reads the
mirror. Two consequences follow. After `git stash pop` and Revert, the buffer
takes the disk text, so the user's reverted typing leaves the document, as the user asked. Collaborator edits made
during the inert window survive, because the splice is relative to the mirror's heads.

**Unbind.** `pairBound` (pair, keep, or `null`: the baseline becomes `null` only when key(disk) differs from the
baseline's key, section 1.3), then `reconcile`.

**Mirror and editor-only.**

- Editor-only writes no disk, has no attachments, and keeps `EditorGate` and `reconcile()` on the binding unchanged.
- Mirror: `reconcile` is written mode-neutral (attachments with `blob: null`, `gen: null`; no gate; an absent file is
  written, not skipped, to keep the pinned behavior at `project-sync.ts:630`; its host reports `staleBlob` and `backstop` as
  false). A mirror keeps `baseline: null`, has no `pairBound`, and calls `reconcile` with `noBaseline:
  'merge-at-current'`, which reproduces today's merge against the document's current state: no fork at a stale
  baseline, so an open buffer cannot double an edit. `reconcile` and `mergeDisk` report the outcome through
  `MergeResult`, and the mirror host logs the `edited-offline` event from it, so the two assertions in
  `project-sync.test.ts` (near lines 144 and 147) keep passing. Clone mode adopts `reconcile` first. Mirror adopts it
  in its own plan, GS-12e, and keeps the old four functions until then (open question 1).

## 6. The plans, as first sliced

This table is the first slicing, of 46 plans. The epic's plan table and the plans' frontmatter are authoritative: after
the consistency audit and the sixth review, GS-17b also waits for GS-17a, `mergeDisk` has the signature GS-12c pins,
`Attachment` gains `diskRewritten` (decision BD), and the count is 52 plans, which adds the two model-based test plans
GS-3c and GS-18c (decision BM).

| Plan | Fate | What changes |
|---|---|---|
| GS-1 | Rewritten | Startup fixture over `files` (no `docMatches`, no attach map); `"git:discarded"` in `vocabulary.json`; no `discarded-cbor.json`; a `blob-changed-while-skipped` scenario |
| GS-2 | Rewritten | No `startup_inputs`; the rest unchanged |
| GS-3 | **Split** | GS-3a: `baselineKey`, the `./baseline` export, the `contentKey` migration. GS-3b: `decide`, `arrivalCase`, `startupInputs` and the record type over `files`, the registry functions, the replay. The change-metadata parser moves to GS-9; the constant `DISCARD_CHANGE_MESSAGE` is added by GS-1 |
| GS-3c | **New** | The executable reference model, a three-way token merge with an exhaustive two-file, depth-4 check, exported as `@quarto/quarto-git-epochs/model` (pure TypeScript). Depends on GS-3b; GS-18c, the conformance test, waits for it |
| GS-4 | Rewritten (small) | The interpreter owns the step dispatcher (`registerStep`; an unregistered kind fails loudly) and registers `restart`; `kill()` stays in GS-12a |
| GS-5 | Rewritten (small) | The Rust interpreter skips a scenario that has an extension-only step, as a whole, and its test asserts the skipped count |
| GS-6a-1 | Rewritten | `HubAttachment` replaces `last_tracked` and `generations`; blob set per applied row; test that a dropped file is decided again |
| GS-6a-2 | Rewritten (small) | Row 2 sync takes the change message; the backstop reads the attachment's blob; the latch stays |
| GS-6a-3 | Rewritten (small) | Arrival sets the attachment |
| GS-6a-4 | Unchanged | |
| GS-6b-1 | Rewritten (small) | The relabel sets `blob` and `generation` on the attachment |
| GS-6b-2 | Rewritten (small) | Adds: blob changes while the file is absent, the file returns, row 5 not row 2 |
| GS-7 | Rewritten | The attach record already exists; repair and re-evaluation read it |
| GS-8 | Unchanged | |
| GS-9 | Rewritten | Notice constants unchanged (the three `NOTICE_OWNER_DISCARDED` forms, `NOTICE_STOPPED_SYNCING`, `NOTICE_REVERT_BUFFER`). `discarded.ts` becomes: the constant; `discardMarkers(doc, seen)` returning the marker hashes and the new `seen`; the 24-hour `fresh` test; the aggregator keyed by document and change hash with an injected clock. Tests: a `null` message is ignored, a fresh load announces nothing, a replayed burst gives one notice, the cutoff, a `time` of 0. No ephemeral parser and no CBOR hex |
| GS-10 | Rewritten | The optional message and time through both sync functions; the row 2 call passes them. Rust test: after a row 2 decision the merged change carries the message (`get_change_by_hash`), also after save and load, and a row 1 change does not. A committed golden document saved by Rust, read by a JavaScript test, replaces `discarded-cbor.json`. No `ciborium` |
| GS-11 | Rewritten | `hub-client` keeps `seen` per shown handle, runs the recipe in its change handler, follows a flip with a new `seen`, and announces through the existing `aria-live` region. No `presenceService` listener. First item: locate the change subscription and confirm it can call `getChangesMetaSince` |
| GS-12a | Rewritten | The Attachment store, `attach`, `detach`, `relabeled`, `markRemoved`, `setBaseline`; record version 2 with `clean` and `pending`; the queue; `kill()`; all current `switchTo` callers |
| GS-12b | Rewritten | `pairBound`: the save event, heads in the mirror, the unbind case |
| GS-12c | Rewritten | `reconcile` and `mergeDisk` in clone mode, the intent write, per-file serialization, `deferred`, derived own-write; removes `lastWritten`, `ownWrites`, `noteWritten` |
| GS-12d | **New** | Unclean-start recovery: the `clean` flag, `suspect`, pending resolution, the look-back. Depends on GS-12c |
| GS-12e | **New** | Mirror mode on `reconcile` and attachments; deletes the old four functions. Depends on GS-12c |
| GS-13a | Rewritten | `decide` reads attachments; rows act through the mutators; `createDoc` from disk text; registers the `kill` and buffer steps in the interpreter |
| GS-13b | Rewritten (small) | The backstop is in `reconcile` step 3 and at the bound-file disk event; the echo-ordering item goes |
| GS-13c-1 | Rewritten (small) | Reattach is `attach()`; `noticed` is a field |
| GS-13c-2 | **Split** | GS-13c-2a: the `inert()` hook, `bufferStale`, the dirty-buffer rule and `NOTICE_REVERT_BUFFER`. GS-13c-2b: leaving inert and the re-pair through `mergeDisk` and `pairBound`. GS-13c-2c: `quartoHub.git.autoRevertDiscardedBuffers`, `revertBuffer`, and the manifest test |
| GS-14 | Rewritten (smaller) | No merge code: the decision calls `reconcile` ungated; V3, non-participating, binary, and line-ending tests stay; the kill tests move to GS-12d |
| GS-15 | Rewritten (small) | The splice is unchanged; an owner's bound row 2 uses `mergeDisk` with the message; no `sendDiscarded` |
| GS-16 | Rewritten | Startup restores attachments (section 4); depends on GS-12d as well |
| GS-17a | Rewritten | Row 6 through `attach(gen: null)`; the owner's row 2 passes `{ message }` to `mergeDisk`; no `sendDiscarded`, no `CloneHost` broadcast; the test asserts the change's metadata and the `discarded` event line; `originate` writes the version 2 record |
| GS-17b | Rewritten | The recipe in the change listener that `track()` installs (`project-sync.ts:343-345`), `seen` set when the handle is tracked, off for the owner role. Adds the first live check: a headless follower against a real hub receives the marker through samod sync |
| GS-18a | **Deleted (merged)** | Fields and lifecycle into GS-12a; the repair guard and the sidecar-replaced case into GS-18b |
| GS-18b | Rewritten | Absorbs GS-18a's repair tests. Depends on GS-13c-1, GS-16, GS-17a |
| GS-18c | **New** | Seeded generated scenarios over the real clone harness, with the common invariants and kill points; CI runs about 20 fixed seeds with no kills, and larger and kill sweeps run by hand or nightly. It is the conformance test against GS-3c's model. Depends on GS-3c and GS-18b; GS-23a waits for it |
| GS-19a, GS-19b, GS-20a, GS-20b, GS-21 | Unchanged | |
| GS-22 | Rewritten (small) | Also deletes `startup.rs` and its test |
| GS-23a | Rewritten | Also removes `switchTo`, `setInert`, `genOf`, `snapshot`; depends on GS-12d and GS-12e in place of GS-18a's chain; it does not delete the owner test that GS-17a re-enables |
| GS-23b | Rewritten (small) | Also removes the old `startupDecision` |
| GS-24 | Rewritten (small) | No CBOR fixture; the startup fixture rename |
| GS-25a, GS-25c | Rewritten (small) | A real hub's discard reaches a browser as a change; the second live check |
| GS-25b | Unchanged | |
| GS-26 | Rewritten (small) | The discard notice's reliability; the gap wording of section 2 |
| GS-27 | Unchanged | |
| GS-28 | Rewritten (small) | Windows items: the intent write and rename; no CBOR item |
| GS-29 | Unchanged | |

**Edges that change:**

```text
remove:  GS-13c-1 -> GS-18a, GS-16 -> GS-18a, GS-17a -> GS-18a, GS-18a -> GS-18b
add:     GS-13c-1 -> GS-18b, GS-16 -> GS-18b, GS-17a -> GS-18b
add:     GS-12c -> GS-12d, GS-12d -> GS-16, GS-12d -> GS-23a
add:     GS-12c -> GS-12e, GS-12e -> GS-23a
add:     GS-3b -> GS-3c, GS-3c -> GS-18c, GS-18b -> GS-18c, GS-18c -> GS-23a
add:     GS-11 -> GS-25b
```

```text
remove:  GS-9 -> GS-10, GS-9 -> GS-17a
```

The constant comes from GS-1 and GS-3, and neither GS-10 nor GS-17a shows a notice, so they no longer wait for GS-9.
GS-9 -> GS-11 and GS-9 -> GS-17b stay. All other edges stay. The critical path loses GS-18a. This list is a first
pass: the reslice recomputes waves and edges from the plans' frontmatter.

## 7. Settled questions

Gordon answered the seven questions of the first draft on 2026-12-02. All seven follow the draft's default.

1. **Mirror mode** moves to `reconcile` in this epic, as GS-12e, after GS-12c. Leaving the old four functions for
   mirrors would keep two merge paths, which is what this redesign removes.
2. **Record write cost.** The record stays one JSON file. GS-12c measures a record write with the intent at 1,000 and
   at 15,000 files; the record becomes an append-only journal only if that measurement fails.
3. **Look-back.** It stays limited to an unclean start. A file with `baseline == null` keeps the accepted fallback.
4. **Age of a replayed discard marker.** A marker that arrives after a reconnect is announced once, in an aggregate,
   unless its `time` is more than 24 hours behind the receiver's clock. A fresh load announces nothing.
5. **Persistent hub.** A hub that reuses `sync-state.json` across runs is out of scope; `q2 preview` runs are new
   projects (G19).
6. **Row 6 and Create** take the disk text, not a dirty buffer's text.
7. **Record version.** The new shape is version 2.

**Splits that follow the redesign** (assumed from the earlier recommendation, to confirm): GS-3 becomes GS-3a (the
baseline key and the `contentKey` migration) and GS-3b (the pure functions and the record type), and GS-13c-2 becomes
GS-13c-2a (the inert hook, `bufferStale`, the dirty-buffer rule and its notice), GS-13c-2b (leaving inert and the
re-pair), and GS-13c-2c (the auto-revert setting and its test). With GS-12d and GS-12e added and GS-18a merged away,
the epic has 50 plans; the model-based test plans GS-3c and GS-18c (decision BM) make it 52.

## 8. Risks, and what must be verified

- **P1 (checked).** `handle.changeAt(heads, fn)` returns heads at which the document's text equals the text the
  callback wrote, also when the document has concurrent changes (spike, automerge-repo 2.6.0-alpha.5 and Automerge
  3.5.0: a remote append plus a disk edit "abcY" merged to "abcYX", and the text at the returned heads was "abcY"; a
  remote prepend plus a disk edit gave "Xabcd" with "abcd" at the returned heads). Two API facts the plans must follow:
  `handle.changeAt` returns `UrlHeads | undefined`, and `undefined` means the change was a no-op, so `reconcile` keeps
  the baseline heads it forked from; and hex heads (`A.changeAt`, `A.view`) and `UrlHeads` (`handle.changeAt`,
  `handle.view`, `handle.heads()`) are different encodings that throw when mixed, so the record stores `UrlHeads` and
  every call goes through the handle. Not checked: same-position concurrent inserts, heads after a reload from
  storage.
- **P2 (checked).** The steady-state defect of the always-on guard: document "abc", a merged disk edit to "abcX", the
  disk written back to "abc". `changeAt` at the baseline heads deletes "X" (the document ends "abc"), so without the
  always-on guard the deletion applies. The kill replay is also as described: forking at the old baseline and applying
  "abcX" gives "abcXX", and the `pending` rule (disk key equals `pending.key`: adopt, skip the merge) leaves "abcX".
  The `pending` check was simulated as logic, not as a real kill and restart; GS-12d tests that. This is the
  regression test of GS-12c and GS-17a.
- **P3 (measured, one gap).** The message survives every step except one that was not run: a live sync from samod to
  automerge-repo. GS-17b's headless follower against a real hub is the first check, GS-25a the second. If it fails,
  the fallback in 1.6 applies and GS-9, GS-10, GS-11, GS-17a, and GS-17b return to their current text.
- **P3b.** The hub's change must carry a `time`: check whether a Rust transaction leaves it at 0 unless
  `with_time` is called (assumed here, from memory of the API), and that JavaScript reads it in Unix seconds. A 0 is
  treated as fresh, so a missing time weakens only the cutoff.
- **P3c.** `getChangesMetaSince` and `getHeads` must be importable where the extension and `hub-client` handle
  change events (the extension imports from `@automerge/automerge-repo/slim` today, `project-sync.ts:26`).
- **P3d.** A handle that becomes ready from a local cache and then syncs must not announce markers older than the
  cutoff; test a mirror restart after an offline discard (expected: one notice) and a cached browser copy older than
  24 hours (expected: none).
- **P4.** Every current caller of `switchTo`, `detach`, and `attachedClean` (`clone-sync.ts:260-272, 449-551,
  556-608`) maps to `attach` or a mutator with a defined `blob` and `gen`. Walk GS-18a's 11-row site table against
  section 1.2, especially "sidecar replaced" and Join.
- **P5.** The own-write derivation: an event for the peer's own write always finds the disk equal to `baseline.key`
  or `pending.key`. `useMyCheckout` (`clone-sync.ts:599-608`) writes and then detaches, so its event reaches a
  detached file and is harmless; confirm.
- **P6.** Per-file blobs on the hub: after each drop path, the next decision gives row 5 or row 6 for a changed blob,
  and removals computed from attachments equal today's (`git_epochs.rs:666-674`).
- **P7.** A kill between the intent and the write, between the write and the commit, and between a user's disk edit
  and its reconcile each restart without doubling or losing text (GS-12d's tests, with `flushStore()` and `kill()`).
  **Known gap (BJ):** a kill between the record write and the document store's flush leaves record heads the store
  lacks. The baseline is unusable at restart and an owner can take row 6; no text is lost. The `kill()` harness must
  not flush the store (it must not call `Repo.shutdown()`), so tests can produce this kill, and the scenario
  generator marks it with an explicit allowlist entry.
- **Risk: scope of GS-12a and GS-12c.** They now carry the central refactor of `clone-sync.ts` and `project-sync.ts`.
  If either runs past one session, cut GS-12a between the store and the call-site migration, and GS-12c between
  `mergeDisk` and the intent write.
- **Risk: the model and the code diverge.** GS-3c's reference model and GS-18c's generated scenarios restate the
  contract in executable form. GS-18c is the conformance test: it runs the generated scenarios through the model
  (imported as `@quarto/quarto-git-epochs/model`) and through the real clone harness, and GS-12c has no dependency on
  the model. A divergence between the model and the code is a bug in one of them, and the plan that finds it decides
  which. The model abstracts documents as token sets, so it cannot see Automerge merge behavior; the generator's
  `FakeBufferHost` is only as real as GS-28's VS Code check. Generated scenarios are replayable: a shrunk
  counterexample, including one with `kill` or buffer steps, is written to `fixtures/scenarios/regression-<seed>.json`
  and replays in GS-4's interpreter. If either plan runs over its time budget in CI, it keeps a fixed seed list or a
  bounded depth in CI and runs the larger search by hand.
- **Risk: mirror regressions.** The mirror tests pin the old paths (`project-sync.test.ts`); GS-12e changes them in
  isolation.
- **Unchanged risks.** The macOS-only buffer measurements, the index trigger's cost, and the Windows run stay as the
  epic lists them.
