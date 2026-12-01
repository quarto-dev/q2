---
title: 'GS-18c: Generated scenarios over the real clone harness'
date: 2026-12-02
description: Adds a seeded generator that emits scenarios in GS-1's JSON format (with the extension-only restart, kill, and buffer steps) from the model's event menu, runs them through the extension's clone harness with real git and the FakeBufferHost, checks the invariants after every settle (conformance to the GS-3c model, and kill equivalence at the step and write-hook boundaries a test can reach), shrinks a failure to a minimal scenario fixture, and runs a fixed list of about 20 seeds inside the vitest suite after a measurement of its own cost.
status: todo
depends-on: [gs-3c, gs-15, gs-18b]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-18c"
files: ["vscode-sync-experiment/demo/tests/unit/invariants.test.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-3c](gs-03c-ts-reference-model.md) (the model, imported as `@quarto/quarto-git-epochs/model`, and its invariants),
[GS-15](gs-15-keystrokes-during-pause.md) (the keystroke splice for a bound buffer during a pause, which the generator
exercises), [GS-18b](gs-18b-extension-reevaluation.md) (the last behavior plan of the extension's decision path in this
plan's closure, so the generator runs against a complete clone peer) · **Branch:** `gs/18c-generated-scenarios`. Decisions BM,
BT, BU, BW, and BZ (kill coverage is limited to step boundaries and the two write hooks; the record-write boundary is not reachable and the hub and GS-12d's targeted kill tests cover it). Through GS-18b the plan also uses GS-4 (the interpreter and its step dispatcher), GS-12a (`kill()`,
`RecordQueue.writes`), GS-12d (`writeHooks`), GS-13a (`lastDropped()`, the `kill` and buffer step handlers), GS-13b
(`CloneSync.requestDecision`), GS-13c-1 (`FakeBufferHost.reloadClean`), and GS-17a (the owner harness).

**Cut line.** If this plan does not fit one session, cut between **part 1** (the measurement, the generator, the runner,
invariants 1 to 5 and 7, the conformance check against the model, and the fixed seed list with no kills) and **part 2**
(shrinking, the regression-fixture writer, kill injection with invariant 6, and the `GE18C_SEEDS` and `GE18C_KILLS`
sweeps). Part 1 is one commit on the branch and part 2 a second session on the same branch; do not merge between them.
Report where it ended in "Notes from the run".

## Goal

GS-3c checks the contract against a model. This plan checks the extension against the contract, by running long random
event sequences through the real clone peer: real git in a temp repository, the extension's `makeCloneEnv` harness, and
the `FakeBufferHost`. It finds the sequence-shaped defects that the per-plan scenarios cannot, because no plan author
thinks of the sequence: a failure shrinks to a short scenario that becomes a regression fixture.

## Invariants (checked after every settle)

Unique tokens ("X1", "T2", and so on) mark every edit, so a token is checked for count and never for position. The
checks read a plain `Snapshot` that `snapshot(env)` extracts (document texts, disk texts, buffer texts, attachments, the
registry view, the notices, the count of `git:discarded` changes), so each invariant is a pure function that a test can
feed a hand-built violating snapshot.

1. No loss and no doubling: each token appears exactly once in the document text, or not at all when the owner's discard
   removed it, and never twice (the F1, F4, and F6 family).
2. Convergence after settle: for an unbound attached file, disk text equals document text (line endings folded); for a
   bound file, once the buffer is clean, buffer equals mirror equals document.
3. One discard, one marker: an owner discard produces exactly one change that carries `git:discarded` (counted with
   `A.getChangesMetaSince` over the document's heads before and after the step) and exactly one `discarded` line in
   `events.jsonl`, and nothing else produces them. "Exactly one notice per follower" is not checked here: the harness has
   no follower surface, so the model (GS-3c) and GS-17b carry it.
4. Idempotent decision: after a settle, the runner calls `env.sync.requestDecision()` (GS-13b) and settles again; the
   second decision changes no text, no baseline, and no registry entry, and shows no new notice (a clean detached file
   stays quiet). This is a check the runner makes, not a scenario step.
5. No overwrite of uncommitted disk text that is not in the document. "No relabel of a document that another peer holds
   at its old blob" is not checked here: the harness has no second attachment holding a document (`OtherPeer` registers
   entries but attaches nothing), so only the model checks it.
6. Kill equivalence (part 2): killing the peer at a kill point (below) and restarting ends, after settle, with the same
   final tokens as the same sequence with no kill. Decision BJ's accepted gap (a kill that drops a store write the record
   already names) is excepted: after the restart the runner compares `attachmentOf(rel).baseline` with its value before
   the kill, and a baseline that became `null` is reported as `allowlisted: bj` and not asserted. Each allowlisted case is
   printed so the list stays visible.
7. A file that a decision dropped is decided again, and ordinary sync never merges it meanwhile (decision BF). The runner
   reads `env.sync.lastDropped()` (GS-13a) after each decision. The generator reaches only the drop path a step can
   cause, an absent file (`remove`, sparse checkout); the unreadable and failed-attach paths are the seam tests of GS-13a
   and GS-14 (`gitProbe`, `beforeAttach`).

**Conformance to the model.** For a one-file scenario the runner also maps each step to a model event with
`toModelEvent(step)` and applies it with `step(state, event)` from `@quarto/quarto-git-epochs/model` (GS-3c's `step` and
event menu). After every settle it compares the token set of the model's document with the extension's document text,
and the model's attachment `state` with `attachmentOf(rel).state`. A difference is a bug in the model or in the
extension; the plan that finds it decides which by reading the contract (decision BU: GS-12c does not conform to the
model, and this check is the conformance test).

## Step kinds

The generator emits GS-1's steps: `git`, `write`, `remove`, `fsEvent`, `sync`, `docEdit`, `bufferOpen`, `bufferType`,
`bufferSave`, `peerRegister`, `peerRelabel`, and the extension-only kinds that GS-1 adds (decision BT): `restart`,
`kill`, `bufferRevert`, and `bufferClose` (close without saving). The interpreter's dispatcher (GS-4's
`registerStep(kind, handler)`) runs them: GS-4 registers `restart`; GS-13a registers `kill` and the buffer steps. This
plan adds no step kind and no handler. A user's "Overwrite" at a save conflict is a `bufferSave` issued after an external
disk write (`FakeBufferHost.save` writes the buffer text unconditionally, GS-12b), and a Revert is `bufferRevert`
(its handler reads the disk file and calls `FakeBufferHost.reloadClean`, GS-13c-1). The Rust interpreter (GS-5) skips a
scenario that contains any extension-only step.

## Tests first

In `vscode-sync-experiment/src/core/clone/generated/` (`generator.test.ts`, `invariants.test.ts`, `generated.test.ts`)
through `makeCloneEnv`. See each fail because the generator does not exist. Each test that runs scenarios sets its own
timeout in the `it(..., timeout)` argument (the package default is 30 s, `vitest.config.ts`), taken from the measurement
below.

- [ ] **The measurement** (first; it fixes every count below). A throwaway test, `measure.test.ts`, runs the generator for
  10 seeds at each of 8, 12, and 20 steps with no kills, one file and then two, and prints the wall time per sequence and
  per step, the number of `git` steps, and the number of kill points each sequence reports. Record the table in "Notes
  from the run" before any seed count or timeout is written; delete the file after.
- [ ] **Each invariant detects its violation.** For each of invariants 1 to 5 and 7 (and 6's comparison), a hand-built
  snapshot that breaks only that invariant fails `check` naming it, and a snapshot that satisfies all passes. This is the
  test that the checker can fail; it replaces a planted-defect harness.
- [ ] **Determinism.** One seed gives one scenario: two generations from the same seed are equal, byte for byte as JSON.
- [ ] **The scenario is valid.** Every scenario of the seed list validates against GS-1's scenario schema, and every
  step kind it uses is registered in GS-4's dispatcher once GS-13a's handlers are installed (a missing handler fails the
  test by name, as the dispatcher fails loudly).
- [ ] **Shrinking** (part 2). A deliberately failing invariant (a test-only invariant that fails when a token count reaches
  2) shrinks a long scenario to the shortest one that still fails, and the shrunk scenario runs through GS-4's
  interpreter and fails the same way.
- [ ] **The settle rule.** A generated scenario that has two decisions in a row has a settle or an ordinary sync between
  them (F2 needs the ordinary sync): assert it over the seed list.
- [ ] **Model mapping.** `toModelEvent` returns an event for every step kind the generator emits in a one-file scenario,
  or the step kind is on a listed set of extension-only kinds that the model has no event for; no kind is silently
  dropped.
- [ ] **Kill points** (part 2). For a fixed scenario, the number of kill points equals the step boundaries plus the
  `beforeDiskWrite` and `afterDiskWrite` calls that a no-kill run counts, and every point produces a restart that ends
  with the tokens of the no-kill run (the allowlisted BJ cases excepted).

## Checklist

- [ ] **Measure first.** Run the measurement test above and write its table in "Notes from the run". The numbers below
  (the seed list size, the lengths, the timeout) are chosen from it, not before.
- [ ] `generated/generate.ts`: `generate(seed: number, o?: { files?: 1 | 2; length?: number; owner?: boolean }): Scenario`.
  A seeded generator (a small PRNG, no `Math.random`) that draws from the event menu below and emits the steps of "Step
  kinds", with a unique token in every edit. It inserts a `sync` (settle) or an ordinary sync between any two
  decisions. `toModelEvent(step)` lives beside it.
  - Event menu: collaborator edit (a token inserted by another peer, `docEdit`); external disk edit (`write`); file
    absent (`remove`) and its return; buffer open, type, save, close without saving, Revert, Overwrite; git commit, switch
    to another branch, stash, stash pop, restore, `checkout HEAD -- file`, `reset --hard`; sparse checkout set; restart
    and kill (`restart`, `kill`); settle (`sync`); registry events from a second peer (`peerRegister`, `peerRelabel`).
    Unreadable files and the failed attach are not on the menu (invariant 7).
- [ ] `generated/run.ts`: runs a scenario with GS-4's interpreter over `makeCloneEnv` (with `{ owner: true }` for owner
  runs) and the `FakeBufferHost`, calls `check(snapshot(env))` after each settle (and the model comparison for one-file
  scenarios, and invariant 4's second decision), and returns the first violated invariant with its step index.
- [ ] `generated/invariants.ts`: `snapshot(env)` and the invariants 1 to 7 as pure functions of it, reading
  `env.sync.attachmentOf(rel)`, `cloneState()`, `lastDropped()`, the disk, the document text, and the notifier's
  messages. Invariant 3 counts the changes whose message equals `DISCARD_CHANGE_MESSAGE`.
- [ ] **Kill injection** (part 2). `run.ts` first runs the scenario with no kill and records the kill points it can reach
  with the seams that exist: (a) every step boundary, where the scenario gets a `kill` step (the harness `kill()` aborts
  the engine without flushing the store and starts a new one, GS-12a) after that step; (b) every call of
  `SyncOptions.clone.writeHooks.beforeDiskWrite` and `afterDiskWrite` (GS-12d), where a hook that never resolves holds the
  write, `abort()` follows, and the run restarts. It then reruns the scenario once per point and compares the final tokens
  (invariant 6). **What this cannot reach:** a kill between two record writes inside one step, and a kill at the n-th
  write of `RecordQueue`: `RecordQueue` exposes only the `writes` counter, read between steps. A write-boundary seam
  (`RecordQueue` reporting each write so a test aborts at the n-th) belongs to GS-12a; this plan does not add one. The run
  records `RecordQueue.writes` after each step and prints it, so the missing granularity is visible in the report.
- [ ] `generated/shrink.ts` (part 2): delta-debugging over the step list (drop steps, then drop tokens that no later step
  reads), keeping a candidate only when it still fails the same invariant. The result prints as scenario JSON and is
  written by a manual script to `ts-packages/quarto-git-epochs/fixtures/scenarios/regression-<seed>.json`. A shrunk
  counterexample that contains `kill` or buffer steps is written the same way: it replays in GS-4's interpreter, through
  the handlers GS-13a registers, once those handlers exist, and GS-5 skips it as extension-only. The person who fixes the
  defect adds the fixture's `expect` before the fix, so the replay fails first.
- [ ] **The fixed seed list.** `generated/seeds.json` lists about 20 seeds (the count follows from the measurement) of the
  length the measurement allows, run by `generated.test.ts` with no kills and with a timeout set in the test from the
  measured per-sequence time. New regression seeds are appended, never removed.
- [ ] **The larger sweeps** (part 2), by environment variable on the same test, never in CI: `GE18C_SEEDS=<n>` (a count of
  seeds starting after the fixed list, or a seed range), `GE18C_LENGTH=<n>`, and `GE18C_KILLS=1` (the kill sweep). They run
  by hand or nightly; the kill sweep multiplies the cost of each sequence by its kill-point count, which the
  measurement reports. A failing run prints the shrunk scenario and exits non-zero.
- [ ] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck (`tsc --noEmit`, `-p e2e`, `-p demo`), and
  `npm test` in `ts-packages/quarto-git-epochs` when a step-kind schema or fixture file changed.

## Known limits

- `FakeBufferHost` is as real as [GS-28](gs-28-windows-run-d.md)'s VS Code check makes it, including the order of a
  save event and the file watcher's event (a parameter of `FakeBufferHost.save`); a defect in how VS Code orders its save
  and revert events is out of reach here.
- The shared document moves by the test hub's samod sync, which is not under test here: GS-17b and GS-25a check it.
- Real timing (the 500 ms `skip_file` window, a watcher that fires late) is not generated; the harness's fake clock
  settles.
- The hub's randomized counterpart is out of scope: GS-6a-1 and GS-6a-2 carry the hub's stale-blob tests (decision BF).
- The BJ window is allowlisted; the runner reports each allowlisted case so the list stays visible.
- The harness has no follower surface and no second attachment, so the notice count per follower and the
  no-relabel-of-another-peer's-document rule are checked by the model only.

## Out of scope

The model and its exhaustive search (GS-3c), the per-defect scenarios (each fix plan), the hub, and real VS Code.

## Notes from the run

(Filled in when the plan runs.)

## Clears

GS-23a can start once this plan is done (it waits for GS-18c with the other extension plans, so the cleanup runs against
a clone peer that the generated scenarios have exercised).
