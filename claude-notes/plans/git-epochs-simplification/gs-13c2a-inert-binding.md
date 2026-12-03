---
title: 'GS-13c-2a: Extension clone peer: the inert bind hook, bufferStale, and the dirty-buffer rule'
date: 2026-12-01
description: 'Encodes the first half of the buffer rules in the extension: a bind hook inert() beside suspended makes a binding inert when its attachment is detached or bufferStale, bufferStale is set before track() binds so a binding is inert from birth, a dirty buffer that git rewrote is never refilled (same document or moved document) and shows NOTICE_REVERT_BUFFER once per decision. Leaving inert is GS-13c-2b; the auto-revert setting is GS-13c-2c.'
status: done
depends-on: [gs-13c1]
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-13c2a"
files: ["vscode-sync-experiment/src/core/host.ts", "vscode-sync-experiment/src/binding.ts", "vscode-sync-experiment/src/core/project-sync.ts", "vscode-sync-experiment/src/core/text-binding.ts", "vscode-sync-experiment/src/core/test-support.ts", "vscode-sync-experiment/src/core/no-vscode.test.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-13c-1](gs-13c1-clone-notices-reattach.md) (and through it GS-9, which fixes the text of `NOTICE_REVERT_BUFFER`, and
GS-12a, which builds `attach`, `detach`, and the `Attachment` store) · **Branch:** `gs/13c2a-inert-binding`.
**Split from GS-13c** (decision AS), and again by decision BC: GS-13c-2 became this plan,
[GS-13c-2b](gs-13c2b-repair-rebind.md) (leaving inert), and
[GS-13c-2c](gs-13c2c-auto-revert-setting.md) (the setting).

## Goal

The buffer rules measured in [spike 3](../2026-12-01-git-epochs-spike-3.md) (decision AA) and the dirty-buffer rule of
decision AC, as the contract states them in
[After a decision](../../designs/git-epoch-registry-contract.md#after-a-decision), step 5. In the model of decision AU
the old second inert flag is derived: a binding is inert when its attachment is detached or has `bufferStale` set
(design note, section 5, "Inert binding"). The one predicate is `CloneSync.attachmentInert(rel)`; the existing
`CloneSync.isInert(rel)` (`clone-sync.ts:147`) is renamed to it, and its callers use the new name. The older
`BufferBinding.setInert?` stays until GS-23a removes it, so both exist in the meantime and agree. The vitest suite cannot reproduce VS Code's refused save, so the manual
check in "Notes from the run" confirms it.

## Names this plan adds

- `BindHooks.inert?(): boolean` in `vscode-sync-experiment/src/core/host.ts`, beside `suspended?()` (`:43`; the
  existing `BufferBinding.setInert?` is at `:35` and stays until GS-23a removes it). True while the binding must neither
  send local edits nor write the document into the buffer because the file is detached or the buffer is stale.
- `TextBindingCore.inertHook: (() => boolean) | null` in `core/text-binding.ts`, next to `suspended` (`:74`) and the
  existing `inert` field (`:80`). A private `inertNow(): boolean` (not `isInert`, so the name does not collide with the predicate above) returns
  `this.inert || (this.inertHook?.() ?? false)`. `onLocalEdit` (`:104`) and `applyRemote` (`:123`) use `inertNow()` in
  place of `this.inert`. `start()` calls
  `applyRemote()` at once (`:92` to `:95`), so a binding whose hook already answers true is inert from birth with no
  constructor argument.
- The same hook is wired in the two production and test hosts: `Binding` in `vscode-sync-experiment/src/binding.ts`
  (next to `this.sync.suspended = hooks.suspended ?? null`, `:56`) and `FakeBufferHost.bind` in
  `core/test-support.ts` (next to `core.suspended = hooks?.suspended ?? null`, near line 103). `NoBuffers` in `headless/peer.ts`
  binds nothing and is unchanged.
- `Attachment.bufferStale: boolean` (in memory, default false; GS-12a's store declares the field).
- `Attachment.diskRewritten: boolean` (in memory, default false; GS-12a's store declares it). It is true when the file's disk text was rewritten while no buffer was bound to it: by git at a decision or the
  startup decision (rows 5 and 6, an owner's row 2), or by the peer's own `reconcile`, `attach(write: true)`, or restore
  write. `CloneSync.noteDiskRewritten(rel: string): void` sets it (GS-12a gives it that one-line body, which does not
  throw when no attachment exists), and GS-12a's callers (`attach()` and `writeWithIntent`) already call it only when
  `CloneHost.hasBuffer(rel)` is false, so a rewrite that reaches an open buffer is not recorded here (the buffer rules
  below cover that case). `hasBuffer` and the `AttachHost` adapter's `isDeciding()` (which returns `CloneSync`'s `deciding`) are GS-12a's; this plan declares neither.
- `CloneSync.markBufferStale(rel: string): void` (GS-12a declares the `CloneHost` member as a no-op stub; this plan gives
  it the body): **stale when `CloneHost.isBufferDirty(rel)` is true AND (the attachment is detached OR
  `CloneSync.isDeciding()` is true)**. `CloneHost.isBufferDirty(rel)` is a new member of `CloneHost`, implemented by
  `ProjectSync.cloneHost()` over `host.buffers.isDirty`. When that holds and `bufferStale` is false, set it to true and add `rel` to
  `batchNotices.revert` (a new `Set<string>`); otherwise do nothing. `flushNotices` (`clone-sync.ts:661`) shows
  `NOTICE_REVERT_BUFFER` (GS-9) once per path in that set and clears it, so a path is announced **once per decision**:
  only the false-to-true transition adds it, and a second call in the same decision finds `bufferStale` already true.
  This definition **replaces** the step-2 formula of GS-12a (`bufferStale = deciding && buffers.isDirty(rel)`), which
  ignored a detached file.
- Wiring: GS-12a's `AttachHost` already carries `markBufferStale(rel): void`, `isDeciding(): boolean`, and
  `hasBuffer(rel): boolean`. `attach()` sets the new `Attachment` in the map first and then calls
  `host.markBufferStale(rel)` **unconditionally**, before `track()` binds; the body above decides whether the file is
  stale, so `attach()` carries no condition of its own. `ProjectSync.cloneHost()` forwards `markBufferStale` and
  `isBufferDirty` to the `CloneSync` and `ProjectSync` implementations.
- `CloneSync.bufferBound(rel: string): void` (the bind-time rule, decision BD). It looks up the attachment (nothing
  to do without one), computes `stale = a.diskRewritten && this.h.isBufferDirty(rel)`, clears `a.diskRewritten`, and, when
  `stale` and `a.bufferStale` is false, sets `a.bufferStale = true`, adds `rel` to `batchNotices.revert`, and calls
  `flushNotices()` so the notice shows without waiting for a decision. It never clears `bufferStale` (only GS-13c-2b's
  `leaveInertIfClean` does). `ProjectSync.bind` (`project-sync.ts:413`) calls it **before** it creates the binding,
  including for the loop `buffers.openPaths().forEach(bind)` that runs after `startClone` returns (`:159`), so a dirty
  buffer that VS Code restores after startup is inert at birth when the file was rewritten, and the dirty buffer of an
  untouched file is **not** marked stale (no spurious `NOTICE_REVERT_BUFFER`). `track` (`project-sync.ts` near lines
  341 to 352) also reaches `bind` when `attach()` rebinds; the call is harmless there, because `attach()` records
  `diskRewritten` only when no buffer was open (`hasBuffer` false), so `bufferBound` finds nothing to change. This name
  is pinned: GS-16 and the startup tests call it.
- The inert hook `ProjectSync.bind` passes is `inert: () => this.clone?.attachmentInert(rel) ?? false`, where
  `CloneSync.attachmentInert(rel)` is `a.state === 'detached' || a.bufferStale`; it replaces the `setInert?.(true)` call at
  `project-sync.ts:427`. The `this.clone?.` form is valid from the first bind because `ProjectSync.startClone` assigns
  `this.clone` before it awaits `clone.start()` (and clears it if `start` throws), so a binding created during startup
  already finds the clone.

## Tests first

- [x] A detach leaves the buffer alone (pinning test; it should pass once GS-13a lands, because a detached attachment
  makes the binding inert, so there is no failing step; it is kept because the later tests depend on it): a stash with an
  unsaved buffer leaves the buffer text and the dirty flag unchanged, and the binding applies no edit to the buffer from
  the document. This test belongs to this plan only; GS-15 does not repeat it.
- [x] The dirty-buffer rule for **both** ways a dirty buffer meets a rewrite: (a) a same-document row 5 attach, and (b) a
  file that moves to another document (`attach()` rebinds through `untrack` and `track`, `project-sync.ts:243` to `:249`
  today and `track` near lines 341 to 352, which creates a **new** binding, and the gate-reopen reconcile then refills the buffer,
  `:278`). In both the peer does not refill the buffer (a WorkspaceEdit leaves it dirty and VS Code still refuses its
  saves, checked after the review), shows `NOTICE_REVERT_BUFFER`, and the typing reaches neither document. Fails
  before: `applyRemote` refills the buffer from the document.
- [x] **Inert at birth**: a binding created for a dirty buffer is inert when the file is detached or a decision is in
  progress. Fails before: `TextBindingCore.start()` calls `applyRemote()` at once and `ProjectSync.bind` sets inert only
  afterwards (`project-sync.ts:418` to `:427`), so a new binding for a dirty buffer refills it before anything marks it
  inert. VS Code restores dirty buffers at reload, which is where startup (GS-16) meets this. Test the moved-document
  rebind of case (b) and a bind during a decision.
- [x] The inert state for a dirty buffer survives a reattach: a reattach of a detached file whose buffer is `bufferStale`
  leaves the binding inert (`attachedClean` calls `setInert(false)`, `clone-sync.ts:542` to `:546`, which would clear it
  and run `applyRemote`; the hook is derived, so `bufferStale` still answers true). Fails before: `setInert(false)`
  refills the buffer.
- [x] `reconcileOpenBuffers` (`project-sync.ts:278`), which the gate's `onReopen` runs, leaves an inert binding alone:
  a gate reopen leaves the text of a stale buffer untouched, and a keystroke in it neither refills it nor splices into
  the document (`BufferBinding.reconcile` calls `applyRemote`, which returns while inert).
- [x] `NOTICE_REVERT_BUFFER` (GS-9) is shown, not `NOTICE_EDITS_NOT_KEPT`, and exactly once per path per decision: a
  decision that meets the same dirty buffer through two actions shows it once. `NOTICE_EDITS_NOT_KEPT` keeps its
  meaning (typing during a pause could not be kept; editor-only code and tests pin it).

- [x] Bind-time rule (`bufferBound`): a dirty buffer opened by the post-`startClone` loop (`project-sync.ts:159`) on a file
  whose startup `reconcile` wrote the disk (so `diskRewritten` is true) is inert at birth and the notice shows once,
  without waiting for a decision; the same dirty buffer on a file nothing rewrote is bound live and shows no notice. Fails
  before: neither the flag nor the rule exists, so the binding refills the buffer or the notice is spurious.

## Checklist

- [x] `host.ts`, `text-binding.ts`, `binding.ts`, `test-support.ts`: the hook and `inertNow()`.
- [x] `CloneSync.markBufferStale` (the body), `bufferBound`, `attachmentInert` (the rename of `isInert`), the `revert`
  notice batch, and the `CloneHost` member `isBufferDirty`.
- [x] `ProjectSync.bind` calls `clone.bufferBound(rel)` and passes the `inert` hook; `attach()` already calls
  `host.markBufferStale` unconditionally (GS-12a), after the attachment is in the map and before `track()`.
- [x] `no-vscode.test.ts` still passes (`core/` imports nothing from `vscode`).
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck. Manual check in VS Code, noted in "Notes
  from the run": stash with an unsaved edit, save, expect the "content of the file is newer" error, and confirm the
  notice shows once and the buffer text is unchanged.

**Cut line.** Two parts that do not land separately. Part 1 is the hook: `BindHooks.inert`, `inertNow()`, the wiring in
`Binding` and `FakeBufferHost`, `attachmentInert`, and the tests that a detach leaves the buffer alone, a binding is inert
from birth, inertness survives a reattach, and `reconcileOpenBuffers` leaves an inert binding alone. Part 2 is the rule:
`markBufferStale`'s body, the `revert` batch and `NOTICE_REVERT_BUFFER`, `bufferBound`, and their tests. Part 2 needs part 1.

## Out of scope

Leaving inert and the re-pair (GS-13c-2b), the auto-revert setting (GS-13c-2c), the reattach rule and the row 2
notices (GS-13c-1), the splice and an owner's row 2 for a bound buffer (GS-15), startup (GS-16; its dirty-buffer test
uses the hook built here), the `reconcile` call after a decision (GS-14).

## Notes from the run

- Tests: `vscode-sync-experiment/src/core/clone/inert-binding.test.ts` (7 tests). Before the implementation the four
  behavior tests failed (the buffer was refilled with the document text; `bufferStale` never set) and the detach pinning
  test passed, as the plan predicted. The suite is 680 passed, 1 skipped, and `npm run typecheck` is clean.
- **Decided: `isInert` became two predicates.** The plan renames `isInert` to `attachmentInert` (detached or
  `bufferStale`) and says callers use the new name. Six callers (`maybeReattach`, `stayDetached`, the snapshot and
  catch-up loops, and `ProjectSync`'s disk-event dispatch) mean "detached", and `maybeReattach` on an attached but stale
  file would try to re-attach it. So the old predicate is renamed `isDetached` for those callers and
  `attachmentInert` is added for the binding hook and the status line. GS-13c-2b should keep this split.
- **Decided: `markBufferStale` lives on `CloneSync` only.** `CloneHost.markBufferStale` is removed; `CloneHost` gains
  `isBufferDirty`, and `ProjectSync.cloneHost()` forwards `markBufferStale` to the clone for `AttachHost`.
- `BufferBinding.setInert?` stays until GS-23a. `ProjectSync.bind` no longer calls it; the hook covers detached files.
- **Not done: the manual VS Code check** (stash with an unsaved edit, save, expect the "content of the file is newer"
  error). No VS Code session is available unattended; the owner should run it. Reported in the handoff.
- No end-to-end user-visible binary run applies: the behavior lives in the extension's vitest harness (real git, test hub,
  fake editor), which is the plan's gate.

## Clears

[GS-13c-2b](gs-13c2b-repair-rebind.md) can start.
