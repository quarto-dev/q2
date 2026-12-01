---
title: 'GS-13c-1: Extension clone peer: the row 2 notices and the reattach rule'
date: 2026-12-01
description: 'Shows NOTICE_STOPPED_SYNCING at a row 2 detach and NOTICE_DETACHED once at a failed reattach (at the first disk event after the detach, never at the reopen of the detaching episode), makes the reattach fire after the gate opens (it never fires after a decision today), and makes a reattach, an adopt, and a failed reattach go through attach() and the noticed field.'
status: todo
depends-on: [gs-13b, gs-9]
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-13c1"
files: ["ts-packages/quarto-git-epochs/src/notices.ts", "vscode-sync-experiment/src/core/test-support.ts", "vscode-sync-experiment/src/core/clone/clone-harness.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-13b](gs-13b-clone-backstop-sparse.md), [GS-9](gs-09-shared-notices.md) (the notice constants) ·
**Branch:** `gs/13c1-clone-notices-reattach`. **Split from the earlier GS-13** (decision AH), and again (decision AS):
the buffer rules are [GS-13c-2a](gs-13c2a-inert-binding.md), [GS-13c-2b](gs-13c2b-repair-rebind.md), and
[GS-13c-2c](gs-13c2c-auto-revert-setting.md).

## Goal

Settle the notice and the reattach rule (decisions F and O). Today a reattach cannot fire after a decision at all, so
the stash-and-pop path of the contract never completes; this plan fixes that as part of the rule. Under decision AU a
reattach is `attach()` and `noticed` is a field of the attachment (design note, sections 1.1 and 1.2).

## Names this plan adds

- `CloneSync.eventSinceDetach: Set<string>` (private, in `clone/clone-sync.ts`): the detached paths that have seen a
  disk event since they detached. This plan creates the set and extends `CloneSync.detachFile(rel)` (GS-13a's async wrapper over `Attachments.detach`, which cannot reach `CloneSync` state) to remove the path from it, so a new detach starts with no event seen. `noteFsEvent(rel)` (`clone-sync.ts:186`, the
  first call of `ProjectSync.onDiskChange`, which runs before the gate check) adds the path when the file is detached.
  Not persisted. It exists so the reattach test never runs for the stash that caused the detach (finding F-101).
- `FILES_DETACHED_ONE: string` and `NOTICE_STOPPED_SYNCING_ONE: string` in
  `ts-packages/quarto-git-epochs/src/notices.ts` (near `FILES_DETACHED`, `:27` to `:29`), the singular forms ("1 file").
  `NOTICE_DETACHED` stays the alias of `FILES_DETACHED` (`:50`).
- `FakeBufferHost.reloadClean(absPath: string, text: string): void` in `core/test-support.ts`: sets the buffer's text to
  `text`, clears its dirty flag, and then reports the change to the binding as one splice (the same call `type` makes
  through `onLocalEdit`) **1 to 4 ms of fake time after** the file watcher's event, the way VS Code reloads a clean
  buffer. The delay needs a clock: `FakeBufferHost` takes an optional `ManualClock` (`makeFakeHost(clock?)`, which
  `makeCloneEnv` calls with its own clock, creating the clock before the host) and schedules the event with
  `clock.setTimeout(fn, 2)`, so a test delivers it with `clock.advance(4)`; with no clock it fires at once.
  [GS-13c-2b](gs-13c2b-repair-rebind.md)'s manual-revert test and [GS-13c-2c](gs-13c2c-auto-revert-setting.md)'s
  `revertBuffer` use it.

## Tests first

- [ ] Scenarios with `"peers": ["clone"]`: `stash-and-pop-clone.json` (row 2 detach, then a silent reattach when the text
  equals the document again; the reattach leaves the file with `state: 'attached'` and a baseline, which `attach()`
  sets, asserted through the record), and `stash-pop-after-collaborator-edit.json` (decision O: the document moved on
  after the stash, so the pop's text no longer equals the document; the file stays detached **and `NOTICE_DETACHED`
  shows after the pop**, once, and not again until the file reattaches or detaches again). See them fail.
- [ ] **A stash alone shows only `NOTICE_STOPPED_SYNCING`** (finding F-101). After the row 2 detach the disk equals the
  blob and the document holds the stashed text, so the reattach test fails; the contract says the failed-reattach
  notice appears at the first **disk event** on the detached file whose test fails, and the stash's own rewrite is not
  that event. The test runs `git stash` on a synced dirty file, lets the gate reopen, and asserts exactly one notice
  (`NOTICE_STOPPED_SYNCING`) and `noticed === false`. It then runs `git stash pop` and asserts the second notice. Fails
  before: a retry at the reopen would show `NOTICE_DETACHED` at once.
- [ ] Row 2 shows `NOTICE_STOPPED_SYNCING` once per batch (GS-9's constant; the text says files "can resume"). One file
  and two files give the right text for both notices (`flushNotices`, `clone-sync.ts:661`, picks the singular form where
  the count is one). Fails before: `FILES_DETACHED` reads "\{n\} files" even for one.
- [ ] A row 6 detach already showed `NOTICE_DETACHED` in its batch and sets `noticed = true`, so a later failed
  reattach test shows no second notice; a row 2 detach leaves `noticed` false. "Stay detached" keeps `noticed` true
  (the choice ends the notices); a reattach or a new detach resets it (`attach()` sets `noticed = false`).
- [ ] After `git stash pop` the file reattaches at the gate reopen with no further event, and a failed reattach shows
  its notice at the reopen. Fails before: `retryReattach()` at the end of `decide()` runs while the gate is still
  closed and `maybeReattach` returns (`clone-sync.ts:583`).
- [ ] A clean buffer's reload (decision AA): git's rewrite reaches the binding as an ordinary minimal edit event 1 to
  4 ms **after** the file watcher's event; the test drives it with `FakeBufferHost.reloadClean` (above), after
  `editDisk`-style watcher event for the file, then `clock.advance(4)`. For rows 2 and 5 and for detached files the
  binding keeps that event out of the document (`applyingRemote` and the closed gate), and nothing waits for a document
  event after a rewrite (a dirty buffer gets none). For a row 1 file (a `stash pop`, a `checkout <rev> -- file`) the
  reload is git's real change and correctly reaches the document through GS-15's splice; the assertion does not apply
  to row 1.

## Checklist

- [ ] `CloneSync.eventSinceDetach` and its clearing in `detachFile`, with a test that a detach, an event, a second detach
  (through `useMyCheckout`), and a reopen shows no failed-reattach notice for the second detach.
- [ ] `notices.ts`: add `FILES_DETACHED_ONE` and `NOTICE_STOPPED_SYNCING_ONE`; use them in `flushNotices`.
- [ ] Register the `bufferRevert` step (decision BT) in `clone/scenario-runner.ts`: the handler reads the file's disk text and calls
  `FakeBufferHost.reloadClean(path, text)`. One test runs a scenario that types, reverts, and expects the buffer, the
  document, and the disk to agree.
- [ ] `test-support.ts`: `FakeBufferHost.reloadClean` and the optional clock of `makeFakeHost`, with `makeCloneEnv`
  (`clone-harness.ts`) passing its clock; a unit test that the event arrives only after `clock.advance` and that the dirty
  flag is cleared.
- [ ] **Fix when the reattach runs.** `retryReattach()` runs at the end of `decide()` (`clone-sync.ts:402`, defined at
  `:406`) and `maybeReattach` returns when `isClosed()` or `deciding` (`:583`). The gate stays closed until the tick
  that ran the decision finishes, so the retry always finds it closed. A `stash pop` is a file event (and an index
  change that closes the gate), and `onDiskChange` forwards the event of a detached file to `maybeReattach`
  (`project-sync.ts:666`) where the closed gate drops it. So, precisely: **the event itself is dropped while the gate
  is closed, `noteFsEvent` still records it in `eventSinceDetach`, and the test runs at the next opportunity once the
  gate is open.** Run `retryReattach` from the gate's `onReopen` (`clone-sync.ts:254`, which today runs only
  `reconcileOpenBuffers`; `CloneGate.observeReopen`, `gate.ts:67` to `:80`, fires it once per closed episode, after
  the gate is open and no decision is running), and only for the detached files that are in `eventSinceDetach`; keep
  the disk-event path (`project-sync.ts:666`) for events that arrive with the gate open. Remove the retry at the end of
  `decide()`.
- [ ] `maybeReattach(rel)` (`clone-sync.ts:582`): the rule is the contract's
  [Reattach](../../designs/git-epoch-registry-contract.md#the-table) paragraph. On success it calls
  `attach(rel, handle, { blob: a.blob, gen: canon.gen, write: false })` (GS-12a), which sets the baseline when the disk
  equals the document, the state, and `noticed = false`, then logs `reattached`. On failure, when `a.noticed` is
  false, it adds the file to the `NOTICE_DETACHED` batch and sets `noticed = true`. `adopt(rel)` is
  `attach(rel, canonical, { blob, gen, write: true })`. `useMyCheckout(rel)` writes the blob, then `await this.detachFile(rel)` (which clears `eventSinceDetach`, above, and
  replaces the direct `detach` call at `clone-sync.ts:604`), and then sets `noticed = true`. The persisted record carries no reason and `noticed` is not persisted, so a restart
  can show the notice once more for a file that already had it; accept that, and say so in "Notes from the run".
- [ ] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck, and `npx vitest run` in
  `ts-packages/quarto-git-epochs` for the notices.

## Out of scope

The buffer rules, including leaving a buffer alone at a detach (GS-13c-2a to GS-13c-2c); startup (GS-16); the
`reconcile` call after a decision (GS-14); the splice and the owner's row 2 for a bound buffer (GS-15); the owner
column (GS-17a); re-evaluation and the repair guard (GS-18b).

## Notes from the run

(Filled in when the plan runs.)

## Clears

[GS-13c-2a](gs-13c2a-inert-binding.md) and [GS-18b](gs-18b-extension-reevaluation.md) (which also waits for GS-16 and
GS-17a) can start.
