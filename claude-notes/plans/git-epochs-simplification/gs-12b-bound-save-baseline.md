---
title: 'GS-12b: Extension: pairBound, the baseline of a bound file at a save and at an unbind'
date: 2026-12-01
description: 'Adds the editor-side pieces the baseline needs for a bound buffer (BufferHost.onSave, heads in the text binding''s mirror, BufferBinding.mirrorState) and pairBound, which sets the baseline to the disk text and the mirror''s heads only when the two agree and, when a buffer unbinds, keeps the baseline if the disk equals the baseline''s key and drops it if the disk differs; its tests assert the baseline''s key and heads and nothing about merges.'
status: done
depends-on: [gs-12a]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-12b"
files: ["vscode-sync-experiment/src/core/clone/pair-bound.test.ts", "vscode-sync-experiment/src/core/text-binding.ts", "vscode-sync-experiment/src/core/project-sync.ts", "vscode-sync-experiment/src/vscode-host.ts", "vscode-sync-experiment/src/binding.ts", "vscode-sync-experiment/src/core/test-support.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-12a](gs-12a-extension-baseline.md) (the Attachment store, `setBaseline`, and `usableBaseline`) · **Branch:**
`gs/12b-bound-save-baseline`.

## Goal

The third observer of [the baseline](../../designs/git-epoch-registry-contract.md#last-synced-baseline) is `pairBound(rel)`
(design note sections 1.3 and 5): for a bound file, when the disk text equals the binding mirror's text the baseline is
`(key(disk), mirror.heads)`, and when a bound buffer unbinds while the disk differs from the baseline the baseline
becomes `null` (decision BI: when the disk still equals the baseline's key, a fork at the baseline is a no-op, so the
baseline stays and [GS-12c](gs-12c-merge-disk-at-baseline.md)'s `reconcile` then writes the document to the disk; this
stops a "Don't Save" close from deleting a collaborator's text through the no-baseline fallback). A remote edit
can reach the document between the user's typing and the save (RF2), so the baseline must pair the saved text with the
mirror's text **and heads** at that moment, never with a comparison against the current document. The pieces do not
exist: `host.ts` has no save event (only `isDirty`), `text-binding.ts` keeps a `mirror` string with no heads (near line
68), and `project-sync.ts` returns early for bound files (near lines 641 and 669). Decision I stands; this plan is the
work it implies. If the heads prove hard to record, stop and tell Gordon.

This plan tests only **the baseline's key and heads** (usable, advanced, not advanced, dropped). Whether a later merge
doubles or reverts text needs `reconcile` and `mergeDisk`, which are not in this plan's closure; those end-to-end cases
are [GS-12c](gs-12c-merge-disk-at-baseline.md)'s (F-94).

## New names

```ts
// src/core/host.ts
export interface BufferBinding {
  // ...existing members...
  /** The text and heads this binding believes the buffer and the document share (the mirror). Heads are `UrlHeads`. */
  mirrorState?(): { text: string; heads: UrlHeads };
}
export interface BufferHost {
  // ...existing members...
  /** A buffer was saved and its disk write finished. Reported only for a clean buffer (`!document.isDirty`). */
  onSave(cb: (absPath: string) => void): void;
}
// src/core/text-binding.ts
TextBindingCore.mirrorState(): { text: string; heads: UrlHeads }
// src/core/clone/clone-sync.ts
CloneSync.pairBound(rel: string, o?: { mirror: { text: string; heads: UrlHeads }; docId: string }): Promise<void>
// src/core/clone/attachments.ts (GS-12a's class)
Attachments.clearBaseline(rel: string): Promise<void>
// src/core/clone/clone-sync.ts (CloneHost)
CloneHost.mirrorOf(rel: string): { text: string; heads: UrlHeads } | null
// src/core/test-support.ts
FakeBufferHost.onSave(cb): void;  FakeBufferHost.holdApply(absPath): void;  FakeBufferHost.releaseApply(absPath): Promise<void>
FakeBufferHost.deferApply(absPath): void;  FakeBufferHost.releaseDeferred(absPath): Promise<void>
// src/core/project-sync.ts (SyncOptions.clone, test seam)
SyncOptions.clone.beforeReadDisk?: (rel: string) => Promise<void>   // awaited at the start of the clone host's readDisk; reaches the engine through GS-12a's makeCloneEnv spread of options.clone
```

`pairBound(rel, o?)` with no `o` is the **save** case: read the attachment, the binding's `mirrorOf(rel)`, and the disk
text; when the attachment is `attached` and the disk text equals `mirror.text`, call `attachments.setBaseline(rel,
baselineKey(disk), mirror.heads, diskText)`, otherwise change nothing (decision V: the baseline does not advance). With
`o` (the **unbind** case, where the binding is already disposed, so the caller captured `mirror` and the document id
first): when the disk text equals `o.mirror.text`, set the baseline as above; otherwise, when `key(disk)` differs from
the attachment's baseline key (or the baseline is already `null`), `clearBaseline(rel)`; and when `key(disk)` equals
the baseline's key, keep the baseline untouched (decision BI). Both cases
re-check, after the disk read, that the attachment is the same object and that its `doc` equals `o.docId` (when given), and do nothing if it
was replaced (a version switch calls `untrack` and then `attach`, so an unbind during a swap must not write the old
document's heads into the new attachment); both do nothing after `dispose()` and for a file that is not `attached`.
`pairBound` is a `CloneSync` method that returns `Promise<void>`; `CloneHost` carries no `pairBound` of its own, and
`ProjectSync` calls `this.clone.pairBound`. [GS-12c](gs-12c-merge-disk-at-baseline.md) adds the `reconcile(rel)` call
after the unbind case (design note section 5, "Unbind"), and its end-to-end tests 11(c) and 11(d) rely on the unbind
rule of decision BI stated above: the baseline becomes `null` only when `key(disk)` differs from the baseline's key,
and stays when the two are equal.

## Tests first

In `vscode-sync-experiment/src/core/clone/pair-bound.test.ts` with `makeCloneEnv`, asserting `attachmentOf(rel)` and
`usableBaseline` only (see them fail; the `onSave`, `holdApply`, and `mirrorState` names do not exist yet):

1. **Type, remote edit, save (RF2).** Type, so the buffer, the mirror, and the document agree at heads `H1`
   (the test records `H1 = handle.heads()` here). Then call `deferApply(absPath)`, which withholds the binding's
   `applyRemote`, and make a remote edit through `other.edit`: the document advances to `H2` while the mirror and the
   buffer stay at the typed text. Save. The baseline is usable (the text at its heads hashes to its key), its key is
   `key(disk)`, and its heads are the **mirror's** heads `H1`, not the document's current heads `H2` (the test asserts
   `H1 != H2`). After `releaseDeferred`, the buffer takes the remote text and the baseline is still `(key, H1)`.
2. **Mirror differs from the saved text (decision V).** A remote edit that `applyRemote` has applied to the buffer but
   not yet to the mirror (`holdApply` applies the text and waits before `applyRemote` assigns the mirror), then a save:
   the baseline does **not** advance (its key and heads are the old ones). After `releaseApply` and the next save it
   advances to a usable pairing.
3. **Unbind with an equal disk.** Type, save by writing the disk directly (no save event), close the tab: the baseline
   becomes `(key(disk), mirror.heads)`, usable.
4. **Unbind and the baseline's key (decision BI), two cases.** (a) *The disk differs from the baseline:* type, edit the
   disk to other text with `editDisk` (a save the host refuses, or an external edit), close the tab: `baseline` is
   `null`. (b) *The disk equals the baseline:* type, do not save (the disk is still the baseline's text), close the
   tab without saving: the baseline is **kept** (the same key and heads), and the next `reconcile` of the file
   (GS-12c adds the call after the unbind) writes the document to the disk, so a collaborator's text typed meanwhile
   survives. In this plan the test asserts only the kept baseline; the write belongs to GS-12c's test of the same
   sequence.
5. **A swap during the unbind.** An arrival replaces the bound file's document while the unbind's disk read is
   pending: the new attachment's baseline is the one `attach` set, not the old mirror's heads. The test holds the read
   through `SyncOptions.clone.beforeReadDisk` (`makeCloneEnv`'s `options` pass it): the hook returns a promise the
   test resolves after it has run the arrival.
6. `NoBuffers.onSave` exists (the headless peer compiles and its `BufferHost` has the member).

## Checklist

- [x] Write tests 1 to 6 and see them fail (they fail on the names that do not exist yet: `onSave`, `deferApply`,
  `holdApply`, `mirrorState`, and `beforeReadDisk`).
- [x] `host.ts`: add `BufferBinding.mirrorState?` and `BufferHost.onSave` as above (`host.ts` near lines 25 to 62 has no save
  hook, only `isDirty`). `UrlHeads` comes from `@automerge/automerge-repo/slim`.
- [x] `text-binding.ts`: the mirror exposes its text and heads, and **the heads are captured in the same synchronous step
  that reads the text**. `applyRemote` reads the text near line 126 and assigns the mirror after an `await` near line
  138, so capture `handle.heads()` in a local at line 126 beside `target`, and assign both where the mirror is
  assigned (near lines 128 and 138); also in the constructor (near line 85) and after the local `handle.change`
  (near line 117, where the mirror is assigned). Add `mirrorState()`.
- [x] `vscode-host.ts` and `binding.ts`: `VscodeBufferHost.onSave(cb)` registers `vscode.workspace.onDidSaveTextDocument((d) =>
  d.uri.scheme === 'file' && !d.isDirty && cb(d.uri.fsPath))` in the same place as `onOpen` and `onClose` (near
  lines 56 to 61 of `vscode-host.ts`); typing can continue while a save runs, hence the `isDirty` test at the
  event, and `pairBound` repeats the text test. `Binding.mirrorState()` forwards to its `TextBindingCore`
  (`binding.ts` near line 78), and the returned `BufferBinding` includes it. `extension.ts` only constructs the host
  (near line 346), so wire the save in `project-sync.ts`, not in `extension.ts`.
- [x] `headless/peer.ts`: `NoBuffers` (near line 70) implements `BufferHost`, so add `onSave(): void {}` (F-105).
- [x] `test-support.ts`: **`FakeBufferHost.bind` returns `mirrorState`** in the `BufferBinding` literal it builds (near
  lines 106 to 118, beside `sendMoved`, `reconcile`, and `setInert`): `mirrorState: () => core.mirrorState()`. Without it
  `CloneHost.mirrorOf` returns `null` for every fake binding and tests 1 to 3 fail on the missing mirror instead of on
  the behavior. `FakeBufferHost.save(absPath)` writes the buffer text to the disk and fires the host's
  watcher `change` event (give `FakeBufferHost` an optional `watcher: FakeWatcher` that `makeFakeHost()` passes), clears
  `dirty`, and then calls the `onSave` callbacks, so the sequence "type, remote edit, save" can run. Add
  `holdApply(absPath)` and `releaseApply(absPath)`: the next `applyReplace` for that path applies the text and then
  awaits a promise that `releaseApply` resolves, so a test holds the mirror behind the buffer (test 2). Add
  **`deferApply(absPath)` and `releaseDeferred(absPath)`** for test 1, which needs the hold **before** the apply: in
  `FakeBufferHost.bind`, wrap the core's `applyRemote` (`core.applyRemote = (...) => deferred.has(absPath) ? Promise.resolve() :
  original()`; `TextBindingCore` calls `this.applyRemote` by name from its `change` handler, near line 57 of
  `text-binding.ts`, so an instance property takes effect) so a document change reaches neither the buffer nor the
  mirror; `releaseDeferred` clears the flag and awaits `core.applyRemote()`. Do not use `suspended` for this: a
  suspended binding also drops local keystrokes (`onLocalEdit` returns early, near line 98).
- [x] `project-sync.ts`: `SyncOptions.clone` (near line 69) gains `beforeReadDisk?: (rel: string) => Promise<void>`, awaited at
  the top of the clone host's `readDisk` (inline in `cloneHost()`, near line 258), for test 5 only. The test reaches it
  through `makeCloneEnv`'s `options: { clone: { beforeReadDisk } }`, which GS-12a's first change (the `options.clone`
  spread) makes reach the engine.
- [x] `project-sync.ts`: `buffers.onSave((p) => this.background('buffer save', () => this.onSave(p)))` in `start()`
  beside `onOpen` and `onClose` (near line 150); `onSave(abs)` maps to `rel` and calls `clone.pairBound(rel)` when
  the file is bound. In `unbind` (near line 431), capture `bound.get(abs)?.mirrorState?.()` and the handle's
  document id **before** `dispose()`, and after it call `clone.pairBound(rel, { mirror, docId })` in the background.
  `CloneHost.mirrorOf(rel)` is `this.bound.get(this.absOf(rel))?.mirrorState?.() ?? null`.
- [x] `attachments.ts`: `clearBaseline(rel)` (sets `baseline = null`, `baselineText = undefined`, persists). A stale
  baseline while the buffer stays bound is harmless to the text, because `reconcile` returns at once for a bound file
  (decision V; comment at the existing `isBound` early returns in `project-sync.ts` near lines 641 and 669), and the
  unbind case keeps it from going stale across a close. The splice and the re-pair are
  [GS-15](gs-15-keystrokes-during-pause.md)'s and [GS-13c-2b](gs-13c2b-repair-rebind.md)'s calls of `pairBound`.
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck. The save event needs a real editor for a
  full check: say in "Notes from the run" whether VS Code was available.

## Out of scope

`reconcile`, `mergeDisk`, and the no-doubling end-to-end cases (GS-12c); using the baseline in decisions (GS-13a); the
splice (GS-15); the re-pair after leaving inert (GS-13c-2b); startup (GS-16).

## Notes from the run

- Tests 1 to 6 are in `vscode-sync-experiment/src/core/clone/pair-bound.test.ts`; they failed first on the missing
  names (`deferApply`, `holdApply`, `onSave`, `mirrorState`, `beforeReadDisk`), then passed. Full vitest suite: 52 files,
  505 passed, 1 skipped. `tsc --noEmit` clean for the extension, `e2e` and `demo` projects.
- Decided: `pairBound` reads the mirror before the disk and pairs the captured mirror with the disk text, so a mirror
  that moves during the read cannot mismatch key and heads. An unbind whose disk is missing drops the baseline.
  `unbind` skips `pairBound` when the path no longer maps to a handle (the version-switch path calls `untrack`, which
  deletes the handle first), so the swap is also covered before the post-read identity check.
  `FakeBufferHost.save` is now async (it writes the file). Test 5 leaves the buffer unsaved so git can switch branches.
- VS Code was not available: `VscodeBufferHost.onSave` (`onDidSaveTextDocument` with the `isDirty` test) is typechecked
  but not exercised in a real editor.

## Clears

[GS-12c](gs-12c-merge-disk-at-baseline.md) can start. [GS-13a](gs-13a-clone-decide.md) can start once GS-3b, GS-4,
GS-12a, and GS-20a are also done.
