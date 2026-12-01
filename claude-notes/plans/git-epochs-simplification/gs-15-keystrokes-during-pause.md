---
title: 'GS-15: Extension: keep keystrokes during the pause (V4)'
date: 2026-12-01
description: 'Makes a bound buffer keep what the user types while the clone gate is closed and splice it into the document when the file stayed on its document, instead of dropping it, and handles an owner''s row 2 on a bound file by calling mergeDisk with the discard change message at the baseline''s heads before the buffer follows. No sendDiscarded.'
status: todo
depends-on: [gs-13c2b, gs-14, gs-17a]
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-15"
files: ["claude-notes/plans/git-epochs-simplification-repros/clone-v3-v4-v5.test.ts.txt", "vscode-sync-experiment/src/core/text-binding.ts", "vscode-sync-experiment/src/binding.ts", "vscode-sync-experiment/src/core/test-support.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-13c-2b](gs-13c2b-repair-rebind.md) (the inert hook, `bufferStale`, leaving inert and re-pair, and the `splice()` and
`resetBuffer` primitives this plan reuses),
[GS-14](gs-14-catch-up-merge.md) (the decision's ungated `reconcile`; decision Z: both change the decision's tail),
[GS-17a](gs-17a-owner-column.md) (the owner column and `isOwner()`; its unbound row 2 passes the discard message to
`mergeDisk`, and this plan does the same for a bound file) · **Branch:** `gs/15-keystrokes-during-pause`.

## Goal

Every reflog change closes the gate for at least the 1 s quiet window, and the binding does not splice keystrokes into
the document while it is suspended; `reconcileOpenBuffers` then resets the buffer to the document (V4). Step 5 of
[After a decision](../../designs/git-epoch-registry-contract.md#after-a-decision) keeps the typing: for every bound text
file whose mirror differs from its buffer it splices the difference into the document at the mirror's heads, brings the
buffer to the document, and calls `pairBound`. The rows treated alike are 1, 3, 4, and `-` (a file that is not a
candidate: the V4 repro types into such a file). Step 5 skips a clone's row 2 (the file detaches), a row 5 with a dirty
buffer (the dirty-buffer rule of GS-13c-2a), and row 6. For an owner's row 2 on a bound file the decision calls
`CloneSync.mergeDisk(rel, { message: DISCARD_CHANGE_MESSAGE })`, which merges the disk into the document at the
**baseline's** heads (decisions AC and AJ; never the mirror's, which includes the unsaved typing), because `reconcile`
returns at once for a bound file (decision V). The discard is announced by the change message
(decision AX, `DISCARD_CHANGE_MESSAGE` from `@quarto/quarto-git-epochs`, added by GS-1); there is no `sendDiscarded`
and no ephemeral message.

## Names this plan adds

- Reused from [GS-13c-2b](gs-13c2b-repair-rebind.md), not declared here: `TextBindingCore.splice()` (the difference
  between the mirror text and the buffer text, applied with `handle.changeAt(mirrorHeads, ...)`; it bypasses
  `suspended()` and returns without effect while the binding is inert), `BufferBinding.splice?()`,
  `CloneHost.spliceBuffer(rel)`, and `CloneHost.resetBuffer(rel): Promise<void>` (the binding's `reconcile()`, which
  returns the `applyRemote` promise). Nothing in `text-binding.ts` changes for a suspended binding: `onLocalEdit` and
  `applyRemote` already return while `suspended()` is true, so the buffer keeps the typing and the mirror keeps the last
  agreed text, which is what `splice()` diffs against.
- Reused too: `CloneHost.bufferText(rel): string | null` (GS-13c-2b, beside `spliceBuffer` and `resetBuffer`) and
  `CloneHost.mirrorOf(rel)` (GS-12b). Step 5 selects "the mirror differs from the buffer" as `bufferText(rel) !== null &&
  bufferText(rel) !== mirrorOf(rel)?.text`; a file with no open buffer or no mirror is not selected.
- `BufferBinding.resetMirror?(): void` and `TextBindingCore.resetMirror(): void`: set the mirror (text and heads) to the
  document's current text and heads, without touching the buffer. Used after an owner's row 2 `mergeDisk`.
- `CloneHost.resetMirror(rel: string): void`: a forwarder in `ProjectSync.cloneHost()` onto
  `this.bound.get(this.absOf(rel))?.resetMirror?.()`.

## Tests first

- [ ] V4: move the V4 test from `claude-notes/plans/git-epochs-simplification-repros/clone-v3-v4-v5.test.ts.txt` under a
  behavior name. The file is not a candidate (row `-`), so this also pins that `-` is treated like row 1. Fails before: the keystrokes typed while the gate is closed are dropped.
- [ ] A remote edit arrives during the pause; the splice forks at the mirror's heads and the document holds the typing
  and the remote edit.
- [ ] The file moves to another document (a row 5 with a different canonical document) under a **dirty** buffer.
  GS-13c-2a implements the dirty-buffer rule for this case and owns its tests (the binding is inert from birth through
  the hook, and the buffer is not refilled); this plan adds only the splice-side assertion, that the typing does not
  reach either document and `NOTICE_REVERT_BUFFER` shows once per decision. A **clean** buffer needs no reset: its
  reload is kept out of the document.
- [ ] An owner's row 2 for a bound file (decision AC): an extension owner (GS-17a's owner harness, `makeCloneEnv(hub, files, { owner:
  true })`) with `a.qmd` open and dirty runs `git stash`. The decision calls `mergeDisk(rel, { message:
  DISCARD_CHANGE_MESSAGE })` (GS-12c's defaults: `noBaseline: 'skip'`, `backstop: false`, so the owner's row 2 never runs the
  backstop even though the disk equals the blob; the message also passes `time`), which forks at the **baseline's** heads, so the unsaved typing T, which is already in the
  document, stays there and only the stashed text S is deleted; the baseline becomes `(key(disk), H')`; the binding's
  mirror is reset to the document's text (`resetMirror`); a clean buffer follows the document, and a dirty one takes the
  dirty-buffer rule instead (`markBufferStale`, GS-13c-2a: not refilled, the binding inert, `NOTICE_REVERT_BUFFER`
  shows); a second decision with the same state is not row 2. The merged change carries the message: read
  `A.getChangesMetaSince` on the document and find exactly one change whose `message` is `DISCARD_CHANGE_MESSAGE`
  (and `mergeDisk` returns `{ outcome: 'merged' }`); the
  `discarded` event line is in `events.jsonl`. See it fail: today no code merges the disk for a bound owner file at row 2.
- [ ] The popped text after a revert (decision BG): the same owner, after `git stash pop` (row 1) and a revert
  (GS-13c-2b's re-pair), has the popped text P on the disk, in the buffer, and in the document. The typing the user
  reverted leaves the document, and neither P nor the stashed text appears twice. A save after the revert does not
  replace P with the document's older text.
- [ ] **The owner doubling scenario (the full version; GS-13c-2b's own test arranges the state by hand on a clone peer).** An
  owner (GS-17a's harness) has `a.qmd` open with text "abc"; the user types T (the document and the mirror hold "abcT",
  the buffer is dirty); `git stash` runs the owner's row 2: the disk merge at the baseline's heads with the discard
  message, the mirror reset to the document, the buffer marked stale; the user clicks Overwrite (the buffer text "abcT"
  is saved). The document ends "abcT" with T once, the disk and the buffer agree, and the baseline is `(key(disk),
  mirror.heads)`. Fails before, and under any design that merges the disk at the baseline in the re-pair: the disk "abcT"
  is diffed against "abc" at `H'`, which inserts T again ("abcTT").
- [ ] A collaborator's edit made during the inert window survives the revert (the splice is relative to the mirror's
  heads), and an Overwrite after the owner's row 2 with a concurrent collaborator edit ends with the typed text once and the
  collaborator's edit once.
- [ ] The baseline after a clean reload: a row 1 `git checkout other -- a.qmd` under a clean bound buffer is spliced into
  the document, and the baseline advances to the buffer's text and the document's heads after the splice (`pairBound`,
  GS-12b); a following commit and `reset --soft HEAD~1` is row 4, not row 6 (without the advance the stale baseline
  makes it row 6, which brings R4 back for an owner).
- [ ] A row 5 attach to the same document with a clean buffer needs nothing beyond keeping the reload event out of the
  document (GS-13c-1 asserts it; not repeated), and a row 2 stash with a dirty buffer on a **clone peer** is GS-13c-2a's
  test, not this plan's.
- [ ] A follower or clone peer never sets the message: a clone's row 2 detach and an owner's row 1 edit produce no change
  with `DISCARD_CHANGE_MESSAGE` (only the two owner row 2 merges do).
- [ ] Scenario `typing-during-commit.json` with `peers: ["clone"]` and `bufferType`.

## Checklist

- [ ] `text-binding.ts`, `host.ts`, `binding.ts`, `test-support.ts`: `resetMirror()` only (as above). `splice()` and
  `resetBuffer` come from GS-13c-2b. Nothing changes in `text-binding.ts` for a suspended binding: it already returns
  from `onLocalEdit` and `applyRemote`.
- [ ] Step 5 in `decide()` (it runs inside the decision, before the gate opens, with that file's row; `onReopen` fires
  later and carries no row: the gate fires it once per closed episode, `gate.ts:67` to `:80`, and
  `reconcileOpenBuffers` is global, `project-sync.ts:278`). For every bound text file whose mirror differs from its
  buffer (`bufferText(rel)` against `mirrorOf(rel)?.text`, above), with row `-` treated like row 1, and excluding a clone's
  row 2, a row 5 with a dirty buffer, and row 6:
  `await this.h.spliceBuffer(rel)`, then `await this.h.resetBuffer(rel)` (awaited, so the mirror equals the document),
  then `await this.pairBound(rel)`. Editor-only mode shares `EditorGate`'s `reconcile` (`project-sync.ts:573`): **do not
  change its meaning**; the new members are separate, and a test asserts editor-only is unchanged.
- [ ] In `decide()`, for an owner's row 2 on a **bound** file: `const r = await this.mergeDisk(rel, { message: DISCARD_CHANGE_MESSAGE })`
  (`CloneSync.mergeDisk`; `CloneHost` has none. GS-12c's signature with its defaults, `backstop: false`, and no
  look-back because a `message` is set; `r` is a `MergeResult`, `{ outcome, heads? }`: `r.outcome` of `'merged'`, `'unchanged'`
  (`changeAt` returned `undefined`, a no-op), and `'skipped-equal'` continue, `'no-baseline'` is logged and the file is left to the dirty-buffer rule; GS-17a does the same for the unbound file),
  `this.h.resetMirror(rel)`, and `markBufferStale(rel)` when the buffer is dirty (the binding is then inert, so step 5
  does not splice it). The unbound owner row 2 is GS-17a's.
- [ ] `NOTICE_REVERT_BUFFER` is shown **once per decision** for each file it applies to; GS-13c-2a's `markBufferStale`
  already dedups, and this plan's tests check that one decision does not announce a file twice.
- [ ] A bound file that receives an external edit while its buffer is dirty keeps the typed text (VS Code keeps a dirty
  buffer), and the external text reaches neither the `isBound` early return in `onDiskChange` nor the decision's
  `reconcile`. State this in a comment at the early return and in "Notes from the run" as the accepted case it is.
  (GS-13c-2b's re-pair brings the buffer's text into the document once the buffer is clean, by a splice at the mirror's
  heads, not by a disk merge.)
- [ ] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck. Manual check in VS Code, noted in "Notes from
  the run": the splice needs a real editor, and so does the experimental auto-revert setting's effect on a dirty buffer
  after an owner's stash (GS-13c-2c).

## Out of scope

The disk merge for unbound files and the owner's unbound row 2 (GS-14, GS-17a); the inert hook, re-pair, the `splice()`
and `resetBuffer` primitives, and the moved-document case (GS-13c-2a, GS-13c-2b); the follower-side receiver of the discard (GS-17b).

## Notes from the run

(Filled in when the plan runs.)

## Clears

[GS-18c](gs-18c-generated-scenarios.md) and [GS-23a](gs-23a-extension-cleanup.md) wait for this plan together with the other plans their frontmatter lists.
