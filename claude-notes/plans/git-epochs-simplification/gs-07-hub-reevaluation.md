---
title: 'GS-7: Hub: re-evaluation and repair read the attachment (V2, the relabel orphan, the race), and the migration of the re-evaluation path off the old arrive'
date: 2026-12-01
description: Rewrites the hub's reevaluate over the attachment map so it re-runs arrival only for a registered document that lost the canonical tie and only for a clean file, repairs a relabeled attach blob at the attachment's generation, never loses a foreign sidecar change that lands during its own decision (sidecar_apply returns its change hash, own changes are excluded from the seen test), pins the end state of a dirty-owner creation race, and leaves no caller of the old arrive function.
status: done
depends-on: [gs-6b2]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-7"
files: ["crates/quarto-hub/src/git_epochs.rs", "crates/quarto-hub/tests/integration/git_epochs.rs"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-6b-2](gs-06b2-hub-line-endings-absent-disk.md) ·
**Branch:** `gs/7-hub-reevaluation`.

## Goal

`reevaluate` (`crates/quarto-hub/src/git_epochs.rs`, near line 532) re-runs arrival for every attached doc that is not
canonical, so a doc the owner seeded at row 6 is re-seeded after every foreign sidecar change (V2). It also does not
repair a doc whose old-blob key another peer deleted by a relabel (RF4). The attach record those rules need already
exists: since [GS-6a-1](gs-06a1-hub-decision-wiring.md) the hub keeps one `HubAttachment { doc, blob, generation }` per
file, set when a row is applied (`attach`, `relabeled`, `forget`), and since [GS-6b-1](gs-06b1-hub-relabel-rows.md) a
relabel updates its generation. This plan makes `reevaluate` read it. Re-evaluation reaches arrival through
`switch(force)`, which still calls the old `arrive` ([GS-6a-3](gs-06a3-hub-arrival-case.md) left it there on purpose),
so this plan also migrates that path: after it, no caller of the old `arrive` remains and
[GS-22](gs-22-rust-cleanup.md) can delete it. Decisions G, L, and P apply.

## Tests first

All in `crates/quarto-hub/tests/integration/git_epochs.rs`.

- **V2.** Port **only the V2 test** from `git-epochs-simplification-repros/hub-v1-v2.patch` (deleted at the closeout; in git history) by hand (the patch also holds
  the V1 test, which does not reproduce; leave it out; the patch appends at the end of the file and will not apply
  after earlier plans appended their tests, so do not run `git apply`). The repeat flips today because `reevaluate`
  re-seeds a row 6 document. Rename it.
- **RF4.** Peer X's relabel deletes `(a.qmd, B0, D)` while the hub is attached to D at B0; assert the hub registers
  `(a.qmd, B0, D)` again and a newcomer at B0 attaches to D instead of creating D′. A second case for a document the hub
  **registered at startup** (the commonest case: startup attaches without planning any operation when the key already
  exists). Fails today: nothing repairs from the attachment's blob.
- **Decision P.** The repair stops once the hub has moved on. After the hub's HEAD blob for the path is no longer B0
  (the hub pulled the amend), another peer's relabel away from B0 is **not** undone. A hub that relabels its own
  document at a commit does not re-add the key it just removed. Pin the lifecycle table of
  [the contract](../../designs/git-epoch-registry-contract.md#registry-operations) for the hub's attachment: arrival
  (Create, Attach, Join) sets the blob arrived at and the generation registered or joined; a relabel moves both (a row 6
  document gets its first generation); a row 6 document and a `ReadOnly` created document have `generation: None`;
  a file git removed has no attachment.
- **The race, end state that does not depend on the winner.** Two creators for one version, the hub's file dirty after
  it registered. The tie between the two documents breaks on a random document id, so a scenario cannot make the
  foreign document win. Write the scenario (`peerRegister` with `"doc": "new"`, decision R) for what holds
  **whichever document wins**: the hub's document text and its disk text are unchanged and the hub records no flip. It
  may pass today; it pins the behavior.
- **The race, the part that depends on the winner** (a Rust test, not a scenario): create foreign documents with
  `peerRegister` until one sorts below the hub's document id (compare the string forms bytewise, as the registry does)
  and register that one. Assert that the hub's dirty document is no longer canonical, **the owner keeps its document
  and its disk text** (no Join, no flip, no new document), and that a second and third foreign sidecar change re-run
  nothing (V2). This is also the test that a dirty owner document that loses a tie keeps its text. A second case: a
  **clean** file that loses a tie attaches to the winner through `arrival_case` (the pointer flips to the winner; with
  equal text the disk is unchanged; the decision ring holds a record for it with `step` `"-"`; the `attach` case travels in `Done.case` and reaches the route
  as `arrival` once GS-8 adds that field). Then the owner commits (row 3 relabels) and everything converges.
- **A foreign change during a decision** (review 2026-12-02, F-71). `switch` and `startup` call
  `remember_sidecar_heads` after their own sidecar write (near lines 809 and 411), and that stores **all** current heads,
  including a foreign change that arrived between the view the decision used (near line 607) and the write, so the
  change is never re-evaluated. Interleave a `peerRegister` during a decision through `GitTestHooks.before_arrival_write`
  (GS-6a-3; it runs inside a decision's arrival, so make the decision a row 5 arrival; `after_read` runs only in
  gated syncs and not in a decision) and assert that `reevaluate` runs for it afterwards: the foreign peer registers a
  lower-generation document at `b.qmd`'s blob and the hub's clean `b.qmd` attaches to it. Fails today.
- **Repair waits for the gate.** A sidecar change that lands while a decision is in progress is not repaired or
  re-evaluated until the gate opens (`tick` already calls `reevaluate` only when `!gate_closed()`, near line 480, and
  `repair` runs inside `reevaluate`; keep it that way and pin it).

## Checklist

**Cut line.** Cut between **part 1** (the own-write exclusion with `sidecar_seen` and `own_changes`, `reevaluate` over the
attachments and `head_blobs`, repair at the attachment's generation, and the V2, RF4, decision P, foreign-change, and
repair-waits-for-the-gate tests) and **part 2** (the migration of the forced path off the old `arrive`, the two race
tests, and the deletion of `Done.step`). Part 1 leaves `switch(force)` on the old `arrive`, which GS-6a-3 kept, so the
branch is green at the cut; do not merge between the parts. Report where it ended in "Notes from the run".

- [x] Tests first, as above; see the failing ones fail.
- [x] Own sidecar writes are excluded precisely (the F-71 fix). `sidecar_apply` (near line 218) returns the hash of the
  change it made: `fn sidecar_apply(h: &DocHandle, ops: &[RegistryOp]) -> Result<Option<ChangeHash>>` (`None` for no ops;
  the transaction's `Success.hash`). `GitEpochs` replaces `sidecar_heads: Mutex<Vec<ChangeHash>>` (near line 137) with
  `sidecar_seen: Mutex<Vec<ChangeHash>>` (the heads of the view `reevaluate` last processed; at startup, the heads
  read together with the view at near line 381) and `own_changes: Mutex<HashSet<ChangeHash>>`. `fn note_own_sidecar_write(&self, hash:
  Option<ChangeHash>)` inserts the hash and is called after the own write in `startup` and `switch`
  (`remember_sidecar_heads`, near lines 334, 411, and 809, goes). `reevaluate` runs only when
  `sidecar.with_document(|d| d.get_changes(&seen).iter().any(|c| !own.contains(&c.hash())))` holds. **The order that
  avoids the race** is: `reevaluate` reads the sidecar's heads and its view together in one `with_document` call, does its
  work, and then sets `sidecar_seen` to **those heads** (never to the heads at the end of its work); `startup` sets
  `sidecar_seen` once, to the heads it read with its view; `switch` never assigns `sidecar_seen` and only calls
  `note_own_sidecar_write`. A foreign change that lands between the view and the write of a decision is therefore still
  returned by `get_changes(&seen)` as a non-own change, and `reevaluate` runs for it. After `reevaluate` advances
  `sidecar_seen`, it drops from `own_changes` every hash that `get_changes(&seen)` no longer returns. (A change the peer
  wrote depends on every foreign change already in the document, so heads alone cannot tell them apart.)
- [x] `reevaluate` reads the attachments. It takes `view = sidecar_view(&sidecar)` (in the same
  `with_document` call as the heads, above), the HEAD blobs from the `head_blobs` cache that
  [GS-6a-2](gs-06a2-hub-backstop-and-merge.md) added (`d.tracked` of the last decision, which is the contract's "the
  peer's current HEAD blob" because the gate is open; no new `ls_tree` and no `spawn_blocking`), and
  `self.attachments()`; then for each `(path, a)`:
  - skip when `a.generation` is `None` (a row 6 document or an unregistered one is left alone; that is V2's fix);
  - skip when the HEAD blob for the path is not `a.blob` (the last decision skipped or failed the file; the next
    decision handles it);
  - when `registry::needs_reevaluation(&view, &path, &a.doc, &a.blob)` (GS-2) holds and the file is clean
    (`disk_is_blob(read_disk(path), &a.blob)`), add it to `force`; a dirty file keeps its document untouched until the
    next decision, as the contract says for an owner (there is no clone-peer case on the hub);
  - otherwise `repair_ops.extend(registry::plan_repair_attached(&view, &path, &a.blob, head_blob, &a.doc, generation))`
    with `generation` the attachment's own, so a repair never registers at a lower generation than the established
    one (GS-6b-1 keeps it current after a relabel).
  The peer's own sidecar writes never trigger it (the item above).
- [x] Migrate the re-evaluation path off the old `arrive` (review 2026-12-02, F-58). `reevaluate` builds a `force` list
  and runs `switch(force)`, which feeds every candidate to `arrive_one`. Change it so the re-evaluation path calls
  `arrival_case` through `arrive_one` for the clean files it selects, with GS-6a-3's disk guard applied here too, and
  sets the attachment through `attach` like any arrival. Delete the old-path branch of `arrive_one`'s flag and
  `Done.step`. After this item nothing reaches `arrive`, `ArrivalStep`, or `Verdict` from the hub.
  **How the forced path of `switch` works after the migration** (it makes no `decide` call): its candidate list is
  exactly `force`, each path read, blob-read, and handed to `arrive_one` (decision-path branch, with the disk guard); it
  has no verdict, computes no removals, drops no attachments, and neither clears nor pushes the row log
  (`GitTestHooks.rows` is for decisions); it applies `puts`, `stale`, `reg_ops`, and the index and registry writes as
  today. Its records are keyed `(event, "-", case)`: a **forced re-evaluation record has `row: "-"` (the `step` field
  until [GS-8](gs-08-status-route.md) renames it, holding `Some("-")`) and the arrival `case` that `arrival_case`
  returned** (`create`, `attach`, or `join`: the `arrival` field of GS-8's route). GS-8 states the same record.
- [x] The hub has no "sidecar replaced" site: `ensure_sidecar` caches the first sidecar handle and never adopts a
  replacement (`git_epochs.rs` near lines 423 to 452), so the contract's fourth attach-blob clearing event does not
  exist here; say so in a comment at `HubAttachment`.
- [x] Gate: `cargo clippy -p quarto-hub --all-targets -- -D warnings` and `cargo nextest run -p quarto-hub`.

## Out of scope

The extension's re-evaluation (GS-18b). Deleting `arrive`, `plan_retire`, and the retired checks (GS-22).

## Notes from the run

Both parts ran in one session (no merge between them). Gate: `cargo clippy -p quarto-hub -p quarto-git-epochs
--all-targets -- -D warnings` and `cargo nextest run -p quarto-hub -p quarto-git-epochs` (712 passed, 0 failed);
`cargo xtask lint` clean. The Windows cross-check could not run (`aws-lc-sys` does not cross-compile from macOS); the
host clippy is clean and the change uses no platform API. The new tests were written first: 7 of them failed before the
change (V2, RF4, the lifecycle table, the race tests, F-71, repair waits for the gate); the "repair stops" test pins
behavior that already held.

- **End to end.** Not run through the `hub` binary: re-evaluation has no CLI-visible output of its own (GS-8's status
  route is the surface). The integration tests drive a real `HubContext` over a real temporary git repository and
  real Automerge documents; I read their assertions, not a rendered output.
- **Decided: the race scenario is a Rust test, not a shared JSON scenario.** The scenario files are shared with the
  TypeScript runners (GS-4, GS-12), which this lane does not own, and nothing in this plan's file list covers them.
  `a_dirty_owner_keeps_its_document_and_text_whichever_document_wins` pins the winner-independent end state.
- **Decided: `needs_reevaluation` (Rust) now returns false for a retired attached document**, as the TypeScript
  function already did (GS-3b). Without it the old test `a_peer_registering_a_better_canonical_doc_re_attaches_and_a_retired_doc_stays`
  went red, because the hub's old `retired` check had been the only guard. GS-22 deletes the `retired` map and this
  check with it. A unit test pins it in `registry_attach.rs`.
- **Decided: a fork is not re-arrived.** `reevaluate` skips a document that lost the tie to a document the index lists
  under another path. Arrival registers a fork at `max + 1`, so a fork always loses to its source; re-running arrival
  would fork again on every foreign change. (Before this plan the own-write exclusion swallowed foreign changes, so the
  loop never showed; the exclusion is now precise, and two fork tests went red until the skip.)
- **Decided: `Done.step` stays**, narrowed to the one thing that still needs it: the disk guard's fall back to row 6
  labels its `seeded` record `6`. The re-evaluation record is `(event, "-", case)`. GS-8 renames the field.
- **Changed test: `the_attachment_takes_the_generation_the_relabel_registered`** now settles once after the foreign
  registration, before the commit. It used to pass because `remember_sidecar_heads` swallowed that foreign change; the
  hub now (correctly) re-evaluates it, and the hub's document, which lost the tie, would attach to the established one.
  The test still pins what it says: the relabel registers `max + 1` and the attachment takes it.
- **`arrive_one` lost its `reeval` flag.** After this plan nothing in `quarto-hub` reaches `arrive`, `ArrivalStep`, or
  `Verdict`; GS-22 can delete them. The `RetireCreateFlip` and `ReBaseline` arms of `arrive_one` are gone (they
  join `StayLive` and `DetachAndAsk` in the unreachable arm).
- **Snapshots:** none.

## Clears

GS-22 waits for this plan together with GS-6b-2, GS-8, and GS-10, and may delete the old `arrive` because this plan
leaves no caller of it.
