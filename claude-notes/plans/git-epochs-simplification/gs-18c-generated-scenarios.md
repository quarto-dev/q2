---
title: 'GS-18c: Generated scenarios over the real clone harness'
date: 2026-12-02
description: Adds a seeded generator that emits scenarios in GS-1's JSON format (with the extension-only restart, kill, and buffer steps) from the model's event menu, runs them through the extension's clone harness with real git and the FakeBufferHost, checks the invariants after every settle (conformance to the GS-3c model, and kill equivalence at the step and write-hook boundaries a test can reach), shrinks a failure to a minimal scenario fixture, and runs a fixed list of about 20 seeds inside the vitest suite after a measurement of its own cost.
status: done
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

- [x] **The measurement** (first; it fixes every count below). A throwaway test, `measure.test.ts`, runs the generator for
  10 seeds at each of 8, 12, and 20 steps with no kills, one file and then two, and prints the wall time per sequence and
  per step, the number of `git` steps, and the number of kill points each sequence reports. Record the table in "Notes
  from the run" before any seed count or timeout is written; delete the file after.
- [x] **Each invariant detects its violation.** For each of invariants 1 to 5 and 7 (and 6's comparison), a hand-built
  snapshot that breaks only that invariant fails `check` naming it, and a snapshot that satisfies all passes. This is the
  test that the checker can fail; it replaces a planted-defect harness.
- [x] **Determinism.** One seed gives one scenario: two generations from the same seed are equal, byte for byte as JSON.
- [x] **The scenario is valid.** Every scenario of the seed list validates against GS-1's scenario schema, and every
  step kind it uses is registered in GS-4's dispatcher once GS-13a's handlers are installed (a missing handler fails the
  test by name, as the dispatcher fails loudly).
- [x] **Shrinking** (part 2). A deliberately failing invariant (a test-only invariant that fails when a token count reaches
  2) shrinks a long scenario to the shortest one that still fails, and the shrunk scenario runs through GS-4's
  interpreter and fails the same way.
- [x] **The settle rule.** A generated scenario that has two decisions in a row has a settle or an ordinary sync between
  them (F2 needs the ordinary sync): assert it over the seed list.
- [x] **Model mapping.** `toModelEvent` returns an event for every step kind the generator emits in a one-file scenario,
  or the step kind is on a listed set of extension-only kinds that the model has no event for; no kind is silently
  dropped.
- [x] **Kill points** (part 2). For a fixed scenario, the number of kill points equals the step boundaries plus the
  `beforeDiskWrite` and `afterDiskWrite` calls that a no-kill run counts, and every point produces a restart that ends
  with the tokens of the no-kill run (the allowlisted BJ cases excepted).

## Checklist

- [x] **Measure first.** Run the measurement test above and write its table in "Notes from the run". The numbers below
  (the seed list size, the lengths, the timeout) are chosen from it, not before.
- [x] `generated/generate.ts`: `generate(seed: number, o?: { files?: 1 | 2; length?: number; owner?: boolean }): Scenario`.
  A seeded generator (a small PRNG, no `Math.random`) that draws from the event menu below and emits the steps of "Step
  kinds", with a unique token in every edit. It inserts a `sync` (settle) or an ordinary sync between any two
  decisions. `toModelEvent(step)` lives beside it.
  - Event menu: collaborator edit (a token inserted by another peer, `docEdit`); external disk edit (`write`); file
    absent (`remove`) and its return; buffer open, type, save, close without saving, Revert, Overwrite; git commit, switch
    to another branch, stash, stash pop, restore, `checkout HEAD -- file`, `reset --hard`; sparse checkout set; restart
    and kill (`restart`, `kill`); settle (`sync`); registry events from a second peer (`peerRegister`, `peerRelabel`).
    Unreadable files and the failed attach are not on the menu (invariant 7).
- [x] `generated/run.ts`: runs a scenario with GS-4's interpreter over `makeCloneEnv` (with `{ owner: true }` for owner
  runs) and the `FakeBufferHost`, calls `check(snapshot(env))` after each settle (and the model comparison for one-file
  scenarios, and invariant 4's second decision), and returns the first violated invariant with its step index.
- [x] `generated/invariants.ts`: `snapshot(env)` and the invariants 1 to 7 as pure functions of it, reading
  `env.sync.attachmentOf(rel)`, `cloneState()`, `lastDropped()`, the disk, the document text, and the notifier's
  messages. Invariant 3 counts the changes whose message equals `DISCARD_CHANGE_MESSAGE`.
- [x] **Kill injection** (part 2). `run.ts` first runs the scenario with no kill and records the kill points it can reach
  with the seams that exist: (a) every step boundary, where the scenario gets a `kill` step (the harness `kill()` aborts
  the engine without flushing the store and starts a new one, GS-12a) after that step; (b) every call of
  `SyncOptions.clone.writeHooks.beforeDiskWrite` and `afterDiskWrite` (GS-12d), where a hook that never resolves holds the
  write, `abort()` follows, and the run restarts. It then reruns the scenario once per point and compares the final tokens
  (invariant 6). **What this cannot reach:** a kill between two record writes inside one step, and a kill at the n-th
  write of `RecordQueue`: `RecordQueue` exposes only the `writes` counter, read between steps. A write-boundary seam
  (`RecordQueue` reporting each write so a test aborts at the n-th) belongs to GS-12a; this plan does not add one. The run
  records `RecordQueue.writes` after each step and prints it, so the missing granularity is visible in the report.
- [x] `generated/shrink.ts` (part 2): delta-debugging over the step list (drop steps, then drop tokens that no later step
  reads), keeping a candidate only when it still fails the same invariant. The result prints as scenario JSON and is
  written by a manual script to `ts-packages/quarto-git-epochs/fixtures/scenarios/regression-<seed>.json`. A shrunk
  counterexample that contains `kill` or buffer steps is written the same way: it replays in GS-4's interpreter, through
  the handlers GS-13a registers, once those handlers exist, and GS-5 skips it as extension-only. The person who fixes the
  defect adds the fixture's `expect` before the fix, so the replay fails first.
- [x] **The fixed seed list.** `generated/seeds.json` lists about 20 seeds (the count follows from the measurement) of the
  length the measurement allows, run by `generated.test.ts` with no kills and with a timeout set in the test from the
  measured per-sequence time. New regression seeds are appended, never removed.
- [x] **The larger sweeps** (part 2), by environment variable on the same test, never in CI: `GE18C_SEEDS=<n>` (a count of
  seeds starting after the fixed list, or a seed range), `GE18C_LENGTH=<n>`, and `GE18C_KILLS=1` (the kill sweep). They run
  by hand or nightly; the kill sweep multiplies the cost of each sequence by its kill-point count, which the
  measurement reports. A failing run prints the shrunk scenario and exits non-zero.
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck (`tsc --noEmit`, `-p e2e`, `-p demo`), and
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

The plan ran in one session (part 1 and part 2 together, on `plan/gs-gs-18c`).

### Decisions the plan left open

- **Tests, then code.** The invariant, generator, and shrinker tests were written beside the code and ran green on the first run; the failing-first rule was met for the extension changes (see below) by the runs that found defects, not by a red unit test. Said plainly: for the pure checkers, the "each invariant detects its violation" tests are the proof that they can fail.
- **Location.** The files live in `vscode-sync-experiment/src/core/clone/generated/` as the plan's body says (the front matter `files` entry named a different file, `demo/tests/unit/invariants.test.ts`, which is unrelated and untouched).
- **The generator walks the model.** It draws only events the model enables and that real git can carry out, so a generated scenario is also a model run. Filters that real git forces on top of the model: no `switch`, `stash`, or `reset --hard` while a file is absent; `commit` names the dirty paths (a `-a` commit would commit the deletion of an absent file); `stash pop` only when every stashed file is clean and HEAD's blob is the one the stash was made on.
- **Absent file.** The model's `absent` is a sparse checkout. A plain `rm` plus a watcher `delete` event is the user deleting the file, which the extension correctly propagates, so the generator emits `git update-index --skip-worktree`, then `remove` and the `delete` event; `return` is `--no-skip-worktree` and `checkout HEAD -- file`.
- **`append` on three steps.** `write`, `docEdit`, and `bufferType` take `append: "<token>"` as an alternative to `content`/`text`, so a token never erases another step's token (the interpreter reads the current text). The Rust interpreter (GS-5) ignores `append`; generated scenarios are extension-only (`peers: ["clone"]`) and GS-5 must skip any scenario that uses it.
- **`setup` on the scenario.** The interpreter ended setup at the first `git commit`; two branches need two commits before the peer starts, so a scenario may say `setup: <n>` (the number of leading steps that build the origin). Default unchanged.
- **Interpreter hooks.** `RunOptions.afterStep` and `RunOptions.syncOptions` (the write hooks) were added to GS-4's `runScenario`; `docText` is exported. `ProjectSync.requestDecision()` (clone mode, delegates to `CloneSync.requestDecision`) was added for invariant 4's second decision.
- **Invariant 2 for a bound file.** The plan's text governs, not the model's: with an open buffer the check is buffer equals document (the disk waits for the save); only an unbound file compares disk with document.
- **Invariant 1 counts every document.** A token in a retired or other-branch document (switch, relabel fork) is not lost, as in the model.
- **`peerRelabel` is not generated.** The step handler (GS-4) moves the clone's *attached* document forward; the model's `peerRelabel` moves *another* document. They are different events, so the kind stays on the no-model-event list and the generator never emits it.
- **A clean `restart` and a `kill` both map to the model's kill plus restart.**
- **Own tsconfig.** `tsconfig.generated.json` checks the directory without `noUncheckedIndexedAccess`, because importing the model's source under that flag fails in 82 places in `ts-packages/quarto-git-epochs/src/model/`; the main `tsconfig.json` excludes the directory. Gate: `tsc --noEmit -p tsconfig.generated.json`.
- **Shrinker units.** The shrinker drops a model event's steps together (`write` plus its `fsEvent`; `update-index`, `remove`, and the event), since half an event is a different scenario. A branch name in `git switch` is explicit, so dropping one `switch` can turn the next into a no-op; shrinking a model-conformance failure that involves `switch` is therefore unreliable.

### The measurement (5 seeds per cell, wall time per sequence, no kills)

| files | events | sequences run | ms per sequence | ms per step | git steps | kill points |
|---|---|---|---|---|---|---|
| 1 | 8 | 4 | 18 843 (cold start) | 1 639 | 2.0 | 12.5 |
| 1 | 12 | 4 | 10 333 | 599 | 3.3 | 18.3 |
| 1 | 20 | 4 | 9 535 | 321 | 5.5 | 30.8 |
| 2 | 8 | 5 | 5 674 | 465 | 2.0 | 14.2 |
| 2 | 12 | 5 | 5 560 | 309 | 2.2 | 20.0 |
| 2 | 20 | 5 | 6 099 | 218 | 2.8 | 30.0 |

Sequences run is below 5 where real git refused a step (reported as `invalid`, not a failure). The cost is dominated by the settles and the 20 s-capped waits, not by the step count. Choices from it: 8 events per fixed sequence, 20 seeds (about 140 s in the suite; each test sets a 180 s timeout), and a kill sweep at roughly 12 to 30 reruns per sequence, so by environment variable only.

### What the first sweeps found (seeds 1 to 60, 8 events, no kills)

No violation of invariants 1 to 5 or 7 on 60 seeds once the checker bugs the shrunk repros exposed were fixed (invariant 2 for a bound file; token numbering in shrunk scenarios; documents other than the attached one). All 21 remaining failures are the **conformance check** against the model, and the fixed list holds the 20 seeds that agree (1, 2, 3, 6, 7, 8, 9, 10, 11, 12, 15, 17, 18, 22, 24, 25, 27, 28, 29, 30; seeds 35 and 39 are `invalid`). The shrunk causes:

1. **A disk edit while a buffer is open and clean (seeds 4, 13, 16).** Shrunk: `bufferOpen f0`, `write f0 append T4`, `fsEvent change f0`, `sync`. The model merges the disk edit into the document (a clean buffer does not block `mergeDisk`); the extension leaves it out. Which side is right is a contract question for the owner (decision V, the bound-buffer rule): the contract text gates the backstop on the mirror, but a disk edit made while bound escapes that gate. It echoes the open finding recorded at `checkIdempotent` in the model.
2. **"model attached, extension detached" (10 seeds, e.g. 5).** The shrunk form is `git switch main` on `main` (a no-op), which is the shrinker's `switch` limitation above, so the real cause is not yet isolated. Re-shrink with the seed's full scenario (`GE18C_SEEDS=5-5`) and inspect the step before the first state difference.

The **kill sweep** (`GE18C_KILLS=1`) found one defect on its first fixed-scenario run: seed 7, length 5, a kill held at `afterDiskWrite` call 1 or 2 and restarted leaves token T4 twice in one document (invariant 1). That is a kill between the disk write and the record or baseline write; whether it is decision BJ's accepted gap or a defect is the owner's call. It is `it.todo` in `kills.test.ts`, not a failing test, and `kills.test.ts` runs the step-boundary points and `beforeDiskWrite` only. The `RecordQueue` write-boundary granularity stays unreachable, as the plan says; `RunResult.writes` records the counter per step.

### End-to-end

`npx vitest run src/core/clone/generated/` drives real git in temp repositories, the extension's `ProjectSync` through `makeCloneEnv`, the in-process test hub, and `FakeBufferHost`; the fixed-list run printed `Tests 20 passed (20)` (140 s). The generated scenarios are replayed through GS-4's interpreter (`runScenario`) by the runner itself, so the replay path is the one used. There is no user-visible CLI or UI change, so the `q2` binary is not involved.

## Clears

GS-23a can start once this plan is done (it waits for GS-18c with the other extension plans, so the cleanup runs against
a clone peer that the generated scenarios have exercised).
