---
title: 'GS-13a: Extension clone peer uses decide (V5): rows 1 to 6 on attachments, the arrival disk guard'
date: 2026-12-01
description: 'Replaces the clone peer''s classify-and-arrive path in clone-sync.ts with one decide call per candidate file read from the attachment store, so git switch -c with an unsaved buffer no longer retires the shared document, row 4 arrives only when the disk equals the blob, every arrival ends in attach(), an arrival re-reads the disk before it writes or registers anything, and the decision''s per-file row is exposed to the scenario runner.'
status: done
depends-on: [gs-3b, gs-4, gs-12a, gs-12b, gs-20a]
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-13a"
files: ["vscode-sync-experiment/src/core/clone/clone-sync.ts", "claude-notes/plans/git-epochs-simplification-repros/clone-v3-v4-v5.test.ts.txt", "vscode-sync-experiment/src/core/origination/owner-writer.test.ts", "vscode-sync-experiment/src/core/project-sync.ts", "vscode-sync-experiment/src/core/clone/git-fixtures.ts", "vscode-sync-experiment/src/core/clone/clone-harness.ts", "ts-packages/quarto-git-epochs/fixtures/scenarios/stash-and-pop.json"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-3b](gs-03b-ts-pure-core.md), [GS-4](gs-04-ts-scenario-runner.md), [GS-12a](gs-12a-extension-baseline.md) (the
`Attachment` store, `attach`, `detach`, `relabeled`, `markRemoved`, record version 2),
[GS-12b](gs-12b-bound-save-baseline.md), [GS-20a](gs-20a-participation-ts.md) (the removals come from the unfiltered
tree; a file with a `filter` attribute never reaches `decide`) · **Branch:** `gs/13a-clone-decide`. **Split from the
earlier GS-13** (decision AH): the disk-event backstop, skip-worktree and sparse-checkout are
[GS-13b](gs-13b-clone-backstop-sparse.md); the notices and the reattach rule are
[GS-13c-1](gs-13c1-clone-notices-reattach.md); the buffer rules are
[GS-13c-2a](gs-13c2a-inert-binding.md), [GS-13c-2b](gs-13c2b-repair-rebind.md), and
[GS-13c-2c](gs-13c2c-auto-revert-setting.md).

## Goal

`vscode-sync-experiment/src/core/clone/clone-sync.ts` `decide()` builds one verdict for the batch (`classify`), and
`enact` takes arrival step 2b for a held file: V5. Switch the clone column to the per-file decision of
[the contract](../../designs/git-epoch-registry-contract.md#the-decision), with every action going through the
attachment mutators of GS-12a (decision AU), and give arrival the disk guard of decision AQ. Decision AV is not this
plan's: the call to `reconcile` after the per-file actions is [GS-14](gs-14-catch-up-merge.md)'s.

## Names this plan adds

Brand-new names, each with its file and signature. Everything else it calls exists today or comes from GS-3b, GS-12a,
or GS-20a.

- `CloneState.lastRows: Record<string, DecisionRowNumber | '-'>` in `clone/clone-sync.ts` (`CloneState` is at
  `clone-sync.ts:103`, returned by `CloneSync.state()`; `ProjectSync.cloneState()`, `project-sync.ts:304`, forwards it). It holds, per
  path, the row `decide` returned at the **latest** decision (`1` to `6`), or `'-'` for a path that was not a candidate.
  `DecisionRowNumber` is `1 | 2 | 3 | 4 | 5 | 6`, declared beside `CloneState`. The map is replaced at the start of every
  decision, so it is the latest decision's rows only. GS-4's scenario runner reads it for `expect.rows`
  (finding F-96).
- `CloneSyncOptions.role?: 'owner' | 'clone'` in `clone-sync.ts` (`CloneSyncOptions` is at `:77`). It defaults to
  `'clone'` and is passed to `decide`. This plan never passes `'owner'` (finding F-110): the owner column is GS-17a's,
  together with `ProjectSync.isOwner()`.
- `CloneSyncOptions.beforeArrival?: (rel: string) => void | Promise<void>`, and the pass-through
  `SyncOptions.clone.beforeArrival` in `project-sync.ts` (the `clone?:` field of `SyncOptions`, `project-sync.ts:69`, which
  `startClone` at `:199` forwards into `new CloneSync`). `enact` awaits it once per arriving file, after `arrive()`
  chose the action and before the disk guard re-reads the file. Production never sets it. It is the disk-guard test
  seam (finding F-103): `CloneHost.loadDoc` is built inside `ProjectSync.cloneHost()`, so a wrapper there would need
  the test to reach private state, while this hook needs one option.
- `SyncOptions.clone.gitProbe?: (real: NodeGitProbe) => NodeGitProbe` (failure injection; the `clone?:` field of
  `SyncOptions`, `project-sync.ts` near line 69). `ProjectSync.startClone` (near lines 199 to 208) builds the real probe
  with `createGitProbe` and passes `gitProbe?.(real) ?? real` to `new CloneSync` (and, when `clone.probe` is not set, to
  the gate), so a test can make any call fail or lie: `catBlobs`, `lsTree`, `checkAttr`, the index stat. It wraps every
  call, not only the controller's subset. [GS-13b](gs-13b-clone-backstop-sparse.md) and
  [GS-14](gs-14-catch-up-merge.md) use it too. `clone.probe` (a `ControllerProbe`) stays for the tests that already use it.
- `SyncOptions.clone.beforeAttach?: (rel: string) => void | Promise<void>`, passed on as `CloneSyncOptions.beforeAttach`.
  `CloneSync` reaches `Attachments.attach` only through one private `CloneSync.attachFile(rel, handle, a)`, which awaits
  `beforeAttach(rel)` first; a throw makes that attach fail before it changes anything. (`CloneHost` has no `attach`, so
  the seam sits in `CloneSync`, where the calls are.) Production never sets it.
- `CloneSync.lastDropped(): ReadonlySet<string>`, forwarded by `ProjectSync.lastDropped()` beside `cloneState()`: the
  paths the latest decision's per-file loop could not act on (the `dropped` item below). It is replaced at the start of
  every decision. GS-14's `reconcileAll(dropped)` takes it as its input, and this plan's test reads it.
- `CloneSyncOptions.rowOverride?: (rel: string, computed: DecideOutput | null) => DecideOutput | null` (test seam,
  reachable as `SyncOptions.clone.rowOverride`): applied to the result of GS-3b's `decide` just before `applyRow` acts
  on it. The relabel-guard test uses it to hand a detached file a row 3 outcome. Production never sets it.
- `CloneSync.applyRow(rel: string, out: DecideOutput, c: RowContext): Promise<void>` (private): the one switch over
  `out.action` that `decide()` calls per candidate. `ordinary-sync` changes nothing; `relabel` is the guarded relabel;
  `arrive` calls `arrivalCase` and then `enact`; `detach-notice` is row 2; `detach-ask` is row 6;
  `create-flip-seeded` is the owner's (GS-17a). `RowContext` is `{ blob, a, disk, canon, canonHandle, batch, T }`, the
  context `enact` takes today plus the attachment `a`. `enact(out: ArrivalCaseOutput, c: RowContext)` keeps its role for
  the three arrival outcomes (`create`, `attach`, `join`) and now takes GS-3b's `arrivalCase` result instead of the old
  `ArrivalOutput`.

## Tests first

Every test below is written first and seen to fail for the reason given. The helpers they import exist
(`git-fixtures.ts`, `clone-harness.ts`, `../test-support`, `../wasm`); the version 2 record reader is GS-12a's
(`readRecord` in `clone/record.ts`), and a test reads an attachment by reading that record.

- [x] V5: move the V5 test from `claude-notes/plans/git-epochs-simplification-repros/clone-v3-v4-v5.test.ts.txt` to
  `vscode-sync-experiment/src/core/clone/` under a behavior name (V3 and V4 stay with GS-14 and GS-15). It fails
  today because the clone's `git switch -c` with an unsaved buffer takes arrival step 2b and retires the shared
  document.
- [x] Every arrival ends in `attach()` (decision AU): after a Create, an Attach, and a Join that run through `decide`
  (include `wait-5s-then-create`, `fork-then-attach`, and `create-from-content-no-history`), the file's record entry has
  `blob` equal to HEAD's blob, the document, `gen` set (Create and Join register), `state: 'attached'`, and a `baseline`
  (the key of the disk and the document's heads, because the disk equals the document). The next decision reports
  `lastRows[path] === '-'`. The `wait-5s-then-create` case needs a canonical document that does not load: the test
  registers an entry for the path whose document the hub never holds (`other.registerExisting(path, blob, id, gen)`
  with `id` from the `create` of a throwaway, unconnected `Repo`), and the arrival waits the **real** 5 s
  (`NUMBERS.unavailableCanonicalMs`; `loadCanonical` uses `AbortSignal.timeout`, which the manual clock does not drive,
  and the constant is not changed). That test sets its own timeout of 15 s (the package default is 30 s) and is flagged
  for GS-28's timing review. GS-12a already moved every `switchTo` site onto `attach()`, so the attachment assertions
  pass once GS-12a lands; the test fails before only on `lastRows`, which does not exist yet.
- [x] `lastRows` is exposed. After `git switch -c` with an unsaved buffer, the blob is unchanged and the disk still
  equals the baseline, so `cloneState().lastRows['a.qmd']` is `'-'`, and so is the row of an untouched file. A separate
  file whose blob changed (committed on another branch, then `git switch` to it) reads `5` when its disk is clean and `6`
  when its disk is dirty. Fails before: the field does not exist.
- [x] A detached file is not a candidate while its blob is unchanged (decision BN). Detach a file at row 2 (`git
  stash`), then run two more decisions with no new events: `lastRows[path]` is `'-'` at both, no second
  `NOTICE_STOPPED_SYNCING` shows, and the shared document is untouched. A detached peer's own `git commit` of the file
  does not relabel the shared document: the file's blob changes while it is detached, so it is decided like a file with
  no usable baseline (row 5 when the disk equals the blob, which is the case after a commit; the attach then follows the
  arrival rules), never row 3 or row 4. Fails before: `detach` nulls the baseline, `diskEqSynced` is false, and a clean
  detached file takes row 2 again with its notice at every decision (finding F-132).
- [x] The disk guard (decision AQ; contract, [Arrival](../../designs/git-epoch-registry-contract.md#arrival)): a test sets
  `SyncOptions.clone.beforeArrival` to change the file on the disk after `arrivalCase` chose the action. The hook runs
  for every arrival, so the first two cases need no 5 s window. (a) A Join (another peer registered a document for
  `(path, blob)` with `other.register`): the file takes the row 6 action instead (a canonical document loads, so
  `attach` it, then `detach`, `blob` HEAD's blob, `NOTICE_DETACHED` batch), the changed text is still on the disk, and
  the canonical text was not written over it. (b) A Create (no registry entry): no document is created from the stale
  read (the index and the registry gain no entry for the path), and the file is recorded `detached` with `doc: null`
  (decision BQ, case b). (c) The `wait-5s-then-create` window, with the unreachable-document setup and the 15 s
  timeout of the test above: the hook changes the disk, and the result is the same as (b). Fails before: arrival writes
  or registers from the stale read.
- [x] Scenarios with `"peers": ["clone"]` (a distinct file name per clone scenario, because `stash-and-pop.json`
  already exists for the old runners with no `peers` field): `switch-create-clone.json` (an unsaved buffer, `git
  switch -c`: the shared document is not retired, the buffer keeps its text, no notice). `reset-mixed-clone.json` is
  not here (see [GS-18b](gs-18b-extension-reevaluation.md)). The scenario setup follows GS-4's boundary (the steps up
  to the first commit build the origin repository, then the peer starts).
- [x] A file whose decision action fails or is skipped keeps its attachment unchanged and is decided again at the next
  decision (the extension twin of the hub's blob-per-applied-row rule, decision AU; scenario
  `blob-changed-while-skipped` from GS-1 runs here with `peers: ["clone"]`): make `readDisk` fail once for one file at
  one decision, then succeed; the file's `blob` in the record is the old one after the failure, and the next decision
  gives it row 5 or 6, not row 2. Fails before: `this.blobs = tree` replaces the map wholesale (`clone-sync.ts:364`).
- [x] A relabel never applies to a detached file with a changed blob (decision BN, enforced in `applyRow`): through
  `rowOverride`, hand a detached attachment (`gen: null`) whose blob changed a row 3 outcome (`{ row: 3, action:
  'relabel' }`) and, in a second case, a row 4 outcome. `relabeled` is not called (the record's `gen` for the path stays
  null and the registry gains no entry), and the file takes the `arrive` path as row 5 does. Fails before: the relabel
  lives in `decide()` (`clone-sync.ts:376` to `:382`, `moveForward`) with no such guard, and it would run for any file
  at row 3 or 4.
- [x] The `dropped` set (the input of GS-14's `reconcileAll`): in one decision make the disk read fail for one file
  (`beforeReadDisk`, GS-12b, throws for that path), `catBlobs` fail for a second (`SyncOptions.clone.gitProbe` wraps
  `catBlobs` to throw whenever the requested ids include that file's blob), and the attach fail for a third
  (`SyncOptions.clone.beforeAttach` throws for that path). After the decision `ProjectSync.lastDropped()` holds exactly
  those three paths and no other, each attachment keeps its old blob, and a later decision with the failures removed
  acts on all three. Fails before: `decide()` has no such set, and `this.blobs = tree` replaces the map wholesale
  (`clone-sync.ts:364`). The test reads `lastDropped()`, not a spy on `reconcileAll`.
- [x] A case collision does not repeat a decision at every sync: a file in the `ordinary-sync` case-collision branch ends
  with `blob` equal to HEAD's blob and its `gen`, `state`, and `baseline` unchanged, and no registry write; the following
  ordinary sync does not request a decision (decision BF's guard finds no stale blob). Fails before: the branch returns
  without touching the attachment.
- [x] `createDoc` builds the document from the disk text (GS-12a made the change; this plan keeps one regression
  assertion against the arrival rewrite): a Create arrival for a file whose buffer is open and dirty gives a document
  whose text equals the **disk** text, not the buffer's. It passes once GS-12a lands and pins that change.
- [x] Removals (decision AU, F-95): a path that has an attachment but is not in the decision's **unfiltered** tree gets
  `markRemoved(rel)` and a pointer removal; a path with a `filter` attribute (GS-20a) is in the unfiltered tree, so it
  is not removed and never reaches `decide`. Fails before: removals come from the filtered `participating()` map.

- [x] A row 6 file with no attachment (git added the path, or a record never held it), in both cases of the checklist item
  on row 6 (decision BQ). (a) A canonical document is registered at HEAD's blob: the record holds a `detached` entry with
  that `doc`, `blob` HEAD's blob, and `gen` not null at the first decision, the disk is untouched, and one
  `NOTICE_DETACHED` shows. (b) Nothing is registered at HEAD's blob (and, as a variant, the canonical document is held
  back past the 5 s window): the record holds a `detached` entry with `doc: null`, `blob` HEAD's blob, `gen: null`, and no
  baseline, the disk is untouched, and one `NOTICE_DETACHED` shows. In both cases `cloneState().lastRows[path]` is `'-'`
  at the next decision and at a third one, no second `NOTICE_DETACHED` shows, and the record is unchanged. Fails before:
  the clone only adds the path to a set, which the record keeps as a path with no attachment, and the notice repeats.

## Checklist

- [x] `decide()` (`clone-sync.ts:328`) computes, per candidate path, `blobChanged = !a || a.blob !== headBlob`
  (`a` is the attachment), `diskEqSynced` (`a.baseline !== null` and `baselineKey(disk) === a.baseline.key`; the key
  folds CRLF, so a line-ending-only change is not a candidate and ordinary sync merges it raw, decision W),
  `diskEqBlob`, `stayDetached` (`a?.state === 'detached' && !blobChanged`, decision BN; the same rule startup already
  uses), and `plainCommits` (`plainCommits(reflog)` from GS-3b over the decision's own reflog slice, `action.reflog`,
  which `decide()` already passes to `classify` today at `clone-sync.ts:351`; the controller computes that slice since the
  previous decision, so the clone does not re-read the reflog "since the record's head"). A detached file whose blob
  changed gets the inputs of a file with no usable baseline (`diskEqSynced` false, `plainCommits` false), so rows 3 and 4
  never relabel it. The call then goes to GS-3b's `decide` and the row goes into `lastRows`. `applyRow` acts on the
  result: rows 3 and 4 relabel (`relabeled(rel, newBlob, gen)`, `gen` is the generation `moveForward` registered: GS-3b's
  `relabel(d, a)` returns `{ doc, registeredGen }`); row 5 arrives (`attachFile(rel, handle, { blob, gen, write:
  caseIsJoin })`); row 2 calls `CloneSync.detachFile(rel)` (no registry write; the notice is GS-13c-1's); row 6 follows
  the row 6 item; row 1 changes no field (ordinary sync, and GS-14's `reconcile`). The owner column waits for GS-17a. A
  file with no usable baseline is decided as row 5 or row 6 and never merged by a decision.
- [x] **The candidate set and its cost.** A candidate is a tree path whose attachment is missing or whose `blob` differs
  from HEAD's, or an attached, non-detached path whose disk key differs from its baseline key (a path with no baseline
  counts as differing). The disk is read once per attached file per decision, as the loop at `clone-sync.ts:338` to
  `:343` does today; the blobs are fetched with one `catBlobs` call over the candidates' blob ids and no other git call.
  A path that is not a candidate gets `'-'` in `lastRows` and no work.
- [x] **The `dropped` set (decision BF).** `decide()` clears `this.dropped` (a `Set<string>`, returned by `lastDropped()`)
  at its start and adds the path in each per-file `catch` block that logs a failure: the disk read, the blob read, and the
  attach. The blob read is one `catBlobs` call over the candidates; when it throws, `decide()` retries once per
  candidate path and drops only the paths whose own call throws, so one unreadable blob does not drop the batch (decision CA;
  the hub keeps its old behavior, where a `cat_blobs` failure drops the whole decision's blobs, and the plans accept the difference). The
  attachment keeps its old blob (decision AU), so the file is decided again at the next decision. `decide()` passes the
  set to [GS-14](gs-14-catch-up-merge.md)'s `reconcileAll(dropped)`, which skips those paths (ordinary sync does not
  touch them meanwhile; GS-12c's guard requests a decision for one if an event reaches it). This plan fills the set and
  exposes it; GS-14 consumes it.
- [x] **The case-collision branch of `enact`.** The `ordinary-sync` outcome (a case collision, `clone-sync.ts:466`) calls
  `await this.h.relabeled(rel, blob, a.gen)` when the file has an attachment (`a`). It advances `blob` only and writes no
  registry entry, so the file stays in ordinary sync, and the stale-blob guard of decision BF does not fire for it at every
  sync. With no attachment it does nothing.
- [x] **No relabel of a detached file, in `applyRow`.** The rule that rows 3 and 4 never relabel a file whose `state` is
  `'detached'` and whose blob changed (such a file has `gen: null`) lives in `applyRow`, as a guard before the `relabeled`
  call, and not only in the inputs of the checklist item on `decide()`: a detached file reaching a `relabel` outcome takes
  the `arrive` path of row 5 instead. The relabel-guard test pins it.
- [x] Row 6 for a clone peer (decision BQ). With an attachment: `await detachFile(rel)`, then `relabeled(rel, headBlob,
  null)`, then batch `NOTICE_DETACHED` and set `noticed = true`. With **no** attachment, `detachFile` and `relabeled` have
  nothing to act on, so the action depends on the shared document:
  - **A canonical document is registered at HEAD's blob and loads** (within the 5 s window): `attach(rel, canonHandle, {
    blob: headBlob, gen: canon.gen, write: false })` first, which creates the attachment (see GS-12a's `detach-and-ask`
    lifecycle row), and then the steps above. The record keeps a `detached` entry with a `doc` at HEAD's blob.
  - **Nothing is registered at HEAD's blob, or the 5 s window ended with the document unavailable**: record the detached
    entry with `doc: null` through `detachNoDoc(rel, headBlob)` ([GS-12a](gs-12a-extension-baseline.md): it creates the
    attachment record in state `detached` with `doc: null`, `blob` HEAD's blob, `gen: null`, `baseline: null`, `pending:
    null`, no handle, and persists), then batch `NOTICE_DETACHED` and set `noticed = true`. A detached entry may carry
    `doc: null` (BQ), so the file has a record entry although it has nothing to attach to.

  In both cases the entry is what stops the notice from repeating: the next decision finds `stayDetached` true (decision
  BN) and reads `'-'` until the blob changes. A later registry change that makes the document appear is
  [GS-18b](gs-18b-extension-reevaluation.md)'s (the "Adopt shared version" notice).
- [x] **Flip the interpreter.** GS-4's scenario interpreter ignores `expect.rows` until this plan lands (its `expect.rows`
  item). Once `lastRows` exists, change the interpreter in `clone/scenario-runner.ts` to compare `String(state.lastRows[path])` with
  each step's `rows[path]`, remove the "ignores `rows`" comment, and keep every `rows` expectation in the shared scenarios
  green. This plan owns the item; GS-4 only names it.
- [x] `RegistryClient.moveForward` (`clone/registry-client.ts`, near `:158`) returns the registered generation by calling GS-3b's
  `relabel(d, a)` (which returns `{ doc, registeredGen }`) and passing `registeredGen` back to its caller; the decision feeds it to
  `relabeled(rel, newBlob, gen)`. (`relabeled` is widened by GS-12a to take `gen: number | null` and changes only `blob` and `gen`, so
  `relabeled(rel, headBlob, null)` is valid.)
- [x] `CloneSync.detachFile(rel: string): Promise<void>` (new, `clone-sync.ts`): awaits `Attachments.detach(rel)` (GS-12a), which
  awaits its record persist. Every detach in this plan goes through it, so [GS-13c-1](gs-13c1-clone-notices-reattach.md), which
  creates the `eventSinceDetach` set, has one place to clear it.
- [x] `enact` and `arriveFile` (`clone-sync.ts:412` to `:540`) are rewritten around `applyRow`. `applyRow`'s `arrive` branch
  calls GS-3b's `arrivalCase` in place of today's `arrive()` (`clone-sync.ts:433`), so the function has a consumer in the
  extension (the hub's `arrival_case` call is GS-6a-3's), and `enact` takes its result with the `RowContext`. The
  `Create`, `Attach`, and `Join` outcomes feed `attachFile`. The old `arrive` is still called by startup (`arriveFile`
  from `start()`, GS-16's) and by `reevaluate` (GS-18b's) until those plans move them.
- [x] **The `PointerBatch` fill after the rewrite** (the old code is at `clone-sync.ts:474` to `:529`). `Create`
  (`create-from-disk`, `wait-5s-then-create`): `batch.flips.push({ path, docId })`, and `batch.additions.push(rel)` when
  there was neither a canonical document nor a previous attachment. `Attach` and `Join` and the two fork actions:
  `batch.flips.push`. Rows 3 and 4 (the document is the same), row 2, and row 6 push nothing. `decide()` pushes
  `batch.removals` for each `markRemoved` path and `batch.relists` for a removed path that returns (the `wasRemoved`
  case at `clone-sync.ts:386` to `:389`, with the attached document id). `batch.resets` is no longer pushed (the retire
  branch is unreachable). A test asserts the batch for a Create with no history (one flip and one addition), a Join (one
  flip), a relabel (empty), and a return after removal (one relist).
- [x] Arrival (the same `enact`) calls `await this.o.beforeArrival?.(rel)`, then re-reads the disk right before it
  creates a document, writes the canonical text, or registers, and applies the table only when the disk still equals the
  blob; otherwise the file takes the row 6 action (decision AQ). The change of `createDoc` to build from the **disk**
  text (`project-sync.ts:254` to `:257`) is GS-12a's, not this plan's; the regression test above pins it.
- [x] Row 4 for a clone peer follows decision N: arrive instead of relabeling only when the disk equals the blob. The
  relabel uses the generation rule of decision AD (`registry.ts`; GS-3b owns the pure function).
- [x] The absent-disk rule: a candidate whose file is absent is skipped, and its attachment is untouched, so a blob that
  changed while the file was absent is still seen when it returns.
- [x] `CloneSyncOptions.role` is added with the default `'clone'` and passed to `decide`. **Not derived here.** In the
  interim the clone column also runs for a folder that is the project's owner: such an owner takes the clone's row 2
  (detach) and row 6 (detach and ask) instead of the owner rows, until GS-17a adds `ProjectSync.isOwner()` and passes
  `role`. That is a known interim state, not a bug; no test in this plan runs an owner.
- [x] Update the old tests that this plan makes wrong, here and nowhere else (GS-23a does not touch these two):
  `clone-modes.test.ts:347` to `:356` ("each decision writes its event to events.jsonl") waits for the document to
  change after `reset --hard` and expects `held`, `retired`, and `reset`; a clone's `reset --hard` is now row 2, a
  detach with a `detached` event. `arrival.test.ts:63` to `:72` ("step 2 ... after the clone's own reset --hard:
  retire") expects a retired document and generation `max + 1`; it expects a detach instead. `clone-modes.test.ts:139`
  ("the documented gap: an offline reset --hard ...") stays for GS-16.
- [x] **Skip the owner test that the new behavior breaks (decision BX).** `vscode-sync-experiment/src/core/origination/owner-writer.test.ts`
  near line 191 ("reset --hard after a browser edit makes a new doc from disk, retires the old entry, and re-points in one
  change") becomes `it.skip`, with a comment that names GS-17a. The owner runs the clone column until GS-17a, so a
  `reset --hard` is row 2 here and no longer retires and flips. GS-17a re-enables the test, rewritten for R2. "Notes
  from the run" records this as the one exception to the green-suite rule.
- [x] **Register the extension-only steps (decision BT).** GS-4's interpreter owns `registerStep(kind, handler)` and
  registers `restart`; an unregistered kind fails loudly. In `clone/scenario-runner.ts` this plan registers `kill`
  (`env.kill()`, GS-12a's harness method) and every buffer step kind that GS-1's schema declares except `bufferRevert` (`bufferOpen`, `bufferType`, `bufferSave`,
  `bufferOverwrite`, `bufferClose`), over `FakeBufferHost` (GS-12b); [GS-13c-1](gs-13c1-clone-notices-reattach.md)
  registers `bufferRevert`, because it needs `reloadClean`. One test runs a scenario
  that contains `kill` (a kill, a restart-equivalent start, then an `expect`) and one that types in a buffer, and a test
  asserts that a kind registered by no plan still fails loudly.
- [x] The controller's held set, `diskDiffersFromSynced`, and `snapshotAtTrigger` (`gate.ts:15` to `:16` and
  `clone-sync.ts:251` and `:307` to `:326`) feed the old `held` concept. `decide()` stops reading `action.held`
  (`clone-sync.ts:336` to `:337`) here; the held machinery stays dead until GS-23a and GS-23b remove it. State that in a
  comment at each site.
- [x] The retire branch of `enact` becomes unreachable. It stays until GS-23a.
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck.

**Cut line.** If the plan runs long, cut between two parts that do not land separately. Part 1 is the `decide` path: the
V5, `lastRows`, detached-file, and failed-action tests; the `decide()`, candidate-set, `dropped`, `detachFile`, `relabel`,
no-relabel-of-a-detached-file, row 6, absent-disk, held-machinery, interpreter-flip, and old-test items; `gitProbe`,
`beforeAttach`, and `rowOverride`; and the scenario steps. Part 2 is arrival: the disk-guard test with `beforeArrival`,
the every-arrival-attach test, the `PointerBatch` fill, the `arrivalCase` call in `enact`, and the case-collision and
removal tests. Part 2 needs only part 1.

## Out of scope

The disk-event backstop and sparse checkout (GS-13b), notices and reattach (GS-13c-1), buffer rules (GS-13c-2a to
GS-13c-2c), startup (GS-16), the call to `reconcile` (GS-14), keystrokes (GS-15), the owner column and `isOwner()`
(GS-17a), re-evaluation and repair (GS-18b).

## Notes from the run

(Filled in when the plan runs. Record the skipped owner test of decision BX as the exception to the green-suite rule, and
the measured length of the `wait-5s-then-create` test.)

**Run notes (lane A).**

- **Exception to the green-suite rule (decision BX):** `owner-writer.test.ts` ("reset --hard after a browser edit makes a new
  doc from disk ...") is `it.skip`, with a comment naming GS-17a. Suite: 576 passed, 2 skipped (this one plus one that was
  already skipped).
- **`wait-5s-then-create` length:** about 6.3 s (the real 5 s window plus setup); its timeout is 15 s. Flag for GS-28.
- **Ghost documents poison a shared test hub.** A request for a document nobody holds stays pending on the hub and reaches
  every peer that connects later, so `other.flush()` then fails with "hub never received". The two tests that wait out an
  unavailable canonical document run on their own hub (`ghostEnv` in `clone-decide.test.ts`).
- **Two further old tests changed, beyond the two the plan names:** `clone-modes.test.ts` "joins that doc instead of moving its
  own" (row 3 relabels at max+1 and the established doc stays canonical; joining it is GS-18b's re-evaluation) and "detach-and-ask:
  state detached ..." (row 6 now moves the blob to HEAD's with `gen: null`, as the row 6 item says). The events test also
  commits on `b.qmd` now, because `a.qmd` is detached and inert after the reset.
- **Decided:** `applyRow`'s relabel falls back to the arrive path when the file has no attached handle or no old blob, and when
  `arriveIfCanonicalElsewhere` is set and another document is canonical. Row 2 logs a `detached` event. Startup and
  `reevaluate` keep the old `arriveFile`/`enactLegacy` path (GS-16, GS-18b); `enact` is the new arrival-case consumer.
  The disk guard compares the re-read disk key with the key the decision used; for a row 5 arrival that is the blob's key.
  The `rows` expectation in the interpreter polls (driving the clock) until a decision reports the path, because
  `git switch -c` leaves HEAD's sha alone and `sync` can return before the decision.
- **Watch for GS-18b:** after a row 3 relabel that loses the generation tie, `reevaluate` is requested while the gate is closed
  and `reevalWanted` is not retried on reopen, so the clone stays on its relabeled document until the next registry change.
  Not tested here: the row 4 `arriveIfCanonicalElsewhere` path and the absent-disk skip have code but no dedicated test.
- **End to end:** no VS Code or browser session. The clone harness runs real `git` in temp repositories through `ProjectSync`
  against a test hub; the shared scenario `switch-create-clone.json` ran through the interpreter and its `expect` (rows `-`,
  document `one\ntyped\n`, disk `one\n`) was checked.

## Clears

[GS-13b](gs-13b-clone-backstop-sparse.md), [GS-14](gs-14-catch-up-merge.md), and
[GS-17b](gs-17b-follower-subscriptions.md) can start.
