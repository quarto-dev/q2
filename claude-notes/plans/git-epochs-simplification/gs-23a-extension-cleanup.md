---
title: 'GS-23a: Extension cleanup: stop using the old code, then remove it from the extension'
date: 2026-12-01
description: Removes the superseded set, resets, the retire call, the held plumbing, the old per-file machinery the attachment replaced (switchTo inlined, setInert, snapshot, and any survivor of the old catch-up), and every extension and e2e reader of the old registry view, so that the shared package can drop retired, held, and the old actions in GS-23b without breaking the extension or its e2e helpers.
status: done
depends-on: [gs-9, gs-12d, gs-12e, gs-13c2c, gs-14, gs-15, gs-16, gs-17a, gs-17b, gs-18b, gs-18c, gs-22]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-23a"
files: ["crates/quarto-git-epochs/src/registry/doc.rs", "ts-packages/quarto-git-epochs/src/swap.ts", "vscode-sync-experiment/demo/src/demo.ts", "ts-packages/quarto-git-epochs/src/registry.ts", "vscode-sync-experiment/e2e/helpers/registry-dump.ts", "scripts/make-golden.mjs", "vscode-sync-experiment/src/core/clone/gate.ts", "vscode-sync-experiment/src/core/project-sync.ts", "vscode-sync-experiment/src/core/text-binding.ts", "vscode-sync-experiment/src/core/clone/clone-sync.ts", "vscode-sync-experiment/src/core/clone/clone-modes.test.ts", "vscode-sync-experiment/src/core/clone/pointer-writer.ts", "vscode-sync-experiment/src/core/origination/owner-writer.test.ts", "vscode-sync-experiment/src/core/clone/registry-client.ts", "vscode-sync-experiment/src/core/clone/registry-client.test.ts", "vscode-sync-experiment/src/core/clone/clone-harness.ts", "ts-packages/quarto-git-epochs/fixtures/golden/from-hub-run.bin", "ts-packages/quarto-git-epochs/src/notice.test.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-9](gs-09-shared-notices.md), [GS-12d](gs-12d-unclean-start-recovery.md), [GS-12e](gs-12e-mirror-reconcile.md),
[GS-13c-2c](gs-13c2c-auto-revert-setting.md), [GS-14](gs-14-catch-up-merge.md),
[GS-15](gs-15-keystrokes-during-pause.md), [GS-16](gs-16-extension-startup.md), [GS-17a](gs-17a-owner-column.md),
[GS-17b](gs-17b-follower-subscriptions.md), [GS-18b](gs-18b-extension-reevaluation.md),
[GS-18c](gs-18c-generated-scenarios.md), [GS-22](gs-22-rust-cleanup.md) · **Branch:** `gs/23a-extension-cleanup`.
**Split from the earlier GS-23** (decision AH): the order matters. The extension must stop using `registry.retire` and
`RegistryView.retired` before the package drops them, so this plan goes first and
[GS-23b](gs-23b-package-cleanup.md) removes them from `ts-packages/quarto-git-epochs`. This plan waits for GS-22
because it stops the extension from creating a `retired` map: a hub that applied ops to a sidecar without that map would
panic at the `expect` in `crates/quarto-git-epochs/src/registry/doc.rs` (near line 80) until GS-22 removes it. It waits
for GS-18c because the generated scenarios exercise the real clone harness: they must pass before this plan deletes the
machinery they run through, and they run again as this plan's last check on the cleaned code.

**Cut line.** If this plan does not fit one session, cut between **part 1** (the `retired` and `superseded` readers,
`resets`, the retire call, and the e2e helpers: the items from the "Remove the superseded set" item through "The
readers the first inventory missed"), **part 2** (`switchTo` and `setInert`: the first bullet of "The machinery the
attachment replaced"), and **part 3** (the gate's `held` option, `heldPaths()`, and `CloneEvent`'s `held`; the remaining
bullets of that item and the `gate.ts` item). Parts are commits on one branch in that order; do not merge between them.
The cut is a stopping point, not a green landing: GS-23b removes `retired`, `held`, and the old actions from the package,
so it must not start until part 3 is done, and a worker who stops earlier hands the rest to a second session on the same
branch.

## Goal

The twin of [GS-22](gs-22-rust-cleanup.md) for the extension. Remove the old code and its readers per the epic's
[removal inventory](../2026-11-30-git-epochs-simplification.md#removal-inventory), which the reviews extended with the
readers below, including the e2e helpers that read the retired map.

## Checklist

- [x] Re-grep each removed name before deleting it (`retired`, `classify`, `reBaseline`, `retire-create-flip`,
  `stay-live`, `retiredByOther`, `held`, `superseded`, `resets`, `DOC_SUPERSEDED`, `reset`, `discarded`) across
  `ts-packages`, `vscode-sync-experiment` (including `e2e`, `demo`, `stories`), `q2-preview-spa/e2e`, and `hub-client`;
  list any reader not named here in "Notes from the run". Two kinds of hit stay. `ts-packages/quarto-git-epochs/src/swap.ts`
  has 21 `retired` hits (`retiredCap`, `Retired<H>`, `retired(path)`): that is the swap coordinator's retired-handle
  concept. `reset` also names the demo's own concept in `vscode-sync-experiment/demo/src/demo.ts` (the `demo reset`
  comment near line 3 and the `reset()` method), `demo/src/cli.ts` (the `reset` command near lines 89 to 95), and
  `demo/tests/e2e/demo.e2e.ts` (near lines 95 and 112, the E5 reset test and the `reset` event of source `demo`).
- [x] **The machinery the attachment replaced.** Re-grep each name and confirm no caller remains before deleting it
  (GS-12a, GS-12c, GS-12e, GS-13a, and GS-16 migrated the callers; a survivor is a bug in an earlier plan, so list it in
  "Notes from the run" and fix it here):
  - `switchTo` and `setInert` are still used after GS-12a and GS-12e (GS-12a's `Attachments` calls `switchTo`, and the
    mirror host of GS-12e implements it), so this plan **inlines** `switchTo` into `Attachments.attach` (the moved
    message on the old document, untrack, track) and deletes the `CloneHost.switchTo` member and its implementation in
    `cloneHost()` (`project-sync.ts`) and in the mirror host. It removes `setInert` from `AttachHost`, from `attach`
    and `detach`, and from `BufferBinding.setInert` (`host.ts`) with the text binding's inert flag it set
    (`text-binding.ts`), for clone and mirror hosts alike. The `inert()` bind hook of GS-13c-2a is the one bind hook in
    the end state; keep it. After this item the second flag (`setInert`) no longer exists.
  - `snapshot` (the map and its reads in `decide`) with `snapshotAtTrigger` (below). Line numbers have moved since
    GS-12a; re-grep. (`genOf` is not in this list: GS-12a owns it and GS-18b removes its last reads.)
  - Survivors of the old catch-up and the four old disk-to-document functions: the `CloneHost.mergeDiskIntoDoc` member,
    `onDocChange`, `onDiskChange`, `writeDoc`, `noteWritten`, `lastWritten`, and `ownWrites`. The functions that exist
    now are `mergeDisk` and `reconcile` (GS-12c); the catch-up call belongs to GS-14. GS-12c and GS-12e delete most of
    the old ones; this item removes whatever the greps still find. The gate's `isOwnWrite` callback stays (GS-12c
    keeps it).
  - The old `startupDecision` and its pure helper stay: GS-23b removes them from the package.
  - **`CloneSync.blobs` stays.** It is not attachment state: it is the cache of the participating tree at the last
    decision that `isTracked`, `adopt`, `maybeReattach`, `useMyCheckout`, `decide`'s tree scan, and the repair guard's HEAD
    blob read (GS-12a keeps it). Do not delete it with the per-file containers, and keep its comment that says so.
- [x] Remove the superseded set in `clone-sync.ts` (filled near lines 469 and 638; read near lines 111 and 121) and the
  `clone-modes.test.ts` expectations: the "1 superseded" status (near lines 258 to 264; GS-18b already
  changed it), `registryView().retired` (near line 250), "never a retired one" (near line 269), and the `held`,
  `retired`, `reset` event assertions that survive GS-13a (GS-13a owns the assertions near lines 345 to 356; this item
  removes only the `held`, `reset`, and `retired` event assertions that remain).
- [x] `resets` in `pointer-writer.ts` and `origination/owner-writer.ts` (near lines 4 and 43), its producer in
  `clone-sync.ts` (near line 483, which also carries the numeric `discarded`), and the tests that name it. **This plan
  does not delete the owner test** `owner-writer.test.ts` near line 191 ("reset --hard after a browser edit makes a new
  doc from disk, retires the old entry..."): GS-13a skips it with `it.skip` until GS-17a, and GS-17a re-enables it
  rewritten as R2 (the owner's row 6 flips, and an owner's row 2 is an ordinary edit with the marker), so by the time
  this plan runs it is a live test of the new behavior. Remove from it only what the removals above break (a `resets`
  expectation, a `retired` read), and grep that it contains no `retire` call.
- [x] The retire call, `retired: {}` creation, and the default view in `registry-client.ts` (near lines 60, 143, and 162
  to 164) and its tests (`registry-client.test.ts` near lines 38 to 81, which also creates a sidecar with
  `retired: {}` near line 61); `OtherPeer.retire` in `clone-harness.ts` (near lines 68 to 71); `retired: {}` in
  `origination/originate.ts` (near line 119); the extension-side `arrival.test.ts` step 2 retire cases (near lines 63 to
  72).
- [x] **The package edit this plan makes, and only this one:** in `ts-packages/quarto-git-epochs/src/registry.ts` make
  the `Sidecar` type's `retired` field optional and have `readRetired` read an absent map as empty (`d.retired ?? {}`).
  Without it, the extension cannot stop creating the map while the type still requires it, and `viewOf` would throw on
  a sidecar that a hub or the extension created without one. GS-23b deletes the field, `readRetired`, and the
  `retired = {}` in `createSidecar` (near lines 42 to 47 of the same file).
- [x] **The e2e helpers that read the retired map**, so the `-p e2e` typecheck and the e2e suites survive GS-23b:
  `vscode-sync-experiment/e2e/helpers/registry-dump.ts` (the `readRetired` import near line 10, the `retired` field of
  the dump near line 18, and its construction near line 33) drops the field;
  `cross-client/registry-crosscheck.e2e.ts` (the `expect(dump.retired).toEqual([])` near line 50, and the manifest
  entry `{ entries, retired: [] }` it writes for `from-hub-run.bin` near line 69) drops the `retired` expectation, and
  the manifest entry it writes becomes `{ entries }`; **this plan owns both lines of that file**, and GS-24 does not edit
  it; and `cross-client/hub-demo.e2e.ts` H5 (near lines 159 to 167: the poll for a retired entry near
  line 161 and the clone "staying in the retired doc" near line 167) asserts what decision A says instead: the
  pointer `files[path]` in the index is unchanged after the discard. That assertion needs a reader that the helpers
  lack (`registry-dump.ts` reads the sidecar through a raw `Repo` and never the index's `files` map), so this plan adds
  `pointerDocId(wsUrl: string, indexDocId: string, rel: string): Promise<string | undefined>` to
  `e2e/helpers/registry-dump.ts`: it opens the index through the same raw `Repo` (`findDoc<IndexDocument>`) and returns
  `index.doc().files?.[rel]`. GS-25b and GS-25c (both in the closure of this plan through GS-24) use it. GS-25b audits the rest of H5 and the other hub
  e2e expectations; this plan only removes the readers that would stop compiling or never pass.
- [x] `gate.ts` (the `diskDiffersFromSynced` option near lines 14 and 41, the initial `held` near line 36, `heldPaths()`
  near lines 92 to 94); `clone-sync.ts` (`snapshotAtTrigger`, near lines 251 and 307 to 326); the retire branch of `enact`;
  `CloneEvent` loses `held`, `reset`, and `retired` (it already gained `seeded` and `discarded` in GS-17a).
- [x] The readers the first inventory missed: the quick pick "your doc was superseded" in `extension.ts` (near line 327),
  the superseded handling in `project-sync.ts` (near lines 299 and 303), the `registryView` default
  `{ entries, retired: [] }` in `project-sync.ts` (near line 310) and every `RegistryView.retired` consumer, and the
  comment about `held` in `project-sync.ts` (near line 635). `DOC_SUPERSEDED` has no reader besides its definition and
  `notice.test.ts` (near line 95); leave the constant for GS-23b.
- [x] The TypeScript fixture tests that live in the extension skip the rows whose op or action the package still has
  until GS-23b; none is needed here.
- [x] Gate: `npx vitest run` and `npm run typecheck` in `vscode-sync-experiment`. The typecheck runs `tsc --noEmit`,
  `tsc --noEmit -p e2e`, and `tsc --noEmit -p demo`, so all three projects must be green. The extension and its e2e
  helpers no longer import `retire` or `readRetired`, or read `retired`, `held`, or `reset`. Run GS-18c's seed list
  once more on the cleaned code (the generated scenarios are the check that the deletions removed no behavior).

## Out of scope

The shared package (GS-23b), the shared fixture data and `scripts/make-golden.mjs` (GS-24), the rest of the e2e and demo expectations (GS-25a to
GS-25c), the READMEs (GS-26).

## Notes from the run

Done in one session as one commit (the cut line was not needed).

- **Inlined `switchTo`.** `AttachHost` and `CloneHost` gain `sendMoved`, `untrack`, `track` (and `AttachHost.handleOf`);
  `Attachments.follow` does the moved message, untrack, track when the document differs. `ProjectSync.track` and
  `untrack` became non-private for the clone host; the private `switchTrack` stays because the hub swap's `rebind` uses it.
- **`setInert` is gone** from `AttachHost`, `BufferBinding`, `Binding`, the fake buffers, and the text binding (the
  `inert` flag; `inertHook` is the only source). Its `applyRemote()` on un-inert is gone with it; no test needed it.
- **Gate.** `diskDiffersFromSynced` is optional in the package controller, so the extension simply stops passing it.
  `DecisionAction.held: []` and `GateState.held` stay because the package types still require them (GS-23b).
- **`enactLegacy`** lost the `stay-live`, `re-baseline`, and `retire-create-flip` cases and `attachedClean`;
  `retiredByOther` is no longer passed to `arrive`. `registryView()`'s default `{ entries, retired: [] }` stays only
  because the `RegistryView` type requires the field until GS-23b.
- **Survivors found by the re-grep:** none of the old catch-up functions (`mergeDiskIntoDoc`, `onDocChange`, `onDiskChange`,
  `noteWritten`, `lastWritten`, `ownWrites`) remain; `writeDoc` remains as the `ReconcileHost`/`IntentWriter` member
  (GS-12c). `snapshot` map went with `snapshotAtTrigger`. `CloneSync.blobs` kept.
- **Hub e2e H5** now asserts the pointer is unchanged via the new `pointerDocId` helper; its "clone stays in the retired
  doc" line is removed (GS-25b audits the rest). `registry-crosscheck.e2e.ts` writes `{ entries }`.
- **Package edit:** `Sidecar.retired` optional; `retire` and `readRetired` tolerate its absence; `registry.test.ts`'s helper
  uses `??=`.
- **Evidence.** `npm run typecheck` (all three projects) green; `npx vitest run` in `vscode-sync-experiment`: 764 passed,
  2 failed. The two failures are in `keystrokes-during-pause.test.ts` ("a clean row 1 reload is spliced...", "a dirty
  buffer under a row 5...") and **fail identically at the plan's base commit `c84b7a3a3`** (checked in a scratch worktree
  with this tree's `node_modules`), so they predate this plan; flagged for the owner. The generated scenarios (GS-18c) are
  part of that run and pass. `ts-packages/quarto-git-epochs`: `tsc` clean, 520 passed. `cargo xtask lint` clean. No
  snapshot files changed. No user-visible command to run: the change is internal to the extension (the e2e suites are
  expected red until GS-25).



## Clears

[GS-23b](gs-23b-package-cleanup.md) can start (its `depends-on` is `[gs-23a]`).
