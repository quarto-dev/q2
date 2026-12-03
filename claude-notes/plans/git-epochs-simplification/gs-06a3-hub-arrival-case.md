---
title: 'GS-6a-3: Hub: row 5 arrives through arrival_case, behind a disk guard'
date: 2026-12-01
description: Moves the hub's row 5 arrival from the old arrive function and its steps onto GS-2's arrival_case (with a fixture-row-to-rig translator for the hub's rows of arrival-cases.json), so the decision path has one arrival function, and makes arrival re-read the disk before it writes or registers anything; the re-evaluation path keeps the old arrive until GS-7 migrates it.
status: done
depends-on: [gs-6a2]
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-6a3"
files: ["crates/quarto-hub/src/git_epochs.rs"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-6a-2](gs-06a2-hub-backstop-and-merge.md) · **Branch:** `gs/6a3-hub-arrival-case`. **Split from GS-6a-1** (decision
AM): GS-6a-1 wired the decision, three scenarios, and V1b; swapping the arrival function is a separate change with its
own risk.

## Goal

`arrive_one` (`crates/quarto-hub/src/git_epochs.rs`, near line 850) still calls the old `arrive` and `ArrivalStep` for
row 5. Move the decision path to `arrival_case` (GS-2, which reads `arrival-cases.json`, decision X), so the hub's
Create, Attach, and Join follow [the contract's registry operations](../../designs/git-epoch-registry-contract.md#registry-operations),
and add the contract's **disk guard** (decision AQ): arrival re-reads the disk right before it creates, writes, or
registers, so an edit made after the decision measured the disk is never overwritten. Every arrival ends by setting
the file's attachment (GS-6a-1's `attach`).

`arrive_one` is shared by two callers: the decision path, and the re-evaluation path (`reevaluate` builds a `force`
list, near lines 543 to 560, and `switch(force)` runs it, near lines 573 to 581 and 701 to 703, through the old
verdict). Only the decision path is migrated here. `arrival_case` assumes the disk equals the blob, which is true for
a row 5 file and not for a document that lost a tie while its owner's file is dirty, so routing the re-evaluation path
through it now could Join and write the canonical text over uncommitted work. GS-7 migrates that path with its own
dirty-file branch.

## Tests first

- **The hub's rows of `arrival-cases.json`** (rows whose `peer` is `hub`; the others belong to GS-13a). The translator
  `arrival_rig_for(row: &serde_json::Value) -> Option<(Rig, String)>` (a test helper in `git_epochs.rs`) builds, from a
  row, a repository and a hub that decide to arrive, and returns the rig and the file's path, or `None` for a row the
  hub cannot reach (listed with its reason in the test's skip list). The mapping:

  | Row field | Rig setup |
  |---|---|
  | `kind` `text` or `binary` | `a.qmd` or `a.png` |
  | `policy` `ReadOnly` or `WriteBack` | `Rig::new(policy, ..)` |
  | `disk` | The text the file holds at the new blob (second commit) and on the disk after the switch |
  | `doc` absent | No sidecar key at `(path, newBlob)` |
  | `doc` present | A foreign document created with that content by a new helper `foreign_doc(repo: &Repo, kind: Kind, content: &[u8]) -> DocHandle` and registered with `regdoc::apply_in` at `(path, newBlob, docId)`, as the V2 repro registers one. `foreign_doc` builds a text document (the `text` object, as `unreachable_doc_id` does) or, for `binary`, a document from `quarto_hub::resource::create_binary_document(content, mime)`; `unreachable_doc_id` (near line 239) is text only, so a binary `canonicalUnavailable` row also needs its twin `unreachable_binary_doc_id(bytes: &[u8])`, built the same way in a second `Repo` |
  | `attached` `none`, `canonical`, `other` | The file's index entry: unlisted (use a path git adds at the switch), the canonical document, or a third document |
  | `canonicalUnavailable` | Register a document that lives in another repo (`unreachable_doc_id`, near line 239) and set `GitTestHooks.attach_timeout_ms` low |
  | `liveUnderOtherPath` | List the canonical document under a second path in the index |
  | `caseCollision` | Register a second key whose path lowercases to this one (`A.qmd` beside `a.qmd`) |

  The test drives a `git switch` to the second commit through `Rig::settle` and asserts the case (from the decision
  record's event and the attachment), the action, and the event. The `match` in `arrive_one` implements this mapping
  from the fixture's `expected.action` (the names are `ArrivalAction`'s, which `arrival_case` reuses; read GS-1's file
  for the exact rows):

  | `expected.case` | When | `ArrivalAction` | What `arrive_one` does |
  |---|---|---|---|
  | `create` | no canonical document at the new blob | `CreateFromDisk` | create from the disk, checkpoint, register at `next_generation`, flip |
  | `create` | the canonical document is unavailable | `WaitFiveSecondsThenCreate` | as above after the wait |
  | `create` | `ReadOnly`, `event` is none | `CreateFromDisk` with no event | create and flip, **leave unregistered** (`generation: None`) |
  | `attach` | the disk equals the canonical document | `AttachSilently` | checkpoint, flip to it, the entry's generation |
  | `join` | the disk equals the blob and differs from the document, `WriteBack` | `JoinAndWarn` | write the document's text to disk, checkpoint, flip |
  | `attach` or `join` | the canonical document is live under another path | `ForkThenAttach` | fork it, register the fork at `next_generation` |
  | any | `caseCollision` | `OrdinarySync` | no event, no flip, the attachment keeps its old blob |

  A fixture row whose `expected.action` this table lacks fails the test loudly. Today the old function returns step-based results,
  so the new rows fail. Add a row 5 scenario with a canonical document under another path or a case collision if the
  fixture has one.
- **The disk guard (decision AQ).** A new `GitTestHooks.before_arrival_write: Mutex<Option<Box<dyn FnMut(&str) +
  Send>>>` (a sibling of `after_read`, `fail_attach`, and `fail_read`, `git_epochs.rs` near line 90) runs with the
  relative path after the decision measured the disk and before arrival creates, writes, or registers; the test
  writes new text into the file from the hook. Assert, for a Create case, an Attach case, and a Join case, that the new
  text is **not** overwritten, that the file takes the row 6 action instead (a document created from the disk, flipped,
  left unregistered, event `seeded`), and that the checkpoint pairs the new heads with the new text. Fails: arrival
  overwrites the new text.

## Checklist

- [x] Tests first, as above; see them fail.
- [x] `arrive_one` takes a flag for the re-evaluation path (the same flag that makes `switch` use the old verdict
  today). With the flag unset (the decision path), row 5 calls `arrival_case(&ArrivalCaseInput { peer: Peer::Hub,
  role: Role::Owner, policy, kind, disk, doc, attached, canonical_unavailable, live_under_other_path, case_collision
  })` and `match`es its `ArrivalAction` as today; with it set, the old `arrive` keeps running until
  [GS-7](gs-07-hub-reevaluation.md) migrates the path. Say so in a comment at the flag. The old `arrive`,
  `ArrivalStep`, and the three actions stay compiled until GS-22 deletes them.
- [x] `Done` (near line 1113): `step: &'static str` becomes `Option<&'static str>` (`Some` only on the
  re-evaluation path, until GS-7) and `Done` gains `case: Option<ArrivalCaseKind>`. The `records` key in `switch` becomes
  `(event, row, case)`, so [GS-8](gs-08-status-route.md) reads the `arrival` field of the route from it.
- [x] The disk guard in `arrive_one`, for the decision path: immediately before arrival creates a document from the
  disk, writes the canonical text to it, or registers anything, call the `before_arrival_write` hook, re-read the
  disk (the same `read_disk` the decision used) and require `disk_is_blob`; the wait for an unavailable canonical
  document (the 5 s window, `find_doc` before the `ss_mutex` guard) is the case that makes the gap long. On a
  mismatch, take the row 6 action for that file: build an **updated `Cand`** from the re-read (`disk` and `disk_hash` from the re-read; the other
  fields are unchanged) and pass it to
  `seed_from_disk` (GS-6a-1, which takes `&Cand`), so the document is created from the text just read and the
  checkpoint pairs its heads with the new disk hash. Record `seeded`. The re-read happens under the `ss_mutex` guard,
  so the checkpoint written afterward matches what was read.
- [x] Every arrival case ends in `attach(path, doc, blob, generation)` through `Done` (GS-6a-1): Create registered
  `Some(g)`, Create under `ReadOnly` or jj `None`, Attach and Join the canonical entry's generation, the fork
  branches the generation they registered.
- [x] The retire and `ReBaseline` branches of `arrive_one` are unreachable after GS-6a-1; leave them until GS-22.
- [x] Gate: `cargo clippy -p quarto-hub --all-targets -- -D warnings` and `cargo nextest run -p quarto-hub`, plus the
  Windows cross-check from `.claude/rules/cross-platform.md`.

## Out of scope

The relabel rules (GS-6b-1), line endings and the absent-disk rule (GS-6b-2), re-evaluation and the `force` path
(GS-7, which migrates it off the old `arrive`), deleting the old code (GS-22).

## Notes from the run

- **Tests first.** Added `the_hubs_rows_of_arrival_cases_json_arrive_through_arrival_case` (translator
  `arrival_rig_for`, helpers `foreign_doc`, `unreachable_binary_doc_id`, `register`), fork and case-collision scenarios,
  and `an_edit_between_the_decision_and_the_arrival_write_is_never_overwritten` (Create, Attach, Join). Before the change
  the guard test failed (the hook never ran, the new text was overwritten) and the fixture test failed on
  `hub-readonly-differs-create-unregistered` (old code recorded `seeded`; the row expects no event).
- **Decided (left open by the plan):**
  - `arrive_one` takes `reeval: bool` (the `switch` variable). The decision path calls `arrival_case`; the re-evaluation
    path keeps `arrive`.
  - `Done.step` is `Option<&'static str>` and `Done.case` is `Option<ArrivalCaseKind>`. The record key is
    `(event, step, case)`; the step is `done.step` when the arrival named one (the re-evaluation path, the disk guard's
    row 6) and the decision's row otherwise. `DecisionRecord` gains no `case` field: GS-8 adds it to the route.
  - The guard runs for every action except `OrdinarySync` (Attach also checkpoints the disk hash, so it needs it). A
    re-read failure returns `Err`, which falls back to ordinary sync for that file.
  - The fixture test covers `attached: none` rows (all the hub has); the translator also builds `canonical`, `other`,
    `liveUnderOtherPath`, `caseCollision`, and `canonicalUnavailable` setups, and explicit tests cover the fork and collision.
- **Behavior change:** under `ReadOnly`, Create now flips but stays unregistered, per the table and fixture. The old test
  `a_checkout_with_a_new_blob_creates_a_doc_and_flips_after_the_checkpoint` asserted a registry entry for both policies;
  it now asserts none for `ReadOnly`.
- **End to end:** not run through a user-facing binary: the change is internal to the hub's arrival, exercised by
  integration tests that drive a real in-process hub with real `git switch`. `cargo nextest run -p quarto-hub`: 574 passed.
- **Windows cross-check:** `cargo clippy --target x86_64-pc-windows-msvc` fails building `aws-lc-sys` (C build script) on
  this macOS host; a Windows user can run the native check. The change adds no platform-specific code.



## Clears

[GS-6a-4](gs-06a4-hub-no-usable-baseline.md) can start.
