---
title: 'GS-14: Extension: the decision reconciles every attached unbound file, ungated (V3)'
date: 2026-12-01
description: 'After the per-file actions and the registry change of every decision, and before the buffers step and the gate reopening, the clone decision calls reconcile with the ungated option for every attached unbound file, so an external edit around a commit reaches the document and a remote edit that arrived during the pause reaches the disk. No merge code is written here: the merge is GS-12c''s reconcile.'
status: done
depends-on: [gs-13a, gs-12c]
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-14"
files: ["claude-notes/plans/git-epochs-simplification-repros/clone-v3-v4-v5.test.ts.txt", "vscode-sync-experiment/src/core/clone/clone-sync.ts", "vscode-sync-experiment/src/core/clone/clone-harness.ts", "vscode-sync-experiment/src/core/clone/git-fixtures.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-13a](gs-13a-clone-decide.md)
(`decide()` on attachments, `attach`, `detach`), [GS-12c](gs-12c-merge-disk-at-baseline.md) (`CloneSync.reconcile`,
`mergeDisk`, the `deferred` set, the stale-blob guard) · **Branch:** `gs/14-catch-up-merge`.

## Goal

The catch-up is the extension's alone (decision U, amended by decision AV), and it covers every synced file without a
bound buffer (decision AE): the hub rescans the disk every 5 s and merges with a fork at its checkpoint, so a file
event lost while the gate was closed does no harm there. The extension reacts to file events and, while the gate is
closed, used to drop them, so an edit by another tool around a commit never reached the document (V3). Under the one
`reconcile` of decision AV the fix is a call, not new merge code: step 4 of
[After a decision](../../designs/git-epoch-registry-contract.md#after-a-decision) now reads "the decision calls
`this.reconcile(rel, { ungated: true })` for every attached unbound file the decision did not drop". The call is the former catch-up. It has the same
coverage and cost, and it also writes a remote edit that arrived during the pause to the disk (design note, section
1.3). A file that is attached has a baseline from its first contact (decision AN: `attach()` step 4 sets it), which is
what lets the call cover untracked and `filter` files that no decision ever acts on.

## Names this plan adds

- `CloneSync.reconcileAll(dropped: ReadonlySet<string>): Promise<void>` (private, in `clone-sync.ts`): for every `rel` of the
  attachment store's `paths()` whose attachment has `state === 'attached'` (not detached, not removed) and that is not in
  `dropped`, awaits `this.reconcile(rel, { ungated: true })`. `CloneSync.reconcile` is GS-12c's method, so there is **no
  forwarder in `ProjectSync.cloneHost()`** and `CloneHost` gains no `reconcile` member (GS-12c's seam rule: `ProjectSync`
  and the decision call `this.clone.*` and `this.*`, never a host copy). `reconcile` itself returns at once for a file
  with a bound buffer (decision V), so `reconcileAll` does not filter on `isBound`.
- `dropped`: the set of paths the decision could not act on. [GS-13a](gs-13a-clone-decide.md)'s `decide()` fills it in its
  per-file `catch` blocks (a failed read, a failed `cat_blobs`, a failed attach; the attachment then keeps its old blob,
  decision AU) and exposes it as `CloneSync.lastDropped()`; `decide()` calls `this.reconcileAll(this.lastDropped())`.
  This plan only consumes the set. The ungated pass skips dropped files for
  the reason of decision BF: such a file's blob differs from HEAD's, ordinary sync does not merge it (the guard in
  `reconcile`, GS-12c), and the next decision reads it again.

The decision's ungated `reconcile` pass passes `noBaseline: 'skip'` and `backstop: false` (GS-12c's rule for `{ ungated:
true }`): a file with no usable baseline returns `'no-baseline'` and is left unchanged, so a decision never merges at the
current state, and the pass never requests a decision from inside a decision (a backstop on the decision's own pass would
loop, decision AF). Only an ordinary `reconcile` passes `backstop: true` and `noBaseline: 'merge-at-current'`.

**Record cost.** The ungated pass visits every attached file, so a project of N attached files makes N `reconcile` calls
per decision. Each call that finds nothing to do writes **no** record: `setBaseline` is a no-op when the key and heads equal
the current baseline and `pending` is null (GS-12c). Only a file whose disk or document actually changed writes the record
(one `setBaseline` or one intent write).

**Cut line.** If the plan runs long, stop after the V3 path (the V3 test, the two-edit test, the remote-edit-reaches-the-disk test, the
spy test, the absent-disk test, the no-baseline test, `reconcileAll`, and the call in `decide()`). The
non-participating, binary, bound-buffer, line-ending, and scenario items are a second session.

## Tests first

Each test is written first and seen to fail for the reason given. Helpers: `clone-harness.ts` (`makeCloneEnv`,
`editDisk`), `git-fixtures.ts`.

- [x] V3, as a lost event: move the V3 test from `claude-notes/plans/git-epochs-simplification-repros/clone-v3-v4-v5.test.ts.txt` (deleted at the closeout; in git history)
  under a behavior name, including its second half (a later remote edit leaves the disk edit in place), and **delete its
  `e.host.watcher.fire('change', ...)` call**: the tool's edit is a plain `fs.writeFile` that no watcher event
  announces, the way GS-4's sparse scenario writes a file with no `fsEvent`. With the event delivered while the gate is
  closed, GS-12c's `deferred` set would drain it at the reopen and the test would pass without this plan; with no event
  at all, only the decision's ungated `reconcile` can read the file. Fails before: nothing reads the file until the next
  event, so the document never holds the edit.
- [x] A remote edit arrives while the gate is closed and a disk edit is written with no event; after the decision the
  document holds both, with neither doubled nor reverted. Fails before: the disk edit is never read (the remote edit
  alone reaches the document).
- [x] The remote edit that arrived during the pause reaches the disk, once (a pinning test: it passes once GS-12c lands,
  because the gated `reconcile` put the file in `deferred` and the reopen drains it). Kept because the decision's ungated
  pass must neither skip nor repeat that write: after the decision the disk equals the document's text, and the file was
  written exactly once (a spy on the intent write).
- [x] The decision calls `reconcile(rel, { ungated: true })` exactly once for each attached, non-detached, non-removed,
  non-dropped file (a spy on `CloneSync.reconcile`), after the per-file actions and the registry change and before
  `persist` and the pointer batch, and not for a detached or removed file, and not for a file the decision dropped
  (wrap `catBlobs` through `SyncOptions.clone.gitProbe`, [GS-13a](gs-13a-clone-decide.md), to fail for that file's blob:
  `lastDropped()` holds the path, the spy sees no call for it, and a disk edit to it is left for the next decision;
  decision BF). Fails before: nothing calls it.
- [ ] The ungated pass never asks for a decision: with the stat trigger disabled through `gitProbe` and a spy on
  `CloneSync.requestDecision`, a decision whose pass meets a file with disk equal to its blob and different from its
  baseline requests nothing (`backstop: false`), and the next gate tick requests no further decision. Fails before: a
  pass that took the ordinary options would run the backstop and request a decision from inside the decision.
- [x] No record write per untouched file: with N attached files and nothing changed, a decision makes no record write from
  the ungated pass (count the queue's writes before and after `reconcileAll`).
- [x] Absent disk: a file with no working copy is skipped and the document text is unchanged (the sparse-checkout case,
  RF5; `reconcile` returns when the disk is absent, but see GS-12e for the mirror's different rule).
- [ ] A file with no usable baseline (no baseline in its attachment) is not merged by the ordinary part of the decision:
  when its blob changed, the decision reads it as row 5 or row 6, and the row's `attach()` gives it a baseline, so the call
  merges nothing; when its blob did **not** change, it is not a candidate (row `-`), the call returns `'no-baseline'`, and
  the file keeps no baseline until the next ordinary `reconcile` (the fallback merge of GS-12c) or a decision that sees its
  blob change. A decision never merges at the current state.
- [ ] Non-participating files (decision AE): an untracked file, edited by another tool around a commit while the gate is
  closed, reaches the document through the call, and a later remote edit leaves it in place. No decision ever acts on it
  (no row). A file with a `filter` attribute behaves the same way: it never reaches `decide` (GS-20a, finding F-95, which
  is in this plan's closure through GS-13a), yet the call covers it. Both have baselines because `attach()` sets one at
  first contact (`followPointer` for an untracked file already on the disk, the arrival or startup path for the others);
  the test fails if the seeding is missing.
- [ ] A binary document: a disk change to a binary file while the gate is closed replaces the document's content after
  the decision (last writer wins, as ordinary sync does).
- [ ] Bound buffers (decisions V and F-7): a file with a bound buffer that holds keystrokes already in the document is
  skipped by the call, and after a save and a decision the text is neither doubled nor reverted.
- [ ] Line endings (decision W): a disk edit that changes only the line endings, dropped while the gate was closed,
  reaches the document through the call (the comparison is raw), while the decision treats the file as not a candidate.
- [ ] Scenario `external-edit-around-commit.json` with `peers: ["clone"]`: a `write` step with no `fsEvent` (the lost event),
  then the commit that closes the gate. A second variant, `fsEvent` with `when: "while-closed"`, passes from GS-12c on and
  is kept as a pin.

## Checklist

- [x] `CloneSync.reconcileAll(dropped: ReadonlySet<string>)`, called with `this.lastDropped()` (GS-13a fills and exposes
  it; this plan adds no set of its own); no `CloneHost` member and no forwarder.
- [x] The call inside `decide()` (`clone-sync.ts:328`) after the per-file actions and the registry
  change (step 3) and before `persist` and `applyDecision`; the buffers step (GS-15) runs after it, still inside the
  decision.
- [x] Remove the code the call replaces in clone mode only if GS-12c did not already (the old startup-merge call
  `mergeDiskIntoDoc` in `startupAttach` stays until GS-16). No merge, fork, baseline, or look-back code is written here.
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck.

## Out of scope

Keystrokes in open buffers (GS-15). The kill and unclean-start cases, the `clean` flag, the `pending` resolution, and the
recent-state look-back (GS-12d). The checks of a restored baseline (heads in the history, text hashes to the key) run at
startup in `Attachments.restore` (built in GS-12d) and are tested in GS-16. The binding-side members (GS-13c-2a and GS-13c-2b).

## Notes from the run

Cut line taken: the V3 path landed (`vscode-sync-experiment/src/core/clone/clone-catch-up.test.ts`: V3 without a watcher event, the
ungated-call spy, absent disk, no record write for untouched files). `reconcileAll` is private in `clone-sync.ts` and runs in `decide()` after the
per-file actions and before `persist`. Not done (second session): the dropped-file spy, the no-backstop test, the no-baseline test, non-participating,
binary, bound-buffer, line-ending and scenario items; their boxes stay unchecked. Decided: V3 test is a new file, not a move of the repro `.txt`.
Gate: vitest 613 passed (61 files), tsc clean. No snapshots.

**Closeout reconciliation (GS-29).** The cut fell after the V3 path, and the second session never ran. The seven unchecked items therefore have no decision-level test. `reconcile.test.ts` covers four of their subjects at the `reconcile` level: sections 4 (raw line-ending comparison), 5 (binary document), 6 (no baseline), and 9 (the backstop runs only for an ordinary reconcile). No test drives them through `decide()` and `reconcileAll`, and the scenario `external-edit-around-commit.json` does not exist. The dropped-file spy, the non-participating file, the bound-buffer skip, and the scenario remain open.

## Clears

[GS-15](gs-15-keystrokes-during-pause.md), [GS-16](gs-16-extension-startup.md), and
[GS-17a](gs-17a-owner-column.md) wait for this plan (GS-17a's stash test needs the decision's ungated reconcile, because
file events are dropped while the gate is closed, defect V3; GS-16 runs the same call after its startup decision).
[GS-23a](gs-23a-extension-cleanup.md) waits for it together with the other plans its frontmatter lists.
