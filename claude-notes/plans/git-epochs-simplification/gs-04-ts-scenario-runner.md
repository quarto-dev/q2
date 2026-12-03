---
title: 'GS-4: The TypeScript scenario interpreter over the clone harness'
date: 2026-12-01
description: 'Plays the shared JSON scenario step lists through the extension''s headless clone peer behind a step dispatcher (registerStep; an unregistered kind fails loudly) and checks document text and disk text, so each clone-side fix plan can add its scenario and register its steps; reads the decision rows from CloneState.lastRows once GS-13a adds it, and checks the owner pointer through the owner harness once GS-17a adds it.'
status: done
depends-on: [gs-1]
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-4"
files: ["vscode-sync-experiment/src/core/clone/clone-harness.ts", "vscode-sync-experiment/src/core/clone/scenario-runner.ts", "vscode-sync-experiment/src/core/test-support.ts", "vscode-sync-experiment/src/core/clone/registry-client.ts", "vscode-sync-experiment/src/core/clone/git-fixtures.ts", "vscode-sync-experiment/e2e/tests/cross-client/registry-crosscheck.e2e.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-1](gs-01-fixtures.md) ·
**Branch:** `gs/4-ts-scenario-runner`.

## Goal

The defects were in the glue, so the runner drives the glue. `vscode-sync-experiment/src/core/clone/clone-harness.ts`
already has `git`, a fake clock, `other.edit`, and `settle`, and the harness's fake host carries a `FakeWatcher`
(`test-support.ts` near line 49) whose `fire` the tests call (`clone-harness.ts` near line 167). The interpreter maps the scenario step
kinds onto them through a dispatcher and asserts the final document text, disk text, and pointer, not only the decision
rows. This plan sits in the first wave, so it uses only what exists today and what [GS-1](gs-01-fixtures.md) adds; the two things it
needs from later plans, the decision rows (GS-13a) and an owner harness (GS-17a), are optional inputs that the runner
skips until they exist.

**Cut line.** If one session is too little, cut between **part A** (the interpreter core: the dispatcher, `git`,
`write`, `writeBinary`, `remove`, `docEdit`, `fsEvent`, `settle`, and `sync`, the event model, the setup boundary with
`EnvOptions.origin`, `expect.doc` and `expect.disk`, and the smoke scenario) and **part B** (`peerRegister` and
`peerRelabel` with the two `OtherPeer` additions, `restart`, the config steps, and the `expect.rows` and
`expect.pointer` stubs). Part A runs `runner-smoke.json` green; part B adds no scenario of its own, because each fix
plan adds its own.

## Tests first

- [x] A vitest file that loads every scenario that declares `clone` in `peers`, starting with
  `fixtures/scenarios/runner-smoke.json` (GS-1 added it, with `peers: ["hub", "clone"]`). Run it and see it fail
  because the interpreter is missing. The smoke scenario must be runnable in the order the interpreter needs (F-97):
  `git init`, `git config` (including `commit.gpgsign false`, which GS-1's scenarios carry so that a runner's global
  signing setting cannot fail a commit), `write`, `git add`, `git commit` (these build the origin), then `docEdit`,
  `sync`, and `expect`.
- [x] A dispatcher test: a scenario containing a step kind with no registered handler fails, and the error names the
  kind; a handler registered with `registerStep` runs for its kind; registering a kind twice throws. `docEdit` needs an attached document, so it cannot come before the peer starts. If GS-1's file has a
  different order, correct it here (one file, in the fixtures directory) and say so in "Notes from the run".

## Checklist

- [x] `vscode-sync-experiment/src/core/clone/scenario-runner.ts`:

  ```ts
  export async function runScenario(hub: TestHub, scenario: Scenario): Promise<void>;

  /** What a handler receives besides its step. */
  export interface StepContext {
    env: CloneEnv;          // the clone harness (replaced by `restart`, so read `ctx.env.sync` at call time)
    hub: TestHub;
    scenario: Scenario;
    index: number;          // the step's position, for messages
  }
  /** `step` is the step object as written in the JSON (`{ docEdit: {...}, peer?, expect? }`); a handler reads only its own key. */
  export type StepHandler = (step: ScenarioStep, ctx: StepContext) => void | Promise<void>;
  /** Registers the handler for the step kind named by the step's one non-meta key. Registering a kind twice throws. */
  export function registerStep(kind: string, handler: StepHandler): void;
  ```

  **The dispatcher.** The interpreter reads a step's kind (its one key that is not `peer`, `expect`, or `expectFail`),
  skips the step when it is tagged `"peer": "hub"`, looks the kind up in the table `registerStep` fills, and awaits the
  handler; it then checks the step's `expect`. A kind with no handler fails the scenario at that step with a message
  that names the kind (`scenario step kind "kill" has no registered handler`), never silently. The interpreter registers
  its own kinds through the same function, at module load. **This plan and GS-12a register only what they can run:**
  GS-4 registers `git`, `write`, `writeBinary`, `remove`, `docEdit`, `fsEvent`, `sync`, `peerRegister`, `peerRelabel`,
  and `restart` (the harness has `env.restart()`); the plan that adds the harness capability a step needs registers
  that step, so GS-13a registers `kill` (the harness `kill()` is GS-12a's) and the buffer steps (`FakeBufferHost` is
  GS-12b's), and GS-4 does not depend on either. The extension-only kinds are listed in GS-1's schema. A scenario that
  uses a kind before its plan lands is not in the fixtures directory yet, so nothing is red in between.

  The step kinds map to the harness as follows.
  - `git`, `write`, `writeBinary`, `remove` (the clone's checkout): `write`, `writeBinary`, and `remove` write the
    working tree **and fire no watcher event**; a scenario that wants one says `fsEvent` (F-97). This is the only way a
    scenario can create the lost-event case of GS-14 (V3).
  - `docEdit` (`{ path, content }`): `env.other.edit(env.sync.cloneState()!.attached[path], content)`. The document id is
    the one the clone is attached to, so the step is valid only after the first `sync` of a started peer.
  - `fsEvent` with `when: "now" | "while-closed"` (`watcher.fire`; for `while-closed` the interpreter advances the fake
    clock until `cloneState().gateClosed`, as the V3 test's `closeGate` does, and then delivers the event).
  - `settle` between steps, and `sync`: advance the fake clock with `env.settle()`, which returns when the controller
    has decided on the current HEAD and the gate is open. **`sync` has no quiescence signal beyond that** (`cloneState()`
    carries `head` and `gateClosed`, not "no pending work"), so the interpreter makes an expectation settle by polling:
    each `expect.doc` and `expect.disk` entry is checked with `waitFor` (`test-support.ts` near line 162) until it
    matches or 10 000 ms of real time pass, and the failure names the path and prints the last text it saw. The
    scenario's test sets its own timeout of 60 000 ms. `expect.rows` and `expect.pointer` are read once, after `sync`,
    because they are decided state, not settling state.
  - `restart`: `await env.restart()` (a window reload on the same folder). The registrant of `kill` is GS-13a.
  - `peerRegister` (`{ path, at, doc: "current" | "new", text? }`): the key's blob is `git rev-parse <at>:<path>` in
    the clone. `new` is the harness's `other.register(path, blob, text)`. `current` registers the document the clone
    is attached to, which needs a generation: **add `OtherPeer.registerCurrent(p, blob, docId)` to `clone-harness.ts`**,
    which calls the existing `registerExisting(p, blob, doc, gen)` with `gen = nextGeneration(registryView(), p)` (both
    exported by `@quarto/quarto-git-epochs` and the harness).
  - `peerRelabel` (`{ path, from, to }`): **add `OtherPeer.relabel(p, oldBlob, newBlob, doc)`** that calls the registry
    client's `moveForward` (`registry-client.ts` near line 158) and flushes, with both blobs resolved by `git rev-parse
    <rev>:<path>`. `OtherPeer.register` and `registerExisting` exist and `retire` is old-registry.
  - Steps tagged `"peer": "hub"` are skipped, so no two-peer assertion exists outside GS-25c.

  **Event model.** `makeCloneEnv`'s watcher is a fake that fires only when told (`FakeWatcher` in `test-support.ts` near
  line 49), so a `git` step (a `stash pop`, a `checkout <rev> -- file`) delivers no file event by itself. After every
  `git` step the interpreter compares the working tree before and after and fires one watcher event per file that
  differs: `watcher.fire('create', abs)` for a path absent before the step and present after, `fire('delete', abs)` for
  a path present before and absent after, and `fire('change', abs)` for a path whose content changed (`FakeWatcher.fire`
  takes all three kinds, `test-support.ts` near line 63). Events fire at `now`, unless the step says `while-closed`; without this a scenario
  cannot show a row 1 merge, and GS-14's lost-event case (V3) would pass for the wrong reason. `write` and the other
  working-tree steps are the exception above.

  **Setup boundary.** Every scenario starts with `git init`, config, a `write`, an add, and a commit, and
  `makeCloneEnv` needs the initial files up front (to publish and attach before `sync.start()`, `clone-harness.ts`
  near lines 110 to 123), and builds its own origin with `repoWith(files)` (near line 111). The steps up to and
  including the first commit build the origin repository with plain git; **add an `EnvOptions.origin` field** (the path
  of a repository the interpreter already built) that `makeCloneEnv` uses instead of calling `repoWith`, so the call is
  `makeCloneEnv(hub, {}, { origin })` and its `files` argument is `{}` (the origin already holds the files). The peer
  starts after that commit; this plan passes no `SyncOptions`, and the option threading that lets a later plan reach the
  clone's seams (`opts.options?.clone`) is GS-12a's; `docEdit` and `peerRegister` need an attached document and so follow it.

  **Config steps.** `cloneRepo` forces `core.autocrlf=false` on the clone (`git-fixtures.ts` near line 67, so that a
  Windows runner's global `true` cannot give the clone CRLF files while it is being created). A scenario that sets
  `core.autocrlf` therefore needs its value on the clone as well as the origin: the interpreter runs a `git config`
  step in the origin before the clone exists, and hands the clone's value to `makeCloneEnv` through its existing
  `prepare` hook (`prepare(clone, origin)`, which runs after `cloneRepo`), so an autocrlf scenario reaches the clone.
- [x] **Finding the scenario files.** The package's `exports` map has `.` and `./probe` (and `./baseline` once
  [GS-3a](gs-03a-ts-baseline-key.md) lands; GS-3a and this plan run in parallel, so this plan relies on neither), so
  the interpreter cannot import the fixtures by package name. Use a relative path from the test file to
  `ts-packages/quarto-git-epochs/fixtures/scenarios`, as `registry-crosscheck.e2e.ts` does for the goldens (near line
  22).
- [x] **`expect.rows`** (F-96). The clone does not expose its per-file decision row today. [GS-13a](gs-13a-clone-decide.md)
  adds `lastRows: Record<string, number | '-'>` to `CloneState` (the rows of the latest decision, `'-'` for a file that
  was not a candidate), and the runner compares `String(state.lastRows[path])` with the step's `rows[path]`. **Until
  GS-13a lands the interpreter ignores `rows`**, and a comment names GS-13a. The flip is a checklist item of GS-13a, not
  of this plan: "the TypeScript scenario interpreter reads `expect.rows` from `CloneState.lastRows`" (GS-13a owns
  it, because GS-13a adds `lastRows`; the comment in the interpreter names that item). `expect.doc` and `expect.disk` compare text
  after CRLF normalization, so a line-ending-only edit cannot be tested through a scenario (GS-14 uses a plain vitest
  test for it).
- [x] **`expect.pointer`** (F-109). The owner's pointer needs an extension owner: `makeCloneEnv` builds a clone
  (`meta.ownerId` unset, no `owner` key in the index, `ownerPointerWriter()` returns the no-op writer), and
  `HeadlessOwner` is a document-level fake. [GS-17a](gs-17a-owner-column.md) builds the owner harness
  (`makeCloneEnv(hub, files, { owner: true })`, with `CloneEnv.pointerOf(rel)` reading the index's `files[rel]`). The runner checks
  `expect.pointer` (`"same"` or `"flipped"`, compared with the pointer's document id before the step) **only when
  `env.pointerOf` exists**; until then it skips the check, with a comment that names GS-17a. A scenario asks for an
  owner harness by listing `owner` in its `peers` (the contract and GS-1 allow the value).
- [x] The scenarios run on Windows unchanged (no shell): scenario `write` paths use `/`; convert with `path.join` for
  the disk and keep `/` for document keys. `settle` uses real waits (`clone-harness.ts` near lines 132 to 143); note
  them for GS-28.
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck.

## Out of scope

Individual defect scenarios: each fix plan (GS-13a, GS-13b, GS-13c-1, GS-13c-2a, GS-13c-2b, GS-14, GS-15, GS-18b) adds
its own. The owner harness (GS-17a) and `lastRows` (GS-13a).

## Notes from the run

- **Smoke scenario order.** GS-1's `runner-smoke.json` already ran in the order the interpreter needs (`git init`,
  config including `commit.gpgsign false`, `write`, `add`, `commit`, then `docEdit`, `sync`); no fixture change.
- **Setup boundary.** The setup ends at the first `git commit` (steps tagged `peer: "hub"` are dropped first). It builds
  the origin in a temp directory with plain git, `makeCloneEnv(hub, {}, { origin })` publishes and attaches, and the
  interpreter settles once before the first post-setup step so `docEdit` finds an attached document. A setup
  `git config core.autocrlf` is replayed on the clone through `prepare`.
- **Added to the harness:** `EnvOptions.origin`, `OtherPeer.registerCurrent(p, blob, docId, gen?)` and
  `OtherPeer.relabel(p, oldBlob, newBlob, doc)`.
- **Registered kinds:** `git`, `write`, `writeBinary`, `remove`, `docEdit`, `fsEvent`, `sync`, `peerRegister`,
  `peerRelabel`, `restart`. `kill` and the buffer steps are GS-13a's. `settle` as a step is not a kind (the plan's
  `sync` is the settle step).
- **Decided:** a `git` step and `fsEvent` accept an optional `when: "while-closed"`; `fsEvent` takes an optional `kind`
  (default `change`). `peerRegister` passes the optional `gen` through. An `expect` mismatch names the path and the last
  text seen; `runScenario` takes `{ expectTimeoutMs }` (default 10 000) so a test can shorten it.
- **Skipped until later plans:** `expect.rows` (reads `CloneState.lastRows` only when it exists; GS-13a owns the flip)
  and `expect.pointer` (only when `env.pointerOf` exists; GS-17a). Both are comments in `scenario-runner.ts`.
- **For GS-28:** `settle` uses real waits (`sleep(20)` per fake-clock step, up to 20 s) and the runner's expectation
  poll uses 50 ms real sleeps up to 10 s.
- **End to end:** the smoke scenario runs through the real `ProjectSync`, a real hub, and real git repositories:
  `cd vscode-sync-experiment && npx vitest run src/core/clone/scenario-runner.test.ts` plays `runner-smoke` (a document
  edit lands on disk, a disk edit with an `fsEvent` lands in the document; both inspected through `expect`) and passes;
  the dispatcher tests pass; the full vitest suite (52 files, 505 passed, 1 skipped) and `npm run typecheck` pass.

## Clears

[GS-13a](gs-13a-clone-decide.md) can start once GS-3b, GS-12a, GS-12b, and GS-20a are also done.
