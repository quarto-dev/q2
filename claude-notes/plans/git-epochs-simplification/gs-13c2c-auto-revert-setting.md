---
title: 'GS-13c-2c: Extension: the experimental auto-revert setting for discarded buffers'
date: 2026-12-02
description: 'Adds quartoHub.git.autoRevertDiscardedBuffers (default false) to the extension manifest, BufferHost.revertBuffer(absPath), reached through CloneHost.revertBuffer(rel), that shows the editor and runs workbench.action.files.revert, and the SyncOptions field that carries the setting into core, with a manifest test.'
status: done
depends-on: [gs-13c2b]
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-13c2c"
files: ["vscode-sync-experiment/src/core/host.ts", "vscode-sync-experiment/package.json", "vscode-sync-experiment/src/core/no-vscode.test.ts", "vscode-sync-experiment/src/package-manifest.test.ts", "vscode-sync-experiment/src/vscode-host.ts", "vscode-sync-experiment/src/core/test-support.ts", "vscode-sync-experiment/src/core/clone/clone-sync.ts", "vscode-sync-experiment/src/core/project-sync.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-13c-2b](gs-13c2b-repair-rebind.md) (a revert raises the change event that leaves inert and re-pairs) ·
**Branch:** `gs/13c2c-auto-revert-setting`. **Split from GS-13c-2** (decision BC).

## Goal

The experimental setting of the contract's
[Dirty-buffer rule](../../designs/git-epoch-registry-contract.md#after-a-decision): with it on, instead of only showing
`NOTICE_REVERT_BUFFER` the peer shows the editor and runs `workbench.action.files.revert`, which discards the buffer's
unsaved text. The command acts on the active editor, so the peer shows the editor first and focus moves (the user guide
says so). The setting is off by default.

## Names this plan adds

- `BufferHost.revertBuffer(absPath: string): Promise<void>` in `vscode-sync-experiment/src/core/host.ts` (the `BufferHost`
  interface; every `BufferHost` member takes an absolute path). `core/` may not import `vscode` (`no-vscode.test.ts`), so
  the host does the work: `VscodeBufferHost` in `src/vscode-host.ts` shows the text document
  (`vscode.window.showTextDocument`) and runs `vscode.commands.executeCommand('workbench.action.files.revert')`.
  `FakeBufferHost` (`core/test-support.ts`) records the call in `revertCalls: string[]`, reads the disk file, and calls
  `reloadClean(absPath, diskText)` (GS-13c-1: it sets the buffer text, clears the dirty flag, and reports the change event
  1 to 4 ms of fake time later, as a real revert does); `NoBuffers` (`headless/peer.ts:70`) implements it as a no-op
  that resolves.
- `CloneHost.revertBuffer(rel: string): Promise<void>` in `clone/clone-sync.ts`, built in `ProjectSync.cloneHost()` onto
  `this.host.buffers.revertBuffer(this.absOf(rel))`. `CloneSync` reaches the editor only through `CloneHost`
  (`isBufferDirty`, `hasBuffer`, `resetBuffer`, `spliceBuffer`, and this member).
- **The revert is queued, not awaited, inside `markBufferStale`.** `markBufferStale` is synchronous and runs inside
  `attach()` **before** `track()` binds the buffer, so no binding exists yet and a revert there could not be awaited or
  would race the bind. With the setting on, the false-to-true transition (GS-13c-2a) adds `rel` to a private
  `CloneSync.pendingReverts: Set<string>`. `CloneSync.flushReverts(): Promise<void>` takes the set, clears it, and, for
  each path in turn, awaits `this.h.revertBuffer(rel)` (each call shows an editor, so they run one after another). It runs
  at two points, both after the binding exists: at the end of `decide()`'s per-file loop (every `attach()` of the decision
  is done, so the buffers are bound inert), and in `ProjectSync.bind` right after `this.bound.set(abs, binding)` (the path
  of `CloneSync.bufferBound`, which queues before the binding is created). The revert's change event reaches the inert
  binding's `onInertEdit`, and GS-13c-2b's `leaveInertIfClean` re-pairs.
- `SyncOptions.autoRevertDiscardedBuffers?: boolean` in `core/project-sync.ts` (the `SyncOptions` interface, near
  `:60`), default false; `ProjectSync` hands it to `CloneSync` as `CloneSyncOptions.autoRevertDiscardedBuffers?:
  boolean`. The extension entry (`src/extension.ts:350`, where `new ProjectSync(...)` is built) reads it with
  `vscode.workspace.getConfiguration('quartoHub.git').get<boolean>('autoRevertDiscardedBuffers', false)` where it builds
  the `ProjectSync`.
- The manifest entry in `vscode-sync-experiment/package.json` (`contributes.configuration`, `:72`):
  `quartoHub.git.autoRevertDiscardedBuffers`, type `boolean`, default `false`, with a description that says it is
  experimental and that it discards unsaved text of a buffer git rewrote.

## Tests first

- [x] With the setting off, a stale dirty buffer is untouched, `NOTICE_REVERT_BUFFER` shows, and `revertBuffer` is not
  called (on `FakeBufferHost`, `revertCalls` stays empty). Fails before: the option does not exist (this one pins the default).
- [x] With the setting on, `markBufferStale`'s false-to-true transition (GS-13c-2a) queues the path in `pendingReverts`;
  the call to `revertBuffer(rel)` happens at the end of `decide()`'s per-file loop, **after** every `attach()` of the
  decision has finished and with the binding in place (the fake's `revertBuffer` asserts `bindings.has(abs)` when it is
  called, and the test asserts `revertCalls` is still empty at the moment the `attach()` that marked the file returns).
  The fake revert clears the dirty flag and fires the change event, which GS-13c-2b turns into a re-pair (splice at the
  mirror's heads, then `pairBound`), so the binding leaves inert and the buffer shows the document's text; the document
  loses the typing the revert discarded. `revertCalls` holds the absolute path once. Fails before: nothing calls
  `revertBuffer`.
- [x] The bind-time path: a dirty buffer restored after startup on a file the startup `reconcile` rewrote (GS-13c-2a's
  `bufferBound`) is queued and reverted right after `ProjectSync.bind` creates its binding, never before it.
- [x] A path already stale at a second call (same decision) is queued once and `revertBuffer` is called once.
- [x] `package-manifest.test.ts` (`src/package-manifest.test.ts`) asserts the manifest declares
  `quartoHub.git.autoRevertDiscardedBuffers` with type `boolean` and default `false`. Fails before: the key is missing.

## Checklist

- [x] `host.ts`, `vscode-host.ts`, `test-support.ts`, `headless/peer.ts`: `BufferHost.revertBuffer`; `clone-sync.ts` and
  `ProjectSync.cloneHost()`: `CloneHost.revertBuffer`; `clone-sync.ts`: `pendingReverts` and `flushReverts`, called at the
  end of `decide()`'s per-file loop and from `ProjectSync.bind` after the binding is stored.
- [x] `package.json`, `extension.ts`, `project-sync.ts`, `clone-sync.ts`: the setting and the option.
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck.
- [ ] Manual check in VS Code (owner step, deferred; see "Notes from the run"): with the setting on, stash a file that has an unsaved edit; the editor comes forward, the buffer reverts to
  the stashed text, and a following edit saves.

## Out of scope

The inert hook, the dirty-buffer rule, and the notice (GS-13c-2a); leaving inert (GS-13c-2b); the user guide text (GS-26).

## Notes from the run

Decided (left open by the plan):

- `flushReverts` skips a path that is no longer stale, no longer bound, or no longer dirty at flush time, and logs (does not throw) when `revertBuffer` fails.
- The bind-time flush runs through `ProjectSync.background('auto-revert', ...)` right after `bound.set`, so the bind itself stays synchronous.
- `SyncOptions.autoRevertDiscardedBuffers` is top-level (not under `clone`), as the plan names it; the manifest description uses `markdownDescription` and starts with "Experimental".
- Tests: `src/core/clone/auto-revert.test.ts` (4 tests: off, queued then reverted after bind with re-pair, once per decision, bind-time path) plus one manifest test. Decision-path tests must advance the fake clock with `e.settle`, not `waitFor`.

Gate: `npx tsc --noEmit`, full vitest in `vscode-sync-experiment` (70 files, 694 passed, 1 skipped), `npm run build` ok.

Manual check in VS Code (setting on, stash a file with an unsaved edit): **not run** in this unattended session. The `VscodeBufferHost.revertBuffer` path (`showTextDocument` then `workbench.action.files.revert`) is covered only by the fake host; it is an owner step.

**Closeout reconciliation (GS-29).** The manual VS Code check stays unchecked: it is an owner step, listed in the GS-29 handoff.

## Clears

[GS-23a](gs-23a-extension-cleanup.md) waits for this plan (with GS-9, GS-12d, GS-12e, GS-14, GS-15, GS-16, GS-17a,
GS-17b, GS-18b, and GS-22).

## Deferred to the owner

Run the manual VS Code check above (setting on, stash a file with an unsaved edit: the editor comes forward, the buffer reverts to the stashed text, a following edit saves).
