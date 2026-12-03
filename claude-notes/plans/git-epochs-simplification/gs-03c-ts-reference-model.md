---
title: 'GS-3c: TypeScript reference model with an exhaustive small-scope check'
date: 2026-12-02
description: Adds a pure, in-memory reference model of one or two files and the peers around them to ts-packages/quarto-git-epochs, exported as ./model and driven by the event menu through GS-3b's decide, plainCommits, arrivalCase, and startupInputs and the shared fixtures, with a three-way token merge and its own generation rule, and an exhaustive depth-bounded search (two files, depth 4) that checks the no-loss, convergence, idempotent-decision, no-overwrite, and dropped-file invariants. It is an executable restatement of the contract, and GS-18c is its conformance test.
status: done
depends-on: [gs-3b]
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-3c"
files: ["ts-packages/quarto-git-epochs/src/model/state.ts", "ts-packages/quarto-git-epochs/src/model/model.test.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-3b](gs-03b-ts-pure-core.md) (`decide`, `plainCommits`, `arrivalCase`, `startupInputs`, and through it GS-1's fixtures) ·
**Branch:** `gs/3c-ts-reference-model`. Decision BM (the model-based test plans).

## Goal

Five review rounds found defects of one family: a rule that holds for one event passes the unit tests and fails for a
sequence of events (a dropped file merged by ordinary sync, a clean detached file that takes row 2 at every decision, a
re-pair that inserts text twice). Example-based tests find these one review at a time. This plan restates the
[contract](../../designs/git-epoch-registry-contract.md) as a small executable model and searches every short event
sequence of it, so the next sequence-shaped defect fails a test instead of a review.

The model is pure TypeScript with no git, no disk, no Automerge, and no clock. It uses the real pure functions of GS-3b
(`decide`, `plainCommits`, `arrivalCase`, `startupInputs`) for every decision it makes, so a change to a decision row
changes the model too. It does not call `relabel`, which needs an Automerge document: the registry is a plain map, and
the model implements the generation rule itself and checks it against the fixtures (see the unit tests below). What the
model adds is the glue the contract describes in prose: which events change which fields, in what order, and what an
ordinary sync does between decisions.

**The model and the code can disagree.** A divergence between the model and the extension (found by GS-18c's generated
scenarios, which are the conformance test) is a bug in one of them. The plan that finds it decides which one, by
reading the contract, and fixes that one in the same change.

## Model

Files: `ts-packages/quarto-git-epochs/src/model/state.ts` (types and `step`), `model/events.ts` (the event menu and
`enabled(state)`), `model/invariants.ts`, `model/explore.ts` (the search), `model/index.ts` (re-exports them), and
`model/model.test.ts`. The folder is exported as `@quarto/quarto-git-epochs/model` (the `./model` entry in
`package.json` `exports`, below) and not from `src/index.ts`: it is test support that GS-18c imports.

State, per file (one file, then two):

- `disk`: a token list, or `absent`, or `unreadable`. A token is a short string such as `"X1"`; text is the token list
  joined with newlines, so a line-ending fold is out of scope (GS-3a pins it).
- `head`: the version id of HEAD's blob for the file (`v0`, `v1`, ...) and its token list.
- `doc`: the shared document as an ordered token list, M below. A document is not Automerge: an edit inserts or deletes
  whole tokens. **The merge is three-way** (decision BU), over the baseline B (the attachment's token list at its
  baseline heads), the disk D, and the document M: the result is `M minus (B minus D)` plus `(D minus B)`. A token that
  the disk deleted since the baseline leaves the document, a token that the disk added joins it, and a token already in
  M is not added again, so no token is ever doubled. Tokens already in M keep M's order, and the new tokens follow in
  D's order (positions are never asserted). A file with no baseline merges as if B were M (only the disk's additions
  land), which is the ordinary reconcile's `noBaseline: 'merge-at-current'`; the decision's own ungated pass skips a file
  with no baseline (`noBaseline: 'skip'`).
- The attachment, with the contract's fields: `state` (`attached`, `detached`, `removed`), `doc` (null only in state
  `detached`: the file was decided at this blob with nothing shared to attach to, decision BQ), `blob`, `gen`, `baseline`
  (the document's token list at those heads, or none), `pending`, `bufferStale`, `suspect`, `diskRewritten`, and
  `noticed` (whether the detach notice has been shown). The names match [GS-12a](gs-12a-extension-baseline.md)'s
  `Attachment`, for the reader's convenience only: the model defines its own types and imports nothing from the
  extension.
- `buffer`: `none`, `clean`, or `dirty`, and the binding's mirror text.
- `gate`: open or closed, and whether a decision is requested.
- The registry: a plain map of entries `(path, blob, doc, gen)`, for this peer's document and the other peers' documents.
  The model implements the generation rule of decision AD itself: a relabel from `oldBlob` to `newBlob` keeps the
  document's generation only when no other document is registered at `(path, newBlob)`, keeps its own when it already
  holds that key, and otherwise (and for a document with no entry under `oldBlob`) takes `max + 1` over the path.
- `lastDecision`: the HEAD blob each file had at the last decision, used for `blobChanged`.

Peers: the subject (an extension clone peer, then the extension owner, and a hub-driven pointer for followers) and any
number of abstract other peers that only act through events.

Event menu (the same menu as [GS-18c](gs-18c-generated-scenarios.md)): collaborator edit (a unique token inserted by
another peer); external disk edit; file unreadable or absent (the sparse case), and its return; buffer open, type, save,
close without saving, Revert, Overwrite; git commit, switch to another branch, stash, stash pop, restore,
`checkout HEAD -- file`, `reset --hard`; sparse checkout set; process kill and restart; settle (advance the gate until
quiet, so ordinary sync and at most one decision run; a macro-event); registry events from a second peer (register, relabel, and **the registry gains the key**: a second peer registers
`(path, blob)` for a path whose subject entry is detached with `doc: null`).

`step(state, event)` applies one event and returns the next state. Decisions call `startupInputs` after a restart and
`decide` for every candidate file, then apply the row's action by the contract's table (row 2 merges the disk into the
document at the baseline, three-way, and records a discard, row 3 and row 4 relabel through the model's generation
rule, row 5 and row 6 follow the table, `-` does nothing). A clone peer's row 6 attaches to the canonical document and then detaches when the registry has one for HEAD's
blob, and otherwise records a detached entry with `doc: null`; both show the notice once. When the registry gains the
key for a `doc: null` entry, the model shows the notice with "Adopt shared version" once and keeps `doc: null` until
the user adopts. Between decisions, an ordinary sync merges a disk edit (three-way, at the baseline) for a participating file whose
attachment blob equals HEAD's blob, and requests a decision (and returns) for one whose blob differs (decision BF).

Rules that exist only as flags, so the first failing test can switch them off:

- `stayDetached` (decision BN): a detached file with an unchanged blob is not a candidate.
- The stale-blob guard (decision BF): ordinary sync does not merge a file whose attachment blob differs from HEAD's.
- A relabel never applies to a detached file whose blob changed (decision BN).

## Invariants (checked after every `settle`)

Unique tokens mark every edit, so a token is checked for count and never for position.

1. No loss and no doubling: each token appears exactly once in the document, or not at all when an owner discard removed
   it, and never twice.
2. Convergence: for an unbound attached file, disk equals document; for a bound file whose buffer is clean, buffer
   equals mirror equals document.
4. Idempotent decision: a second decision with no new events changes no document, no baseline, no registry entry, and
   shows no new notice (a clean detached file stays quiet, with or without a document: a detached entry with
   `doc: null` does not repeat its notice at later decisions, and shows the adopt notice exactly once after the
   registry gains the key).
5. No overwrite of uncommitted disk text that is not in the document, and no relabel of a document that another peer
   holds at its old blob.
7. A file that a decision dropped (unreadable, absent, failed attach) is decided again and is never merged by ordinary
   sync meanwhile.

The kill invariant (6) and the one-discard-one-notice invariant (3) need the real harness and belong to GS-18c.

## Tests first

All in `ts-packages/quarto-git-epochs/src/model/model.test.ts`. The first run fails because the test file imports
`./state.js`, `./events.js`, `./invariants.js`, and `./explore.js`, which do not exist (the failure is the unresolved
import, not an assertion). Then build the model with the old behavior first and the rules switched on one at a time.

- [x] **The model with the contract's old behavior fails.** Run the exhaustive search with `rules = { stayDetached:
  false, staleBlobGuard: false }` (a detached file is a candidate, ordinary sync merges a file whose blob differs). The
  search finds a counterexample to invariant 4 (the clean detached file takes row 2 at every decision) and one to
  invariant 7 (a dropped file is merged by ordinary sync). The test asserts that both counterexamples exist, and prints
  each minimal sequence. Then run it with the rules on and see no counterexample.
- [x] **A model unit test per rule**, each a fixed event list: the three-way merge itself (a token the disk deleted
  leaves the document, a token the disk added joins it once, a token in both is not doubled); the doubled re-pair (an
  owner stash, a collaborator edit, Overwrite) ends with the token once; a dropped file and a `settle` with ordinary sync
  between two decisions merges nothing; the clean detached file at a second decision shows no notice; a row 6 with
  nothing registered records a `doc: null` detached entry, and a second decision and a `settle` show no second notice;
  after "the registry gains the key" the adopt notice appears once and the entry still has `doc: null`.
- [x] **The generation rule agrees with the fixtures.** The model's relabel generation rule reproduces every
  `op: "moveForward"` row of `decision-tables/registry.json` and every `op: "relabel"` row of
  `decision-tables/registry-attach.json` (GS-24 merges the second file into the first), by loading the row's entries
  into the model's plain map and comparing the resulting entries.
- [x] **Fixture agreement.** Every row of `decide.json`, `arrival-cases.json`, and `startup-decide.json` that the model
  can express is reproduced by driving the model to that input and checking the row the model's decision takes. A
  fixture row the model cannot express is listed in the test by id, with a reason.
- [x] **The exhaustive search.** Two files, depth 4 (events, not steps: a `settle` is one macro-event and counts once
  toward the depth). Assert invariants 1, 2, 4, 5, and 7 after each `settle`. The search is breadth first with state
  de-duplication:
  - **State hash fields.** For each file: the disk (a token list, `absent`, or `unreadable`), HEAD's blob version and its
    token list, the document's token list, the attachment (`state`, `doc` or null, `blob`, `gen`, the baseline's token
    list or none, `pending`, `bufferStale`, `suspect`, `diskRewritten`, and the `noticed` count capped at 2), the buffer
    (`none`, `clean`, or `dirty`, and the mirror's token list), the registry entries for the path (every document), and
    the blob at the last decision. Shared: the gate (open or closed, and whether a decision is requested), whether the
    process is alive, and the count of shown notices per kind capped at 2 (so invariant 4 can see a second notice). The
    step number is not hashed.
  - **Symmetry reduction.** Tokens are renamed in order of first use in the canonical serialization, document ids and
    blob versions likewise, and the two files are ordered: of the two serializations (file one first, file two first),
    each after renaming, the search keeps the lexicographically smaller.
  - The test sets its own timeout (generous, in the `it` options) and asserts no wall-clock time. It reports the
    number of states it visited (a `console.info` line), and "Notes from the run" records it. A deeper run is manual:
    `GS_MODEL_DEPTH=5 npx vitest run src/model` (the default is 4).

## Checklist

- [x] Tests above, written first.
- [x] `model/state.ts`, `model/events.ts`, `model/invariants.ts`, `model/explore.ts`, and `model/index.ts`. The model
  calls GS-3b's `decide`, `plainCommits`, `arrivalCase`, and `startupInputs` and no copy of them; it implements the
  generation rule itself (the fixture-agreement test above holds it to the registry fixtures) and does not call
  `relabel`.
- [x] `package.json`: add a `./model` subpath to the `exports` map, beside `./probe` and (once GS-3a has landed)
  `./baseline`: `{ "types": "./src/model/index.ts", "source": "./src/model/index.ts", "import": "./dist/model/index.js"
  }`. The `tsconfig.json` already compiles `src/**/*` into `dist/`. The model imports no `node:` module, so a consumer
  that bundles from the `source` condition (vitest and esbuild in `vscode-sync-experiment`) needs no build. Do not
  export it from `src/index.ts`.
- [x] A minimal-sequence printer: a failing invariant prints the shortest event list (the search is breadth first, so the
  first counterexample is shortest) as a GS-4 scenario step list where the events map onto steps, so a counterexample can
  seed a regression fixture.
- [x] State in the file header of `model/state.ts` that the model is an executable restatement of the contract, that a
  model/code divergence is a bug in one of them, and that the plan that finds it decides which.
- [x] Gate: `npx vitest run` and `npm run typecheck` in `ts-packages/quarto-git-epochs`.

## Out of scope

VS Code behavior, real git, Automerge semantics (merge order, change messages, heads), and timing. The hub's decision
(GS-2 and GS-6a-1 and GS-6a-2 carry its tests). Replaying the model against the real clone: [GS-18c](gs-18c-generated-scenarios.md), the
conformance test.

## Notes from the run

**End to end.** This plan is test support with no user-visible surface. The "end to end" run is the search itself:
`npx vitest run src/model` in `ts-packages/quarto-git-epochs`, output inspected.

- Depth 4: about 10,000 states per role (owner and clone), about 1 s each. Depth 5 (`GS_MODEL_DEPTH=5`): 72,259 states
  (owner) and 72,022 (clone), about 12 s together. Both are clean with the rules on.
- Old behavior (`stayDetached: false`, `staleBlobGuard: false`), clone role, 4,847 states, both counterexamples found.
  Minimal sequences, as printed by `formatCounterexample`:
  - Invariant 4: `collab`, `settle`, `checkout HEAD -- f0.qmd` (the clean detached file takes row 2 at every decision).
  - Invariant 7: `unreadable`, `switch`, `settle`, `return` (ordinary sync merges the file that the decision dropped).
- Fixture agreement: every extension-peer row of `decide.json` that has no jj and no `ReadOnly` policy, every expressible
  extension row of `arrival-cases.json`, and every row of `startup-decide.json` passes. Skipped by id with a reason in
  the test: the hub rows and jj rows of `decide.json` (the model drives the extension peer only; no jj), and the hub,
  binary, `ReadOnly`, already-attached, and environment rows of `arrival-cases.json`.

### Decided (the plan left these open)

- A single `settle` runs ordinary sync, then at most one decision when one is requested, then ordinary sync again (the
  gate reopens). The search also applies one implicit, uncounted `settle` to every visited state before checking, so a
  sequence that ends in a dropped or stale file is still seen within depth 4. Invariant 4 forces a second decision
  (`requested: true`) on that settled state, because a real second decision only follows an event.
- `lastDecision` is not a separate field: `blobChanged` is `att.blob !== head.v`, which is the same thing, and the
  startup decision uses `startupInputs` over a record built from the attachments. The gate is `requested` and
  `alive`; there is no separate open/closed bit (a requested decision keeps ordinary sync suppressed).
- `absent` (a sparse removal) is enabled only for a clean file, because git refuses to remove a dirty one. `unreadable`
  keeps the text (`hidden`) and `return` gives it back.
- A token that the disk deleted since the baseline is a deletion, not a loss (decision BU), and so is disk text that
  `restore` or `reset --hard` throws away. Both are recorded in `discarded` for invariant 1.
- A join merges the disk at the blob: the baseline after `join-with-notice` is the blob's text, and the caller's
  three-way merge brings the disk in. (The first version used the document as the baseline and deleted a collaborator's
  token on the second switch.)
- `peerHold` (another peer attached to the subject's document) and `peerRelabel` are added to the event menu so that
  invariant 5's relabel clause can fire. A relabel of a held document forks it instead (model rule).

### Open finding for the owner (not resolved by this plan)

Invariant 4 is checked only when no file has a dirty bound buffer. With a dirty buffer the search finds this: a disk
edit made while the buffer is bound and dirty, then `git commit -a` (row 3 relabel), leaves the baseline behind the
document (decision V: a bound file is never reconciled). A second decision then reads the file as row 2
(`blobChanged` false, disk equals the blob, disk differs from the lagging baseline), and a clone detaches with a notice
that it should not show. Minimal sequence for a clone: `diskEdit`, `bufOpen`, `bufType`, `commit`. The contract's
decision BY gates the backstop on "disk differs from the mirror", but here the mirror (which holds the typing) differs
from the disk, so the gate does not stop it. Whether the code, the contract, or the model changes is a design question
for GS-18c or the owner. The carve-out and this note are the only record until then.

### Unexplained flake

One full `npx vitest run` in the package (20 files) reported one failed test in a file other than the model's, and
the immediate rerun passed (513 passed, 51 skipped). Not attributed.

## Clears

[GS-18c](gs-18c-generated-scenarios.md) can start as far as GS-3c goes (the only plan whose `depends-on` names GS-3c).
