---
title: 'GS-23b: Shared package cleanup: remove the old registry, classify, arrival, and controller code'
date: 2026-12-01
description: Removes retire, the retired checks, the Sidecar retired field, readRetired, classify, arrival steps 2a and 2b and their actions, the old startupDecision, the old pure repair, the controller's held set, and DOC_SUPERSEDED from ts-packages/quarto-git-epochs once the extension and its e2e helpers no longer use them. The vocabulary and its fixture-test event list wait for GS-24.
status: done
depends-on: [gs-23a]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-23b"
files: ["scripts/make-golden.mjs", "ts-packages/quarto-git-epochs/scripts/make-golden.mjs", "ts-packages/quarto-git-epochs/src/classify.ts", "ts-packages/quarto-git-epochs/src/classify.test.ts", "ts-packages/quarto-git-epochs/src/arrival.ts", "ts-packages/quarto-git-epochs/src/controller.ts", "vscode-sync-experiment/src/core/clone/gate.ts", "ts-packages/quarto-git-epochs/src/startup.ts", "ts-packages/quarto-git-epochs/src/startup.test.ts", "ts-packages/quarto-git-epochs/src/vocabulary.ts", "ts-packages/quarto-git-epochs/fixtures/vocabulary.json", "ts-packages/quarto-git-epochs/src/notices.ts", "ts-packages/quarto-git-epochs/src/notice.test.ts", "ts-packages/quarto-git-epochs/src/scenarios.test.ts", "ts-packages/quarto-git-epochs/src/registry-concurrency.test.ts", "ts-packages/quarto-git-epochs/src/fixtures.test.ts", "ts-packages/quarto-git-epochs/src/controller.test.ts", "ts-packages/quarto-git-epochs/fixtures/golden/retire.bin"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-23a](gs-23a-extension-cleanup.md) · **Branch:** `gs/23b-package-cleanup`. **Split from the earlier GS-23** (decision AH).

## Goal

The extension and its e2e helpers no longer reach the old code. Remove it from the package, with its tests, per the
epic's [removal inventory](../2026-11-30-git-epochs-simplification.md#removal-inventory).

## Checklist

- [x] Re-grep each removed name before deleting it, as in GS-23a, and list any new reader in "Notes from the run".
  `readRetired` in particular: GS-23a edited the only readers outside the package (`e2e/helpers/registry-dump.ts` and
  its callers), so it is removed here. If the re-grep finds another reader, leave `readRetired` exported (returning
  an empty list for an absent map), say so in "Notes from the run", and let GS-24 remove it.
- [x] `ts-packages/quarto-git-epochs`: delete `classify.ts` and `classify.test.ts`; simplify `arrival.ts` and
  `registry.ts`: retire, the retired checks, the three actions, the input, the `Sidecar.retired` field (GS-23a made it
  optional), `readRetired` and the `retired` member that `viewOf` builds, and the `retired = {}` that `createSidecar`
  creates (near lines 42 to 47), and the old pure `repair` (near line 118), which GS-18b replaced by `repairAttached`
  and left without a caller; remove the controller's held set and its
  option (`GateState.held` is in `controller.ts` near lines 36 to 43; `gate.ts` is the extension's and GS-23a changed it);
  remove the old `startupDecision` (`startup.ts` near line 25) with the version 1 record shape it took and its tests in
  `startup.test.ts`: GS-16 calls GS-3b's `startupInputs` instead, which stays, so re-grep for callers first; **leave `reset`, `retired`, and `held` in `vocabulary.ts`** until GS-24
  removes them from both languages and `vocabulary.json` in one commit (the exact-equality vocabulary tests); remove
  `DOC_SUPERSEDED` from `notices.ts` and its pin in `notice.test.ts` (near line 95); `scenarios.test.ts` runs through
  `decide` only.
- [x] The package's own tests: `registry-concurrency.test.ts` (near lines 9 to 59, the `retired` map), `fixtures.test.ts`
  (the golden decode test near lines 116 to 128 builds `{ entries: dump('entries'), retired: dump('retired') }` and
  compares it with `toEqual(expected)`, and `dump('retired')` throws when a document has no `retired` map: change it to
  compare only `entries` (`expect({ entries: dump('entries') }).toEqual({ entries: expected.entries })`), so any golden
  passes with or without the map; the manifest's `retired` members and the documents that carry the map are GS-24's;
  **do not edit the event list near lines 21 to 23**: it
  checks the vocabulary, `held`, `reset`, and `retired` stay in `vocabulary.ts` until GS-24, and GS-24 changes the list
  with the vocabulary in one commit),
  `controller.test.ts` (near lines 61, 91, 103 to 107, and 123, `held`), `arrival.test.ts` (near line 16, `discarded`),
  `registry.test.ts` (the `readRetired` import near line 20, and near lines 44, 115, 159 to 161, and 176 to 188, which
  build documents with `retire`; GS-24 regenerates the goldens that depend on them).
- [x] **`scripts/make-golden.mjs`** (`ts-packages/quarto-git-epochs/scripts/make-golden.mjs`; the removal inventory placed it
  at the repository root by mistake). It imports only `@automerge/automerge`, builds its documents with its own `put` and
  `del` helpers, and never calls the package's `retire` or `readRetired`, so the slimmer package does not break it:
  **this plan makes no edit to it.** GS-24 owns every edit (the `retired` map in `base()` near line 16, the `retire.bin`
  builder near line 41, the manifest write near line 70, and keeping the manifest entries the script does not write).
  Confirm with a grep that nothing in the script imports a name this plan removes, and list the result in "Notes from
  the run".
- [x] The TypeScript fixture tests skip the rows whose op or action the package no longer has, through one skip list with
  a comment naming GS-24, which deletes the rows and the list. The skip list also covers rows that only carry a
  `retired: []` expectation (22 hits), which the first draft of the rule missed. GS-22 does the same for Rust, and either
  may land first.
- [x] Gate: `npx vitest run` and `npm run typecheck` in `ts-packages/quarto-git-epochs`, and `npx vitest run` and
  `npm run typecheck` in `vscode-sync-experiment`. The second typecheck runs `tsc --noEmit`, `tsc --noEmit -p e2e`, and
  `tsc --noEmit -p demo`, so the e2e helpers GS-23a edited and the demo (whose readers of the route's `discarded` and
  `step` GS-8 already updated) must all compile against the slimmer package.

## Out of scope

The shared fixture data (GS-24), the e2e and demo expectations (GS-25a to GS-25c), the README (GS-26).

## Notes from the run

- **Re-grep.** No reader of `readRetired`, `retire`, the old `repair`, `startupDecision`, `classify`, or `DOC_SUPERSEDED`
  remains outside the package. `readRetired` is removed. The one new reader found is the extension's
  `CloneSync.arriveFile`, which still calls the old `arrive()` from `reevaluate` (a document that lost the canonical tie).
  So `arrive()` and its steps 1, 3, 4, and 5 stay, and only steps 2a and 2b, their three actions (`re-baseline`,
  `retire-create-flip`, `stay-live`), the `retiredByOther` input, and `discarded` go. Nothing in `enactLegacy` handled
  those actions.
- **Beyond the plan's list.** Removing the controller's `held` also removed `DecisionAction.held` (its one writer
  in `clone-sync.ts` passed `held: []`), and removing `RegistryView.retired` touched `registry-client.ts` and
  `project-sync.ts`, which built an empty view with a `retired: []` member. Each is a one-token edit; typecheck found
  them. The old `StartupRecord`, `StartupInput`, `StartupCase`, `FileStartup`, and `StartupPlan` types went with
  `startupDecision`; `startup.test.ts` held only its tests and is deleted. `startup.json` stays (GS-24).
- **`scenarios.test.ts`** now takes its verdict from `decide`: `commit` when every changed file lands on row 3 or 4 (or is
  no candidate), `checkout` otherwise. All scenarios pass unchanged.
- **Skip lists** (each names GS-24, which deletes the rows and the list): `registry.test.ts` skips rows with op `retire`
  or `repair` and rows whose input has a non-empty `retired`; `arrival.test.ts` skips rows that expect step 2a or 2b
  or carry `retiredByOther`.
- **`make-golden.mjs`** (`ts-packages/quarto-git-epochs/scripts/`): imports only `@automerge/automerge`, `node:fs`,
  `node:path`, and `node:url`; no removed name. No edit. There is no `scripts/make-golden.mjs` at the root.
- **Left for GS-24:** `retire.bin` and the `retired` members of the manifest and documents; `reset`, `retired`, and
  `held` in `vocabulary.ts`; the fixture rows named above. The README's `startupDecision` row is GS-26's.
- **Gate.** `npx vitest run` in the package: 19 files, 475 passed, 87 skipped (the skips are the fixture rows above plus
  the existing peer scenarios). `npm run typecheck` in both packages passes, including `-p e2e` and `-p demo`.
  `npx vitest run` in `vscode-sync-experiment`: 764 passed, 2 failed. The two failures,
  `keystrokes-during-pause.test.ts` ("a clean row 1 reload is spliced ..." and "a dirty buffer under a row 5 ..."), fail
  the same way on the base commit `24092acd4` (checked by running that file there), so this plan did not cause them.

## Clears

[GS-24](gs-24-fixtures-cleanup.md) waits for this plan and GS-22.
