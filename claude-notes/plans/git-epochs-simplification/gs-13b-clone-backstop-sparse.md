---
title: 'GS-13b: Extension clone peer: the disk-event backstop (F-1), skip-worktree, and sparse checkout'
date: 2026-12-01
description: 'Makes git restore and git checkout -- file reach row 2 on the clone peer through the index trigger and a disk-event backstop that sits in reconcile step 5 (and at the bound-file disk event) and requests a decision through the gate''s requestDecision, and keeps skip-worktree and sparse-checkout removals from being read as deletions.'
status: done
depends-on: [gs-13a, gs-12c, gs-20b]
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-13b"
files: ["vscode-sync-experiment/src/core/clone/blob-id.ts", "vscode-sync-experiment/src/core/project-sync.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-13a](gs-13a-clone-decide.md), [GS-12c](gs-12c-merge-disk-at-baseline.md) (`reconcile`, whose step 5 holds the
backstop), [GS-20b](gs-20b-gate-triggers-ts.md) (the index stat, `skipWorktree`, and `CloneGate.requestDecision`, which
this plan uses) · **Branch:** `gs/13b-clone-backstop-sparse`. **Split from the earlier GS-13**
(decision AH).

## Goal

Decision S for the clone peer. The index trigger (GS-20b) closes the gate for a `git restore`; the backstop covers an
index stat that fails or stays equal. The decision never runs a second, separate path: the backstop only requests one.
After decision AV the backstop is one test inside `reconcile` ([design note, section 1.3](../../designs/git-epochs-one-attachment-reconcile.md)):
an own write equals `baseline.key` or `pending.key`, so it never reaches step 5, and the earlier "run after the
own-write echo check" ordering item is gone. The stale-blob guard of decision BF is a separate `reconcile` step (step
2, [GS-12c](gs-12c-merge-disk-at-baseline.md)); this plan supplies the per-file latch that guard and the backstop share (below).

## Names this plan adds

- `CloneSync.requestDecision(rel?: string): void` in `clone/clone-sync.ts`. It **uses** `CloneGate.requestDecision()`,
  which [GS-20b](gs-20b-gate-triggers-ts.md) adds to `clone/gate.ts` (it delegates to GS-20b's
  `Controller.requestDecision(): void` and closes the gate); this plan adds only the `CloneSync` method, which does
  nothing before the gate exists.
  With a `rel`, it holds a per-file latch, the twin of the hub's `backstop_latch`: a set of paths with a request
  outstanding. A second request for the same path is a no-op until the next decision, and a decision clears the latch
  at its start. The stale-blob guard of decision BF (`ReconcileHost.requestDecision(rel)`, [GS-12c](gs-12c-merge-disk-at-baseline.md))
  and the backstop below both call it with the path, so a file with a stale blob asks once per decision, not at every
  disk event. Without a `rel` (the index trigger's callers), it only closes the gate.
- `gitBlobId(bytes: Uint8Array): string` in `vscode-sync-experiment/src/core/clone/blob-id.ts`: SHA-1 of
  `blob <length>\0` plus the bytes, hex. `diskIsBlob(bytes: Uint8Array, blob: string): boolean` beside it: true when
  `gitBlobId(bytes) === blob`; otherwise, when the bytes contain `\r\n`, fold every CRLF to LF, hash again, and compare
  (the same rule as the hub's `disk_is_blob`, `crates/quarto-hub/src/git_epochs.rs:162`; finding F-107). TypeScript has
  no such function today (a search of `ts-packages/quarto-git-epochs/src` and `vscode-sync-experiment/src` finds no
  `hashObject`, `blobId`, or `sha1`).
- `CloneSync.backstop(rel: string, disk: DiskContent): boolean` in `clone/clone-sync.ts`, **synchronous**: the body of
  the seam `CloneHost.backstop(rel: string, disk: DiskContent): boolean`, which GS-12c adds (its `ReconcileHost` calls it at
  step 5; GS-12c wires it to `() => false`). `CloneSync` looks up the attachment from `rel` (its `blob`, `baseline`, state) and
  hashes the disk bytes itself with `diskIsBlob` (below, synchronous), so the test needs no `await`. True when the
  contract's rule holds and a decision is requested or already outstanding (`CloneSync.requestDecision(rel)`, which
  asks once per file through its latch); `reconcile` (which passes
  `backstop: true` to `mergeDisk`) then returns `'backstop'`. A decision's own ungated `reconcile` pass passes
  `backstop: false` (and `noBaseline: 'skip'`), because a backstop on the decision's own pass would request a decision
  from inside a decision (decision AF); only an ordinary `reconcile` passes `backstop: true`.
  **For a bound file** the rule adds one condition: the disk text differs from the binding's mirror text
  (`CloneHost.mirrorOf(rel)`, GS-12b). A save writes the mirror's text to the disk, so a save whose text equals the
  blob (the user typed back to HEAD's text) reaches the disk event with `diskIsBlob` true and a baseline that still holds
  the earlier text; without the condition the backstop would request a decision that reads the file as row 2 and
  detaches it. A git restore writes a text that differs from the mirror (the mirror holds the typing), so it still fires.
  In the other order of the real events (the save event first), `pairBound` has already advanced the baseline to the
  saved text, so the disk equals the baseline and the rule does not fire either. `ProjectSync.cloneHost()` forwards `CloneHost.backstop` to it
  and `onDiskChange` calls it directly for a bound file. An owner's row 2, a re-pair, and the decision's calls pass
  `backstop: false` and never reach it. `noteDiskRewritten(rel)` is [GS-12a](gs-12a-extension-baseline.md)'s (a one-line
  body that sets `diskRewritten`); this plan does not touch it.
- `NodeGitProbe.skipWorktree(paths: string[])` is GS-20b's; this plan only asks "is this path marked".

## Tests first

- [x] F-1 (decision S): move `git-epochs-simplification-repros/f1-restore.test.ts.txt` (deleted at the closeout; in git history) to
  `vscode-sync-experiment/src/core/clone/` under a behavior name. For `git restore` and `git checkout -- file` on a
  synced dirty file the file detaches and the shared document keeps the edit; `git stash` is the control and passes
  once GS-13a lands. With GS-20b's index trigger in place the restore cases already detach through the gate, so these
  tests pin the end state and do not exercise the backstop. The repro sleeps 600 ms past the 500 ms mtime skip with
  real time (a real sleep, not the manual clock, because the mtime comes from the file system); keep the sleep, and flag
  it for GS-28, which runs the suite on Windows.
- [x] Scenarios with `"peers": ["clone"]`: `checkout-rev-file-clone.json` and `stash-pop-clone.json` (a `git checkout
  <rev> -- file` and a `git stash pop` are row 1: the text merges as an author edit; GS-4's interpreter fires the file
  events for the files the `git` step changed).
- [x] The backstop with the controller's index stat disabled (the only test that exercises it): `git restore` still
  detaches the file. Disable the stat through the `SyncOptions.clone.gitProbe` seam of [GS-13a](gs-13a-clone-decide.md)
  (`project-sync.ts` near line 69): the wrapper over the real probe returns the first `cheapState()` index value it saw
  on every later call, so the index looks unchanged. (This replaces a `ControllerProbe` through `clone.probe`; the
  wrapper over the real probe is needed because the clone harness uses the real git probe, not `FakeGitProbe`.) The rule is the
  contract's ([Discards that leave no reflog entry](../../designs/git-epoch-registry-contract.md#discards-that-leave-no-reflog-entry)):
  in `reconcile` step 5 (an attached unbound file, through `mergeDisk` with `backstop: true`) or at the disk event of a
  bound file, with no decision pending, test blob unchanged (`attachment.blob === HEAD blob`), `diskIsBlob(disk, blob)`,
  disk differs from the baseline, and **a baseline exists**. When true, call `requestDecision` and skip the merge. Fails
  before: the disk text merges into the document as an ordinary edit (row 1), deleting nothing, and the file never
  detaches.
- [x] The backstop for a bound, clean buffer with the index stat disabled: `git restore` requests a decision and the
  reload is not merged. **Where it runs:** `reconcile` returns at once for a bound file (decision V), so the bound-file
  check stays in `ProjectSync.onDiskChange` (`project-sync.ts:660` today; GS-12c moves the line, so find the function by
  name) **before** the `isBound` return (`:669` today), for every attached participating file, bound or not, through
  `CloneSync.backstop`. GS-12c leaves this call site alone. Without it a clean bound buffer's VS Code reload would
  reach the document as typing whenever the index trigger fails.
- [x] **Save versus watcher order, bound file.** The real order of the file watcher's event and
  `onDidSaveTextDocument` is unmeasured ([GS-28](gs-28-windows-run-d.md) measures it), so the test runs both.
  GS-12b's `FakeBufferHost.save(absPath)` writes the disk, fires the watcher `change`, clears `dirty`, and then fires
  the save callbacks (watcher first). This plan adds `order?: 'watcher-first' | 'save-event-first'` to
  `FakeBufferHost.save` (default `'watcher-first'`; the other order calls the save callbacks and then fires the watcher).
  The test: a bound buffer with text X saved (baseline holds X); the user types the blob's text back and saves. The disk
  now equals HEAD's blob and differs from the baseline, so the backstop's other conditions hold; the mirror check keeps
  it silent. In **both** orders no decision is requested (a spy on `CloneGate.requestDecision` sees no call), the file
  stays attached, and after `pairBound` the baseline holds the blob text. A second case in both orders is the
  restore: `git restore` over a bound clean buffer requests exactly one decision.
- [x] `gitBlobId` and `diskIsBlob` against `git hash-object --no-filters` in a repository with `core.autocrlf` set to
  `false` (a Windows runner defaults to `true`, and `hash-object` would then hash the converted bytes), for an LF text, a
  CRLF text, and a binary file; plus the CRLF-variant rule: a CRLF disk of an LF blob is `diskIsBlob`; an LF disk of a
  CRLF blob is not.
- [x] The per-file latch: two backstop hits for the same file before a decision request the decision once (a spy on
  `CloneGate.requestDecision`, GS-20b's method, sees one call) and both skip the merge; after the decision runs, a third
  hit requests again. A file with a stale blob (GS-12c's BF guard, an earlier decision dropped it) asks once however many
  disk events arrive before the next decision. Fails before: `CloneSync.requestDecision` has no `rel` and no latch.
- [x] The own-write case: the extension writes the blob's text itself when a collaborator undoes an edit. Its event finds
  the disk equal to `baseline.key` (or `pending.key`), so it does not reach step 5 and no decision is requested. (A bound
  file has no echo: the extension never writes a bound file's disk.)
- [x] Skip-worktree (decision S, F-2): a watcher delete of a file marked `skip-worktree` leaves the document and pointer
  unchanged; the delete handling asks `skipWorktree` (GS-20b) before it propagates a delete and treats a marked file as
  absent (its attachment is untouched). A `git sparse-checkout set --no-cone` round trip deletes nothing in the
  document, and a file that returns with an unchanged blob is not row 2.

## Checklist

- [x] `blob-id.ts` with `gitBlobId` and `diskIsBlob`, and their test.
- [x] `CloneSync.requestDecision(rel?)` with its per-file latch (cleared at the start of each decision), over GS-20b's
  `CloneGate.requestDecision`, and a test that a request closes the gate and a decision runs after the quiet window (a
  manual clock).
- [x] `CloneSync.backstop` (with the bound-file mirror condition) wired into GS-12c's `CloneHost.backstop(rel, disk):
  boolean` seam, and the call in `onDiskChange` before the `isBound` return; `FakeBufferHost.save`'s `order` parameter.
- [x] The delete path asks `skipWorktree` before it propagates a delete.
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck. The sparse-checkout test needs `--no-cone`;
  flag it for GS-28.

## Out of scope

Notices, reattach, and buffers (GS-13c-1, GS-13c-2a to GS-13c-2c); the call of `reconcile` after a decision (GS-14).

## Notes from the run

**Decided (the plan left these open):**

- `ReconcileHost.backstop` is built inside `CloneSync`, so `CloneSync.backstop` is wired there directly; no new
  `CloneHost.backstop` member and no forwarding in `ProjectSync.cloneHost()`. `ProjectSync.dispatchDiskChange`
  calls the new `CloneSync.backstopDiskEvent(rel)` (read the disk, then `backstop`) for a bound file, before
  `reconcile` returns at once for it.
- The stale-blob guard's request (`ReconcileHost.requestDecision`) now goes through the same latch. The
  `decisionRequests` array stays as a test measurement and records each request that got past the latch.
- The delete path asks `CloneSync.isSkipWorktree(rel)` (one `skipWorktree([rel])` call; a probe failure counts as
  not marked) after the closed-gate check in `ProjectSync.onDiskDelete`.
- `stash-pop-clone.json` writes a dirty file, fires `fsEvent`, and expects only disk and doc (no `rows` check on the
  stash step: on the clone peer `lastRows` starts defined as `-`, so the runner's `rows` wait returns before the
  stash's decision runs). The stash step still pins that the shared document keeps the dirty text.
- The F-1 repro moved to `restore-backstop.test.ts` (passes through the index trigger, as the plan predicted). The
  backstop tests are in `backstop.test.ts`; the skip-worktree test freezes the index stat too, otherwise the closed
  gate would hide the delete and the test would pass without the check (verified: it fails with the check removed).

**Evidence.** `npx vitest run` in `vscode-sync-experiment`: 64 files, 637 passed, 2 skipped; `npm run typecheck` and
`npm run build` clean. The backstop tests drive the real `ProjectSync` over the clone harness (real git, real
watcher events fired by the fake watcher) and inspect the document text, the detached set and the gate spy. I did
not run the e2e or demo suites (expected red until GS-25) or a Windows run.

**For GS-28:** the real-time 600 ms sleeps in `restore-backstop.test.ts`, the `sparse-checkout set --no-cone` round
trip in `backstop.test.ts`, and the unmeasured watcher-versus-save order (`FakeBufferHost.save` now takes
`order`).

## Clears

[GS-13c-1](gs-13c1-clone-notices-reattach.md) can start.
