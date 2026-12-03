---
title: 'GS-21: Editor-only refuses a foreign checkout (R3)'
date: 2026-12-01
description: Makes the extension refuse to start editor-only mode in a folder whose repository identity (root commits and path prefix) does not match the hub's repo entry, or whose path is not the hub's project root (recorded at Join), before it tracks anything, and offer clone mode or a mirror instead. Updates every other editor-only binder and notes that earlier bindings are refused until rejoined.
status: done
depends-on: []
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-21"
files: ["vscode-sync-experiment/e2e/tests/cross-client/hub-demo.e2e.ts", "vscode-sync-experiment/src/core/project-sync.ts", "vscode-sync-experiment/src/core/clone/clone-sync.ts", "ts-packages/quarto-git-epochs/src/notices.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** nothing ·
**Branch:** `gs/21-editor-only-identity`.

## Goal

Editor-only is correct only in the directory the hub serves. In any other checkout, an ordinary save writes the hub's
version into that working tree and `git switch` then refuses (R3, the open Windows failure of `hub-demo.e2e.ts`
H2e). The contract ([Roles](../../designs/git-epoch-registry-contract.md#roles-in-more-detail)) says editor-only starts
only when the folder's repository identity (root commits plus the path prefix) matches the hub's `repo` entry and
`/health`'s `project_root`.

What exists today, and what is missing:

- The **Join flow already gates the offer.** `offeredModes` (`core/join.ts` near lines 171 to 188) offers editor-only on a
  loopback server only when `projectRootMatches` (near line 127) says the hub's `project_root` names the open folder.
  `projectRootMatches` already canonicalizes case, backslashes, and trailing separators (`canonical`, near lines 119 to
  124, through `fs.realpath`).
- **Nothing checks at start.** `ProjectSync.start()` tracks every file of the index in editor-only mode with no identity
  check, and the binding that Join wrote (`bindFolder`, `core/join.ts` near line 216, called from `bind()` in
  `src/join-command.ts` near line 195) records no repository identity and no hub root. The identity code that does exist
  (`verifyIdentity` and `RepoIdentity`, `core/clone/attach.ts` near lines 12 and 96) runs only for clone mode. (The
  file `core/repo.ts` holds `makeRepo`, `findDoc`, and `webSocketAdapter` and has no identity code.)

## Design

The check runs in `ProjectSync.start()` for `mode === 'editor-only'`, **immediately after `this.index` is loaded
(`project-sync.ts` near line 118) and before the Phase 1 `track()` loop (near line 122)**, so a refused folder tracks
nothing, binds nothing, and writes nothing. It compares two things, both available offline, because `start()` runs
offline first (Phase 1) and `/health` is a network call:

1. **The repository identity: root commits and path prefix.** The index's `repo` entry (it is in the local store that
   `bindFolder` seeded, so no network is needed) against the folder's repository. The root commits use `verifyIdentity`
   (`core/clone/attach.ts` near line 96, which compares roots only and is shared with clone mode, so it does not
   change), with a probe built as `startGate` builds it (near line 557). The path prefix is a second, explicit check
   in the new editor-only function: `await probe.showPrefix()` (no trailing slash, empty at the repository root)
   must equal the `repo.prefix` of the index entry (`RepoIdentity.prefix`). The `hubRoot` comparison below covers the
   same ground from the path side; keeping both means a folder that matches in one but not the other is refused.
2. **The hub's project root.** Join records the hub's `/health` `project_root` in `.quarto-hub/project.json` as a new
   optional `ProjectMeta.hubRoot` (`core/meta.ts`; `bindFolder` takes an optional `hubRoot`). The value comes from the
   `/health` read in `src/join-command.ts`, where `health` is a local of `joinSession` (near line 91) and
   `health?.projectRoot` is what `projectRootMatches` already receives (near line 106); `BindContext` (near line 135)
   gains `hubRoot: string | undefined`, `joinSession` fills it from `health?.projectRoot`, and `bind()` passes it to
   `bindFolder`. At start the extension compares `hubRoot` with the folder through
   `projectRootMatches`, which needs no network. The repository identity alone cannot tell the hub's own directory from
   another clone of the same repository; the root comparison can.

The rule: when the index has a `repo` entry, the start is **refused** if the folder is not inside a git repository, if
`verifyIdentity` fails, if the prefix differs, or if `hubRoot` is absent or does not match the folder. (A binding with no `hubRoot` cannot
confirm that the folder is the hub's own directory; the user rejoins through the Join command, which records it. A hub
that has a `repo` entry is a q2 hub, and q2 hubs report `project_root`.) **A project with no `repo` entry** (a hub that
does not track git) is not checked: R3's harm needs a git working tree under a git-tracking hub, so editor-only starts as
today and the gate runs with no repository. A refusal throws an `EditorOnlyRefusedError` (the twin of
`CloneRefusedError`, `clone-sync.ts` near line 87, handled where `startClone` handles it near line 218 of
`project-sync.ts`) and shows `notifier.error` with a message that says why and offers the way out: use the Join command
and pick clone mode or a mirror. The message is extension-only text, so it lives in the extension, not in
`notices.ts`.

## Checklist

- [x] Test first, start: an editor-only `ProjectSync` start in a folder whose repository does not share a root commit
  with the index's `repo` entry, in a folder that is not a git repository, and in a folder whose path differs from the
  recorded `hubRoot` is refused before any file is tracked (assert no handle was tracked and nothing was written), and
  the notifier gets the error naming clone mode and mirror. A start in the hub's own directory (matching identity and
  `hubRoot`) succeeds, and a project whose index has no `repo` entry starts as today. See them fail.
- [x] Test first, Join: `bindFolder` records `hubRoot` in `project.json` when the Join flow knows it, and
  `offeredModes` still does not offer editor-only on a loopback server when `projectRootMatches` is false (pin the
  existing behavior).
- [x] Test first, the comparison cases that differ on Windows: case, a backslash, and a trailing separator, through
  `projectRootMatches` with its `platform` parameter. An 8.3 short name depends on `fs.realpath` expanding it on
  Windows, which is unverified off Windows: keep that case as a GS-28 item and say so in "Notes from the run".
- [x] Test first, the prefix: a folder whose repository shares a root commit with the index's `repo` entry but whose
  `git rev-parse --show-prefix` differs from `repo.prefix` is refused. Fails before: only roots are compared.
- [x] Implement the check in `project-sync.ts` as described (a function such as `verifyEditorOnlyFolder(root, meta,
  index, probe): Promise<{ ok: true } | { ok: false; message: string }>`, called from `start()`), add
  `ProjectMeta.hubRoot?: string` (`core/meta.ts`) and the optional `hubRoot` parameter of `bindFolder`
  (`core/join.ts` near line 216), add `hubRoot` to `BindContext` in `src/join-command.ts` (near line 135), fill it in
  `joinSession` from `health?.projectRoot` (near line 91), and pass it from `bind()` to `bindFolder` (near line 195).
- [x] **Every other editor-only binder.** Under the new rule a binder that omits `hubRoot` is refused when the project's
  index has a `repo` entry. Two kinds of binder exist: callers of `bindFolder`, and code that calls `writeProjectMeta`
  with `mode: 'editor-only'` directly. Grep both (`bindFolder(` and `writeProjectMeta`) once more for any caller added
  since this plan was written. Check each, add `hubRoot` where the hub tracks git, and leave the rest unchanged (a plain
  project has no `repo` entry and starts as today):
  `src/core/editor-only.test.ts` near line 60 (its `editorOnly` helper writes the meta by `writeProjectMeta` against a
  `HeadlessOwner`, a plain project: unchanged, and confirm it has no `repo` entry), `e2e/tests/follower-modes.e2e.ts`
  near line 159 (`editorOnlyRepo`: `writeProjectMeta` in a git folder bound to a headless owner, a plain project:
  unchanged, confirm the same), `core/join.test.ts` near lines 257 to 280 (a plain test hub: unchanged, and add the one `hubRoot` recording test above),
  `e2e/tests/join.e2e.ts` near line 80 (a plain hub: unchanged), `demo/src/demo.ts` near line 806
  (`bindFolder` for the demo's journal folder: confirm in "Notes from the run" whether the demo hub has a `repo`
  entry; pass the demo hub's project root when it does), and `e2e/tests/cross-client/hub-demo.e2e.ts` near line 270
  (the H2e test binds a clone of a git-tracking hub's repository, which is exactly the folder this plan refuses, so
  that test goes red inside GS-21 until GS-25b rewrites it; passing `hubRoot: hub.dir` would not help, because the
  clone is not `hub.dir`. It is a Playwright test, outside this plan's vitest gate, and GS-25b audits the rest of that
  file).
- [x] **Bindings from earlier releases.** An editor-only binding written before this plan has no `hubRoot`, so when the
  project's index has a `repo` entry it is refused after the upgrade until the user rejoins through the Join command.
  This is intended (the contract's rule needs a recorded root). Record the one-line user note in "Notes from the run"
  for GS-26's docs page.
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck. Gordon reruns `hub-demo.e2e.ts` H2e on
  Windows in GS-28.

## Out of scope

Changing mirror or clone modes.

## Notes from the run

- **Decided.** The check is `ProjectSync.verifyEditorOnlyFolder`, run right after the index loads and before any
  `track()`. A refusal shuts the repo down, shows `notifier.error`, and throws `EditorOnlyRefusedError`;
  `extension.ts` logs it instead of calling `showError` (no double notification). The identity probe is a real git
  probe on the folder (independent of the gate's injected probe). The check passes no registry to `verifyIdentity`,
  so a shallow hub directory is judged by root commits only.
- **Test seeding.** The folder's local store must already carry the `repo` entry (Join seeds it after the hub has it).
  Tests set the entry before `createProjectFolder` and re-seed through `bindFolder`; `HeadlessOwner.setRepo` is new.
  The Windows comparison cases (case, backslash, trailing separator) were already pinned in `join.test.ts`
  (`projectRootMatches`, spec 3); the 8.3 short-name case stays a GS-28 item (depends on `fs.realpath` on Windows).
- **Binder audit.** `bindFolder`: `join-command.ts` (now passes `hubRoot`), `demo/src/demo.ts` (the demo hub runs in the
  journal, so it passes `hubRoot: this.journal`), `hub-demo.e2e.ts` H2e (binds a clone: refused by design, red until
  GS-25b rewrites it; a Playwright test outside this gate). `writeProjectMeta` with `mode: 'editor-only'`:
  `editor-only.test.ts` and `follower-modes.e2e.ts` bind plain `HeadlessOwner` projects with no `repo` entry, so they
  are unchanged. Other `writeProjectMeta` callers write mirror or clone bindings.
- **Note for GS-26's docs page.** An editor-only binding made before this release has no `hubRoot`. For a project that
  tracks git it is refused after the upgrade until the user rejoins through the Join command.
- **End to end.** Not run through a real VS Code window (the Playwright suites are expected red until GS-25b). Evidence
  is `editor-only-identity.test.ts` (real git repositories, real test hub, real `ProjectSync.start`): 7 tests.

## Clears

GS-25b waits for this plan together with GS-11, GS-20a, GS-20b, and GS-24.
