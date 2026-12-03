---
title: 'GS-20b: Gate triggers in the TypeScript probe and controller (decision S)'
date: 2026-12-01
description: 'The TypeScript twin of GS-19b. Adds the second spike''s gate changes to the probe and controller: the git index stat as a trigger, SQUASH_MSG as a marker, a skipWorktree query, a controller requestDecision method, and the CloneGate method that exposes it.'
status: done
depends-on: []
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-20b"
files: ["ts-packages/quarto-git-epochs/src/probe.ts", "ts-packages/quarto-git-epochs/src/controller.test.ts", "vscode-sync-experiment/src/core/test-support.ts", "ts-packages/quarto-git-epochs/src/probe-types.ts", "ts-packages/quarto-git-epochs/src/controller.ts", "ts-packages/quarto-git-epochs/src/probe.test.ts", "vscode-sync-experiment/src/core/editor-only.test.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** nothing ·
**Branch:** `gs/20b-gate-triggers-ts`. **Split from the earlier GS-20** (decision AH): participation is [GS-20a](gs-20a-participation-ts.md).

## Goal

The TypeScript twin of [GS-19b](gs-19b-gate-triggers-rust.md), in `ts-packages/quarto-git-epochs/src/probe.ts`,
`probe-types.ts`, and `controller.ts`, plus the clone gate that wraps the controller.
[GS-13b](gs-13b-clone-backstop-sparse.md) waits for this plan (its backstop calls the clone gate's `requestDecision`,
and its delete path uses `skipWorktree`). This plan adds `CloneGate.requestDecision`; GS-13b only uses it. GS-13b is the one consumer of `skipWorktree` and the one TypeScript consumer
of `requestDecision`; [GS-13a](gs-13a-clone-decide.md) uses neither.

The TypeScript names are camel case (`skipWorktree`, `requestDecision`); the Rust twin's are `skip_worktree` and
`request_decision`. The TypeScript controller has an injected clock (`createController(probe, options, clock)`, with
`clock.now()`), so `requestDecision` takes **no** `now` argument; the Rust controller's `request_decision(now)` does.

## Signatures

```ts
// probe-types.ts
export interface CheapState {
  markers: MarkerState[];
  reflog: { size: number; mtimeMs: number } | null;
  /** The size and mtime of the git index file (`rev-parse --git-path index`); null when it does not exist. */
  index: { size: number; mtimeMs: number } | null;
}

export interface GitProbe {
  // ...
  /** The subset of `paths` marked skip-worktree (sparse checkout), one `git ls-files -v -z -- <paths>` call. */
  skipWorktree(paths: string[]): Promise<Set<string>>;
}

// controller.ts, on the object createController returns
/** Close the gate as if a change had been seen: a decision follows after the quiet window. */
requestDecision(): void;

// core/clone/gate.ts, on CloneGate
/** Delegates to the controller's requestDecision. */
requestDecision(): void;
```

`ControllerProbe` (`Pick<GitProbe, 'headSha' | 'reflogSince' | 'cheapState'>`) is unchanged, so `skipWorktree` is not
part of it. `skipWorktree` returns the paths whose `ls-files -v` tag is `S`.

## Tests first

The index tests separate their git commands by more than one filesystem timestamp tick, by sleeping or by backdating
with `utimes`, so coarse mtimes do not make two writes compare equal.

- `probe.test.ts`, the index: in a temp repo, `git restore a.qmd`, `git checkout -- a.qmd`, `git stash pop`, and
  `git sparse-checkout set` each change the size or mtime that `cheapState()` reports for the index, while `git fetch`
  and `git stash drop` do not. See it fail (no `index` field). In a linked worktree the stat is the worktree's own
  index (`rev-parse --git-path index`).
- `controller.test.ts`: with no reflog change and no marker, a changed index stat closes the gate, and the decision
  follows after the quiet window (the file's `FakeProbe`, as the existing controller tests use).
- `probe.test.ts`, the marker: `git merge --squash other` leaves `SQUASH_MSG`, which `cheapState()` reports as a held
  state marker until the closing commit. `MERGE_MSG` alone (after `cherry-pick -n`) does not hold the gate; this is a
  pinning test (green before the change, because `MERGE_MSG` is not in `STATE_MARKERS`), kept so a later edit does not
  add it.
- `probe.test.ts`, `skipWorktree(paths)`: reports a file marked by hand with `git update-index --skip-worktree` and every
  file that `git sparse-checkout set --no-cone dir/` removes, and not an ordinary file.
- `controller.test.ts`, `requestDecision()`: closes the gate and yields a decision after the quiet window, with no
  reflog change. GS-13b's backstop depends on it.
- `core/clone/gate.test.ts` (new), through `CloneGate` with a `FakeGitProbe` and a `ManualClock`:
  `requestDecision()` makes `isClosed()` true and calls `onDecision` once after the quiet window.

## Checklist

- [x] `probe-types.ts`: add `index` to `CheapState` and `skipWorktree` to `GitProbe` (above).
- [x] `probe.ts`: add `SQUASH_MSG` to `STATE_MARKERS` (near line 40), and put `index` in the `names` list that
  `resolve()` passes to `rev-parse --git-path` (near line 122: `[...LOCK_MARKERS, ...STATE_MARKERS, 'logs/HEAD']`).
  `reflogPath` is read as `paths[names.length - 1]` (near line 142): add `index` **before** `logs/HEAD` and fix the
  index arithmetic (`indexPath = paths[names.length - 2]`). Store `indexPath` in `Resolved`, stat it in `cheapState()`
  (near line 261) beside the reflog, and add `skipWorktree(paths)` (`run(['ls-files', '-v', '-z', '--', ...chunk])` in
  chunks of 500 paths; the environment already sets `GIT_OPTIONAL_LOCKS=0`).
- [x] `controller.ts`: `sigOf` (near line 58) is a string of the reflog's size and mtime; make it cover the index stat
  too (`${reflog}|${index}`), so a change closes the gate as a reflog change does. Add `requestDecision()`: it calls
  `enterPending()` and sets `quietSince = clock.now()`.
- [x] `core/clone/gate.ts`: add `CloneGate.requestDecision(): void` delegating to the controller. `CloneGate` exposes
  no such method today (it has `noteActivity`, `isClosed`, `isOff`, `describe`, `heldPaths`), and GS-13b needs it.
- [x] **Update the fakes.** `CheapState` gains a required `index` field, and two fakes return `{ markers, reflog }`
  literals that no longer type-check: `FakeProbe` in `ts-packages/quarto-git-epochs/src/controller.test.ts` (near lines 22
  to 33, a `ControllerProbe`) and `FakeGitProbe` in `vscode-sync-experiment/src/core/test-support.ts` (near lines 259
  to 270, which only `editor-only.test.ts` uses). Give both an `index` field the tests can set, as they set the reflog,
  and have `FakeGitProbe.unlock()` bump it the way a real command would. **The clone harness needs no such bump:**
  `makeCloneEnv` runs the real git probe (`ProjectSync.startClone` builds `createGitProbe` and passes
  `options.clone.probe` only when a test gives one), so real git commands change the real index. The Rust twin gets the
  same effect from `..Default::default()` in GS-19b; TypeScript has no such default, so the fakes are edited by hand.
  Grep for any other literal `CheapState` (a `cheapState()` returning `markers`) and fix it.
- [x] Gate: `npx vitest run` and `npm run typecheck` in `ts-packages/quarto-git-epochs` **and in
  `vscode-sync-experiment`** (the extension's typecheck and vitest consume the changed `CheapState` and the edited
  fake). The sparse-checkout and `git restore` cases need only `git`; the second spike ran them on Linux, macOS, and
  Windows with identical results, so GS-28 only re-runs them. Whether VS Code's own git extension rewrites `.git/index`
  when it runs `status` is not measured; GS-28's first run checks it.

## Out of scope

Participation attributes (GS-20a) and the Rust probe (GS-19b).

## Notes from the run

- Decided: `skipWorktree` parses `ls-files -v -z` records (`S <path>`) and takes the tag `S` only (not the lowercase
  `s` of assume-unchanged-style tags). Paths are relative to the probe's `cwd`, as `ls-files` prints them.
- Decided: `sigOf` is now `${reflog}|${index}`, with `none` for a missing file, so the initial `seenSig` is `none|none`.
- Decided: `FakeGitProbe.unlock()` bumps the fake index as it bumps the reflog; `FakeProbe` in `controller.test.ts` has
  a settable `index`. No other literal `CheapState` exists (grep).
- Added a `requestDecision()` test that a second call restarts the quiet window of an already pending gate.
- Gate: `npx vitest run` + `npm run typecheck` in `ts-packages/quarto-git-epochs` (257 passed, 2 skipped); in
  `vscode-sync-experiment`, `npm run typecheck` (extension, e2e, demo) is clean and `npx vitest run` passed 460, with
  one flake in `editor-only.test.ts` ("after a checkout it waits for the hub flip", a 15 s `waitFor` under a full parallel
  run). That file passes 9/9 on two reruns alone and the single test passes alone, so it is load timing, not this change.
- End to end: no user-visible surface (a library change); the real-git probe tests above are the evidence. Not run in a
  browser or VS Code.

## Clears

[GS-13b](gs-13b-clone-backstop-sparse.md) waits for this plan with GS-13a and GS-12c. GS-25b waits for it with GS-20a,
GS-21, and GS-24.
