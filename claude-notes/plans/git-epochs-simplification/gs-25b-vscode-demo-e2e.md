---
title: 'GS-25b: The VS Code e2e suites and the demo follow the new behavior'
date: 2026-12-01
description: Updates the vscode-sync-experiment e2e tests, the demo observer and stories, and the H2e editor-only test, regenerates from-hub-run.bin, and adds real-VS-Code assertions for the new notices.
status: done
depends-on: [gs-11, gs-20a, gs-20b, gs-21, gs-24]
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-25b"
files: ["vscode-sync-experiment/e2e/tests/cross-client/hub-demo.e2e.ts", "vscode-sync-experiment/demo/src/observer.ts", "vscode-sync-experiment/e2e/README.md", "ts-packages/quarto-git-epochs/fixtures/golden/from-hub-run.bin", "vscode-sync-experiment/demo/src/journal-content.ts", "vscode-sync-experiment/e2e/tests/follower-modes.e2e.ts", "vscode-sync-experiment/e2e/tests/clone-mode.e2e.ts", ".github/workflows/vscode-extension-e2e.yml"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-11](gs-11-browser-discard-notice.md), [GS-20a](gs-20a-participation-ts.md), [GS-20b](gs-20b-gate-triggers-ts.md),
[GS-21](gs-21-editor-only-identity.md), [GS-24](gs-24-fixtures-cleanup.md) (`depends-on: [gs-11, gs-20a, gs-20b, gs-21, gs-24]`) · **Branch:** `gs/25b-vscode-demo-e2e`. **Split from the earlier GS-25** (decision AH).

## Goal

Every VS Code-side suite that asserted the retire behavior changes with the per-file decision, and the new notices get
the assertions that the unit tests cannot give: a real VS Code shows them.

`hub-demo.e2e.ts` (near lines 140 to 167) and the demo's hub story go red when the hub's decision changes (GS-6a) and stay
red until this plan fixes them: the epic's "every plan leaves the suite green" holds for the unit and integration
suites only. No push happens in between.

## Cut line

This plan lands as one change and stops at no other point, but it has three parts, and a worker who runs short stops
between them: (1) H5, H2e, the audit of the other hub-demo expectations, and the `from-hub-run.bin` regeneration (the
items down to the `observer` item: the suites that go red when GS-6a lands); (2) the demo (the observer, the story, the
journal text, and the e2e README); (3) the real-VS-Code notice scenes. Parts 2 and 3 are never green-gating (see the
CI note in part 3), so stopping after part 1 leaves the epic's suites green. The cut is a stopping point, not a
separate landing, and the plan count stays 52.

## Checklist

- [x] Re-grep before editing: `reset`, `retired`, `discarded`, `superseded` across `vscode-sync-experiment/e2e` and
  `vscode-sync-experiment/demo`; list readers not named below in "Notes from the run". The demo's own `reset` (the
  `demo reset` command, the E5 test, and the `reset` event of source `demo`) is a false positive that stays.
- [x] **Rebuild before running.** The e2e legs run the built `q2` with its embedded bundles, and a plain `cargo build`
  leaves them stale (`AGENTS.md`). GS-11 changes `hub-client/src` (the reason this plan waits for it), so run, in this order, `cd hub-client && npm run
  build:wasm`, `cargo xtask build-q2-preview-spa`, `cargo xtask build-hub-client-embed`, and `cargo build --bin q2`
  before any e2e run, and record that in "Notes from the run".
- [x] `vscode-sync-experiment/e2e/tests/cross-client/hub-demo.e2e.ts` H5 (near lines 140 to 167: it asserted
  `discarded >= 1`, a retired entry, and the clone staying in the retired doc; GS-8 already changed the
  `discarded` predicate and GS-23a the retired-entry poll). The new expectations: the same document (the pointer
  `files[path]` unchanged, read with GS-23a's `pointerDocId`), a `discarded` decision with `row: "2"` and no `flipped`, the browser sees the deletion, and
  the clone peer detaches with its disk kept. **Audit the other hub e2e assertions against the decision table**: the
  `flipped` or `seeded` expectations near lines 75, 110, 216, 253, and 280 (the GE-13 and GE-14 cases) change where
  the per-file decision changes the row, and the ones that stay need a comment saying which row they pin.
- [x] `cross-client/registry-crosscheck.e2e.ts` (near lines 36, 50, and 69) writes `from-hub-run.bin` with the
  manifest entry in `golden/manifest.json`. **This plan regenerates both**, by running the test with `UPDATE_GOLDEN=1`
  after the rebuild above (a real hub, Playwright, and the rebuilt `q2`); GS-24 does not, because its gate has no hub.
  GS-24 already strips `retired` from the manifest entry and changes the spec's write (near line 69) to `{ entries }`,
  so the regenerated entry has no `retired` key; check that `jq '.["from-hub-run.bin"] | keys'` prints only `entries`.
  Report the changed golden files in the commit message.
- [x] **H2e** (`cross-client/hub-demo.e2e.ts` lines 262 to 283; `bindFolder` at line 270) deliberately binds editor-only to a
  clone of the hub repository; after GS-21 that is refused. Change the test to assert the refusal and the clone-mode or
  mirror offer. The other editor-only binders that the same rule refuses (`demo/src/demo.ts` near line 806,
  `src/core/join.test.ts` near lines 257 to 280, `e2e/tests/join.e2e.ts` near lines 70 to 80, which picks "Editor only" in the join flow) are GS-21's (F-113); a hub-less
  `bindFolder` without a `hubRoot` is the case they keep. Also assert that a folder bound editor-only before the upgrade
  and not rebound is refused until the user rejoins, if GS-21 shipped that check.
- [x] `vscode-sync-experiment/demo/src/observer.ts` (near lines 10, 11, and 53: "The hub retired ... and discarded") and
  `demo/tests/unit/observer.test.ts` (its `dec()` helper builds `time_ms`, `step`, and `discarded`, near lines 29 to 31),
  `demo/stories/hub.ts` (near lines 141 to 146, whose caption says a reset discards the edit), and `journal-content.ts`
  (near line 11). GS-8 already moved their types and predicates to the new route shape; this plan rewrites the wording
  and the story for decision A.
- [x] **The window helper and the toast reader, named and placed first.** `Scene` (`e2e/helpers/cross-client.ts`) has
  no real-window method today: the specs that open a real VS Code call `launchVscode` (`e2e/helpers/launch.ts`) and
  close it in their own `afterEach` (`hub-demo.e2e.ts` near lines 25 to 34 keeps a module-level `vscode`). Add
  `Scene.vscodeWindow(workspace: string, opts?: Omit<LaunchOptions, 'workspace'>): Promise<RunningVscode>`, which calls
  `launchVscode` and registers `window.close()` with the scene's cleanups, so the scene tears it down. The toast
  reader exists only as a private `const toasts = (page: Page) => page.locator('.notifications-toasts')` in
  `follower-modes.e2e.ts` (near line 68) and again in `clone-mode.e2e.ts` (near line 39). Export one from
  `e2e/helpers/palette.ts`, beside `activeEditorText`: `export const toasts = (page: Page) =>
  page.locator('.notifications-toasts')`, and `export async function toastText(page: Page): Promise<string>`, which
  returns its `innerText` or the empty string when it is absent. Repoint both private copies at the export, so the
  notice scenes and the older specs share one reader.
- [x] Real-VS-Code notice assertions in the `Scene` scene (`e2e/helpers/cross-client.ts`, using `scene.vscodeWindow` and
  `toastText` above): `NOTICE_OWNER_DISCARDED_ONE` (a folder window passes no open
  document to `discardNotice`, so one discarded file reads "to 1 file"; GS-17b's text) in a mirror, an editor-only, and a clone window after the owner's stash, where the
  owner is the real hub of `scene.trackingHub()` and the notice is read from the change message `git:discarded` on the
  deleting change (decision AX; a window opened after the stash shows none, decision AY); `NOTICE_STOPPED_SYNCING` for a clone peer's own
  stash; and the refused-save error with a dirty buffer after a stash, with `NOTICE_REVERT_BUFFER` shown, followed by
  File > Revert File and a save that succeeds (spike 3 and the 2026-12-01 revert check were measured on macOS only).
  **The CI job (`vscode-extension-e2e.yml`) is `workflow_dispatch` only and `continue-on-error: true`** (its lines 16
  and 28), so these Playwright assertions, like the new scene of GS-25c, gate nothing automatically. Say so in "Notes
  from the run" and name the unit tests as the only automatic coverage of the notices.
- [x] The demo's Playwright and story parts have no automatic coverage: `npm run test:demo` (`demo/run-tests.mjs`,
  which runs the demo's e2e) and `npm run demo:all` are in no workflow and not in `cargo xtask verify`. The demo's
  **unit** test, `demo/tests/unit/observer.test.ts`, is different: `vitest.config.ts` includes
  `demo/tests/unit/**/*.test.ts`, so it runs under `npm test` and is green-gating, and the observer rewrite must keep it
  passing. Run both demo commands by hand for this plan and record the results, and say that a stale story (the hub
  story's caption still describes the old reset behavior until this plan rewrites it) only fails or misleads when
  someone runs the demo.
- [x] `vscode-sync-experiment/e2e/README.md` (near lines 100 and 104 to 105: the `reset` description and the
  `UPDATE_GOLDEN` instructions for `from-hub-run.bin`) follows the new behavior.
- [x] Gate: run the e2e legs that apply (after the rebuild) and the two demo commands, and record what ran and what
  did not. A leg that needs a display or Windows is flagged for GS-28.

## Out of scope

The SPA suites (GS-25a), the real-binary scene (GS-25c), docs (GS-26), Windows (GS-28).

## Notes from the run

Rebuilt before running: `cd hub-client && npm run build:wasm`, `cargo xtask build-q2-preview-spa`,
`cargo xtask build-hub-client-embed`, `cargo build --bin q2`, and `npm run build` in `vscode-sync-experiment` (the real
VS Code windows load `dist/extension.js`; a 11:41 build lacked the discard receiver, so every notice scene failed until
it was rebuilt).

**Part 1 (green).** `node e2e/run.mjs --cross` (every `@permanent` scene): H1, H2, H3, H5, H6, H7, H2e, H2f, L1 to L4,
discard-relay and registry-crosscheck pass. Changes:

- H5 now pins row 2: same document (`pointerDocId` unchanged), a `discarded` decision with `row: "2"` and no `flipped`,
  the browser loses the edit. **The plan said the clone peer detaches; it does not.** Under decision A the owner's discard
  reaches the clone as an ordinary edit of the shared document, and the clone's own git did not change, so the clone has no
  row 2 of its own. The test asserts the clone's disk follows to the committed text and `detached` stays empty. The
  clone's own stash (which does detach) is N4.
- H1 (audit): the registry assertion "none under the old blob" went red. A headless clone still on the old blob repairs
  `(oldBlob, doc)` (decision P, "Accepted gaps"), so H1 pins only the new key.
- H2e now asserts the GS-21 refusal for a clone bound with `hubRoot`; H2f asserts the refusal for a pre-upgrade folder
  with no recorded `hubRoot`. Both read the error toast ("clone mode", "mirror folder", "Join command").
- The `flipped`/`seeded` and `moved-forward` assertions in H1, H2 and H8 got comments naming the rows they pin (3 and 4;
  5 and 6).
- `from-hub-run.bin` and its manifest entry regenerated with `UPDATE_GOLDEN=1` (505 to 494 bytes; the manifest diff is
  the five document ids; `jq '.["from-hub-run.bin"] | keys'` prints only `entries`). The TypeScript golden suite
  (`npx vitest run` in `ts-packages/quarto-git-epochs`: 475 passed, 75 skipped) passes with it.

**Part 2.** The observer says "discarded the uncommitted changes in ...; the document keeps the committed text" (the
`retired` case is gone), its unit test follows, the hub story's caption and check (row 2, no flip) and the journal comment
follow decision A, and `e2e/README.md` follows. `npx vitest run demo/tests/unit/observer.test.ts` passes; `tsc --noEmit`
passes for the root, `e2e` and `demo` projects.

**Part 3.** `Scene.vscodeWindow` and the shared `toasts`/`toastText` are in. The new file
`e2e/tests/cross-client/discard-notices.e2e.ts` (tagged `@exploratory`: run with `GE14_ALL=1 ... --grep "N[1-5] "`):

- N1 (mirror), N2 (editor-only on the hub folder), N3 (clone): `NOTICE_OWNER_DISCARDED_ONE` shows after the owner's stash.
  Pass.
- N4: a clone's own stash shows `NOTICE_STOPPED_SYNCING_ONE`. Pass.
- N5: after a stash under a dirty buffer, VS Code's own "Failed to save ... content of the file is newer" error appears and
  File > Revert File lets the next save succeed (macOS only). **`NOTICE_REVERT_BUFFER` did not show**, only the
  stopped-syncing notice; the scene reports that as a soft failure (`expect.soft`). That is a gap against decision AC for
  the owner to look at (`clone-sync.ts`, `flushNotices`, `batchNotices.revert`).
- Also seen: a mirror window opened on a freshly Joined folder of a `--git track` hub shows "5 files were replaced because
  the project owner's checked-out version changed" at startup, with no hub decision in the status. Not investigated.
- Only the unit tests cover the notices automatically: `vscode-extension-e2e.yml` is `workflow_dispatch` only and
  `continue-on-error: true`, so none of these scenes gates a merge.

**Demo commands (run by hand).** `npm run test:demo`: 20 passed, 1 failed (10.1 min). The failure is E1 for the
`hub-vscode-clone` story, at its last beat `maurice-replies` ("the hub wrote Maurice's reply": Maurice's real VS Code clone
types a reply that never reaches the hub within 30 s). It fails the same way with this plan's demo edits reverted (re-run
twice, the second time on the unmodified `demo/` tree), so this plan did not cause it; the observer, the hub story's
reset beat and every other story (E1 for the other presets, E5 resets, E8 control) pass with the new wording. The
cause is not investigated: it sits in the clone's VS Code typing path, after GS-23's cleanup. `npm run demo:all` was
not run (it plays every story with real windows for about 10 minutes, and `test:demo` already runs each story). The demo
unit test (`observer.test.ts`) runs under `npm test` and passes.

## Deferred to the owner

None. Findings for the owner, not blockers: `NOTICE_REVERT_BUFFER` does not show in N5; `demo` story `hub-vscode-clone`
fails at `maurice-replies` and `src/core/clone/clone-modes.test.ts` / `keystrokes-during-pause.test.ts` have 2 failing
tests, both also on the unmodified integration tip.

## Clears

[GS-26](gs-26-docs.md) (`depends-on: [gs-25a, gs-25b, gs-25c]`) waits for this plan with GS-25a and GS-25c.
