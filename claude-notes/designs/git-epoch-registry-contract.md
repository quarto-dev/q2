---
title: 'Git epochs: registry and index contract'
date: 2026-11-18
description: 'Normative contract for git-aware sync: the sidecar registry, the version 4 index keys, the per-file attachment with its last-synced baseline and write intent, the one reconcile function, the per-file decision, arrival, startup, what a peer does after a decision, the follower surfaces with the discard marker, and the module map and fixtures that the Rust crate and the TypeScript package build.'
---

**Orientation:** read the [overview](git-epochs-overview.md) first.
**Status:** normative. The Rust crate `quarto-git-epochs`, the TypeScript package `@quarto/quarto-git-epochs`, the
hub (`crates/quarto-hub/src/git_epochs.rs`), the swap module, and the extension all follow this file. Where this file
and a plan disagree, fix the disagreement in the same commit.
**Revision, 2026-12-01.** Rewritten for [the simplification plan](../plans/2026-11-30-git-epochs-simplification.md):
the per-file decision replaces the batch classifier, the retire operation and the `retired` map are gone, and the
sections on the last-synced baseline, re-evaluation, catching up after a decision, and the discard notice are new.
The code now implements this version.
**Second pass, 2026-12-01,** after a design review with Gordon: the baseline is a hash that is paired with heads and
checked before use, `diskEqSynced` folds line endings, a file with no usable baseline or no file on disk has an
explicit rule, startup runs the decision in every case, repair follows the blob a peer attached at, a clone peer's
row 2 detach shows a notice and reattaches by a stated rule, and the accepted gaps are listed. The simplification plan
is now an epic of small plans (the same file, [the simplification epic](../plans/2026-11-30-git-epochs-simplification.md)).
**Third pass, 2026-12-01,** after a second review by five agents and a conversation with Gordon (decisions N to R of
the simplification epic): row 4 arrives only when the disk equals the blob; a clone peer shows `NOTICE_DETACHED` when
a reattach fails, and `NOTICE_STOPPED_SYNCING` promises less; repair follows the attach blob only while that blob is
still the peer's HEAD blob, and the attach blob has a stated lifecycle; and the scenario format gains five step kinds.
**Fourth pass, 2026-12-01,** after [the second git spike](../plans/2026-12-01-git-epochs-spike-2.md) (about ninety git
invocations on Linux, macOS, and Windows runners, with identical results): the gate also closes when the `.git/index`
mtime changes, and a disk-event test backs that up ([Discards that leave no reflog entry](#discards-that-leave-no-reflog-entry)),
so `git restore` and `git checkout -- file` reach row 2; `SQUASH_MSG` joins the marker list; a watcher delete of a
`skip-worktree` file is treated as absent; and the commands that stay invisible or ordinary are listed under
[Accepted gaps](#accepted-gaps).
**Fifth pass, 2026-12-01,** after a review of the open findings F-4 to F-16 with Gordon (decisions T to Z of the
simplification epic): one baseline key function, with the document kind deciding binary; the hub and the extension
check different things before using a baseline, and the catch-up merge is the extension's alone; a save advances the
baseline only when the binding mirror equals the saved text; the catch-up skips files with a bound buffer; the
catch-up compares raw text, so a line-ending-only edit is an ordinary edit; the discard message has an encoding, a
receive window, and a list of receivers.

**Sixth pass, 2026-12-01,** after [the third git spike](../plans/2026-12-01-git-epochs-spike-3.md) (decisions AA and AB
of the simplification epic): the buffer rule at a git rewrite and the discard message's delivery were measured on
macOS, and the two rules the fifth pass had left unmeasured stand, now stated with the measured behavior.

**Seventh pass, 2026-12-01,** after an implementability and design review (five agents) and a VS Code check of the
revert workaround, answered with Gordon (decisions AC to AH of the simplification epic): the baseline has a complete
list of update points (arrival, a startup attach, a reattach, and a clean bound buffer after a splice join the write,
the merge, and the save) and a pinned record shape; the extension keeps a baseline and the catch-up covers every
synced file without a bound buffer, participating or not; a relabel takes `max + 1` when another document already
holds the new blob; the hub merges a row 2 discard inside the decision, so the disk-event backstop cannot fire twice
for one discard; an owner's row 2 on a bound file merges the disk at the baseline's heads; a dirty buffer that git
rewrote is reverted by the user, or by an experimental setting that is off by default; and the accepted gaps gained
the cases the review found.

**Eighth pass, 2026-12-01,** after a second review of the amended plans (a builder and a contradiction hunter),
answered with Gordon (decisions AI to AM of the simplification epic): the startup record is written synchronously
after each advance, not debounced, and the catch-up skips a file whose disk already equals the document, so a kill
cannot apply a remote edit twice; an unbind re-pairs or drops a stale baseline; the binding goes inert under a dirty
buffer that git rewrote, and an owner's row 2 forks at the baseline's heads, so unsaved typing stays in the document;
an extension owner's row 6 records a baseline; a relabel updates the attach entry's generation; the accepted gaps
gained a clone peer's discard of a non-participating file, the measured list of commands that remove `SQUASH_MSG`,
and the clean-file case of a relabeled document that loses the tie.

**Ninth pass, 2026-12-02,** after a review by fresh readers (five agents, none of whom had seen the review history),
answered with Gordon (decisions AN to AT of the simplification epic): a file's baseline is seeded the first time it
attaches, and ordinary sync keeps its old merge only for a file whose baseline was dropped; the catch-up's guard also
recognizes a disk that equals the document at a recent earlier state, so a kill followed by a later remote edit
cannot apply the first edit twice; a bound buffer that git rewrote re-pairs by merging the disk first, has a stated
way to notice that it is clean again, and has its own notice, `NOTICE_REVERT_BUFFER`; arrival re-reads the disk
right before it writes or registers anything; the read-only viewer is not a receiver of the discard message; the
hub syncs a file before it relabels it at row 3; and `git stash pop` after a stash with a collaborator's edit
pending joined the accepted gaps.

**Tenth pass, 2026-12-02,** after a review that asked whether the design could be simpler
([the design note](git-epochs-one-attachment-reconcile.md); decisions AU to BC of the simplification epic). Each
earlier pass had added per-file state to the extension, and each review found a site that forgot to update part of
it. AU: one attachment per synced file, built by one `attach` function, with the blob kept per file in both peers, so
a file that a decision skips is decided again and is never read as a discard. AV: one serialized `reconcile` per
file replaces the catch-up and the separate merge and write paths, and one rule sets a baseline (amends U). AW: a
persisted write intent makes the peer's own writes exact after a kill, and the look-back over recent states runs only
after an unclean start, so a disk that returns to an earlier text merges as a deletion (amends AP). AX: the owner's
discard is marked by the change message `git:discarded` on the row 2 merge, not by an ephemeral message (replaces the
mechanism of E, Y, and AB). AY: a marker replayed after a reconnect is announced once unless it is more than 24 hours
old. AZ: mirror mode uses reconcile. BA: the Rust `startup` module is dropped. BB: the record takes the version 2
shape below, the cost of a record write is measured, a hub that persists its sync state across runs is out of scope,
and row 6 and Create take the disk text. BC: plan splits (GS-3 into GS-3a and GS-3b; GS-13c-2 into GS-13c-2a,
GS-13c-2b, and GS-13c-2c; GS-12d and GS-12e are new; GS-18a merges into GS-12a and GS-18b).

**Eleventh pass, 2026-12-02,** after a sixth review of the amended plans (decisions BF to BO of the simplification
epic; decisions BD and BE, applied earlier, pinned the bind-time inert rule and the seams of the new core). BF: a file
whose attachment blob differs from HEAD's blob is never merged by ordinary sync; it requests a decision instead. BG:
leaving the inert state re-pairs by splicing the buffer at the mirror's heads, not by merging the disk at the baseline.
BH: `mergeDisk` with a message skips the look-back. BI: an unbind nulls the baseline only when the disk differs from
it. BJ: the window between the record write and the store's flush is an accepted gap, and a restored write intent is
validated. BK: the plan splits are confirmed. BL: the ephemeral discard fallback is kept as a pointer into git. BM:
two model-based test plans join the set (52 plans). BN: a detached file with an unchanged blob is not a candidate, and
a relabel never applies to a detached file. BO: reconcile re-checks the gate and the disk right before it writes.

**Twelfth pass, 2026-12-02,** after the plan editors found that a clone peer's row 6 had nothing to record when no
document existed (decisions BQ to BS of the simplification epic). BQ: a detached attachment may have `doc: null`, so a
clone peer's row 6 records the file with `detachNoDoc` when nothing is registered at HEAD's blob or the canonical
document does not load, and the notice no longer repeats at every decision; the record loader accepts a null `doc` only
in state `detached`, and re-evaluation shows the detach notice when the key appears in the registry. BR: the scenario
step property `expectFail` stays, and `rebase-stopped.json` expects `{"rows": {}}` instead of the deleted `verdict`.
BS: Gordon confirmed that a mirror merges binary disk events.

Decision ids (G6, G7, and so on) refer to [the epic](../plans/2026-11-18-git-epochs-epic.md); A to BS refer to the
simplification epic.

The shared fixtures live in `ts-packages/quarto-git-epochs/fixtures/`. Both implementations read them, and
`fixtures.test.ts` validates every row schema below.

## Terms

| Term | Meaning |
|---|---|
| Version | The content of a file at HEAD, named by its blob id (the value `git ls-tree` prints) |
| Owner | The one peer that writes the pointer: the `--git track` hub for a hub-created project, the originating folder for an extension-originated one (G16) |
| Follower | A peer with no checkout of its own; it shows the pointer's documents |
| Clone peer | A disk peer with its own checkout that is not the owner |
| Disk peer | The owner when it has a checkout, or a clone peer |
| Pointer, flip | `files[path]` in the index, and the owner changing it |
| Participating file | A tracked file (mode 100644 or 100755) under the project prefix, text or binary, with none of the attributes `filter`, `ident`, or `working-tree-encoding` set |
| Attachment | Per synced file, the one record of its sync state: the document, the blob at which a row was last applied, the generation of the registry key the peer holds, the state, the baseline, and the write intent. The extension persists it; the hub's holds the document, the blob, and the generation. See [Last-synced baseline](#last-synced-baseline) |
| Last-synced content, baseline | Per attached file: a hash key of the content the peer last knew to be equal on disk and in the document, with the document heads at that moment |
| Write intent | The key and heads of a document-to-disk write, persisted before the write, so a restart can tell whether the write landed |
| Reconcile | The extension's one function that merges a disk change into the document and writes the document to the disk, for a file with no bound buffer |
| Attach blob | The attachment's blob, when its generation is not `null`: the blob at which the peer holds a registry key for its document; see [Registry operations](#registry-operations) |
| Discard marker | The change message `git:discarded` on the owner's row 2 merge; see [Discard marker](#discard-marker) |
| Decision | One pass of the per-file rule over the candidates, after git has been quiet |

## Sidecar document

One Automerge document per project, referenced from the index by the key `epochs` (see
[Index version 4](#index-version-4)).

| Field | Type | Meaning |
|---|---|---|
| `version` | integer, `1` | Sidecar schema version. A reader that sees a higher version leaves the document alone |
| `entries` | flat map, key to integer | One key per registered document. The value is the document's generation, stored as an Automerge `int` |

**Key.** The path, a NUL byte (U+0000), the blob id, a NUL byte, and the document id, concatenated as one string. The
path is project-relative with `/` separators; the document id is the string form of the Automerge document id. Because
every entry is its own key, concurrent additions form a set union and nothing is overwritten (G6). A nested
`path → blob → doc` map loses one side of a concurrent creation (Gate 0 item 6), which is why the map is flat.

**Creating the map.** The one writer that creates the sidecar creates `entries` in the same change. A second writer
never creates `entries` in a later change, because two concurrent creations of the map object lose one side exactly
like the nested form. If two peers create sidecars at once, the index key `epochs` resolves to one winner; the loser
adopts the winner's document and registers its attached documents again (G6).

**Integers and keys.** The generation is written as an Automerge `int`, and both languages read it back as a number.
A NUL byte in a key survives save and load in both languages.

**Soft limit.** 15,000 participating paths, about 2 MB and about 100 ms to load in JavaScript (Gate 0 item 9). Above
the limit a peer logs one warning per session and keeps working.

**Older sidecars.** A sidecar written before 2026-12-01 may also hold a `retired` map. Readers ignore it, and no
writer adds to it. Nothing with that map has been pushed, so no migration is needed.

## Scalar forms

Every string value this contract names (the `epochs` pointer, `owner`, each item of `repo.roots`, and `repo.prefix`)
may arrive in either of two forms: a scalar string or a Text object. A JavaScript client writes a string as Text and
the Rust hub writes a scalar string; each reads the other's form as a distinct type (`ImmutableString` in
JavaScript, `Text` in Rust). Writers use their platform's default form, and readers accept both. Every golden
document exists in both forms.

## Index version 4

The index document moves from version 3 to version 4 with no structural change. The existing keys (`files`,
`version`, `identities`, and `folders`) are unchanged. New optional keys:

| Key | Value | Written by |
|---|---|---|
| `epochs` | The sidecar's document id | Whichever git-aware peer needs the sidecar first |
| `owner` | The originating folder's random `ownerId`; absent for a hub-owned project | The extension that originates a project (G16) |
| `repo` | A map with `roots` (the root commit hashes) and `prefix` (the project's path inside the repository, empty at the root) | A git-aware owner (G17, G24) |

`createIndexDocumentContent()` and the Rust creation path write exactly `files`, `version: 4`, `identities`, and
`folders` for a new project. `migrateIndexDocument` raises a version 3 document to 4 as a pure version bump and
reports a change; it leaves a document at version 4 or above untouched. **Every reader and writer preserves unknown
keys**: no accessor rebuilds the document.

## Participation

A file participates when it is tracked at HEAD (mode 100644 or 100755, so symlinks and submodules are out), lies
under the project prefix, is not in the peer's ignore set, and has none of the attributes `filter`, `ident`, or
`working-tree-encoding`. Git LFS and other smudge filters, `$Id$` expansion, and re-encoding make the working copy
differ from the blob by design, so such a file would look dirty after every checkout; it syncs as an ordinary file
instead, like an untracked one. A peer reads the attributes for all candidates with one
`git check-attr -z --stdin filter ident working-tree-encoding` call, which reads `.gitattributes` and runs no filter.
An attribute counts as set when `check-attr` reports any value other than `unspecified` or `unset`: `filter=lfs`,
`ident` (reported as `set`), and `working-tree-encoding=utf-16` exclude a file, while `-filter` (reported as
`unset`) and an attribute that no pattern mentions do not. Both implementations test the same four outputs
(`unspecified`, `unset`, `set`, and a value).
The `eol` attribute needs no exclusion, because the comparisons with the blob already fold line endings.

A sparse checkout leaves tracked files absent from the disk. They still participate, and the
[absent-disk rule](#the-decision) keeps their absence from being read as an edit or a deletion.

Untracked and ignored files are not participating files. They follow the pointer as before; a clone peer syncs an
untracked file only when it already exists on its disk, and the pointer never creates one (G14). A non-participating
file is **never a candidate and never takes a row**, but the extension's [reconcile](#last-synced-baseline) and baseline
cover it (decision AE), so an edit by another tool around a commit is not lost. A file that gains an excluding
attribute at a commit is **not** a file git removed: peers compute removals from the unfiltered tree, so the owner
does not unlist its document and the hub does not `apply_switch` it away.

## Last-synced baseline

Every disk peer keeps, per attached file, the **last-synced content** (a key) and the document heads at that moment.
The two peers keep it in different forms, and nothing compares one peer's baseline with the other's: the hub has no
startup record, and the extension persists only its own.

- **Hub.** The sync checkpoint is the baseline: the SHA-256 of the text as read (`sha256_hash`) and the document
  heads, paired atomically inside `with_document`. No new state. Because the hash covers the text as read, the hub
  compares **line-ending variants**: `diskEqSynced` is true when the checkpoint hash equals the hash of the disk text
  as read, with CRLF folded to LF, or with LF expanded to CRLF. Without this, a `git stash` or `git restore` under
  `core.autocrlf=true` makes an unedited file look changed.
- **Extension.** The baseline is a field of the file's attachment (below). The key is `baselineKey(bytes, binary)`,
  one function in the shared TypeScript package: `sha256:` and the hex digest of the CRLF-normalized UTF-8 text, or of
  the raw bytes when `binary` is true. `binary` comes from the document's kind (the extension list that
  `quarto-automerge-schema` and `quarto-project-files` mirror), never from sniffing the content: the document kind
  already decides how the file is stored, and a NUL sniff could disagree with it. The key is a hash, not the text, so
  the startup record stays small. Its fixture is `baseline-key.json`.

The decision compares the disk with this baseline, never with the document. The document is legitimately ahead of
the disk whenever a collaborator's edit has not been written yet or a buffer holds unsaved typing; a comparison with
the document would make those files look changed. The heads are what a disk-to-document merge forks at.

### The attachment (extension)

The extension keeps **one attachment per synced file** (decision AU), in every mode that writes the disk, and nothing
else holds per-file sync state: there is no separate map of blobs, baselines, generations, detached files, or own
writes. One cache is not state: `CloneSync.blobs`, the participating tree at the last decision, serves `isTracked`,
`adopt`, `maybeReattach`, `useMyCheckout`, the decision's tree scan, and the repair guard's HEAD blob. It is rebuilt
from git and never read as the blob a row was applied at; that is the attachment's `blob`.

| Field | Meaning |
|---|---|
| `doc` | The document the path is attached to. Non-null in every state except `detached`: a detached attachment may have `doc: null` and no handle, which means "decided at this blob; nothing shared to attach to" (decision BQ) |
| `blob` | The blob at which a row was last applied to this path; `null` for a file that does not participate (an untracked file, a file with an excluding attribute, every file of a mirror) |
| `gen` | The generation of the registry key `(path, blob, doc)` this peer holds; `null` when it holds none (a row 6 document, a detached file, a file that does not participate) |
| `state` | `attached`, `detached`, or `removed` (git removed the path; see [After a decision](#after-a-decision)) |
| `baseline` | `{ key, heads }`, or `null` when the file has **no usable baseline** |
| `pending` | `{ key, heads }`, the write intent (below), or `null` |

These six fields are persisted in the [startup record](#startup). In memory the attachment also holds the document
handle, the raw text at the baseline's heads (for the raw comparison below), `bufferStale` (a dirty buffer met a
rewrite; see [After a decision](#after-a-decision)), `diskRewritten` (git or the peer rewrote the file while no
buffer was bound, so a dirty buffer that binds later is stale), `noticed` (`NOTICE_DETACHED` was shown for this file), and
`suspect` (an unclean start, not reconciled yet).

**One function creates or replaces an attachment:** `attach(rel, handle, { blob, gen, write })`. All three options
are required, so no call site can leave out the blob or the registration. It does these steps in order:

1. It sets the new attachment in the map, so the flags of the next step land on the live object.
2. It calls `markBufferStale` (unconditionally; the body decides), which sets `bufferStale` when the file's buffer is
   dirty and the attachment is detached or a decision (or the startup pass) is in progress. This happens before the new
   document is tracked and bound, so a new binding is inert from birth.
3. When the document differs from the current one, it sends the `moved` message on the old document, stops tracking
   the old document, and tracks the new one.
4. When `write` is true, it writes the document to the disk, through the write intent.
5. It reads the disk. When the disk equals the document's text at the current heads, the baseline is the disk's key
   with those heads; otherwise the baseline is `null`, and the next reconcile handles the file.
6. It sets `state` to `attached`, clears `noticed`, and persists.

The startup restore follows the same order: it sets the attachment, then tracks the document, then binds. An entry with
`doc: null` has no document to load, track, or bind; it restores as a detached attachment with no handle.

Four smaller functions cover the other transitions, and each persists the record: `detach(rel)` (`state` becomes
`detached`, `gen` and `baseline` become `null`, and `blob` is kept), `detachNoDoc(rel, blob)`, `relabeled(rel, blob,
gen)`, and `markRemoved(rel)`. `detachNoDoc` creates the attachment for a file that has none and that has no document
to attach to: `doc: null`, `blob` set to HEAD's blob, `gen: null`, `state: 'detached'`, `baseline: null`,
`pending: null`, and no handle (decision BQ). The startup loader is the only other producer of attachments.

**A document is created from the disk text**, never from a dirty buffer's text (decision BB). A document created
from buffer text would differ from the disk, step 5 would leave it with no baseline, and an owner's row 6 would repeat
at the next decision (defect V2). The dirty-buffer rule already says that such typing reaches neither document.

### Reconcile (extension)

One function does every disk-to-document merge and every document-to-disk write for a file with no bound buffer
(decision AV). It has the shape of the hub's `sync_document`. It runs serialized per file, and triggers that arrive
while it runs for a file are folded into one more run.

```text
reconcile(rel, o?: { ungated, noBaseline, backstop }):
  a = the attachment of rel
  return unless a.state is attached and rel has no bound buffer
  if the gate is closed and not ungated: record rel as deferred; return
  D = read the disk; if the file is absent: return            (the absent-disk rule)
  if the gate is closed and not ungated: record rel as deferred; return
  1. if the document's text equals D, raw: setBaseline(key(D), current heads); return
  2. if staleBlob(rel): request a decision; return             (the stale-blob guard)
  3. if a.suspect and no message: run the look-back (below)
  4. if a.baseline is null:
       merge-at-current: merge D at the document's current state, with a warning (an ordinary reconcile's option)
       skip: return 'no-baseline'                              (the decision's ungated pass and every mergeDisk default)
  5. if D differs, raw, from the text at the baseline's heads:  (the disk changed)
       when backstop (an ordinary reconcile only): run the disk-event backstop; it may request a decision and return
       H' = handle.changeAt(a.baseline.heads, updateText(D))
       setBaseline(key(D), H')
  6. M = the document's text, H = the current heads
     if M differs from D:
       a.pending = (key(M), H); persist
       run the gate's synchronous check() again and re-read the disk (the write-time re-check)
       if the gate closed or the disk no longer equals D: drop pending; record rel as deferred; return
       write M to the disk; setBaseline(key(M), H)
```

- The gate is asked a second time after the read, as the hub's sync does, so a git command that starts between the
  two wins. It is asked a third time, together with a second read of the disk, after `pending` is persisted and
  immediately before the write (decision BO): a closed gate, or a disk that no longer equals `D`, drops `pending` and
  defers the file, and nothing is written. The hub's `sync_document_gated` has the same read-then-write gap; the hub
  keeps it, as an [accepted gap](#accepted-gaps), because git's write window is milliseconds and the hub's `skip_file`
  guard (500 ms) and its second gate check remain the mitigation.
- **The stale-blob guard** (decision BF). A file whose attachment blob differs from HEAD's blob, the tree that the
  last decision read, has a rewrite by git that the document has not been decided against. This happens after a
  decision dropped the file (a read failure, a `cat_blobs` failure, a failed attach): its attachment keeps the old
  blob (decision AU). Merging such a file would apply git's rewrite to the old document as an author edit, and the
  next decision would then read the file as row 4. So reconcile asks the host, through the synchronous
  `ReconcileHost.staleBlob(rel)`, requests a decision through the existing request path and its per-file latch, and
  returns without merging or writing. The decision's own ungated reconcile pass skips the files that the decision
  dropped, for the same reason. The guard applies only to a participating file; the hub does the same in the ordinary
  path of `sync_document_gated`, next to the [backstop](#discards-that-leave-no-reflog-entry).
- `handle.changeAt` returns the heads of the forked change, at which the document's text is exactly `D`, also when
  remote changes are concurrent (measured on `automerge-repo` 2.6.0-alpha.5). It returns `undefined` when the change
  was a no-op; the baseline then keeps the heads it forked from.
- **No usable baseline at step 4** (`a.baseline` is `null`): reconcile merges the disk at the document's current state
  and logs a warning, then sets the baseline. This is the fallback that keeps a file with a dropped baseline from
  silently ceasing to sync; it is an [accepted gap](#accepted-gaps). The decision's ungated pass (which passes
  `noBaseline: 'skip'` and `backstop: false`), an owner's row 2, and a re-pair call with `noBaseline: 'skip'`, so none
  of them takes it. The decision's pass must not run the backstop: the decision is the response to a backstop request,
  so a backstop on its own pass would request another decision and loop.
- **A binary document** does not fork: a disk that differs from the baseline replaces the content, which is last
  writer wins.
- `setBaseline` stores the key and heads, clears `pending`, keeps the raw text in memory, and persists synchronously.
  It writes no record when the key and heads equal the current baseline and `pending` is `null`, so a pass over files
  that did not change costs no record write.
- **The API.** `CloneSync` owns three methods, all returning promises: `reconcile(rel, o?: { ungated?: boolean })`;
  `mergeDisk(rel, o?: { message?: string; noBaseline?: 'merge-at-current' | 'skip'; backstop?: boolean })`, which
  resolves to a `MergeResult`, an object `{ outcome, heads? }` whose `outcome` is `'skipped-equal'`, `'unchanged'`,
  `'merged'`, `'merged-at-current'`, `'no-baseline'`, or `'backstop'` (`'merged'` means a change was committed, and
  `'unchanged'` means `changeAt` returned `undefined`; `heads` is the baseline's heads after the call, when set);
  and `pairBound(rel, o?)`.
  `mergeDisk` is steps 1, 3, 4, and 5 as a function of their own, for the bound-file cases in
  [After a decision](#after-a-decision) and for the owner's row 2. Its defaults are `noBaseline: 'skip'` and
  `backstop: false`; an ordinary `reconcile` passes `'merge-at-current'` and `true`, and the decision's ungated
  `reconcile` pass passes `'skip'` and `false`. A `message` is the
  [discard message](#discard-marker): it also passes the time, and it skips the look-back (decision BH, see
  [Look-back after an unclean start](#look-back-after-an-unclean-start)). `CloneHost` has no `mergeDisk`, `pairBound`,
  or `reconcile` of its own; `ProjectSync` calls the `CloneSync` methods.

**Callers:** a disk event; a document change event; the end of startup; an unbind; the decision, ungated and with
`noBaseline: 'skip'` and `backstop: false`, for every attached unbound file that it did not drop (step 4 of [After a
decision](#after-a-decision)); and the gate's reopen, for the deferred paths.

**Modes.** A clone peer and an extension owner use reconcile as stated. A **mirror** uses the same function
(decision AZ): its attachments have `blob` and `gen` `null`, it has no gate, and a file that is absent while the
session runs is written from the document, not skipped. A mirror keeps `baseline: null` and has no `pairBound`; it
calls `reconcile` with `noBaseline: 'merge-at-current'`, which merges the disk at the document's current state, as
today, so an open buffer cannot double an edit through a fork at a stale baseline. The mirror host reads the
`MergeResult` that `reconcile` and `mergeDisk` return and logs the `edited-offline` event from it. What a mirror's startup does with a file that was deleted
while it was offline is unchanged. **Editor-only** mode writes no disk and has no attachments; its bindings and its
gate are unchanged.

**A file with a bound buffer** is never reconciled: the editor owns it, its disk changes only when the user saves, and
a remote edit reaches it through the buffer, not the disk. So a remote edit is never "pending on the disk" for a
bound file, and its baseline can stay behind the document while the buffer is dirty (decision V).

### The one rule that sets a baseline

**The baseline becomes `(key(X), H)` only when the peer has just observed that the disk bytes `X` equal the document's
text at heads `H`.** `setBaseline` is the only function that sets one, and it asserts the equality. There are three
observers, and no other update point:

1. **`attach()`,** step 5: the first time a file attaches to a document, by any path (an arrival's Create, Attach, or
   Join, a reattach or "Adopt shared version", following the pointer to a file that already exists on the disk, an
   owner's row 6). A file that arrives has no earlier baseline, so without this every unedited attached file would be
   a candidate at every later decision.
2. **`reconcile`,** steps 1, 5, and 6: the disk was found equal to the document, the disk was merged (the pair is the
   disk with the heads of the forked change), or the document was written.
3. **`pairBound(rel)`,** for a file with a bound buffer: when the disk text equals the binding mirror's text, the
   baseline is that key with the mirror's heads. It runs at a save event, after a splice, at an unbind, and at the end
   of a re-pair. A save can find the mirror ahead of the saved text (the mirror includes a remote edit that the buffer
   has not received yet); the baseline then stays where it was, the buffer converges, and the next save pairs it
   (decision V). The mirror's heads are captured in the same synchronous step that reads its text. **At an unbind**
   with a disk that differs from the mirror's text, the baseline becomes `null` only when the key of the disk differs
   from the baseline's key. A fork at a stale baseline would apply the saved typing a second time (decision AI), and
   the disk differs from the baseline exactly when a save moved it. When the disk is unchanged since the baseline, the
   fork would be a no-op, so the baseline is kept, and the reconcile that follows the unbind writes the document to the
   disk (the typing is already in the document, decision V). Without this exception, a "Don't Save" close would fall
   into the no-baseline fallback and delete collaborators' text (decision BI).

The peer persists the record **synchronously, right after each change to an attachment**, never debounced (see
[Startup](#startup)).

**The extension keeps a baseline for every file it syncs**, participating or not (decision AE). No decision acts on a
non-participating file; reconcile is what uses its baseline.

### Write intent

Before every document-to-disk write, the peer persists `pending`, the key of the text it is about to write with the
document's heads; then it writes; then `setBaseline` commits the pair and clears `pending` (decision AW). Reconcile
is serialized and folds triggers, so a burst of remote changes costs one pair of record writes per pass, not one per
change.

At a restart, before any decision, a `pending` entry is resolved against the disk:

| The disk's key equals | Result |
|---|---|
| `pending.key` | The write landed: the baseline becomes `pending`, after the peer validates it (below) |
| The baseline's key | The write never happened: `pending` is dropped |
| Neither | `pending` is dropped, and the file is suspect |

The old baseline is kept beside the intent until the write is committed. So a kill before the write does not look
like a row 2 discard (which a record written before the disk write, in place of the baseline, would), and a kill after
it does not apply the written remote edit a second time.

**An adopted `pending` is validated** like a recorded baseline before it becomes the baseline: its heads must be in the
document's history, and the text of the document at those heads must hash to its key. A failure drops `pending` and
leaves the file with no usable baseline. The record is written before the document store flushes (see
[Startup](#startup)), so a kill can leave heads that the store lacks, and an unvalidated `pending` would become a
baseline that no merge can fork at (decision BJ).

### Look-back after an unclean start

The record carries `clean`, written `false` at start and `true` at dispose. A start that reads `false` marks every
attachment suspect. At a suspect file's first plain `reconcile`, when its disk differs from its baseline, the peer
searches the document's current heads and the heads after each of its most recent 50 changes for a state whose text
equals the disk. On a match the baseline becomes that state and nothing is merged; with no match the merge forks at the
recorded baseline. The file is then no longer suspect. The look-back guards the peer's own interrupted write, which
the write intent already makes exact; it is the safety net for the cases the intent does not cover (see
[Accepted gaps](#accepted-gaps)).

**A `mergeDisk` with a `message` skips the look-back** (decision BH). That call is the owner's row 2. After an unclean
start the look-back would find the stashed-away text among the recent states, merge nothing, and let reconcile write
the document back over git's clean tree. The accepted cost: when a user undoes a suspect file's text in another editor
and saves while the extension is down, the peer reads the undone text as its own state and writes it back.

**In steady state no look-back runs.** A disk that returns to an earlier text (an owner's `git stash` or
`git restore`, a `git checkout <rev> -- file`, an undo in another editor) is a disk change, and it merges at the
baseline as a deletion. A guard that ran at every merge would take such a disk for a state the document already
holds, skip the merge, and later write the discarded text back.

### Line endings in the extension

The key folds CRLF, so the decision's `diskEqSynced` is true for a file whose only change is its line endings, and
such a file is not a candidate. Reconcile compares **raw text** instead: the document stores the text as read, and a
line-ending-only edit is an ordinary edit that reaches the document (decision W). Reconcile compares the disk, byte
for byte, with the document's text at the baseline's heads, which the attachment keeps in memory and reads once with
`handle.view(heads)` after a restart, so it needs no second hash.

### Checks before use

The two peers check different things, because they use the baseline for different merges.

- **Extension.** The startup loader checks each recorded baseline, and `setBaseline` asserts the same of every new
  one: the heads must be in the document's history (an empty local store, or a record from another machine, fails
  this), and the text of the document at those heads must hash to the baseline key. When either fails, the baseline is
  `null` and the file has **no usable baseline**. A baseline is a field of the attachment that names its document, so
  a baseline can never belong to another document. A file with no usable baseline is decided as if `blobChanged` were
  true, `diskEqSynced` false, and `plainCommits` false: row 5 when the disk equals the blob, row 6 otherwise. A
  decision never merges it. Outside a decision, reconcile's fallback (`noBaseline: 'merge-at-current'`) merges its disk
  edit at the document's current state, as ordinary sync did before baselines existed; that is an [accepted gap](#accepted-gaps), and the seeding in
  `attach()` keeps it rare.
- **Hub.** The hub's usability test is that the checkpoint heads exist in the document's history, under both
  policies; the hash is never checked against the text at the heads. Its merge is the ordinary sync's fork at the
  checkpoint, and the checkpoint is written inside `with_document` together with the heads. Under `ReadOnly` the
  checkpoint pairs the current heads with the disk hash on purpose (the file is never written), so the text at the
  heads need not hash to it. A missing or invalid checkpoint is no usable baseline, with the same decision rule as
  the extension. The ordinary sync's own fallback for an invalid checkpoint, a fork at the current state with the disk
  as the winner, is existing behavior and an [accepted gap](#accepted-gaps). The hub has no write intent and no
  `clean` flag. Its ordinary path in `sync_document_gated` applies the [stale-blob guard](#reconcile-extension) (decision
  BF): a participating file whose attachment blob differs from HEAD's blob requests a decision through the existing
  request path and its per-file latch, and the sync returns without merging or writing. The guard sits next to the
  disk-event backstop (`backstop_after_read`) and reads synchronously a `head_blobs` cache (path to HEAD blob), which
  the decision's tracked list and the startup `ls_tree` fill; the cache is not attachment state (GS-6a-2 owns it). The same function reads the disk and then writes the document with no
  check in between; that read-then-write gap is pre-existing and accepted (decision BO, see
  [Accepted gaps](#accepted-gaps)).

## Gate and controller

Before every sync entry point (the periodic loop, the watcher path, the shutdown flush, and the initial sync), a
disk peer calls the controller's synchronous `check()`. It stats the marker paths, the reflog file, and the git index file with no subprocess, and closes the gate when it finds a marker, or a reflog or an index that changed since the last decision (G1, G5).

**Markers.** `index.lock`, `rebase-merge`, `rebase-apply`, `MERGE_HEAD`, `CHERRY_PICK_HEAD`, `REVERT_HEAD`,
`SQUASH_MSG`, `sequencer/`, `BISECT_LOG`, and colocated jj's `.jj/working_copy/working_copy.lock`, resolved once
with `git rev-parse --git-path` so linked worktrees work (a linked worktree keeps its own index, lock, and reflog
under `.git/worktrees/<name>/`). `SQUASH_MSG` is left by `git merge --squash` until the closing commit, so the gate
holds until then, like a stopped merge; `MERGE_MSG` and `AUTO_MERGE` are not markers, because `stash pop` and
`cherry-pick -n` also leave them and they carry no state that a later step depends on. A lock file older than 60 s is stale: the gate ignores it and
logs a warning. A state marker holds the gate until it is removed, because a rebase stopped for conflicts is
legitimately long (G3).

**Quiet.** While the gate is closed, the controller ticks every 250 ms. It emits a decision when no marker blocks, no
watcher event other than the peer's own write has arrived for 1 s, and HEAD is stable. A peer that keeps writing
files cannot hold the gate forever: with no marker present, the decision comes at most 30 s after the gate closed, or
after the last marker cleared. The decision carries HEAD, the reflog subjects since the previous decision (or
none, when there is no reflog), and the participating files with their blob ids. The gate stays closed until the
peer has applied the decision and reconciled.

**The peer's own write.** A watcher event is the peer's own write when the file's disk content equals what the peer
last synced: in the hub, the disk hash equals the checkpoint hash; in the extension, the disk's key equals the
attachment's baseline key or its write intent's key. Neither peer keeps a separate list of its writes.

**Events while the gate is closed (extension).** A disk event or a document change that arrives while the gate is
closed is not dropped: the peer records the file's path as deferred and returns. The decision reconciles every
attached unbound file that it did not drop before the gate opens (step 4 of [After a decision](#after-a-decision)),
and the gate's reopen reconciles any path deferred after that. The hub needs no such list, because its periodic sync rescans the disk.

**Order of git's writes** (Gate 0 item 7 and the second spike, git 2.55 and 2.56): git creates `index.lock`, writes
the working files, removes the lock and updates `.git/index` in the same millisecond, and appends to `logs/HEAD` 1 to
2 ms later. So the reflog may not have changed yet when the lock disappears, and the periodic loop skips any file
modified in the last 500 ms. Git holds the lock for under 1 ms (one file) to 134 ms (a stash of 100 files on
Windows), and it takes the lock 14 to 25 ms after the command starts, so a marker poll can miss a short command
entirely: the spike saw `CHERRY_PICK_HEAD` during a rebase on Linux and Windows but not on macOS. The reflog and the
index file persist after the command ends, which is why the gate reads them.

**Subprocess hygiene** (G4). `GIT_OPTIONAL_LOCKS=0`; plumbing only (`rev-parse`, `ls-tree -r -z`, `cat-file --batch`,
`check-attr`, `ls-files -v` for the `skip-worktree` check, and reading `logs/HEAD` directly); never `hash-object` and never `--path` filters; a timeout on every
call. A missing `git`, or a repository git refuses, turns the feature off with one log line. A repository with no
commits is refused. A missing `logs/HEAD` means "no reflog", not an error.

## The decision

The decision replaces the batch classifier and arrival steps 2a and 2b of the 2026-11-18 contract. It runs once per
participating file, and no file's outcome depends on another's.

### Inputs

| Input | Meaning |
|---|---|
| `blobChanged` | The file's blob id at HEAD differs from its attachment's `blob`: the blob at which a row was last applied to this path (from the startup record after a restart). True for a file with no attachment |
| `diskEqSynced` | The disk content equals the [last-synced content](#last-synced-baseline), with line endings folded as that section says. False when the file has no usable baseline |
| `diskEqBlob` | The disk content equals the blob's content (text after CRLF normalization, binary by hash) |
| `plainCommits` | The reflog span since the previous decision is non-empty, and every entry is `commit`, `commit (amend)`, or `commit (initial)`. False when there is no reflog |
| `stayDetached` | The file's attachment is `detached` and its blob is unchanged (`blobChanged` is false). The same rule startup uses. Always false on the hub, which has no detached state |
| `role` | `owner` or `clone` |
| `policy` | `WriteBack` or `ReadOnly` (the hub only) |
| `jj` | Colocated jj |

**Candidates.** A file is a candidate when `stayDetached` is false and either `blobChanged` is true or `diskEqSynced`
is false. Every other file is left to ordinary sync, which already handles a document that is ahead of the disk, and a
detached file whose blob is unchanged takes the row `-` (decision BN). Without the `stayDetached` input, `detach()`
would null the baseline (`diskEqSynced` false), so a clean detached file would take row 2 again, with its notice, at
every later decision.

**A detached file whose blob changed** is decided like a file with no usable baseline: `blobChanged` true,
`diskEqSynced` false, and `plainCommits` false, so it takes row 5 or row 6. A relabel (rows 3 and 4) never applies to
it, because a detached peer's own commit would otherwise relabel the shared document that the peer no longer
follows.

**The blob is kept per file (decision AU).** Both peers set an attachment's `blob` when a row is applied to that
path, and never replace the blobs of all files at once after a decision. A file that a decision skips (an absent
working copy) or fails to handle (a read failure, a blob that cannot be read, a failed attach) keeps its old blob, so
`blobChanged` stays true for it and the next decision decides it again. Until then, ordinary sync does not touch the
file: its attachment blob differs from HEAD's blob, which is the [stale-blob guard](#reconcile-extension) (decision
BF). Without the guard, git's rewrite would be merged into the old document as an author edit, and the next decision
would read the file as row 4 (a relabel). If the blobs were replaced wholesale, such a
file would next read as "blob unchanged, disk equals the blob, disk differs from the baseline", which is row 2, and an
owner would merge git's rewrite into the old document as a discard. A file git removed is an attachment whose path is
not in the unfiltered tree, and a file git added is a tree path with no attachment.

**Absent-disk rule.** A participating file that has no file on the disk (a sparse checkout, or a tool that removed
it) is not a candidate, because there is nothing to compare, and its attachment is left as it is. Reconcile never merges it, so an absent file is
never read as empty text, and it is never a deletion. A deletion reaches the shared project only from a watcher
delete event that arrives while the gate is open **and** whose file is not marked `skip-worktree`: the peer checks the
mark with one `git ls-files -v -- <path>` call and treats a marked file as absent. `git sparse-checkout set` marks
every file it removes (measured with `--no-cone`), and a user can mark a file by hand. A file that returns is judged
by its content like any other file.

### The table

Evaluate the rows in order; **the first matching row wins**.

| Row | `blobChanged` | `plainCommits` | `diskEqSynced` | `diskEqBlob` | Meaning | Owner | Clone peer |
|---|---|---|---|---|---|---|---|
| 1 | no | any | no | no | An author edited the file | Ordinary sync | Ordinary sync |
| 2 | no | any | no | yes | The file became clean: `git restore`, `git checkout -- file`, `git checkout HEAD -- file`, `git stash`, `git reset --hard`, a merge or rebase abort | Ordinary sync, merged inside the decision; the merge's change carries the [discard marker](#discard-marker) | Detach; no registry write; show `NOTICE_STOPPED_SYNCING` |
| 3 | yes | yes | any | any | The author committed | Hub: ordinary sync of the file inside the decision (ungated, as at row 2), then relabel. Extension: relabel; the decision's reconcile merges any disk edit | Same as the owner |
| 4 | yes | no | yes | any | Git moved the blob without rewriting the file: `reset --soft`, `reset --mixed`, or a jj commit | Relabel. When another document is already canonical at the new blob **and the disk equals the blob**, arrive instead | Same as the owner |
| 5 | yes | no | no | yes | Git rewrote the file | [Arrive](#arrival) | Arrive |
| 6 | yes | no | no | no | The file is dirty after a rewrite: `switch -m`, an autostash, a merge with local changes | Create a document from the disk text, flip, leave it unregistered; record `seeded` | Detach and ask (see [Row 6 for a clone peer](#row-6-for-a-clone-peer)) |

`git checkout <rev> -- file` and `git stash pop` never reach row 2: the disk differs from the blob, so the file is row 1, an
author edit, which is right (git stages the checked-out text, and a pop returns the stashed edit).

**Why row 3 precedes rows 4 to 6.** After an ordinary `git commit` the disk equals the new blob, which also matches
row 5. Without the order, every commit made before the sync caught up would go through arrival.

**Why the hub syncs before it relabels at row 3.** A commit made within the hub's 5 s interval carries an edit that
the document does not hold yet. Relabeling first would register the document at a blob whose text it lacks, and a
later Join at that blob would write the document's older text over a clean checkout. The ungated sync merges the
edit first. The extension's reconcile runs inside the decision, before the gate opens, so it needs no such step.

**Why row 4 arrives only when the disk equals the blob.** After `git reset --mixed HEAD~1` or `--soft HEAD~1` the
disk still holds the undone commit's text, so `diskEqBlob` is false even though `diskEqSynced` is true. Arrival never
runs on a disk that differs from the blob (see [Arrival](#arrival)): a Join there would overwrite the user's
uncommitted text with another document's text. In that case the peer relabels as usual. If another document is
canonical at the new blob and wins the tie, the relabeled document is a registered document that lost the tie, and
[re-evaluation](#re-evaluation) applies its ordinary rule for a dirty file: an owner keeps its document until the next
decision, and a clone peer detaches. The decision fixture for row 4 therefore carries
`arriveIfCanonicalElsewhere`, which is true exactly when `diskEqBlob` is true.

**Relabel** (formerly "move forward", G8). In one change, add `(path, newBlob, doc)` and remove `(path, oldBlob, doc)`.
The new entry keeps the document's existing generation **only when no document is registered at `(path, newBlob)`**;
when one is, it takes `max + 1` (decision AD), so a relabel never displaces an established document: a squash merge
or a `reset --mixed HEAD~1` leaves the established document canonical at that blob and the relabeled one loses the
tie. When the document has no entry under the old blob (a row 6 document), the new entry gets generation `max + 1`. The peer's attachment takes the new blob and the
generation the relabel registered, together (see [Registry operations](#registry-operations)), so a later repair
registers the key at that generation, never a lower one that would displace the established document. Two
peers that commit different subsets of one document leave it under two blobs; that is accepted.

**Owner at row 2 (decision A).** The owner's working tree is the truth for followers, and in a shared session its
uncommitted changes include collaborators' edits, which the owner wrote to its disk. The deletion therefore reaches
everyone as an ordinary edit, attributed to the owner's actor; the document's history keeps the discarded text, and
`git stash pop` restores it through ordinary sync (row 1).

**Where the owner's row 2 merge happens (decisions AC, AF, and AX).** The merge runs inside the decision, the same
discard must never be decided twice, and the merge's change carries the [discard marker](#discard-marker), so
followers learn of the discard with the deletion itself.

- **Hub.** The decision merges each row 2 file itself, before the gate opens: it syncs the file through an ungated
  sync (the decision holds `deciding`, so the gated entry point would skip it), with the discard message on the
  fork's transaction. The sync advances the checkpoint to the merged heads and the disk hash. The backstop below then
  sees a disk that equals the checkpoint and does not fire again.
- **Extension owner, no bound buffer.** The decision calls `mergeDisk` with the discard message and then reconcile
  (step 4 of [After a decision](#after-a-decision)). `mergeDisk` forks at the baseline's heads. No look-back runs in
  steady state, and the discard message skips it after an unclean start too (decision BH), so a disk that returned to
  an earlier text is merged as a deletion, never skipped.
- **Extension owner, bound buffer.** Reconcile skips bound files, so step 5 does the work: it calls `mergeDisk` with
  the discard message, which merges the disk text on a fork at the **baseline's heads** (typing that is already in the
  document stays there, and only the discarded text is deleted) and sets the baseline, then sets the binding's mirror
  to the document's new text, and then applies the dirty-buffer rule of step 5.

**Clone peer at row 2.** A clone peer's disk holds other people's live edits too, so a discard there would delete
their work from the shared document. The clone peer detaches its own file instead and leaves the document alone, and
shows `NOTICE_STOPPED_SYNCING` once per batch: "\{n\} files stopped syncing because you discarded or stashed your
changes. They can resume when their text matches the shared version again." The wording says "can", because whether
they resume depends on what collaborators do in the meantime (see Reattach). Row 2 cannot tell `git checkout -- file`
from an author who undoes every change by hand; both detach, which is safe.

**Reattach, and a reattach that fails.** A detached file reattaches silently when its disk text equals the text of the
canonical document at the file's blob, and the peer logs `reattached`. A reattach is an `attach` to that document, so it sets the file's blob and generation and seeds its baseline. That is how `git stash pop` brings a row 2 file
back when the document has not moved on. When collaborators have edited the document since, the restored text differs
from it and the reattach fails. The file would then stay detached, receive no collaborator edits, and show nothing.
So the peer shows `NOTICE_DETACHED` (`FILES_DETACHED`: "your checked-out version differs from the shared one", with
"Adopt shared version" and "Stay detached") at the first disk event on a row 2 detached file whose reattach test
fails, once per file. The notice is not shown again for that file until it reattaches or detaches again, and choosing
"Stay detached" ends it. The test runs on every disk event for a detached file, because the pop produces one; it does
not wait for the user to save.

#### Row 6 for a clone peer

A clone peer cannot flip a pointer or create the shared document, so at row 6 it detaches the file and shows
`NOTICE_DETACHED` once (the `noticed` flag lives on the attachment). The detach has two forms, chosen by what the
registry holds at HEAD's blob (decision BQ):

- **A canonical document is registered at HEAD's blob and loads.** The peer attaches the file to it, then detaches it:
  an entry with a `doc`, so a later "Adopt shared version" has the document at hand.
- **Nothing is registered, or the 5 s wait for the canonical document ended with it unavailable.** The peer records
  the entry with `detachNoDoc(rel, blob)`: `doc: null`, no handle, `state: 'detached'`. An attachment needs a document
  except in this state, and without the entry the notice would repeat at every decision.

Either entry makes the file's `stayDetached` input true while its blob is unchanged, so the next decision reads the
row `-` and shows nothing. A detached entry with `doc: null` reattaches only through the user: when the registry later
gains the key `(path, blob)`, [re-evaluation](#re-evaluation) shows the ordinary detach notice once, and "Adopt shared
version" calls `attach(rel, canonical, { blob, gen, write })` as for any detached file. The entry keeps `doc: null`
until then.

**Colocated jj.** jj writes no useful reflog, so `plainCommits` is false. Arrival is unsupported under jj, because
HEAD is the parent of the working-copy commit and no blob key matches the files, so rows 5 and 6 both take the row 6
action.

**`ReadOnly` hub.** A hub that must not write its disk attaches only when the disk equals the canonical document's
content; otherwise it creates a document from disk and **leaves it unregistered**, as at row 6, so that re-evaluation
has nothing to re-run after every foreign sidecar change. It never joins.

### Discards that leave no reflog entry

`git restore`, `git restore .`, `git checkout -- file`, and `git checkout HEAD -- file` write no reflog entry and no
state marker, so neither of the gate's old triggers sees them. The second spike measured every command that rewrites
working files, on Linux, macOS, and Windows with git 2.56, and found one signal that all of them leave: **the
`.git/index` mtime changes** (the index is rewritten as the files are written). The same holds for `stash pop` and
`apply`, `merge --squash`, `cherry-pick -n`, `checkout <rev> -- file`, and `sparse-checkout`. Two rules follow.

1. **Index trigger.** `check()` also stats the git index file, resolved once with `git rev-parse --git-path index`, and
   closes the gate when its size or mtime differs from the last decision's. The decision then runs as for any other
   trigger, so `git restore` of a synced file is row 2 with no special path. The peer's own subprocesses never write
   the index (`GIT_OPTIONAL_LOCKS=0`, plumbing only). A user's `git add`, `rm`, `mv`, or `status` also changes the index,
   so the gate closes and reopens after the quiet window with no candidates (every row is `-`). The cost is one
   `ls-tree -r -z`, one `check-attr` call, and the disk comparisons, once per such command.
2. **Disk-event backstop.** An index stat can fail or stay equal (an unreadable index, a `GIT_INDEX_FILE` override, a
   filesystem with coarse mtimes). So before an ordinary merge of a disk change into an attached participating file,
   with no decision pending, the peer tests whether the blob is unchanged, the disk equals the blob, and the disk
   differs from the baseline. A file with **no baseline yet** (its first sync) never passes the test, or every clean
   file would become a row 2 `discarded` at first sync. When all three hold, the peer **requests a decision** (it
   closes the gate) and does not merge. The test never decides by itself, so there is one decision path. The
   comparison of the disk with the blob uses the blob ids the decision already holds for every participating file
   (`blob_id` of the disk bytes against the tracked id, with the CRLF variant), so it adds no subprocess and reads no
   blob content; the check needs only the baseline and the attachment's blob id, and the gate itself takes no lock that a
   sync holds. Because the decision merges row 2 inside itself (above), the same discard is never decided twice. The
   hub runs the test in `SyncGate::backstop_after_read`, a default-bodied sibling of `closed_after_read` that `sync_document_gated` and `sync_binary_document_gated` call right after it, after the read. The extension runs it inside reconcile (step 5, only when `backstop` is true), when the disk differs from the baseline and before the merge, and at the disk event of a file with a bound buffer, which reconcile skips. For a bound file the test adds a fourth condition (decision BY): the disk text differs from the binding's mirror text. A save writes the mirror's text to the disk, so a save whose text equals the blob (the user typed back to HEAD's text) has `diskIsBlob` true and a baseline that still holds the earlier text; without the condition it would request a decision that reads the file as row 2 and detaches it. A `git restore` writes a text that differs from the mirror, so it still fires. When the save event comes first, `pairBound` has already advanced the baseline, so the rule does not fire either. The save event comes first in practice: VS Code 1.101.2 fires it before the file watcher's event on macOS and on Windows (20 of 20 each, the watcher following by 59 to 187 ms), so `FakeBufferHost.save` defaults to that order and the generated scenarios choose either order per save step (GS-28c); the rule holds in both. The complementary case, a file whose blob is **changed** relative to its attachment, never reaches the backstop: the [stale-blob guard](#reconcile-extension) requests a decision first (decision BF). The peer's own write never reaches the test, because its disk equals the baseline's key or the write intent's key. The idle tick is 5 s, so
   a gate that the backstop closes may wait about 5 s plus the 1 s quiet window for its decision.

Both rules rely on a recent-write skip (the hub's, below): git's write of a file arrives before its index rename, and the skip keeps a
half-finished command from being read as an edit. The hub's is `skip_file` (`git_epochs.rs`), which skips a file only
when the gate closed within the last 2 s **and** the file's mtime is under 500 ms old; a decision-time ungated sync
bypasses it on purpose, and the 1 s quiet window stands in for it.

**A repository with `core.logAllRefUpdates=false`** has no `.git/logs`, so a reflog never closes the gate there. At
startup the peer logs one line saying so. `switch` and `reset --hard` still move the index (measured), so they reach the
decision. A plain `git commit` of staged changes touches neither the reflog nor the index, and is noticed at the next
trigger. Without a reflog `plainCommits` is false, so that commit is row 4 (a relabel) when the disk equals the baseline,
and row 5 (a new document for the file) when an unsynced edit made them differ. The text is safe; the continuity is
not. This is an accepted gap.

**Commands that stay ordinary or invisible.** `git checkout <rev> -- file`, `stash pop`, `stash apply`,
`merge --squash`, and `cherry-pick -n` leave the disk different from the blob, so every file they change is row 1, an
author edit, and ordinary sync merges it. The commit that closes a squash or a `cherry-pick -n` writes the plain
subject `commit: ...` and gives row 3 for every file the command changed, so the documents are relabeled at the
squashed result (see [Accepted gaps](#accepted-gaps)). Because `SQUASH_MSG` is a marker, a squash holds the gate until
that commit. `git fetch`, `worktree add`, `reflog expire`, `stash drop`, and a refused `switch` change no working
file.

## Arrival

Arrival runs for a row 5 file, and for a row 4 file whose new blob already has another canonical document. By the
time it runs, the disk equals the new blob. Arrival never runs on a disk that differs from the blob: the decision
sends such a file to row 6, including at startup. With S the disk content and T the canonical document's content:

| Case | Condition | Action |
|---|---|---|
| Create | No document is registered at `(path, blob)` | Create a document from S (the disk text, never a dirty buffer's text), register it with generation `max + 1`, flip |
| Attach | S equals T | Attach to the canonical document, flip |
| Join | S differs from T | The canonical document holds collaborators' live edits that are not in git. Attach to it and write T to disk. Hub: log a warning, record `joined`. Extension: show `NOTICE_JOINED_LIVE` with "Use my checkout instead" |

"Flip" means the owner adds the pointer change to the decision's index change; a clone peer only rebinds its own
file. In the extension every case ends in one `attach` call, which sets the attachment's document, blob, and
generation and seeds its baseline (see [Last-synced baseline](#last-synced-baseline)); Join passes `write`, so the
canonical text goes to the disk through the write intent. Every arrival also applies these rules:

- **Disk guard** (decision AQ). Immediately before arrival creates a document from the disk, writes the canonical text
  to it, or registers anything, the peer re-reads the disk and checks that it still equals the blob. When it does not
  (a formatter or an editor wrote the file after the decision measured it, possibly during the 5 s wait below), the
  file takes the row 6 action instead (an owner creates a document from the disk and flips; a clone peer detaches and
  asks), and nothing is overwritten.
- **Unavailable canonical document** (G11). A `find` can reject at once as `unavailable` when another peer created
  the document a moment ago and the server has not pulled it yet. Retry within a 5 s window; only the end of the
  window means absent, and then the Create case applies. The generation rule makes the peers converge if the original
  returns.
- **Fork rule** (G12). A document is live under at most one path. If arrival would attach a document that the index
  lists under another path, fork it (`repo.clone(handle)`: a new document id with the history kept) and register the
  fork.
- **Case collision** (G12). When two registry keys have the same lowercased path, the file falls back to ordinary
  sync.
- **Binary files** follow the same cases with byte hashes.

## Registry operations

The operations are pure functions of the sidecar content and plain-data inputs; the caller applies the result as one
Automerge change.

- **Register.** Put-if-absent on `entries` for `(path, blob, doc)` with the document's generation.
- **Canonical** for `(path, blob)`: the entry with the lowest generation, then the lowest document id compared bytewise
  on its string form (identical in Rust and TypeScript). A creation race resolves by set union, with no timing
  involved (G7).
- **Next generation.** `max + 1` over every entry of the path on any blob, where the maximum over no entries is -1.
  The first document of a path has generation 0, the value startup registration writes, so an established document
  beats a latecomer. Concurrent creators tie on generation and break by document id.
- **Relabel** (`moveForward` in code). As in [the decision](#the-decision). Equal old and new blobs plan nothing.
- **Needs re-evaluation.** True for an attached document registered at `(path, blob)` that is not canonical there;
  see [Re-evaluation](#re-evaluation).
- **Attach blob.** The blob at which a peer holds a registry key for a file's document is not a separate record: it
  is the attachment's `blob`, and the peer holds a key exactly when the attachment's `gen` is not `null` (decision
  AU). In the extension the fields belong to the [attachment](#last-synced-baseline) and are persisted with the
  startup record; in the hub they are one map, path to `{ doc, blob, generation }`, which replaces the earlier
  per-path blob map and per-document generation map. Every change goes through the attachment's own functions, so no
  site sets the blob or the generation separately:

  | Event | `blob` | `gen` |
  |---|---|---|
  | Arrival: Create, Attach, Join, and the fork branches (`attach`) | The blob arrived at | The generation registered, or the generation of the key found or joined |
  | A reattach, or "Adopt shared version" (`attach`) | The file's blob | The canonical entry's generation |
  | An owner's row 6, and a `ReadOnly` hub's created document (`attach`) | The blob at HEAD | `null`: the document is unregistered |
  | A relabel, rows 3 and 4 (`relabeled`) | The new blob | The generation the relabel registered; a row 6 document gets its first one here |
  | A detach (`detach`) | Kept, or the blob at HEAD for a row 6 detach | `null` |
  | The hub's startup registration | The blob at HEAD | The generation registered or found; `null` for a dirty file |
  | An extension owner's origination | The blob at HEAD | 0 |
  | A startup restore from the record | The record's | The record's |
  | A file git removed (`markRemoved`) | Kept | Kept |

  Leaving a document for another is an `attach` to the other document, which replaces all the fields at once, so a
  relabel of the old document by another peer cannot make this peer repair a key for a document it no longer holds. A
  file that a decision skips or fails to handle keeps its attachment unchanged.
- **Repair.** After a sidecar change by another peer, a peer registers `(path, blob, doc)` again, at the attachment's
  `gen`, when all of these hold: the attachment's `gen` is not `null`, the key is gone, the file is still attached to
  the document, and the attachment's `blob` still equals the peer's current HEAD blob for the path. The last condition
  is what keeps repair from undoing every relabel. A peer that has pulled the amend or the relabel has a different blob at HEAD, so it stops
  repairing and the other peer's deletion stands. Without the condition, a key a relabel removed would come back, and
  a later checkout of the old commit would Join the live document and overwrite the working tree, which decision G
  rejected (the condition removes it for every peer that has moved on; the one that has not keeps it, and that case is
  the first accepted gap). Three things remove a key: another peer's relabel, an amend of a commit that others
  hold, and a sidecar that lost the entry (including a sidecar that another peer's creation replaced, G6). Without
  repair, a peer still on the old blob keeps working in a document
  that a newcomer at that blob cannot find, and the newcomer creates a second one. The key that repair leaves behind
  after the peer moves on is the accepted two-blobs case. Concurrent relabel and repair converge: an Automerge set of
  a key survives a concurrent delete of it, and repair adds keys but never removes one, so the two cannot ping-pong. A
  document whose attachment has no `gen` (a row 6 document, a detached file) is left alone (see
  [Re-evaluation](#re-evaluation)). Repair runs only while the gate is open, so "the blob equals the current HEAD
  blob" is also a statement about the last decision. The hub's re-evaluation and the extension's sidecar-change
  handler both defer repair while the gate is closed or a decision is in progress, and run it when the gate opens.

## Re-evaluation

A sidecar change made by another peer can make a peer's attached document stop being canonical (G7). After each such
change, a peer re-runs arrival for a file **only when its attached document is registered at `(path, blob)` and
another document won the canonical tie**. A clean file then attaches to the winner; a dirty one detaches (clone
peer) or keeps its document until the next decision (owner).

A clone peer's detached entry with `doc: null` (decision BQ) is the other case that watches the registry: when the key
`(path, blob)` appears, the peer shows the ordinary detach notice with "Adopt shared version", once, and the entry keeps
`doc: null` until the user adopts.

A document the owner created at row 6 is unregistered on purpose and is never canonical. Re-evaluation leaves it
alone: it waits for the next decision, and a commit registers it through row 3. (Re-running arrival for it would
create a new document and flip again after every foreign sidecar change; that was defect V2.) The peer's own sidecar
writes never trigger re-evaluation.

**Races, accepted.** Two peers that create a document for one version at the same moment tie on generation and the
document id breaks the tie. If the loser is an owner whose file has become dirty since it registered, the owner keeps
its document: followers stay with it, and clone peers move to the winner. The split ends when the owner commits (row
3 relabels its document) and the clone peers pull. Peers that create while offline both register generation 0, so a
latecomer can displace an established document; no rule without coordination can prevent that. The scenario for the
first case pins the end state so that nobody changes it by accident.

## After a decision

The peer applies a decision in this order, with the gate still closed:

1. **Per-file actions.** For each document the owner creates or attaches, write the sync checkpoint (heads and disk
   hash) before the pointer changes, because under `WriteBack` "no checkpoint" means "never on disk" and would let a
   removed file be re-created.
2. **One index change** (G13). The owner writes every flip, every removal of a file git removed, every relisting of a
   file that returned (pointing at the registry's document), and every file git added, in a single change. A clone
   peer writes nothing to the index. The owner of an extension-originated project waits up to 10 s for the server to
   hold the new documents' heads before it writes.
3. **Registry change.** Every registration and relabel of the decision, in one sidecar change.
4. **Reconcile** (extension only; decision AV). The peer calls [reconcile](#reconcile-extension) with
   `{ ungated: true }`, for every attached file that has no bound buffer and that the decision did not drop,
   participating or not (decision AE). A dropped file is skipped for the reason of the stale-blob guard (decision BF). This is ordinary sync, run once more
   with the gate still closed; there is no separate catch-up merge. It merges a disk change whose file event arrived
   while the gate was closed (the extension reacts to file events, and while the gate is closed it only records their
   paths; defect V3), on a fork at the baseline's heads, and it writes a remote edit that arrived during the pause. A
   detached file, a removed file, a file with no working copy, and a file with a bound buffer are skipped by
   reconcile's own conditions. A file that arrived in step 1 has a baseline from its attach, so reconcile finds
   nothing to do for it. A file with no usable baseline was decided as row 5 or row 6 and is never merged here.
   Replacing a text document's content wholesale is not allowed, because it would revert remote edits that arrived
   since the last sync; a binary document's content is replaced (last writer wins). The hub does not run this step:
   its periodic sync reads the disk every 5 s and already forks at its checkpoint, and merges only when the disk
   changed, so a file event lost while the gate was closed does no harm there.

   A file with a bound buffer is skipped, because its keystrokes are already in the document and not in the baseline:
   a fork at the old baseline would apply the whole disk text again and double them. Step 5 is the only path for such
   a file (decision V).
5. **Buffers** (extension). While the gate is closed, a bound buffer keeps what the user types and stops splicing it.
   The step runs inside the decision, before the gate opens, once per file, with that file's row. When the row is 1,
   3, or 4, or the peer is an owner at row 2 (the file stayed on its document, possibly relabeled), the peer splices
   the difference between the binding's mirror and the buffer into the document, on a fork at the mirror's heads if
   remote changes arrived meanwhile, then applies remote changes, and then calls `pairBound`, which sets the baseline
   when the disk equals the mirror's text (a clean buffer that VS Code reloaded is never saved again, so no save would
   advance the baseline, and a stale baseline is read by the next decision). The splice is a binding method of its
   own: GS-13c-2b adds the primitive, `TextBindingCore.splice()` with `CloneHost.spliceBuffer` and
   `CloneHost.resetBuffer`, and the re-pair and GS-15 reuse it; editor-only mode keeps its `reconcile` meaning.

   **An owner's row 2 on a bound file (decisions AC and AJ)** first calls `mergeDisk` with the discard message: the
   disk text is merged on a fork at the **baseline's heads**, never the mirror's, so typing that is already in the
   document stays there and only the discarded text is deleted. The baseline becomes the disk's key with the heads
   that `changeAt` returned for the forked change; the text at those heads is the disk text even though the document
   also holds the unsaved typing. The binding's mirror is then set to the document's new text. A clean buffer follows
   the document; a dirty one takes the dirty-buffer rule below.

   **Measured** ([spike 3](../plans/2026-12-01-git-epochs-spike-3.md), VS Code 1.146.0 on macOS, 96 runs, stable across
   repeats). When git rewrites a file under an open editor, VS Code reloads a **clean** buffer within 90 to 185 ms,
   as one minimal range replacement that reaches `onDidChangeTextDocument` 1 to 4 ms **after** the file watcher's
   change event. It **keeps a dirty buffer** (its text and its dirty flag for the whole 10 s observed) and fires **no**
   document event for it, only the watcher event. A later save, explicit or autosave, is **refused** with a
   non-modal error notification ("Failed to save 'a.qmd': The content of the file is newer. ...", buttons Compare and
   Overwrite) and leaves git's text on disk; it never overwrites the file by itself.

   The rule that follows: for a file that detaches (a clone peer's row 2 or row 6) the peer **leaves the buffer alone**. At row 2 the
   document still holds the stashed text, so refilling a dirty buffer from it would let the next save undo the stash;
   VS Code refuses that save, and the user must click Overwrite to undo it. For a row 5 attach to the same document,
   which is a git rewrite of the file, the splice would apply git's rewrite as typing, so a **dirty** buffer takes the
   dirty-buffer rule below. A clean buffer needs no reset, but its reload arrives as an ordinary
   minimal edit event, so the binding must keep that event out of the document (`applyingRemote` and the closed gate
   do), and nothing may depend on a document event arriving for a rewrite: a dirty buffer gets only the watcher event,
   and a clean buffer's event comes after it.

   **Dirty-buffer rule (decision AC, amended by AO).** A WorkspaceEdit that sets a dirty buffer to the disk text
   leaves it dirty, and VS Code still refuses every save of it (checked after the review on VS Code 1.146.0, macOS, 8
   runs each for `stash` and `restore`: with no fix the save resolves `false` and git's text stays on disk; after
   the WorkspaceEdit, even with the buffer text equal to the disk, it is still refused; after
   `workbench.action.files.revert` the buffer is clean, equals the disk, and the next edit saves normally). So the
   peer **does not refill a dirty buffer**. It shows `NOTICE_REVERT_BUFFER`, whose text tells the user to revert the
   file (File > Revert File) to keep saving, and leaves the buffer as it is. The rule applies to both ways a dirty
   buffer meets a rewrite: a file that stays on its document (a row 5 attach to the same document, an owner's row 2)
   and a file that moves to another document (the arrival rebinds it).

   **The inert binding.** A binding asks one hook, `inert()`, which is true when the file's attachment is detached or
   its `bufferStale` flag is set. In the end state there is no second flag and no argument at construction; the older
   `setInert` flag exists only until GS-23a removes it. While `inert()` is true the
   binding does nothing in `onLocalEdit` and `applyRemote`, and the gate-reopen reconcile of open buffers skips it,
   because a live binding would reject the next keystroke and refill the buffer, or splice at offsets the document no
   longer has. `bufferStale` is set in three places: by `attach()`, which calls `markBufferStale` unconditionally and whose body
   sets the flag when the buffer is dirty and the attachment is detached or a decision (or the startup pass) is in
   progress, **before** the file is tracked and bound, so a new binding is inert from birth (VS Code restores dirty
   buffers at reload, a rebind creates a new binding, and a binding's `start()` would otherwise refill the buffer); by
   an owner's row 2 on a bound file, when the buffer is dirty after `mergeDisk`; and **at bind time**, whenever the
   attachment's `diskRewritten` flag is set (git rewrote the file at a decision or at startup, or the peer's own
   reconcile, attach, or restore wrote it, while no buffer was bound) and the buffer being bound is dirty. The bind
   then clears `diskRewritten`. The bind-time rule covers a dirty buffer that VS Code restores and the peer binds
   after startup has finished, and it leaves the dirty buffer of an untouched file live, so no notice is shown for it.

   **Leaving inert, and re-pair.** A binding with `bufferStale` set stays inert until the buffer is clean. The peer
   notices that in five places, each by asking the host `isDirty`: a change event of the inert buffer (a revert
   replaces the text and raises one, unless the two texts were already equal), a save event (the user clicked
   Overwrite), a disk event for the file, a gate reopen, and the next decision. A binding that is inert because its
   attachment is `detached` has no re-pair; only a file whose `state` is `attached` leaves inert. When the buffer is
   clean, the peer **re-pairs** it in this order (decision BG): (1) it clears `bufferStale`; (2) it splices the
   difference between the buffer's text and the binding mirror's text into the document, at the **mirror's heads**,
   exactly as for an ordinary local edit; (3) it applies the document's remote changes to the buffer, awaited, and sets
   the mirror (`CloneHost.resetBuffer`); (4) it calls `pairBound`. A clean buffer equals the disk by definition, so at
   this point the buffer's text is the user's truth: git's text after a revert, the buffer's text after Overwrite, the
   popped text after `git stash pop`. The mirror keeps the text and the heads that the buffer last agreed with (it was
   reset at the owner's row 2 or when the binding went inert), so the splice is relative to them, and a collaborator's
   edit made during the inert window survives. **The re-pair does not merge the disk at the baseline.** The baseline
   that an owner's row 2 wrote (the heads `changeAt` returned) cannot contain typing that the document already holds, so
   a disk merge at that baseline would insert the saved text a second time. The consequence is intended: after
   `git stash pop` and Revert, the buffer takes the disk text, and the typing that the user reverted leaves the
   document, as the user asked. The experimental setting
   `quartoHub.git.autoRevertDiscardedBuffers`, **off by default**, lets the peer do the revert itself: it shows the
   editor and runs `workbench.action.files.revert`, which discards the buffer's unsaved text. The user guide
   documents both. The command acts on the active editor, so the peer shows the editor first; this steals focus.

   **Unbind.** When a bound buffer unbinds (the tab closes), the peer calls `pairBound`, which pairs the baseline when
   the disk equals the mirror, sets it to `null` when the disk differs from the baseline's key, and keeps it when the
   disk is unchanged since the baseline (decision BI). Then the peer calls reconcile, which now owns the file and
   writes the document to the disk when it is ahead.
6. **Announce.** Captures for flipped paths are marked stale, the post-sync callback fires for each flipped path, and
   the decision is recorded. An owner's row 2 needs no separate send: the [discard marker](#discard-marker) is on the
   change that made the deletion.
7. **Open the gate.**

Files git removed stay listed in the registry, and their attachments take the state `removed`. The owner suppresses document-to-disk writes for them until their
blob returns; a clone peer ignores the removal and never deletes a file because the pointer dropped it (G13).

## Startup

The extension persists a startup record (the hub keeps its sync state instead). It is the persisted form of the
[attachments](#last-synced-baseline), version 2 (decision BB):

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

`head` is the HEAD of the last decision. `files` has one entry per attachment: `doc` is the document id, `null` only
when `state` is `detached` (the loader drops any other entry with a null `doc` as corrupt; decision BQ), `blob` is the blob at which a row was
last applied to the path (`null` for a file that does not participate), `gen` is the generation of the registry key
the peer holds (`null` when it holds none), `state` is `attached`, `detached`, or `removed`, and `baseline` and
`pending` are `null` or a key with heads. `heads` are the base58 `UrlHeads` form that `handle.view`,
`handle.changeAt`, and `handle.heads()` use; the record never holds the hex form, and every call goes through the
handle, because the two encodings fail when mixed. `clean` is written `false` at start and `true` at dispose, which
runs `repo.flush()` first and then the final record write with `clean: true`, so a kill between the two leaves `clean:
false`. A
version 1 record reads as no record. A participating file with no entry (never attached, or absent from the disk)
has no usable baseline.

The peer writes the record each time an attachment changes (a baseline, a write intent, a blob, a generation, or a
state), **synchronously after the change** and serialized so an older write cannot overwrite a newer one, and at the
end of startup and at dispose (flush first, then the `clean: true` write). The record stays one JSON file; the plan that builds reconcile measures the cost of a
write at 1,000 and at 15,000 files.

**Order at startup.**

1. Read the record and note `clean`. Write `clean: false`.
2. For each entry with a non-null `doc`, load it. A document that does not load within the 5 s window for an unavailable document
   leaves the file with no attachment, so it has no usable baseline. The document that loads is the record's, not the
   registry's canonical one; when the two differ, that is the [re-evaluation](#re-evaluation) case, handled in step 5.
3. Restore the attachment. Check the baseline (the heads are in the document's history, and the text at the heads
   hashes to the key); a failure sets the baseline to `null`. Resolve a write intent against the disk (the table in
   [Last-synced baseline](#last-synced-baseline)), and validate an adopted `pending` as a recorded baseline is
   validated. After an unclean start, mark the attachment suspect.
4. Run [the decision](#the-decision) for every participating file, always, then reconcile every attached unbound
   file, then start the gate. Arrival therefore never sees a disk that differs from the blob, and a disk edit never
   meets a document that has not loaded.
5. Re-evaluation and repair run once the gate is open.

| Case | What the decision sees |
|---|---|
| Record present | `blobChanged` compares HEAD's blob id with the entry's `blob`; `stayDetached` is true for a `detached` entry whose blob is unchanged; `diskEqSynced` compares the disk with the entry's baseline; `plainCommits` reads the reflog from the recorded HEAD when that entry is still present, and is false otherwise |
| No record, or a record that is corrupt or unreadable | Every file has no usable baseline: `blobChanged` is true, `diskEqSynced` false, `plainCommits` false. A clean file takes row 5 (arrive) and a dirty one takes row 6. The disk is never merged into a document |
| A file with no entry, an entry whose document does not load, or a baseline that fails its check (an entry with `doc: null` is not a load failure: it restores as detached) | That file has no usable baseline, as above; the other files use their baselines |

An expired reflog entry for the recorded HEAD makes `plainCommits` false, so an offline commit takes row 5 and the
peer leaves its live document for the one at the new blob. The text is safe; the continuity is not (see
[Accepted gaps](#accepted-gaps)).

A kill can leave the record's heads absent from the document store, because automerge-repo writes its storage with a
short delay, and the peer writes the record before the store flushes (decision BJ). The heads-in-history check then
makes the baseline unusable, and the file takes row 5 or row 6, which is safe for the text: an owner may take row 6, a
new document and a pointer flip for all followers, and no text is lost. This window is an
[accepted gap](#accepted-gaps). The peer does not flush the store before every baseline commit, which would cost a
disk write for each reconcile write; it flushes at dispose. The same check covers a record from another machine and an
empty store.

An extension owner's **origination** writes the first record: HEAD, and for every file it shared an entry with the
document it created, the file's HEAD blob, generation 0, a baseline when the disk equals the document, and
`clean: true`. The first start after origination therefore does not see a project with no record (which would create
a second document for every file).

A detached file stays detached while its blob is unchanged: the decision's `stayDetached` input, computed from the
record's `state` and `blob`, makes it row `-` (decision BN). That holds for an entry with `doc: null` too, which
restores with no document load (decision BQ). Because the decision compares with the recorded baseline,
an offline `git reset --hard` with an unchanged HEAD is row 2 for an attached file, which closes the startup gap the
2026-11-18 contract accepted.

The hub has no record: every `q2 preview` run is a new project (G19), and a hub that reuses its sync state across
runs is out of scope (decision BB). It registers each participating file's document under its blob at startup, only
when the disk equals the blob, creates the file's [attachment](#registry-operations) there (with a generation when it
registers the key or finds it present, and with none for a dirty file), and takes the sync checkpoints as its
baseline. It runs no decision at startup; a file whose disk differs from its blob simply syncs as an ordinary file.
The Rust crate has no `startup` module.

## Roles in more detail

- **The hub as owner** (G17) creates the sidecar, writes the `repo` entry, takes the owner column of the table, and
  keeps its last 20 decisions for the status route.
- **An extension folder as owner** (G16, G24) is the folder whose `ownerId` equals the index's `owner` key. It takes
  the owner column too: at row 6 it creates a document from disk and flips, as the hub does, so followers see the
  owner's working tree.
- **A clone peer** (G21) takes the clone column. It ignores the pointer for participating files and follows it for
  untracked ones. It never writes the index.
- **A mirror** follows the pointer and writes each document to its own folder (G20), through the same reconcile as a clone peer, with attachments that have no blob and no generation (decision AZ).
- **Editor only** follows the pointer inside the directory the hub serves, writes nothing to disk itself, and runs the
  gate so that git's rewrite of an open buffer is not sent as an edit (G20). It starts only when the folder's
  repository identity (root commits and path prefix) matches the hub's `repo` entry and `/health`'s `project_root`.
  In any other checkout, an ordinary save would write the hub's version into that working tree (the open Windows
  failure of `hub-demo.e2e.ts` H2e), so the Join command offers clone mode or a mirror instead. The check runs at
  start, offline: Join records the hub's project root in the folder's project record (`hubRoot`), and the start
  compares the folder's identity with the index's `repo` entry and its own path with `hubRoot`. A project whose index
  has no `repo` entry (a hub that is not tracking git) is not checked.

## Follower surfaces

### Swap

A follower swaps through the swap module (`swap.ts`, G26) when `files[path]` changes to another document: phases
`pending`, `done`, and `unavailable`; one swap at a time per path, with the latest index state winning; a 5 s timeout
before `unavailable`; and the previous handles kept, at most 8 per path, never deleted. Writes carry the document id
they were made against; a write to a previous document stays there and is counted as stranded.

### Notices

Every notice text lives in `notices.ts` and nowhere else; clients import the constants. The names this contract
relies on:

| Constant | Shown when |
|---|---|
| `NOTICE_SWITCHED_VERSIONS` (and the one-file and many-file forms) | A follower swapped one or more files |
| `NOTICE_STRANDED_EDITS` | Edits stayed with a previous document |
| `NOTICE_UNAVAILABLE` | The new document did not load within 5 s |
| `NOTICE_DETACHED` | A clone peer detached files at row 6, or a row 2 file failed to reattach (see [Reattach](#the-table)) |
| `NOTICE_JOINED_LIVE` | A clone peer joined collaborators' uncommitted live edits |
| `NOTICE_EDITS_NOT_KEPT` | Typing during a pause could not be kept (editor-only folders use it too) |
| `NOTICE_REVERT_BUFFER` | Git rewrote a file whose buffer had unsaved changes (see the dirty-buffer rule in [After a decision](#after-a-decision)); the text tells the user to revert the file to keep saving |
| `NOTICE_STOPPED_SYNCING` | A clone peer detached files at row 2: "\{n\} files stopped syncing because you discarded or stashed your changes. They can resume when their text matches the shared version again." |
| `NOTICE_OWNER_DISCARDED` | The owner discarded uncommitted changes: "The project owner discarded uncommitted changes to \{n\} files." Two more names cover the small counts: `NOTICE_OWNER_DISCARDED_ONE` ("... to 1 file.") and `NOTICE_OWNER_DISCARDED_THIS_FILE` ("... to this file.", when the only file is the one open) |

`DOC_SUPERSEDED` is removed with the retire operation.

### Presence messages

One ephemeral message on a file's document, with the shape of the existing `leave` presence message
(`hub-client/src/services/presenceService.ts`) and no reason field. Its type is defined once in the shared package.

- **Moved** (G25): `{ "type": "moved", "peerId": "<id>" }`, sent on the old document by a peer that leaves it because
  of a switch. Others show "\{name\} switched versions" briefly.

The owner's discard is not a presence message. It is a marker on the change that makes the deletion (next section).

### Discard marker

The owner's row 2 merge commits with the Automerge change message `git:discarded` (decision AX; the constant
`DISCARD_CHANGE_MESSAGE` lives in the shared package, is mirrored in Rust, and is listed in `vocabulary.json`).
Followers read the message from the metadata of the changes they receive and show `NOTICE_OWNER_DISCARDED`.

**Measured** (2026-12-02: `@automerge/automerge` 3.5.0, `automerge-repo` 2.6.0-alpha.5, Rust `automerge` 0.12.0 as
the hub pins it, samod 0.16.0). The message survives `change`, `changeAt`, a merge, `save` and `load`, and a fork
followed by a merge, in both languages, and a document saved by Rust shows it in JavaScript.
`getChangesMetaSince(doc, seen)` returns `message`, `actor`, `time` (Unix seconds), and `hash` for each new change, at
about 0.3 ms per call on a document of 5,001 changes, whatever the size of the delta. **Not measured:** a live sync
from samod to automerge-repo. Sync ships whole change bytes, so the message should arrive; the first plan that has a
real hub and a JavaScript follower checks it.

**Who sets it.** Only the owner's two row 2 merges:

- **The hub:** the ungated row 2 sync inside the decision. The transaction on the fork is committed with the message
  and with the current time in Unix seconds; the binary sync takes the same options. Every other sync passes neither.
- **An extension owner:** `mergeDisk` at row 2, for an unbound file and for a bound one (see
  [After a decision](#after-a-decision)), through `handle.changeAt(heads, fn, { message })`.

Ordinary reconcile, row 1, a clone peer, and a follower never set it. A peer that makes the same deletion in a
transaction of its own carries no marker.

**What follows from the marker being on the change.** It cannot arrive before, after, or without the deletion, so
there is no ordering rule between a notice and an edit. A merge that changes nothing produces no change, and so no
notice. The marker cannot be separated from the edit, and it stays in the document's history.

**Receivers.** Every follower surface that shows notices: `hub-client`, which is also the editor that
`q2 preview --ui editor` serves; mirror and editor-only folders; and a **clone peer**, whose disk the owner's discard
rewrites. The read-only preview viewer is **not** a receiver (decision AR): it mounts no notice region, because its
re-render already shows the deletion. **A peer with the owner role does not run the receiver.** A project has one
owner, so a marker that any other peer sees came from the owner, and the notice texts ("The project owner discarded
...") need no name. The change's actor is not used: it is an Automerge actor id, not a peer id, and it is not
verified.

**Recipe,** once per document handle the surface holds:

```ts
let seen = A.getHeads(handle.doc()); // at load: history before this point is never announced
handle.on('change', ({ doc }) => {
  for (const m of A.getChangesMetaSince(doc, seen)) {
    if (m.message === DISCARD_CHANGE_MESSAGE && fresh(m.time)) aggregator.note(handle.documentId, m.hash);
  }
  seen = A.getHeads(doc);
});
```

**Rules.**

1. **Strict comparison.** `message` is `null` on an ordinary change; a receiver compares with `===` against the
   constant.
2. **A fresh load announces nothing.** `seen` starts at the heads the handle had when the surface first held it. The
   marker stays in the history, so this is what keeps a page load, a new mirror, and a follower swap to a document
   that holds an old discard silent. After a flip, the new handle gets its own `seen` at its loaded heads.
3. **A reconnect announces once, unless the marker is old** (decision AY). Changes that arrive after a disconnection
   pass through the same handler, and the follower's text changes at that moment, so the notice explains what the
   follower sees. `fresh(time)` drops a marker whose `time` is more than 24 hours behind the receiver's clock, so a
   cached copy that is opened weeks later does not announce history. A `time` of 0, or none, counts as fresh.
4. **One notice per batch.** The aggregator has a 300 ms quiet interval and an injected clock, so tests do not sleep,
   and it removes duplicates by document id and change hash. A mirror, an editor-only folder, or a clone peer, which
   holds every document, shows `NOTICE_OWNER_DISCARDED` with a count; a browser, which listens only on the documents it
   shows, usually shows the single-file form. A browser announces through the same `aria-live` region as the swap
   notices; the folders show a VS Code information message.
5. **No filter.** `getChangesMetaSince` runs on every change event.

**Durable trace.** The hub's `discarded` decision record and the extension's `events.jsonl` line are unchanged.

**Fallback.** Only if the live samod-to-automerge-repo check fails, the owner sends an ephemeral message
`{ "type": "discarded", "peerId": "<id>" }` on each document after the deletion has merged. The full specification
(the message encoding, the receive window, and the receivers) is in git: run
`git show fc2d353f0^:claude-notes/designs/git-epoch-registry-contract.md` and read the "Presence messages" and "Discard
marker" sections of the ninth pass.

### `GET /api/preview/git-status`

```json
{
  "tracking": true,
  "paused": false,
  "pending": false,
  "markers": ["index.lock"],
  "decisions": [
    { "kind": "flipped", "time_ms": 1764590400000, "files": ["a.qmd"], "row": "5", "arrival": "create" },
    { "kind": "discarded", "time_ms": 1764590460000, "files": ["b.qmd"], "row": "2" }
  ]
}
```

`markers` names the markers holding the gate. `decisions` holds the last 20, oldest first: `kind` from the
vocabulary below, `time_ms` (milliseconds since the Unix epoch), `files`, the decision table's `row` as a string, and, for an arrival, the
`arrival` case (`create`, `attach`, or `join`). Web clients show a "paused for git" banner while `paused` is true.

### Event vocabulary

One list, shared by the hub's decision ring and the extension's `.quarto-hub/events.jsonl`, in
`fixtures/vocabulary.json`: `flipped` (an owner changed the pointer), `switched` (a clone peer rebound a file),
`detached`, `reattached`, `moved-forward` (a relabel; the name is kept for compatibility with existing logs),
`joined` (the Join case), `seeded` (an owner's row 6, and the jj fallback), and `discarded` (an owner's row 2). The
names `held`, `reset`, and `retired` are removed.

## Accepted gaps

The design leaves these cases as they are. The user guide lists the ones a user can meet.

- **A peer still on an old blob repairs its key, and a later checkout of that old commit Joins the live document.**
  Repair puts `(oldBlob, doc)` back for a peer that is still on the old blob (decision P). If another peer later checks
  out a commit with that blob, that is a row 5 whose canonical document is the live one, and it Joins: the checkout shows
  the live text, not the commit's. The hub logs a warning and the extension shows `NOTICE_JOINED_LIVE`.
- **Any operation that lands on a blob another branch already has a live document for** (a cherry-pick, a revert, a
  squash) Joins that document and imports its uncommitted text.
- **Collaborators' edits that have not reached the owner's disk** when a rewrite arrives (a browser edit inside the
  hub's 5 s window, or edits during a long stopped rebase) stay in the document they were made in, which the file
  leaves at a row 5 or row 6. They are safe in that document's history and are not counted as stranded.
- **An abandoned `git merge --squash`** leaves `SQUASH_MSG` until a command removes it, so the gate holds and sync
  pauses in both directions; the banner is the only signal. Measured on git 2.55.0: `commit`, `commit --amend`,
  `reset` (any mode, no pathspec), `reset --hard`, `stash` (with or without `-u`), and `switch` or `checkout` to a
  branch remove it; `restore`, `checkout -- .`, `checkout HEAD -- .`, `merge --abort`, `cherry-pick --abort`,
  `rebase --abort`, `clean -fd`, `add`, `status`, `stash push -- <path>`, and `reset -- <path>` keep it. The natural
  undo of a squash (`git restore .`) therefore leaves the gate held; `git reset` clears it, and the user guide says so.
- **A clone peer's discard of a tracked file that does not participate** (a `filter`, `ident`, or
  `working-tree-encoding` attribute, or an LFS file). The file is never a candidate, so its restored text reaches the
  document through reconcile as an ordinary edit (decision AE), which is the harm a clone peer's row 2 detach
  prevents for participating files. Untracked files cannot be restored (git refuses), and `git stash -u` removing one
  is covered by the absent-disk rule. A scenario pins the behavior.
- **A relabeled document that loses the tie, on a clean file.** Re-evaluation attaches a clean owner to the
  established document or Joins it, which writes that document's live text to the clean disk, and edits typed after
  the commit stay in the old document. Decision N says an owner keeps a dirty document; a clean one does not.
- **Editor-only mode and the index trigger.** A buffer that differs from its document while the gate is closed waits up
  to 10 s for a flip that never comes, then stays suspended with the "no flip" warning; every `git add` or `status`
  closes the gate for a quiet window, so typing during one can stall an editor-only buffer. Whether VS Code's own git
  extension rewrites the index (and so closes the gate) when it runs `status` was not measured; GS-28's first run
  checks it.
- **A dirty buffer under VS Code's refusal** (see the dirty-buffer rule): without the experimental setting the user
  must revert the file by hand.
- **`git stash pop` after a stash with a collaborator's edit pending.** The stash removes the owner's edit from the
  disk, and ordinary sync then writes the collaborator's text, which was never on the disk, into the cleaned tree.
  Git refuses the pop because the tree is dirty. No text is lost; the user commits or discards the collaborator's
  text first.
- **A tracked file that never participated** (a `filter`, `ident`, or `working-tree-encoding` attribute from its first
  appearance, or an LFS file) has no attachment in the hub. When git removes it, the owner does not unlist it from the
  index, because removals come from attachments (and indexed files that were tracked before) against the unfiltered
  tree. A file that gains an excluding attribute at a commit keeps its attachment, and a later removal unlists it.
- **Ordinary sync without a baseline (extension).** A file whose baseline was dropped (a failed check, or an unbind
  whose disk differs from the baseline) still merges its next disk edit at the document's current state, which
  can revert a remote edit that has not reached the disk yet. A decision never does this.
- **A kill, then a disk that matches neither the baseline nor the write intent (extension).** The peer's own
  document-to-disk writes are exact after a kill, through the write intent. For any other difference after an unclean
  start (a kill between a bound save and its pairing, or between a disk edit's merge and its record), the look-back
  searches the last 50 changes; when the matching state is older than that, the merge at the old baseline can apply
  text a second time. The look-back covers the document's current heads and the heads after each recent change, a
  prefix list, so it can also miss the forked state `H'` when concurrent changes interleave; that is rare. In steady
  state there is no look-back and no such gap.
- **A user's undo-and-save while the extension was down, on a suspect file.** The look-back finds the undone text among
  the recent states, reads it as the peer's own state, and the reconcile that follows writes the undone text back
  (decision BH). An owner's row 2 is not affected, because its `mergeDisk` carries a message and skips the look-back.
- **The window between the record write and the document store's flush.** A kill there leaves record heads that the
  store lacks. The baseline is then unusable, and an owner may take row 6: a new document and a pointer flip for all
  followers. No text is lost. The peer flushes the store at dispose, not before every baseline commit (decision BJ).
- **A mirror merges binary disk events.** Before decision AZ, a mirror's `onDiskChange` ignored a changed binary file
  on its disk. A mirror now runs the same reconcile as a clone peer, so the change replaces the binary document's
  content: last writer wins. Gordon confirmed this behavior on 2026-12-02 (decision BS). A binary event whose bytes are
  unchanged (a `touch`) changes nothing, because the key compares bytes.
- **A kill between `originate`'s `repo.flush()` and its record write.** The folder is then bound with no record. At the
  next start a clean file takes row 5, and a dirty one takes row 6; a dirty owner creates a second document for the
  file. No text is lost.
- **The hub's read-then-write gap.** `sync_document_gated` reads the disk, then writes the document, with no check
  between the two (decision BO). A git command that starts in that window can lose its race with the write; git's write
  window is milliseconds, and the 500 ms `skip_file` guard and the second gate check remain the mitigation. The
  extension's reconcile closes the gap with its write-time re-check.
- **Two peers commit different subsets of one document.** The document sits under two blobs; a later Join at one
  commit overwrites the joiner's disk with both subsets.
- **A commit and a switch in one reflog span.** `plainCommits` is false for the whole span, so the committed document
  is not relabeled, and returning to that commit later creates a new document.
- **Colocated jj.** A file with an unsynced edit takes row 6 on `jj new` although git did not rewrite it, which
  flips the pointer once. Arrival under jj is unsupported.
- **A forgotten state marker.** A leftover bisect or merge marker holds the gate and pauses writes until it is
  removed; the banner is the only signal.
- **An expired reflog entry at startup** (see [Startup](#startup)).
- **A file that returns from a sparse checkout** with the blob's text while the document holds live edits looks like
  a discard (row 2): the owner's merge carries the discard marker, and a clone peer detaches. This holds only while
  the file's blob is unchanged; a blob that changed while the file was absent is still seen as changed when the file
  returns, and the file takes row 5 or row 6.
- **The discard notice** travels with the edit, so a follower that was disconnected sees it when the change arrives.
  A follower that loads the document fresh, or joins later, sees nothing, and a marker more than 24 hours old is not
  announced. Any peer can set the message, as any peer could send the earlier presence message; it is not verified.
  The notice also appears when an author undoes an edit by hand inside the hub's 5 s sync interval and then commits
  something else; the effect on followers is the same. If a live sync from samod to automerge-repo does not carry the
  message (the one step that was not measured), the fallback in [Discard marker](#discard-marker) applies.
- **Creation races** (see [Re-evaluation](#re-evaluation)).
- **`skip-worktree` files** still participate. The absent-disk rule and the delete check protect them, but `git switch`
  rewrites such a file when the two branches differ and leaves the mark set (measured), and the file then takes row 5.
- **A squash or `cherry-pick -n`** is an author edit followed by a commit: ordinary sync merges the changed text into the
  live documents, and the closing commit relabels them (row 3). Another branch's version of a file never gets its own
  document this way.
- **A repository with the reflog disabled** (see [above](#discards-that-leave-no-reflog-entry)).
- **A user's `git add`, `rm`, `mv`, or `status`** closes the gate for one quiet window, with nothing to decide.
- **The hub's ordinary sync with an invalid checkpoint.** When the checkpoint heads are not in the document's
  history, or `fork_at` fails, the sync forks at the current state and applies the disk as the winner, which
  reverts any remote edit that is not yet on disk. A decision never does this (no usable baseline takes row 5 or
  row 6), but the ordinary sync keeps it, because skipping the merge would let the next write-back overwrite the
  user's disk edit. It logs a warning.

## Numbers

| Quantity | Value |
|---|---|
| Preview periodic sync | 5 s |
| Quiet window | 1 s |
| Decision cap | 30 s |
| Stale lock | 60 s |
| Follower swap timeout | 5 s |
| Unavailable canonical document | 5 s |
| Editor-only wait for a flip | 10 s |
| Owner wait for the server before a pointer write | 10 s |
| Proxy readiness | 15 s |
| Publish cap per file | 10 MB |
| Previous handles kept per path | 8 |
| Controller tick while the gate is closed | 250 ms |
| Mtime skip after a lock release | 500 ms |
| Registry soft limit | 15,000 paths |
| Look-back after an unclean start | 50 changes |
| Quiet interval of the discard notice's aggregator | 300 ms |
| Replay cutoff for a discard marker | 24 h |

The hub's own default sync interval of 30 s is unchanged; `q2 preview` sets 5 s.

## Module map

Both implementations build the same five modules with the same names, plain-data inputs, and plain-data outputs: `decide`, `arrival`, `registry`, `probe`, and `controller`. The TypeScript package has a sixth, `startup`; the Rust crate has none, because the hub keeps no startup record and runs no decision at startup (decision BA; the old Rust `startup` module had no caller outside its crate and is deleted). (In code today the Rust names are `plan_repair` and, for the relabel, `plan_move_forward`. The plans add `decide`, `arrival_case`, `plain_commits`, `needs_reevaluation`, `plan_relabel`, and `plan_repair_attached`; GS-2 keeps `plan_move_forward` as a thin wrapper over `plan_relabel`, and GS-22 deletes the wrapper and `plan_repair`.) In
Rust they are modules of `quarto-git-epochs`; in TypeScript they are files of `src/` (`probe` is Node-only and
exported from `./probe`). Rust spells the names in `snake_case` and TypeScript in `camelCase`; the fixtures use the
TypeScript spelling, and Rust maps it with serde renames.

| Module | Entry points | Role |
|---|---|---|
| `decide` | `decide(input) -> Row`, `plainCommits(reflog) -> boolean` | The per-file table: inputs as in [the decision](#the-decision) (including `stayDetached`), output the row and its action for the role |
| `arrival` | `arrive(input) -> ArrivalOutput` | The Create, Attach, and Join cases, with the unavailable, fork, case-collision, jj, and `ReadOnly` rules |
| `startup` (TypeScript only) | `startupInputs(record, blobs, checks) -> per-file inputs` | The decision inputs for every file from a startup record: `blobChanged`, whether a baseline is usable, and `stayDetached` |
| `registry` | `register`, `canonical`, `nextGeneration`, `moveForward` (the relabel; Rust `plan_relabel`; TypeScript `relabel` returns the registered generation), `repairAttached` (the repair; Rust `plan_repair_attached`), `caseCollisions`, `needsReevaluation` | Pure operations over the flat `entries` map |
| `probe` | `probeRepo`, `cheapState`, `headBlobs`, `filterAttributes`, `skipWorktree`, `rootCommits`, `isShallow`, `pathPrefix`, `catBlobs` | The git subprocess calls and the synchronous cheap state read (markers, the reflog's and the index's size and mtime) |
| `controller` | `tick(state, now) -> (state, actions)`, `check() -> state` | The gate (markers, reflog, and index), the quiet window, and the 30 s cap |

The TypeScript package also exports `baselineKey` from its Node entry (it hashes synchronously with `node:crypto`; the browser-safe index does not export it; see [Last-synced baseline](#last-synced-baseline)). It has no Rust
twin, because the hub keeps its raw checkpoint hash and compares line-ending variants. The package also exports the
discard marker's pieces, which every JavaScript receiver uses (see [Discard marker](#discard-marker)): the constant
`DISCARD_CHANGE_MESSAGE`, `discardMarkers(doc, seen)`, which returns the hashes of the new changes that carry the
message and the new `seen` heads, and the aggregator with its injected clock. Rust mirrors only the constant.

The pure modules do no I/O. Everything else (reading the disk, the attachments and their baselines, reconcile, the
buffers, the index and sidecar writes) belongs to the disk peer, which is where every defect found after the epic was.
The cross-peer scenarios below are the test for that layer.

## Fixtures

All fixtures are JSON under `fixtures/`, and every row has a unique string `id`.

**`decision-tables/decide.json`:** `{ "id", "peer": "hub" | "extension", "role": "owner" | "clone", "policy"?: "WriteBack" | "ReadOnly", "jj"?: boolean, "blobChanged", "plainCommits", "diskEqSynced", "diskEqBlob", "stayDetached"?: boolean, "expected": { "row", "action", "event"?, "arriveIfCanonicalElsewhere"? } }`. `stayDetached` defaults to false, and every hub row carries false, because the hub has no detached state; both implementations read the field. `action` is one of `ordinary-sync`, `relabel`, `arrive`, `detach-notice`, `create-flip-seeded`, `detach-ask`, and
`event` is a name from the vocabulary; GS-1 writes the list into `vocabulary.json` as `actions`. It includes rows that match two conditions, to pin the evaluation order; an ordinary commit (`blobChanged`, `plainCommits`, and `diskEqBlob` all true) must give row 3. A row 4 expectation carries `arriveIfCanonicalElsewhere`, true exactly when `diskEqBlob` is true, with rows for `reset --soft` (the disk equals the new blob only when nothing was edited) and `reset --mixed`. It also has a row for each command class of the second spike that reaches row 2 (`git restore` and `git checkout -- file` on an owner, an extension owner, and a clone peer), a row 1 for `checkout <rev> -- file` and `stash pop`, and a row 3 for the commit that closes a squash. The `stayDetached` rows (decision BN) are a detached file with an unchanged blob (row `-`), a detached file with a changed blob (decided as if it had no usable baseline, so `plainCommits` is false in the input), and a clean detached file at a second decision (row `-` again, no repeated row 2).

**`decision-tables/arrival.json`** (GS-24 deleted the old rows, which had `step`, `blob`, and `retiredByOther`, and renamed the new file from `arrival-cases.json`): `{ "id", "peer": "hub" | "extension", "role": "owner" | "clone", "policy"?, "kind": "text" | "binary", "disk", "doc", "attached": "none" | "canonical" | "other", "canonicalUnavailable"?, "liveUnderOtherPath"?, "caseCollision"?, "expected": { "case": "create" | "attach" | "join", "action", "event"? } }`. `doc` is absent when no document is registered. Under colocated jj arrival is unsupported, so there is no `jj` field: the jj rows are `decide.json` rows 5 and 6 with `jj: true`. The disk always equals the blob at arrival, so there is no `blob` field, and the old step 5 rows (a dirty file) are `decide.json` row 6, not arrival rows.

**`decision-tables/startup.json`** (GS-1 writes it as `startup-decide.json` beside the old startup fixture until GS-24 renames it; only the TypeScript package reads it, because the hub has no record): `{ "id", "record": null | "v1" | { "head", "files": { "<path>": { "doc": string | null, "blob": string | null, "gen": number | null, "state": "attached" | "detached" | "removed", "baseline": null | { "key", "headsKnown": boolean } } } }, "head", "blobs", "expected": { "<path>": { "blobChanged": boolean, "baseline": "use" | "none", "stayDetached": boolean } } }`. The fixture is an abstraction of the version 2 record, not its type: real heads and document ids cannot be written in a language-neutral file, so `headsKnown` stands for the impure check that the heads are in the document's history; the pure function cannot make that check, so the I/O layer computes it and passes it in (`record.ts` keeps the record type). `blobChanged` is true when the file has no entry or its entry's `blob` differs from the blob at HEAD. A baseline is a field of the entry that names the document, so there is no check that a baseline belongs to the attached document. `doc` is `null` only in state `detached` (decision BQ). `"v1"` (a version 1 record) reads as no record, like `null`. A corrupt record is the I/O layer's concern and gives `record: null`. The pure function cannot read the disk, so it returns the inputs that do not need it; the peer computes `diskEqSynced` and `diskEqBlob`, resolves a write intent, and marks files suspect after an unclean start.

**`decision-tables/baseline.json`:** `{ "id", "kind": "text" | "binary", "disk", "checkpointHash", "expected": { "diskEqSynced": boolean } }`, with rows for the same text, the same text with CRLF in both directions (an LF checkpoint with a CRLF disk, and a CRLF checkpoint with an LF disk), an edit, and a binary file (`disk` as hex, `checkpointHash` as `sha256:<hex>`), to pin the line-ending variants.

**`decision-tables/baseline-key.json`:** `{ "id", "kind": "text" | "binary", "text"?: string, "hex"?: string, "expected": "sha256:<hex>" }`, the golden values of `baselineKey` for the same text, the same text with CRLF (equal keys), an edit, a text file whose bytes contain a NUL (still hashed as text, because the document kind decides), and a binary file. Only the TypeScript package reads it.

**`decision-tables/registry.json`:** `{ "id", "op", "entries": [...], "args": {...}, "expected": {...} }`, where an entry is `{ "path", "blob", "doc", "gen" }`. The repair rows (`op: "repair"`) take `args: { "path", "attachBlob", "currentBlob", "doc", "generation" }` and expect either the planned registration or nothing; they cover a missing key with `attachBlob` equal to `currentBlob` (repair), the same with `currentBlob` different (no repair), a present key (no repair), and a document whose attachment has no generation, passed as a `null` `attachBlob` (no repair). The relabel rows (`op: "relabel"`, the module's `moveForward`) take `args: { "path", "oldBlob", "newBlob", "doc" }` and expect the entries after the change, with the generation rule of decision AD (the document's own generation when no document is registered at the new blob, `max + 1` otherwise, and `max + 1` for a document with no entry under the old blob); they also expect the attachment's generation to equal the registered one. The re-evaluation rows use `op: "needsReevaluation"` with `args: { "path", "attachedDoc", "blob" }` and expect a boolean: true only for a document registered at `(path, blob)` that lost the canonical tie.

**Scenarios** (`scenarios/*.json`): `{ "id", "title", "peers"?: ["hub", "clone", "owner"], "steps": [ step ] }`. A step is one of:

- `{ "git": [args...] }`: run `git` with those arguments in the named peer's checkout.
- `{ "write": { "path", "content" } }`, `{ "writeBinary": { "path", "hex" } }`, `{ "remove": "path" }`.
- `{ "docEdit": { "path", "content" } }`: a collaborator changes the document remotely.
- `{ "sync": true }`: run the peer's ordinary sync until it is quiet, so that a following `doc` or `disk` expectation sees the settled state. For the hub that is the mtime-skip wait and two full syncs; for the clone peer it is advancing the fake clock and letting the pending work finish. The interpreters never sync implicitly beyond what the controller does on its own, so a scenario says `sync` wherever an expectation needs a quiet peer.
- `{ "peerRegister": { "path", "at", "doc": "current" | "new", "text"?, "gen"? } }`: a foreign peer, one that is neither the hub nor the clone peer under test, registers a key in the sidecar. `at` is a git revision (`"HEAD"`, `"HEAD~1"`), and the key's blob is the blob of `path` at that revision. `current` registers the document the peer under test is attached to; `new` creates a document that holds `text`. `gen` is the generation the key is registered at; omit it to take the next generation, and set it to register the current document without displacing the peer's own. A scenario whose `peers` list names `owner` runs the extension-owner harness.
- `{ "peerRelabel": { "path", "from", "to" } }`: a foreign peer relabels the document attached to `path` from the blob at revision `from` to the blob at revision `to`, which is the sidecar change that a commit by that peer makes. Both interpreters run the two foreign-peer steps, because both need a sidecar to change.
- `{ "bufferOpen": { "path" } }`, `{ "bufferType": { "path", "text" } }`, `{ "bufferSave": { "path" } }`, `{ "bufferRevert": { "path" } }`, `{ "bufferOverwrite": { "path" } }`, `{ "bufferClose": { "path" } }`: open, type into, save, revert to the disk text, save over a disk file that changed since the buffer loaded, and close without saving a buffer (the clone peer only).
- `{ "restart": true }` and `{ "kill": true }`: the clone peer restarts cleanly, or is killed with no flush and no `clean: true` write and then restarted (the clone peer only).
- `{ "fsEvent": { "path", "when": "now" | "while-closed" } }`: deliver or delay a file event. `while-closed` makes the interpreter drive the clock until the gate is closed, and then deliver the event.

Each step can carry `"expect"`: `{ "rows"?: { "<path>": "<row>" | "-" }, "doc"?: { "<path>": "<text>" }, "disk"?: { "<path>": "<text>" }, "pointer"?: { "<path>": "same" | "flipped" } }`. A scenario with `peers` runs through a `--git track` hub and a headless clone peer, and checks document text and disk text, not only the rows. A step names its peer with `"peer": "hub" | "clone"`; `bufferOpen`, `bufferType`, `bufferSave`, `bufferRevert`, `bufferOverwrite`, `bufferClose`, `restart`, `kill`, and `fsEvent` with `while-closed` run on the clone peer only, because the hub has no buffers, no restart that keeps a record, and rescans the disk every 5 s. These **extension-only step kinds** (`restart`, `kill`, and the buffer steps) are what the generated scenarios of GS-18c need to be replayable. The TypeScript interpreter owns a step dispatcher, `registerStep(kind, handler)`, and fails loudly on a kind with no handler; each plan that adds a harness capability registers the step that uses it (GS-4 registers `restart`; GS-13a registers `kill` and the buffer steps). The Rust interpreter skips a scenario that contains an extension-only step, as a whole and with a reason. The Rust interpreter drives the hub's integration-test rig and the TypeScript interpreter drives the clone harness; one real-binary scenario keeps the two together. A scenario that declares `peers` is not a step list for the older simulated runners, which skip it. There are no shell scripts, so Windows runs the scenarios unchanged.

**Scenario for a skipped file** (`scenarios/blob-changed-while-skipped.json`): a file's blob changes while a decision skips it (its working copy is absent, or its read fails), and the file then returns with the new blob's text. The expectation is row 5 or row 6, never row 2, and the old document's text is unchanged.

**`vocabulary.json`:** `{ "events": [string], "swapEvents": [string], "actions": [string] }`, equal to the lists above, plus the discard marker's change message, the string `git:discarded`, under the key `discardChangeMessage`; the enums in `vocabulary.rs`, `vocabulary.ts`, and `fixtures.test.ts` are the other copies, and `discarded` is appended last in each. There is no CBOR fixture: the discard marker is a change message (see [Discard marker](#discard-marker)). One golden document, saved by the hub's sync with the discard message set, is read by a JavaScript test, which finds the message in the change's metadata.

**Golden documents** (`golden/*.bin`, one Automerge document each, plus `golden/index-v4.json`):
`golden/manifest.json` maps each file to its decoded content, `{ "entries": [ { "key", "gen" } ] }` for a sidecar or
`{ "index": { "epochs", "owner", "repo": { "roots", "prefix" } } }` for an index. `index-v4-text-form.bin` and
`index-v4-scalar-form.bin` hold the same values as a Text object and as a scalar string. One sidecar golden keeps a
`retired` map, to test that readers ignore it. `scripts/make-golden.mjs` regenerates the documents in the `docs` map and the manifest. Three files are not its output: `from-hub-run.bin` (written by `registry-crosscheck.e2e.ts`), `ge05-registry-ops.bin` (written by `registry.test.ts`), and `from-rust-registry-ops.bin` (written by `golden.rs`); each of the three builds its documents with the registry operations and is regenerated by its own test with `UPDATE_GOLDEN`. A sidecar manifest entry is `{ "entries": [...] }`, and the decode test tolerates a document with no `retired` map.
