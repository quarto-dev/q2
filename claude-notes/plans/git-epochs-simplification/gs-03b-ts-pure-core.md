---
title: 'GS-3b: TypeScript pure core: decide, arrivalCase, startupInputs and the record type, the registry functions, and the replay'
date: 2026-12-01
description: 'Adds the per-file decision, the arrival case, the startup inputs over a version 2 record, the attach-aware registry functions (a relabel that returns the registered generation, repair by attach blob, re-evaluation), and a reflog-only replay peer to the TypeScript package beside the old classifier, tested against the GS-1 fixtures, so the two implementations agree.'
status: done
depends-on: [gs-3a]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-3b"
files: ["ts-packages/quarto-git-epochs/src/arrival.ts", "ts-packages/quarto-git-epochs/src/startup.ts", "ts-packages/quarto-git-epochs/src/classify.ts", "ts-packages/quarto-git-epochs/src/scenarios.test.ts", "vscode-sync-experiment/src/core/clone/record.ts", "ts-packages/quarto-git-epochs/fixtures/scenarios/stash-and-pop.json"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-3a](gs-03a-ts-baseline-key.md)
(and through it [GS-1](gs-01-fixtures.md)) · **Branch:** `gs/3b-ts-pure-core`. **Split from the earlier GS-3** (decision
BC): the baseline key is [GS-3a](gs-03a-ts-baseline-key.md). [GS-3c](gs-03c-ts-reference-model.md) builds the
executable reference model on top of these functions.

**Cut line.** The plan adds five modules (`decide.ts`, `arrival.ts`'s `arrivalCase`, `startup.ts`, `registry.ts`'s
attach-aware functions, and the replay) and four test files. If it does not fit one session, cut between **part A**
(`decide.ts`, `arrivalCase`, and `relabel`, with `decide.test.ts`, `arrival-case.test.ts`, and `registry-attach.test.ts`) and
**part B** (`startup.ts` with the record type and `startupInputs`, `startup-inputs.test.ts`, and the replay). Each part
ends green and merges on its own, because nothing outside this plan calls either yet.

## Goal

The TypeScript pure core, in `ts-packages/quarto-git-epochs/src/`. Its source is the contract's [decision
table](../../designs/git-epoch-registry-contract.md#the-table) and [GS-1](gs-01-fixtures.md)'s fixtures, in particular the
per-row table of actions and events in GS-1's "Decide rows"; it reads no Rust code, and the Rust implementation
([GS-2](gs-02-rust-pure-core.md), which is not in this plan's closure) reads the same fixtures. The Rust crate has no
startup module (decision BA). The old `classify.ts`, `arrival.ts`'s `arrive`, and `startupDecision` stay until GS-23b,
because the extension calls them.

## Tests first

- [x] Tests that read `decide.json`, `arrival-cases.json`, `startup-decide.json`, `plain-commits.json`, and
  `registry-attach.json` (the `baseline.json` and `baseline-key.json` rows are GS-3a's), one vitest file per module
  (`decide.test.ts`, `arrival-case.test.ts`, `startup-inputs.test.ts`, `registry-attach.test.ts`). They fail because
  the functions do not exist.
- [x] `startup-inputs.test.ts` also covers `isValidEntry` (a detached entry with `doc: null` is valid; an `attached` or
  `removed` entry with a null or missing `doc` is not) and the two `doc: null` rows that GS-1 adds to
  `startup-decide.json`.
- [x] The replay (below), in a new `src/replay.test.ts` with its own `runReplay`, which fails because `runReplay` does
  not exist. It does not edit `scenarios.test.ts` or its `runScenario`.
- [x] `decide.test.ts` includes the `stayDetached` rows that GS-1 adds to `decide.json` (a detached file with an unchanged
  blob is not a candidate; a detached file whose blob changed is decided like a file with no usable baseline; a clean
  detached file at a second decision stays quiet, so no row 2 repeats).

## Checklist

- [x] `src/decide.ts` (new), the contract's row order, and the actions and events of GS-1's per-row table, including `arriveIfCanonicalElsewhere` for
  row 4 (true exactly when `diskEqBlob` is true) and the `stayDetached` input (decision BN):

  ```ts
  export type DecideAction = 'ordinary-sync' | 'relabel' | 'arrive' | 'detach-notice' | 'create-flip-seeded' | 'detach-ask';
  export interface DecideInput {
    peer: 'hub' | 'extension';
    role: 'owner' | 'clone';
    policy?: 'WriteBack' | 'ReadOnly';
    jj?: boolean;
    blobChanged: boolean;
    plainCommits: boolean;
    diskEqSynced: boolean;
    diskEqBlob: boolean;
    /** True when `state === 'detached'` and the blob is unchanged. The hub has no detached state: its rows carry false. */
    stayDetached: boolean;
  }
  export interface DecideOutput { row: 1 | 2 | 3 | 4 | 5 | 6; action: DecideAction; event?: EventKind; arriveIfCanonicalElsewhere?: boolean }
  /** `null` when the file is not a candidate (the fixtures' row `-`). */
  export function decide(input: DecideInput): DecideOutput | null;
  /** True when the reflog span is non-empty and every subject starts with `commit:`, `commit (amend):`, or `commit (initial):`. */
  export function plainCommits(reflog: readonly string[] | null): boolean;
  ```

  `stayDetached` is checked before any row: a detached file with an unchanged blob is not a candidate, so `decide`
  returns `null` (row `-`). Without it, `detach()` nulls the baseline (`diskEqSynced` is false), a clean detached file
  would take row 2 with its notice at every later decision, and a detached peer's own commit would relabel the shared
  document. A detached file whose blob changed has `stayDetached` false and a null baseline, so it is decided like a
  file with no usable baseline; `decide` stays pure and the rule that a relabel (rows 3 and 4) never applies to a
  detached attachment is GS-13a's `enact`, which has the attachment (a detached attachment has `gen` null and nothing to
  relabel). Every other row is unchanged. The first matching row wins (the contract's order). `plainCommits` reads `plain-commits.json` (a `commit (merge)`,
  `commit (cherry-pick)`, or `commit (revert)` subject is not plain; a `null` or empty span is false).
- [x] `src/arrival.ts`: `arrivalCase(input: ArrivalCaseInput): { case: 'create' | 'attach' | 'join'; action: string; event?: EventKind }`,
  reading `arrival-cases.json` (decision X): `ArrivalCaseInput` is `{ peer, role, policy?, kind: 'text' | 'binary',
  disk, doc?, attached: 'none' | 'canonical' | 'other', canonicalUnavailable?, liveUnderOtherPath?, caseCollision? }`.
  The old `arrive` and its steps stay. `arrivalCase` has one consumer: GS-13a's `enact` calls it, so
  the function is not dead code between this plan and GS-13a.
- [x] `src/startup.ts`: the **version 2 record type** and the pure per-file inputs. The old `StartupRecord` (near
  lines 4 to 8) and `startupDecision` stay for the extension until GS-23b, so the new type has a new name:

  ```ts
  export interface RecordEntry {
    /** Null only in state `detached` (decision BQ): decided at this blob with nothing shared to attach to. */
    doc: string | null;
    blob: string | null;
    gen: number | null;
    state: 'attached' | 'detached' | 'removed';
    baseline: { key: string; heads: string[] } | null;   // heads are the UrlHeads strings; GS-12a's record.ts casts them
    pending: { key: string; heads: string[] } | null;
  }
  export interface RecordV2 { head: string; clean: boolean; files: Record<string, RecordEntry> }
  /** The loader's per-entry check: the field shapes, and `doc` non-null unless `state === 'detached'`. */
  export function isValidEntry(e: unknown): e is RecordEntry;
  export interface StartupFileInput { blobChanged: boolean; baseline: 'use' | 'none'; stayDetached: boolean }
  /** `blobs` is HEAD's path-to-blob map now. `checks[path].headsKnown`: the I/O layer found the baseline's heads in the document's history. */
  export function startupInputs(
    record: RecordV2 | null,
    blobs: Record<string, string>,
    checks: Record<string, { headsKnown: boolean }>,
  ): { recordedHead: string | null; files: Record<string, StartupFileInput> };
  ```

  `blobChanged` is true when the file has no entry or its entry's `blob` is `null` or differs from `blobs[path]`;
  `baseline` is `'use'` only when the entry has a baseline and `checks[path].headsKnown`; `stayDetached` is `state ===
  'detached' && !blobChanged`. A corrupt record and a version 1 record are the I/O layer's concern and arrive as
  `null` (the fixture's `"v1"` and `null` rows both map to `null` in the test). `recordedHead` is the record's `head`
  (null for no record), which the caller needs for `plainCommits`. The function takes no `head` argument: the caller
  already holds HEAD's id, and the per-file inputs read only `blobs`. The function takes **no** attach map and **no**
  `docMatches` (decision BB: a baseline is a field of the entry that names the document). GS-1's fixture is an
  abstraction of this type, not the type itself, and the test maps a fixture row onto it field by field: a fixture
  `baseline: { key, headsKnown }` becomes the entry's `baseline: { key, heads: ['h1'] }` (the heads value is a
  placeholder, because the pure function never reads it) together with `checks[path] = { headsKnown }`; a `null`
  baseline stays `null` and gets no check; the fixture's `doc`, `blob`, `gen`, and `state` copy across, `pending` is
  `null`, and the record's `clean` is `true` (the pure function never reads it; the fixture has no such field). `record.ts` (GS-12a) reads and writes `RecordV2`, and its loader calls `isValidEntry` on each entry and drops an
  entry that fails it (an entry with a null `doc` outside state `detached` is corrupt; the file then has no entry and
  is decided as new). `isValidEntry` is pure and lives here so the rule has one home and a test beside the other pure
  functions. `startupInputs` reads a detached entry with `doc: null` like any detached entry: `stayDetached` is true
  while its blob is unchanged, and `baseline` is `'none'` (it has no baseline).
- [x] `src/registry.ts`: the attach-aware functions.

  ```ts
  /** A key's registration plan: nothing unless the key is gone, not retired, and `attachBlob` equals `currentBlob` (decision P). */
  export function repairAttached(
    view: RegistryView,
    a: { path: string; attachBlob: string | null; currentBlob: string; doc: string; generation: number },
  ): Entry | null;
  /** True only for a document registered at `(path, blob)` that lost the canonical tie. */
  export function needsReevaluation(view: RegistryView, a: { path: string; attachedDoc: string; blob: string }): boolean;
  /**
   * The relabel (decision AD), now returning the generation it registered, so the caller can update its attachment
   * (`relabeled(rel, blob, gen)`, GS-12a). The document's own generation is kept only when no other live document is
   * registered at `(path, newBlob)`; otherwise, and for a document with no entry under `oldBlob`, `max + 1` over the path.
   * The one no-op is `oldBlob === newBlob` for a document that already has its entry there (`registeredGen` is that
   * entry's generation); a document with no entry at all is registered at `max + 1`, equal blobs or not.
   */
  export function relabel(
    d: A.Doc<Sidecar>,
    a: { path: string; oldBlob: string; newBlob: string; doc: string },
  ): { doc: A.Doc<Sidecar>; registeredGen: number };
  ```

  `moveForward(d, a)` (near lines 87 to 101) becomes `relabel(d, a).doc`, so the existing `RegistryClient.moveForward`
  (`clone/registry-client.ts` near line 158) picks up the new rule; **its return value changes to the registered
  generation in GS-13a**, not here (this plan edits no extension file). When `oldBlob === newBlob` and the document has its entry at that blob, nothing changes and
  `registeredGen` is that entry's generation; when it has no entry at that blob, the general rule registers it at
  `max + 1` (the document is then registered where it is attached, as repair would register it). Both are read by the `op: "relabel"`,
  `"repair"`, and `"needsReevaluation"` rows of `registry-attach.json`, which also pin that the attach entry's
  generation equals `registeredGen`. The old `repair` (near line 118) stays until GS-23b. The contract's module map names `repairAttached` (Rust `plan_repair_attached`) as the repair, and notes that `relabel` returns `{ doc, registeredGen }`.
- [x] `src/vocabulary.ts`: `discarded` was added to the event list in GS-1; confirm it is there (the change-message
  constant `DISCARD_CHANGE_MESSAGE` is GS-9's, and nothing in this plan reads it). Export from `src/index.ts` (the browser-safe root): `decide`,
  `plainCommits`, `arrivalCase`, `startupInputs` and the record types, and the registry functions (the `export *` lines
  for `arrival`, `registry`, and `startup` already cover the last three; add `export * from './decide.js'`). `baselineKey` and
  `diskEqSynced` stay in `./baseline` (GS-3a).
- [x] **The replay** (`src/replay.test.ts`, with `runReplay(s)`; a separate function, not an edit of `runScenario`,
  because the old runner skips a step whose HEAD and reflog are unchanged, fills its `synced` map with every tracked
  path's disk after each decision, and compares a verdict, which are different meanings from the ones below): runs every
  scenario that declares **no** `peers` field through `decide` and checks each step's `expect.rows`; it skips every
  scenario that declares `peers`, because GS-6a-1 and GS-13a add `peers` and `sync` steps that this replay does not
  interpret. The **peer model** is a reflog-only simulation of an extension **owner** (the row numbers do not depend on
  the role; an owner never detaches, so the model needs no detached state): per tracked path it keeps `appliedBlob` (the
  blob at which a row was last applied; a path with no entry has `blobChanged` true) and `synced` (`baselineKey` of the
  disk the last decision left in agreement with the document). The existing maps near lines 25 to 49 of
  `scenarios.test.ts` (`synced`, `lastBlobs`) are the seed, copied, not shared.
  After **every** git step the replay runs `decide` for each path in HEAD's tree with `blobChanged = headBlob !== appliedBlob`,
  `diskEqSynced = baselineKey(disk, binary) === synced`, `diskEqBlob = baselineKey(disk, binary) === baselineKey(blobBytes, binary)`
  (`binary` from the `writeBinary` set, as in GS-3a), and `plainCommits(reflog subjects since the previous step)`; it
  compares `String(row)` with the step's `expect.rows[path]` for the paths the step lists (`"-"` means not a candidate:
  `decide` returned `null`; a tracked path the step does not list is not asserted). A path that has left HEAD's tree
  loses its `appliedBlob` and `synced` (git removed the file, so its attachment is gone); it returns, if it does, as a
  path with no entry. A step that leaves a state marker (a stopped rebase: `probe.cheapState().markers` is non-empty)
  runs no decision, as the gate would hold, and has no `expect.rows`. Then it applies the row: rows 3, 4, 5, and 6 set
  `appliedBlob = headBlob`, and every row sets `synced = key(disk)` (a row 1 merges the disk, a row 2 discards into the
  disk's text, which is the document's after the owner's merge, and a row 6 creates a document from the disk).
  **`stash pop` is simulated by the ordinary step:** it leaves no reflog entry, so the gate would not fire, but the
  replay decides after every git step on purpose; the replay checks the table, not the gate (the index trigger is
  GS-19b's). The `stash-and-pop.json` scenario therefore gives row 2 at the `stash` and row 1 at the `pop`. A `write`
  step sets `synced` (the peer saw its own write, as the runner does today).
- [x] Gate: `npx vitest run` and `npm run typecheck` in `ts-packages/quarto-git-epochs`.

## Out of scope

Calling any of it from the extension (GS-13a and later; `enact` calls `arrivalCase`, and `decide` consumes
`stayDetached`, in GS-13a). The executable reference model that exercises these functions (GS-3c). `RegistryClient.moveForward` returning the generation
(GS-13a). Removing `classify.ts`, `arrive`, `startupDecision`, and `repair` (GS-23b).

## Notes from the run

Both parts ran in one session; gate: `npx vitest run` (19 files, 422 passed, 4 skipped) and `npm run typecheck` in
`ts-packages/quarto-git-epochs`. The tests were written first and failed because the functions did not exist.

- **Fixture fix (GS-1's file).** `registry-attach.json` rows `reevaluate-lost-tie` and `reevaluate-won-tie` had their
  generations swapped: the contract makes the lowest generation canonical, so the document at gen 0 wins. The ids and
  `expected` values stay; the `entries` generations were swapped. GS-2 (Rust) reads the same rows and needs no change.
- **`ArrivalCaseInput`** also carries `forkSyncs?` (the fixture's `fork-no-history-fallback` row needs it).
- **ReadOnly differing disk** gives `create` / `create-from-disk-unregistered` with no event, per `arrival-cases.json`
  (the old `arrive` says `create-from-disk` / `seeded`; it stays for the extension until GS-23b).
- **`needsReevaluation`** is false for a retired document, since a retired entry is never canonical.
- **`moveForward`** stays as `relabel(d, a).doc`; `registryClient.moveForward` returning the generation is GS-13a's.
- **Replay:** `replay.test.ts` simulates an extension owner; rows 3 to 6 set `appliedBlob`, every candidate row sets
  `synced`. All 9 scenarios without `peers` assert their `expect.rows`; scenarios with `peers` are skipped.
- **End to end:** no user-visible surface; nothing calls these functions yet (GS-13a does).

## Clears

[GS-12a](gs-12a-extension-baseline.md) and [GS-3c](gs-03c-ts-reference-model.md) can start. GS-13a also needs GS-4,
GS-12a, GS-12b, and GS-20a.
