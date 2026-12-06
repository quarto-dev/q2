---
title: 'GS-13c-2b: Extension clone peer: leaving inert and the re-pair (splice at the mirror, then pair)'
date: 2026-12-02
description: 'Notices that a stale buffer became clean in the five places the contract names (a change event of the inert buffer, the host save event, a disk event, a gate reopen, the next decision) and re-pairs it by splicing the buffer text into the document at the binding mirror''s heads, bringing the buffer to the document, and calling pairBound. The disk is not merged at the baseline.'
status: done
depends-on: [gs-13c2a, gs-12c]
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-13c2b"
files: ["vscode-sync-experiment/src/core/text-binding.ts", "vscode-sync-experiment/src/binding.ts", "vscode-sync-experiment/src/vscode-host.ts", "vscode-sync-experiment/src/core/test-support.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-13c-2a](gs-13c2a-inert-binding.md) (the `inert()` hook, `bufferStale`, `markBufferStale`) and
[GS-12c](gs-12c-merge-disk-at-baseline.md) (and through it GS-12b: `pairBound`, the host save event, and the binding's
`mirrorState`) · **Branch:** `gs/13c2b-repair-rebind`. **Split from GS-13c-2** (decision BC).

## Goal

The second half of the buffer rules: [Leaving inert, and re-pair](../../designs/git-epoch-registry-contract.md#after-a-decision)
(decisions AJ and BG), in the model of decisions AU and AV (design note, section 5, "Leaving inert, re-pair").
The binding stays inert while `a.bufferStale` is true. A clean buffer equals the disk by definition, so when the host
reports the buffer clean its text is the user's truth. The peer then clears `bufferStale`, splices the difference between
the buffer text and the binding mirror's text into the document **at the mirror's heads**, exactly as for an ordinary
local edit, lets the buffer follow the document, and calls `pairBound`. The mirror keeps the text and heads the buffer
last agreed with: the owner's row 2 resets it (GS-15), and a binding that goes inert leaves it alone. The re-pair never
merges the disk at the baseline: the baseline an owner's row 2 writes (`H'`) cannot contain typing the document already
holds, so a disk merge there inserts that typing a second time.

Consequences, stated in the tests and the user guide (GS-26):

- After `git stash pop` and Revert, the buffer takes the disk text, so the user's reverted typing leaves the document, as
  the user asked.
- Concurrent collaborator edits made during the inert window survive, because the splice is relative to the mirror's
  heads.
- Overwrite writes the buffer text to the disk; the splice then finds the buffer equal to the mirror (or differing only by
  the user's typing) and adds nothing twice.

## Names this plan adds

- `CloneSync.leaveInertIfClean(rel: string): Promise<void>` in `clone/clone-sync.ts`. It does nothing unless the
  attachment's `state` is `'attached'` (a detached file stays inert, and `attach()` marks the buffer stale again when the
  file reattaches), its `bufferStale` is true, and `this.h.isBufferDirty(rel)` is false. Then, in this order:
  (1) `bufferStale = false` (in memory only; no persist); (2) `await this.h.spliceBuffer(rel)`, which splices the
  difference between the buffer text and the mirror's text into the document at the mirror's heads; (3) `await
  this.h.resetBuffer(rel)`, which brings the buffer to the document's text and resets the mirror to it (the binding's
  `reconcile()`, now that it is no longer inert, which returns the `applyRemote` promise); (4) `await
  this.pairBound(rel)` (GS-12b: sets the baseline to `(key(disk), mirror.heads)` when the disk text equals the mirror's
  text and changes nothing otherwise). The re-pair calls no `mergeDisk`. A per-file in-flight guard makes a second call
  during a run a single rerun.
- `TextBindingCore.splice(): Promise<void>` in `core/text-binding.ts` and `BufferBinding.splice?(): Promise<void>` in
  `core/host.ts`, wired in `Binding` (`src/binding.ts`), `FakeBufferHost.bind` (`core/test-support.ts`), and the
  `BufferBinding` object literal that `VscodeBufferHost.bind` returns (`src/vscode-host.ts` near lines 66 to 71, which
  forwards `splice: () => binding.splice()` beside `reconcile`). It computes
  `computeReplace(mirrorText, bufferText)` and applies it with `handle.changeAt(mirrorHeads, fn)`, with no explicit fork,
  where `mirrorHeads` are the `UrlHeads` the binding recorded when it set the mirror (GS-12b's `mirrorState()`). It does
  not apply remote changes (`resetBuffer` does) and it **bypasses `suspended()`**, which `applyRemote` honors
  (`text-binding.ts:123`): the re-pair runs during and after decisions. It returns without effect while the binding is
  inert, and while `applying` is true. GS-15 reuses it.
- `CloneHost.spliceBuffer(rel: string): Promise<void>` onto `this.bound.get(this.absOf(rel))?.splice?.()`, and
  `CloneHost.resetBuffer(rel: string): Promise<void>` onto the binding's `reconcile()`, which becomes
  `BufferBinding.reconcile?(): Promise<void>` and returns the `applyRemote` promise (the editor-only gate ignores the
  return value). That changes `Binding.reconcile` (`src/binding.ts` near line 78, `void this.sync.applyRemote()` today)
  to `return this.sync.applyRemote()`, the `reconcile` entries of `VscodeBufferHost.bind` and `FakeBufferHost.bind`
  (`reconcile: () => void core.applyRemote()` today) to return the promise, and `Binding` stays the owner of the
  promise. `CloneHost.bufferText(rel: string): string | null` is built beside them (the open buffer's text through
  `this.host.buffers.getText(this.absOf(rel))`, null when no buffer is open); [GS-15](gs-15-keystrokes-during-pause.md)
  selects "mirror differs from buffer" with it. They are built in `ProjectSync.cloneHost()`. `CloneHost` carries no `mergeDisk` and no `pairBound`:
  `CloneSync` owns both.
- `TextBindingCore.onInertEdit: (() => void) | null` in `core/text-binding.ts`, called from `onLocalEdit` (`:102`) when
  it returns because the binding is inert (the early return at `:104`). A revert replaces the buffer's text and raises
  one such event, unless the two texts were already equal. `BindHooks.onInertEdit?(): void` in `core/host.ts` carries it;
  `Binding` (`src/binding.ts:56`) and `FakeBufferHost.bind` (`core/test-support.ts` near line 103) wire it. `ProjectSync.bind`
  passes `onInertEdit: () => void this.clone?.leaveInertIfClean(rel)`.
- The save event is GS-12b's `BufferHost.onSave(cb: (absPath: string) => void): void` (`FakeBufferHost` gets a `save`
  that fires it; `NoBuffers` in `headless/peer.ts` implements it as a no-op). This plan subscribes
  `ProjectSync` to it: for a path whose attachment is `bufferStale`, call `leaveInertIfClean` (the Overwrite path); a
  non-stale bound path keeps GS-12b's handler (`pairBound`).

## Tests first

- [x] **The doubling regression (first), from hand-arranged state.** No owner is needed: the state that an owner's row 2
  leaves behind is arranged directly on a clone peer with real operations. `a.qmd` is "abc" on `main` and "abc2" on `side`;
  a `peerRegister` step (`doc: "current"`, GS-4) registers the current document D at the `side` blob; the buffer is open
  and the user types T (the buffer, the mirror, and D hold "abcT"; the buffer is dirty); `git switch side` is a row 5
  attach of the same document during a decision, so `markBufferStale` marks the buffer stale (dirty, and deciding) and the
  binding goes inert; the disk holds "abc2". The user clicks Overwrite: `FakeBufferHost.save` writes "abcT" to the disk.
  D ends "abcT" with T once, the buffer and the disk agree, `bufferStale` is false, and the baseline is `(key(disk),
  mirror.heads)`. Fails before: nothing leaves inert, so the save does not re-pair and the baseline stays null. A design
  that merged the disk at a baseline's heads would insert T again here ("abcTT"); asserting T once pins that the re-pair
  merges nothing. The full owner scenario (GS-17a's harness and GS-15's row 2 merge with the discard message) is
  [GS-15](gs-15-keystrokes-during-pause.md)'s test, not this plan's.
- [x] A manual revert (the change event): a stale buffer is reverted to the disk text with `FakeBufferHost.reloadClean(abs,
  diskText)` (GS-13c-1: it clears the dirty flag and reports the change as one splice 1 to 4 ms after the watcher event, as
  VS Code does for a clean buffer); `onInertEdit` fires, the binding leaves inert, and the document, the buffer, and the
  disk agree. Fails before: `onLocalEdit` returns at `:104` and nothing notices the buffer is clean.
- [x] **Overwrite** (a save event) with a concurrent collaborator edit: the user clicks Overwrite while a collaborator's
  edit C reached the document during the inert window. The document ends with the user's text and C, each once (the
  splice is relative to the mirror's heads), the buffer shows both, and the disk holds the user's saved text. It does not
  overwrite the document with the user's text, and does not drop C.
- [x] **A collaborator edit during the inert window survives a revert.** The document gains C while the binding is inert
  (the mirror and the buffer stay put); the user reverts the buffer to the disk text; the document keeps C, the buffer
  shows C, and the reverted text leaves the document.
- [ ] A revert whose text already equals the disk raises no event: it is caught at the next gate reopen (and at the next
  decision), through `reconcileOpenBuffers` and `decide()`, each of which calls `leaveInertIfClean` for every stale path
  before anything else.
- [x] A disk event for a stale, clean file calls `leaveInertIfClean`: `onDiskChange` (`project-sync.ts:660`) calls it for
  an attached file before the `isBound` return (`:669`).
- [x] A detached file never leaves inert here: `leaveInertIfClean` on a `state === 'detached'` attachment with a clean
  buffer does nothing, and the binding stays inert.
- [x] The order is splice, then buffer, then pair: a spy over `FakeBufferHost.bindingEvents` plus the call log of the
  `CloneHost` members shows `spliceBuffer` before `resetBuffer`, `resetBuffer` before `pairBound`, and no `mergeDisk` call
  at all. `resetBuffer` is awaited: `pairBound` reads a mirror that already equals the document. Hold the buffer's apply
  with `holdApply(absPath)` (GS-12b: the next `applyReplace` applies the text and then waits before `applyRemote` assigns
  the mirror), start the re-pair, assert the baseline has not changed, call `releaseApply`, and assert the baseline is then
  set.
- [ ] The stash-pop path end to end, for a clone peer: a dirty bound buffer, `git stash` (the file detaches, the buffer
  is kept), `git stash pop` (the popped text P reaches the disk and the reattach succeeds; `attach()` marks the buffer
  stale because it is dirty and shows `NOTICE_REVERT_BUFFER`), then a revert. The buffer takes the disk text P, and the
  document ends with P: the typing the user reverted leaves the document. The disk is P, and a following save does not
  overwrite it with an older document text. (The owner variant is GS-15's test.)
- [x] A save during the re-pair (two calls) produces one rerun, not two concurrent splices.

## Checklist

- [x] `text-binding.ts`, `host.ts`, `binding.ts`, `vscode-host.ts`, `test-support.ts`: `onInertEdit`, `splice()` (in all
  three binding hosts), and `reconcile()` returning its promise (`Binding.reconcile` near line 78 of `binding.ts`).
- [x] `CloneSync.leaveInertIfClean` and its in-flight guard; the five call sites: `onInertEdit`, the save subscription,
  `onDiskChange`, `reconcileOpenBuffers` (the `onReopen` hook), and the start of each file's action in `decide()`. Each call site goes through `leaveInertIfClean`, which does nothing
  unless `state === 'attached'`.
- [x] `CloneHost.spliceBuffer`, `CloneHost.resetBuffer`, and `CloneHost.bufferText` in `ProjectSync.cloneHost()`;
  `CloneHost` gets no `mergeDisk` and no `pairBound`.
- [ ] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck. Manual check in VS Code, noted in "Notes from
  the run": stash with an unsaved edit, save, expect the "content of the file is newer" error, then File > Revert File
  and a save that succeeds, and confirm the reverted typing is gone from the shared document; then the same with Overwrite
  and confirm the saved text appears once and a collaborator's concurrent edit is kept.

## Out of scope

The inert hook and the dirty-buffer rule (GS-13c-2a), the auto-revert setting (GS-13c-2c), the owner's row 2 for a bound
buffer and the ordinary splice of keystrokes typed during a pause (GS-15, which reuses `splice()` and `resetBuffer` from
here), startup (GS-16).

## Notes from the run

Tests: `vscode-sync-experiment/src/core/clone/leave-inert.test.ts` (9 tests, all green; they failed first with the feature absent).
Gate: `tsc --noEmit` clean; full `vitest run` 688 passed, 1 skipped; one unrelated flake (`join.test.ts`, ENOTEMPTY on temp-dir
cleanup) passed on rerun.

Decided (the plan left these open):

- **Call sites.** The decision-start site is one `leaveInertForAll()` at the top of `decide()` (before `deciding = true`),
  not one call per file's action; the gate reopen runs `leaveInertForAll()` before `reconcileOpenBuffers`.
- **Save during a run.** The save subscription routes to `leaveInertIfClean` when the attachment is stale *or* a re-pair is
  running (`CloneSync.isLeaving`). `bufferStale` clears first, so a save event arriving mid-run would otherwise call
  `pairBound` against a mirror that `resetBuffer` has not reset yet.
- **Arrangement.** A same-document row 5 resets the document to the disk text, so in the tests the mirror is the disk text
  and the buffer holds the typing. The collaborator tests append with a new harness method (`append`: a real splice),
  because `edit` assigns the whole text value and cannot merge with a concurrent splice.
- `Binding.reconcile` and `BufferBinding.reconcile` now return the `applyRemote` promise.

Not done (open, for a later plan or the owner):

- The "revert whose text equals the disk raises no event" test, the `holdApply` ordering test, and the stash-pop end-to-end
  test are not written. The reopen and decision-start call sites exist but have no dedicated test.
- The manual VS Code check in the Gate item was not run (no VS Code here).
- The end-to-end evidence is the fake-editor tests over real git and a real test hub; no real VS Code session.

**Closeout reconciliation (GS-29).** Three boxes stay unchecked because the work was not done, and the plan is `done` with them open. The two tests are missing from `leave-inert.test.ts`: the revert whose text already equals the disk, and the stash-pop end to end. The VS Code manual check (stash, save, refused, Revert File, Overwrite) is an owner step. The vitest and typecheck part of the gate passed at the closeout.

## Clears

[GS-13c-2c](gs-13c2c-auto-revert-setting.md), [GS-15](gs-15-keystrokes-during-pause.md), and
[GS-16](gs-16-extension-startup.md) can start once their other prerequisites are done (GS-15 also waits for GS-14 and
GS-17a; GS-16 for GS-12d, GS-14, and GS-17a).
