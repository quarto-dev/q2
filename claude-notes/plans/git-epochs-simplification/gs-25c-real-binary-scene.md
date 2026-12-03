---
title: 'GS-25c: One real-binary scene: a real hub, a clone peer, a browser, and an extension owner'
date: 2026-12-01
description: Adds the end-to-end scenarios that run a real q2 hub with --git track and a headless clone peer through the same stash and pop, restore, and switch -c, assert the pointer, the status route, and document and disk text for both, check that the real hub's discard reaches a browser as a change that carries the discard marker (the live samod-to-automerge-repo step that no spike ran), and check an extension owner's marker through a sync server with the GS-17a owner harness.
status: done
depends-on: [gs-11, gs-17b, gs-24]
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-25c"
files: ["vscode-sync-experiment/e2e/tests/cross-client/real-binary.e2e.ts", "vscode-sync-experiment/e2e/tests/cross-client/hub-demo.e2e.ts", "vscode-sync-experiment/e2e/playwright.cross-client.config.ts", "vscode-sync-experiment/src/core/test-support.ts", "vscode-sync-experiment/src/core/clone/git-fixtures.ts", ".github/workflows/vscode-extension-e2e.yml"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-11](gs-11-browser-discard-notice.md), [GS-17b](gs-17b-follower-subscriptions.md), [GS-24](gs-24-fixtures-cleanup.md) (`depends-on: [gs-11, gs-17b, gs-24]`) ·
**Branch:** `gs/25c-real-binary-scene`. **Split from the earlier GS-25** (decision AH).

## Goal

The runners from GS-4 and GS-5 cover the rest, but only this harness runs the real hub and a clone peer together. It
also runs the one delivery step that no spike measured: **a change committed by the Rust hub (samod) reaches a
JavaScript peer (automerge-repo) through a live sync with its message intact** (design note, risk P3). The discard marker
is the change message `git:discarded` on the owner's row 2 merge (decision AX), so a browser that has the file open sees
it with the deletion. GS-17b made the first check with a headless follower; this scene makes the check with a real
browser, and fails the design if the message does not survive. The fallback is the ephemeral message; its full spec is in git
(`git show fc2d353f0^:claude-notes/designs/git-epoch-registry-contract.md`, the "Presence messages" and "Discard marker"
sections).

**What "real" means here.** The hub is the real `q2` binary: `scene.trackingHub()` starts `q2 preview --git track --ui
editor --allow-edit`, and `--ui editor` is the mode that matters, because the read-only viewer is not a receiver of the
marker (decision AR). The clone peer is the extension's headless harness peer (`src/headless/`), the same `core/` code
that the extension runs with a fake host: not a real VS Code, so nothing here exercises VS Code's buffers, save refusal,
or notices (GS-25b does, in a manually dispatched job). The browser is a real Playwright browser on the editor embed.
`Scene.previewOver` (`e2e/helpers/cross-client.ts` line 103) talks to the in-process `standaloneHub()` test server,
never to the real q2 hub, so it is not used for the real-hub cases.

## Checklist

- [x] **Rebuild before running.** The scene runs the built `q2` with its embedded bundles, and a plain `cargo build`
  leaves them stale (`AGENTS.md`). Run, in this order, `cd hub-client && npm run build:wasm`, `cargo xtask
  build-q2-preview-spa`, `cargo xtask build-hub-client-embed`, and `cargo build --bin q2` (GS-27 later rebuilds every
  embedded artifact), and record that in "Notes from the run".
- [x] **Where the scenarios live.** Each scenario below is a test in a new file,
  `vscode-sync-experiment/e2e/tests/cross-client/real-binary.e2e.ts`, written like `hub-demo.e2e.ts` (a `Scene` per
  test in `beforeEach`, `scene.close()` in `afterEach`, `ensureWasm()` in `beforeAll`). The cross-client config
  (`playwright.cross-client.config.ts`) runs only tests whose title carries `@permanent`, unless `GE14_ALL=1`, so every
  title here includes `@permanent`. Nothing is added to `helpers/cross-client.ts`. The pointer `files[path]` document id is read with
  `pointerDocId(wsUrl, indexDocId, rel)` from `e2e/helpers/registry-dump.ts`, which [GS-23a](gs-23a-extension-cleanup.md)
  adds (this plan's closure holds it through GS-24 and GS-23b), because the registry dump reads the sidecar only and
  never the index's `files` map.
- [x] The first scenario: a real `q2` hub with
  `--git track` and a headless clone peer take the same stash and pop, the same `git restore`, and the same `switch -c`
  on a file that was first made dirty and synced (`scene.trackingHub()`, `scene.clone(hub)`). Document and disk text alone pass under the old retire behavior (a
  stash and a pop end with identical text), so assert, after each step: **the pointer `files[path]` document id** (the
  same document for the stash, the pop, and the restore; a new one only where the row says so, for `switch -c` with a
  dirty file); **the status route's `kind` and `row`** (`discarded` and `2` for the stash and the restore, with no
  `flipped` after them; none for the pop, which is row 1); the **intermediate document text** after the discard
  (the deletion) as well as after the pop; and the document and disk text of both peers. The clone peer detaches at the
  stash and reattaches or shows its notice at the pop, as the contract says.
- [x] **A real hub's discard reaches a browser as a change (F-115).** With `scene.trackingHub()` and one browser guest
  (`scene.guest(hub.handle.url, 'a.qmd')`, the editor embed, with `a.qmd` open **before** the discard, because a fresh
  load announces nothing, decision AY), make `a.qmd` dirty and let the hub sync it, run `git stash` in `hub.dir`, and
  assert: the status route shows a `discarded` decision at `row: "2"`; the document text in the editor shows the
  deletion; and the guest's `aria-live` region shows **`NOTICE_OWNER_DISCARDED_THIS_FILE`** (imported from
  `@quarto/quarto-git-epochs`, not copied), because exactly one file was discarded and it is the open one. Then `git
  stash pop` and assert that no second notice appears. A second guest that opens `a.qmd` after the stash shows no notice.
  In "Notes from the run", record that the marker arrived through samod sync, and what the guest's page saw (the new
  heads, the message `git:discarded`, a `time` in Unix seconds, not 0: design note risk P3b; GS-10 owns the Rust
  `with_time` check and this run confirms it from the JavaScript side).
- [x] **A second case: an extension owner's marker through a sync server (F-109, F-115).** An extension owner needs the
  GS-17a harness, because `HeadlessPeer` has no originate-and-own mode and `makeCloneEnv` builds a clone by default.
  Use `makeCloneEnv(await scene.standaloneHub(), files, { owner: true })` (GS-17a adds `EnvOptions.owner`, which sets
  the index `owner` and `meta.ownerId`). `makeCloneEnv` is a vitest-oriented helper in
  `src/core/clone/clone-harness.ts`, but it imports no vitest (it imports `test-support.ts`, `git-fixtures.ts`, and
  `headless/publish-git.ts`, none of which import vitest, and `e2e/helpers/hub.ts` already re-exports `test-support`
  under Playwright), so Playwright's ESM loader can load it; confirm that with one import and an empty test before
  writing the rest, and say in "Notes from the run" what happened. If it does not load, record that and keep
  only the real-hub case above; do not hand-build an owner outside the harness. Edit `a.qmd` on the clone's disk so the
  document holds the text, run `git stash` in `env.clone`, `await env.settle()`, and assert that the follower `env.other` (its repository syncs through the in-process
  server) sees one change whose `message` is `git:discarded` (through `discardMarkers` of GS-9) and whose text is the
  deletion, and that `events.jsonl` has the `discarded` line. This is an automerge-repo to automerge-repo relay, not the
  samod step; the real-hub case above covers that. It does not show a browser: if a browser over `scene.previewOver(hub.url,
  env.pub.indexDocId)` shows `NOTICE_OWNER_DISCARDED_THIS_FILE` too, assert it; if `q2 preview --hub-url` cannot open a
  harness-published project, record that and keep the headless follower assertion.
- [x] Gate: run the leg after the rebuild and record what ran and what did not. Flag Windows for GS-28. The job that
  runs the real-VS-Code scenes, `vscode-extension-e2e.yml`, is manual (`workflow_dispatch`) and `continue-on-error`, so
  this scene gates nothing automatically; say so in "Notes from the run".

## Out of scope

The SPA and VS Code suites (GS-25a, GS-25b), docs (GS-26). The marker cannot arrive before, after, or without the
deletion, because it is a message on the change that deletes the text (decision AX), so there is no delivery-order case
to test. The replay rules (a reconnect, a marker older than 24 hours, a fresh load) are tested at the unit layer with
GS-9's injected clock; this plan adds only the late-opener assertion above.

## Notes from the run

Invocation: `cd vscode-sync-experiment && NODE_OPTIONS=--conditions=source npx playwright test -c e2e/playwright.cross-client.config.ts real-binary`
(the `npm run test:e2e:cross` path). Result: R1, R2, and R3 pass (about 1 minute). The output of each run was inspected.

- **Rebuild.** `npm run build:wasm`, `cargo xtask build-q2-preview-spa`, `cargo xtask build-hub-client-embed`, and
  `cargo build --bin q2` ran in that order. The first attempt failed at `cross-env: command not found` because the
  worktree's `node_modules` was stale; `npm install` from the repo root fixed it (its `package-lock.json` change was reverted).
- **Files.** `e2e/tests/cross-client/real-binary.e2e.ts` (R1 to R3) and a new helper `e2e/helpers/marker-dump.ts`
  (`dumpMarker` and `docText`, raw-`Repo` reads like `registry-dump.ts`). The plan listed no new helper file; it was
  added because `helpers/cross-client.ts` is to stay unchanged.
- **R1 (real hub plus clone peer).** Asserts the pointer, the `discarded` decision at row 2 with no `flipped`, and both disks
  after the deletion, for `git stash` and `git restore`; the pop is row 1 (no new `discarded`, same pointer, text back on both disks).
  Before the `git restore` round the test waits for the popped text to reach the hub's document (`docText`); without that
  wait the restore ran before the hub had synced the pop, the document already held the committed text, and no
  decision fired. `git switch -c` with a dirty file does not rewrite the file, so the blob is unchanged: the test asserts no
  `flipped`, the same pointer, and the dirty text kept. The plan expected a new document there; only a rewrite
  (`switch -m`, row 6) makes one, which GS-25b and the unit layer cover.
- **R2 (F-115, the live samod-to-automerge-repo step).** The marker arrived through samod sync: the editor guest, with
  `a.qmd` open before the stash, showed `NOTICE_OWNER_DISCARDED_THIS_FILE` in the `swap-notice-region` aria-live
  region (testid `discard-notice`), the deletion in the editor, and no second notice at the pop. A guest that opened after
  showed none. A raw JavaScript peer read the change: message `git:discarded`, `time=1796338561` (Unix seconds, not 0, so the
  Rust `with_time` check holds), one head. The design does not need the ephemeral-message fallback.
- **R3 (extension owner).** `makeCloneEnv(..., { owner: true })` loads under Playwright (it imports no vitest). The follower sees
  one change with message `git:discarded`, text `abc\n`, and the `discarded` line in `events.jsonl`. The harness stamps changes with
  its manual clock (`time` about 1001), so `discardMarkers` is given that time as `nowMs`; with the real clock the marker would be
  older than 24 hours. `discardMarkers` takes full-build documents, so the test reloads the slim document's bytes with
  `@automerge/automerge`.
- **Not done.** The optional browser over `scene.previewOver(hub.url, env.pub.indexDocId)` for the extension owner: not attempted
  (the headless follower assertion stands). The `GE14_GIT=ignore` control run was not repeated.
- **Gate.** `vscode-extension-e2e.yml` is manual (`workflow_dispatch`) and `continue-on-error`, so this scene gates nothing
  automatically; `real-binary.e2e.ts` is picked up by the cross-client config's `@permanent` grep. Windows is for GS-28: it uses
  `git` through `execFileSync` and temp directories only, but the hub binary and Playwright were not run there.

## Clears

[GS-26](gs-26-docs.md) (`depends-on: [gs-25a, gs-25b, gs-25c]`) waits for this plan with GS-25a and GS-25b.
