---
title: 'GS-18b: Extension: re-evaluation and repair (V2, the relabel orphan, the repair guard)'
date: 2026-12-01
description: Gives the extension's reevaluate the same rule as the hub's, re-running arrival only for a registered document that lost the tie, repairs a relabeled key from the attachment (gen not null, key gone, blob equal to HEAD's), covers the replaced-sidecar case, and defers both repair and re-evaluation while the gate is closed or a decision is in progress. Absorbs the repair guard tests of the deleted GS-18a.
status: done
depends-on: [gs-13c1, gs-16, gs-17a]
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-18b"
files: ["vscode-sync-experiment/src/core/clone/clone-sync.ts", "vscode-sync-experiment/src/core/clone/clone-modes.test.ts", "vscode-sync-experiment/src/core/clone/clone-harness.ts", "vscode-sync-experiment/src/core/clone/registry-client.ts", "vscode-sync-experiment/src/core/clone/gate.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-13c-1](gs-13c1-clone-notices-reattach.md), [GS-16](gs-16-extension-startup.md),
[GS-17a](gs-17a-owner-column.md) (the owner harness and row 6) · **Branch:** `gs/18b-extension-reevaluation`.
**Split from the earlier GS-18** (decision AH). The earlier GS-18a (the attach blob lifecycle) is deleted
(decision BC): its fields and lifecycle table are in [GS-12a](gs-12a-extension-baseline.md), where every site calls
`attach`, `detach`, `relabeled`, or `markRemoved`, and its repair guard and sidecar-replaced case are in this plan.

**Cut line.** If this plan does not fit one session, cut between **part 1** (the registry changes, the re-evaluation and
repair rule in `reevaluate`, and tests 1, 2, 4, 5, 6, 7, and 9) and **part 2** (the gate deferral of both entry points and
the `onReopen` wiring, the replaced sidecar, the detached entry with `doc: null`, and tests 3, 8, 10, and 11). Part 1 is
one commit on the branch and part 2 a second session on the same branch; do not merge between them, because after part 1
`onSidecarSwitched` still repairs while the gate is closed. Report where it ended in "Notes from the run".

## Goal

The extension's `reevaluate` and `onSidecarSwitched` (`clone-sync.ts` near lines 612 to 656) re-run arrival for any
attached document that is not canonical, and repair at the document's generation (`this.genOf` today; after GS-12a, `a.gen ?? 0`
on the attachment). The twin of [GS-7](gs-07-hub-reevaluation.md):
decisions G, L, and P. After GS-12a the state they need is one record per file, the `Attachment`
(`blob`, `doc`, `gen`, `state`), so repair and re-evaluation **read the attachment** and nothing else. Without the
repair guard a stale or never-registered document would be registered for the wrong key, which is defect V2 for the owner
and lets a later Join overwrite a working tree.

**The repair rule** ([contract, Registry operations](../../designs/git-epoch-registry-contract.md#registry-operations)):
after a sidecar change by another peer, a peer registers `(path, blob, doc)` again, at the attachment's `gen`, when the
attachment's `gen` is not `null`, the key `(path, a.blob, a.doc)` is gone, the file is still attached to that document,
and `a.blob` equals the peer's current HEAD blob for the path (`CloneSync.blobs[rel]`, the participating tree at the
last decision, which GS-12a keeps). A peer that has moved on has a different HEAD blob and stops repairing, so the other
peer's relabel stands.

The contract says repair runs only while the gate is open. Today `reevaluate` defers while a decision is in progress or
the gate is closed (setting `reevalWanted`), but `onSidecarSwitched` loops `repair` first with no such check. With git in
the middle of a checkout, `CloneSync.blobs[rel]` still holds the last decision's blob, so repair would put back the key
that a relabel by another peer removed. Both entry points defer, and the deferred work runs when the gate opens: `CloneGate` calls `onReopen` once per closed
episode, after the gate is open and no decision is running, and `CloneSync` wires `onReopen` to run `reevaluate` when
`reevalWanted` is set.

## Tests first

All in `vscode-sync-experiment/src/core/clone/` (`clone-modes.test.ts` and a new `reevaluate.test.ts`), through the
clone harness (`makeCloneEnv`) and its `OtherPeer`. The owner cases use `makeCloneEnv(hub, files, { owner: true })`
from GS-17a. Each fails today for the reason given.

1. **V2 for the owner.** An extension owner's row 6 document (created and flipped by GS-17a, `gen: null`) is not
   re-seeded after unrelated sidecar changes by another peer: `reevaluate` neither registers it nor runs arrival on it.
   Fails: `reevaluate` repairs with `a.gen ?? 0` (GS-12a's replacement of `genOf`, which keeps the old fallback), so it
   registers the row 6 document at generation 0.
2. **RF4.** Another peer relabels the key a clone peer attached at; the clone peer registers it again and a newcomer
   attaches instead of creating a second document.
3. **The gate.** A sidecar change that arrives while the gate is closed (a `git switch` in progress) makes neither
   repair nor re-evaluation run; after the decision and the gate's reopen, both run once with the new HEAD blob, so the
   key that the other peer's relabel removed is not put back by a peer that has moved on. Fails: `onSidecarSwitched`
   repairs immediately. A second case: the sidecar change arrives while `decide()` is running; the deferred pass does not
   run in the decision's own `finally` (the gate still reports closed there, because `CloneGate` clears its `deciding`
   flag only after `onDecision` returns), and runs once from `onReopen`.
4. **The race.** Two clone peers create at once; the end state matches [the contract's race
   paragraph](../../designs/git-epoch-registry-contract.md#re-evaluation). The tie breaks on a random Automerge
   document id that no scenario step controls (`peerRegister` takes no id, and a later foreign registration gets
   `max + 1`, so it can never win a tie), so the work divides in two. The **scenario** (`peers: ["clone"]`) asserts
   only what holds whichever document wins: one document is canonical at the blob, the clean peer is attached to it
   after a `sync`, and every document and disk text is equal to the blob's text (the foreign document is registered
   with `text` equal to the disk text). The **vitest** covers the winner-dependent cases (the clean loser moves to the
   winner, a dirty loser detaches, a dirty winner keeps its document) by registering foreign documents in a loop until
   the foreign id is the lower one, with `OtherPeer.register(..., gen)`.
5. **Decision P.** The repair stops once the clone peer's HEAD blob for the path is no longer its attachment's blob, and
   a relabel by the clone peer itself does not re-add the key it removed.
6. **`reset-mixed-clone.json`** (decision N, moved here from GS-13): with another document canonical at the parent blob
   and the disk holding the undone commit's text, the clone peer's relabeled document loses the tie, and the old
   `reevaluate` would run arrival on it; assert that the clone peer does not arrive and the disk is not overwritten.
   The scenario needs this plan's re-evaluation rule.
7. **The repair guard** (absorbed from the deleted GS-18a; each asserts the attachment and, after a restart that
   GS-16 restores from the record, the same outcome):
   - A file with `gen === null` (an owner's row 6 document, or a detached file) is never repaired, also after a foreign
     sidecar change that removes unrelated keys.
   - A file whose key a foreign relabel removed, with `a.blob` equal to HEAD's blob and `gen` not null: the key is
     registered again at `a.gen` (not at a lower generation, so it never displaces the established document).
   - The same with `a.blob` different from HEAD's blob (the peer moved on): nothing is registered.
   - After a flip to another document (an `attach` replaced the fields), a relabel of the old document by another peer
     cannot make this peer repair a key for the old document: repair reads `a.doc`, which names the new one.
   - A relabel by this peer (rows 3 and 4 call `relabeled`, which sets `blob` and `gen`): the later repair uses the new
     blob and the registered generation. Test: relabel under an established document at the new blob, restart, repair.
8. **The replaced sidecar** (the case `onSidecarSwitched` exists for: the index's `epochs` key resolves to a sidecar
   other than the one this client holds, because another peer's creation won the race). `OtherPeer.replaceSidecar()`
   (new, below) points the index at an empty sidecar. Assert: the attachments are unchanged, and for each attached file
   with `gen !== null` whose `a.blob` equals HEAD's blob the key `(path, a.blob, a.doc)` is registered again in the
   **new** sidecar at `a.gen`; a `gen === null` file and a detached file register nothing; the registration happens
   once the gate is open (test 3's deferral applies).
9. **The old `reevaluate` rule.** `clone-modes.test.ts` near lines 258 to 264 ("1 superseded") fails here, because this
   plan drops the `retired` branch of `reevaluate` (`clone-sync.ts` near lines 637 to 640). Update that test here, not at
   GS-23a.

10. **The registry gains the key for a detached file with nothing shared** (decision BQ). A clone peer takes row 6 for a
   file that has no registered document at HEAD's blob, so its record holds a `detached` entry with `doc: null` (GS-13a).
   `OtherPeer` then registers a document for `(path, blob)` (`OtherPeer.register`). Assert: once the gate is open the clone
   peer shows the ordinary detach notice with the "Adopt shared version" action once, the entry still has `doc: null` and
   is still `detached` (nothing is attached until the user adopts), a second sidecar change in the same session shows no second
   notice (an in-memory `adoptOffered` set guards it, see the checklist), and the adopt action calls `attach(rel, canonical, { blob, gen, write })` as for any detached file (the
   attachment then has the document, `state: 'attached'`). A `doc: null` entry whose key is still absent shows nothing.
   Fails today: re-evaluation reads attached files only, so a detached entry never notices the registry.

11. **`onReopen` runs the deferred re-evaluation.** Close the gate (a `git switch` in progress, held with a marker file),
   let `OtherPeer` change the sidecar so that the clone peer's document loses the tie, and assert that `reevaluate` ran
   zero times while the gate was closed and `reevalWanted` was set; then finish the switch and assert it ran exactly
   once, after the gate reopened, with no decision in between (a `git status` that never changes HEAD closes and reopens
   the gate). Fails today: `onReopen` is `() => this.h.reconcileOpenBuffers()`, so a deferred re-evaluation waits for the
   next sidecar change or the next decision.

## Checklist

- [x] `OtherPeer.replaceSidecar(): Promise<string>` in `clone-harness.ts`: `const h = this.repo.import<Sidecar>(A.save(createSidecar()))`
  (`createSidecar` from `@quarto/quarto-git-epochs`, so the test does not spell the sidecar's maps), set the index's
  `epochs` key to `h.documentId` with `this.index.change`, `await this.flush()`, rebuild `this.registry` on the new
  sidecar, and return the document id.
- [x] `RegistryClient.repairAttached(a: { path: string; doc: string; gen: number; attachBlob: string; headBlob: string }): void`
  (`registry-client.ts`): `const plan = repairAttached(this.view(), { path: a.path, attachBlob: a.attachBlob, currentBlob: a.headBlob, doc: a.doc, generation: a.gen }); if (plan) this.register(plan);`
  where `repairAttached` is GS-3b's pure function (`registry.ts`, object form `repairAttached(view, { path, attachBlob, currentBlob, doc, generation })`; it returns the planned `Entry` or `null` and plans
  nothing unless the key is gone and `attachBlob` equals `currentBlob`). It replaces `RegistryClient.repair(attached,
  headBlob)` (near line 166), which has no caller afterward and is deleted here; the old pure `repair` in `registry.ts`
  stays until GS-23b (there is no rename step: `repairAttached` is the final name).
- [x] `RegistryClient.onSidecarChange` (near lines 28 and 110) fires for local and remote changes, so "the peer's own
  sidecar writes never trigger re-evaluation" needs a mechanism. Test first: `register`, `moveForward`, and
  `repairAttached` fire no change listener of this client, and a change by `OtherPeer` fires one. Implement with a
  `private localWrites = 0` counter incremented around each `this.h.update(...)`, with the listener returning while it
  is above zero. If the test shows that automerge-repo delivers the event after `update` returns, replace the counter
  by tagging: after each write record `this.ownHeads = JSON.stringify(this.h.heads())`, and have the listener skip an
  event whose current heads equal `ownHeads`.
- [x] `reevaluate()` (`clone-sync.ts` near line 624): for each attached file with `a.state === 'attached'` (read from
  the attachment store, `this.attachments`), call `needsReevaluation(view, { path: rel, attachedDoc: a.doc, blob: a.blob })` (GS-3b: registered
  and lost the tie); when true, run arrival for the file as today (`arriveFile`). Otherwise call
  `this.o.registry.repairAttached(...)` when `a.gen !== null` and `this.blobs[rel] === a.blob`, passing `a.gen` as
  `gen`. Remove the `view.retired` branch and the `superseded.add` (GS-23a deletes the set), and every `a.gen ?? 0` read that
  GS-12a left in `reevaluate` and `onSidecarSwitched` (the `gen !== null` guard replaces the fallback).
- [x] **A detached entry with `doc: null` watches the registry** (decision BQ). `reevaluate()` also visits each attachment
  with `a.state === 'detached'` and `a.doc === null`: when the registry now holds the key `(path, a.blob)` (some document
  is registered at that blob; use the view's canonical lookup, which GS-3b exposes), it shows the ordinary detach notice
  once per session with the "Adopt shared version" action of GS-13c-1 (the entry's `noticed` flag is already true from
  GS-13a's row 6 notice, so a private in-memory `adoptOffered` set of paths guards this second notice; after a restart the
  startup re-evaluation offers it once more while the key exists and the entry is still `doc: null`, which is the point:
  the user has not adopted), and it changes nothing else: the entry keeps `doc: null` until the user adopts, which goes through
  `attach(rel, canonical, { blob, gen, write })` like any other detached file. The same pass runs when the gate is open
  (test 3's deferral applies).
- [x] `onSidecarSwitched` (near line 612) no longer loops `repair` itself: it calls `reevaluate()`, which repairs
  and re-evaluates together. Both entry points defer while `deciding` is true or the gate is closed: they set
  `reevalWanted` and return, and the decision's `finally` and the gate's reopen run the deferred work once.
  The decision's `finally` near line 401 also calls `reevaluate` when `reevalWanted` is set, but it runs inside
  `CloneGate.runTick` while the gate still reports closed, so `reevaluate` re-defers there; the gate's reopen is the
  call that works.
- [x] **Wire `CloneGate`'s `onReopen` to `reevaluate`** (`clone-sync.ts` near line 254, where `start()` builds the gate:
  `onReopen: () => this.h.reconcileOpenBuffers()` today). Make it `onReopen: () => { this.h.reconcileOpenBuffers(); if
  (this.reevalWanted) void this.reevaluate(); }`. `CloneGate.observeReopen` (`gate.ts` near line 68) calls it once per
  closed episode with the gate open and no decision running, so `reevaluate`'s guard (`this.deciding || this.isClosed()`,
  near line 626) passes. Tests 3 and 11 pin it.
- [x] The persisted-entry check of the deleted GS-18a is gone: an attachment's `doc`, `blob`, and `gen` are fields of one
  record, so a baseline or registration for a document the file is not attached to cannot occur. Note it in "Notes
  from the run" and keep the restart variants of test 7 as the proof.
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck.

## Out of scope

The hub side (GS-7), the attachment fields and their lifecycle sites (GS-12a), and the pure `repairAttached` and
`needsReevaluation` (GS-3b).

## Notes from the run

Ran as one session (part 1 and part 2, two commits).

- **Done:** `RegistryClient.repairAttached` (the old `repair` deleted) and the `localWrites` counter (the test showed
  automerge-repo emits `change` synchronously inside `update`, so the counter suffices; no heads tagging); `reevaluate`
  reads the attachment, runs arrival only on `needsReevaluation`, repairs only for `gen !== null` and `a.blob === HEAD`;
  `onSidecarSwitched` just calls `reevaluate`; the `retired` branch and every `a.gen ?? 0` are gone; `onReopen` runs a
  deferred `reevaluate`; a detached `doc: null` entry offers the adopt notice once per session (`adoptOffered`);
  `OtherPeer.replaceSidecar()`.
- **The persisted-entry check of the deleted GS-18a** is gone by construction: `doc`, `blob`, `gen` live in one
  attachment record. The restart variant of test 7 (`the repair survives a restart`) is the proof.
- **Decided:** test 7's "flip to another document" and "dirty loser detaches" bullets have no dedicated test: repair
  reads `a.doc` from the one record, and the dirty-loser path is arrival's, covered by GS-13c. Test 5's "moved on" arm is
  covered by the commit test (new HEAD blob; the old key is never re-added). Test 11 cannot isolate `onReopen` from a
  decision: removing `index.lock` also triggers a decision in this harness, so it asserts that nothing runs while closed
  and a pass runs after the reopen.
- **`reset-mixed-clone.json`** (1 scenario added) passes on the old rule too, because the old rule's trigger (own
  sidecar writes) is not reachable in this harness ordering; it is kept as a regression guard.
- **Updated tests:** the superseded test (test 9) and the "relabels its own doc at max+1" test in `clone-modes.test.ts`:
  the relabeled doc now loses the tie and the clean file joins the canonical doc through re-evaluation, as its title said
  GS-18b would do.
- **Pre-existing red:** two tests in `keystrokes-during-pause.test.ts` (GS-15) fail identically on the integration tip
  without this plan's changes (checked by reverting `clone-sync.ts` and `registry-client.ts`).
- Snapshots: none.

## Clears

[GS-18c](gs-18c-generated-scenarios.md) waits for this plan with GS-3c. GS-23a waits for this plan together with GS-9,
GS-12d, GS-12e, GS-13c-2c, GS-14, GS-15, GS-16, GS-17a, GS-17b, GS-18c, and GS-22.
