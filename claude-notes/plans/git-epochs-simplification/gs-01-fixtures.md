---
title: 'GS-1: Shared fixtures for the per-file decision, added beside the old ones'
date: 2026-12-01
description: Adds the decide (with its stayDetached input and a per-row table of actions and events), startup (over files rows, no docMatches, no attach map), baseline, baseline-key, arrival-cases, repair, and scenario-schema fixtures (including the extension-only step kinds and the step-dispatcher contract) and the validators that check them, adds the discarded event and the discard change-message key to the vocabulary and the Rust constant, adds the blob-changed-while-skipped scenario and the runnable smoke scenario, adds the new row expectations to the existing scenarios, and keeps both old suites green, without removing anything the old code reads.
status: done
depends-on: []
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-1"
files: ["ts-packages/quarto-git-epochs/src/fixtures.test.ts", "crates/quarto-git-epochs/src/vocabulary.rs", "ts-packages/quarto-git-epochs/src/vocabulary.ts", "ts-packages/quarto-git-epochs/fixtures/vocabulary.json", "ts-packages/quarto-git-epochs/fixtures/decision-tables/startup.json", "ts-packages/quarto-git-epochs/fixtures/decision-tables/arrival.json", "ts-packages/quarto-git-epochs/fixtures/decision-tables/registry.json", "crates/quarto-git-epochs/tests/integration/scenarios.rs", "ts-packages/quarto-git-epochs/src/scenarios.test.ts", "ts-packages/quarto-git-epochs/fixtures/scenarios/amend.json", "ts-packages/quarto-git-epochs/fixtures/scenarios/autocrlf-checkout.json", "ts-packages/quarto-git-epochs/fixtures/scenarios/binary-changed-by-checkout.json", "claude-notes/plans/quarto-rules-scss-audit-investigation/img.png", "ts-packages/quarto-git-epochs/fixtures/scenarios/commit.json", "ts-packages/quarto-git-epochs/fixtures/scenarios/file-added-and-removed-by-checkout.json", "ts-packages/quarto-git-epochs/fixtures/scenarios/pull.json", "ts-packages/quarto-git-epochs/fixtures/scenarios/rebase-stopped.json", "ts-packages/quarto-git-epochs/fixtures/scenarios/reset-hard.json", "ts-packages/quarto-git-epochs/fixtures/scenarios/save-then-commit.json", "ts-packages/quarto-git-epochs/fixtures/scenarios/stash-and-pop.json", "ts-packages/quarto-git-epochs/fixtures/scenarios/switch-and-back.json", "ts-packages/quarto-git-epochs/fixtures/decision-tables/classify.json"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** nothing (`depends-on: []`) ·
**Branch:** `gs/1-fixtures` off `feature/git-epochs`. Nothing is pushed.

## Goal

Both implementations build the new pure functions against one set of fixtures
([contract, Fixtures](../../designs/git-epoch-registry-contract.md#fixtures)). This plan writes the data and the
schema validators, and the small changes that keep the old suites green while the new data sits beside the old. It is
additive: the old fixtures stay, because the old code reads them until GS-24 removes it. Two old suites are strict and
would go red otherwise: the vocabulary test in each language asserts that the exported event list equals
`vocabulary.json` exactly, and the old registry reader and the old scenario runners fail on rows and steps they do not
know.

## Checklist

- [x] Test first: extend `ts-packages/quarto-git-epochs/src/fixtures.test.ts` with a validator for each new schema
  below, and run it to see it fail because the files are missing.
- [x] `decision-tables/decide.json`: the schema has a `peer` field (`hub` or `extension`) beside `role`, so the hub
  owner and the extension owner are separate rows (they differ in `policy`, which only the hub has), and the
  `expected.action` strings are the closed list `ordinary-sync`, `relabel`, `arrive`, `detach-notice`,
  `create-flip-seeded`, `detach-ask`, which this plan also writes into `vocabulary.json` as `actions` (two languages read
  them). Every `expected` is `{ row, action, event?, arriveIfCanonicalElsewhere? }` with `row` a string (`"1"` to `"6"`,
  or `"-"` for a file that is not a candidate, which carries no `action` and no `event`), and every `action` and
  `event` comes from the table in [Decide rows](#decide-rows) below, never from the author's memory of the old code. The input has a boolean `stayDetached` (default false; decision BN): true when the file's state is `detached`
  and its blob is unchanged. The hub has no detached state, so every hub row carries `stayDetached: false`. One row per
  table row and per peer and role (owner on the hub, owner in the extension, clone peer), rows that match two conditions to pin the order (an ordinary commit, with `blobChanged`,
  `plainCommits`, and `diskEqBlob` all true, must give row 3; `reset --soft` and `reset --mixed` must give row 4),
  the colocated jj and `ReadOnly` variants, a row 2 row for `git restore` and `git checkout -- file` on an owner, an
  extension owner, and a clone peer (decision S), a row 1 row for `git checkout <rev> -- file` and `git stash pop`, a
  row 3 row for the commit that closes a `merge --squash` or a `cherry-pick -n`, and `arriveIfCanonicalElsewhere` on every row 4 expectation (true exactly
  when `diskEqBlob` is true; decision N). Three extension-peer rows pin `stayDetached` (decision BN): a detached file
  with an unchanged blob (`stayDetached: true`, expected row `-`: it is not a candidate); a detached file whose blob
  changed (`stayDetached: false`, decided like a file with no usable baseline, so `diskEqSynced` is false, and the
  relabel rows 3 and 4 never apply to it); and the same clean detached file at a second decision (the first decision's
  `detach()` nulled its baseline, so `diskEqSynced` is false, and `stayDetached: true` still gives `-`: no repeated
  row 2 and no repeated notice). A clone peer's row 6 has the one action `detach-ask` whether or not a canonical
  document exists (decision BQ): which record entry it leaves (a `doc`, or `doc: null`) is `enact`'s choice in GS-13a,
  so `decide.json` needs no extra row for it.
- [x] `decision-tables/startup-decide.json` (a temporary name; GS-24 renames it to `startup.json`): the row shape
  `{ id, record, head, blobs, expected }` (the [contract's fixtures section](../../designs/git-epoch-registry-contract.md#fixtures)
  describes the same shape), where `record` is `null`, `"v1"`, or `{ head, files: { "<path>": { doc, blob, gen, state, baseline } } }` with
  `doc` a string, or `null` only when `state` is `detached` (decision BQ: a detached entry decided with nothing shared
  to attach to; every other state needs a document), `state` one of `attached`, `detached`, `removed`, and `baseline`
  either `null` or `{ key, headsKnown }`. The fixture validator in `fixtures.test.ts` rejects a row whose entry has a
  null `doc` in any other state, because the record loader drops such an entry before `startupInputs` runs (the loader
  test is GS-12a's). **There is no
  `docMatches` and no attach map** (decisions AU and BB): the baseline and the registration are fields of the entry
  that names the document, so no check can say that a baseline belongs to another document. `headsKnown: false`
  stands for the impure check (the heads are in the document's history) that failed, and gives `baseline: "none"` for
  that file only. `blobs` is HEAD's path-to-blob map, and `expected` maps every path in `blobs` to
  `{ blobChanged, baseline: "use" | "none", stayDetached }`. Rows: a present record with HEAD unchanged (nothing
  changed, baselines used); HEAD changed for one file (`blobChanged` for that file only); no record (`null`: every file
  `blobChanged`, `baseline: "none"`); a baseline whose heads are missing (`headsKnown: false`); a file with no entry
  (`blobChanged` true, no baseline); an entry with `baseline: null`; a detached file whose blob is unchanged
  (`stayDetached`); a detached file whose blob changed (not `stayDetached`); a detached entry with `doc: null` and an unchanged blob
  (`stayDetached`, `baseline: "none"`: it carries no baseline, and the input reads the entry like any detached
  one); the same entry with a changed blob (not `stayDetached`); a `removed` entry; and `record: "v1"`
  (a version 1 record reads as no record). A corrupt record is the I/O layer's concern and gives `record: null`, so it
  has no row. Only the TypeScript package reads this file (decision BA: the hub keeps no record and runs no startup
  decision, so GS-2 has no reader). The old `startup.json` is not touched.
- [x] `decision-tables/baseline.json`: rows `{ id, kind: "text" | "binary", disk, checkpointHash, expected: {
  diskEqSynced } }`. `disk` is the disk text for a text row and hex for a binary row. `checkpointHash` is
  `sha256:<hex>` of the checkpoint's bytes as the hub read them (the UTF-8 of the checkpoint text, with its own line
  endings, not folded), and for a binary row `sha256:<hex>` of the file's bytes. Rows: the same text, the same text with
  CRLF in both directions (an LF checkpoint with a CRLF disk, and a CRLF checkpoint with an LF disk), an edited text,
  and a binary file, with the expected `diskEqSynced` from the [line-ending rule](../../designs/git-epoch-registry-contract.md#last-synced-baseline).
- [x] `decision-tables/baseline-key.json` (decision T): the golden `baselineKey` values for the same text, the same
  text with CRLF (equal keys), the same text with a lone CR (also an equal key: `normalizeText` folds a bare `\r` as
  well as `\r\n`, arrival.ts near line 39), an edited text, a text file whose bytes contain a NUL (still hashed as
  text, because the document kind decides), and a binary file. Only the TypeScript package reads it; the validator in `fixtures.test.ts`
  checks the shape.
- [x] `decision-tables/arrival-cases.json` (decision X; a temporary name that GS-24 renames to `arrival.json`): the
  contract's shape (`peer`, `role`, `policy`, `kind`, `disk`, `doc`, `attached`, `canonicalUnavailable`,
  `liveUnderOtherPath`, `caseCollision`, and `expected: { case, action, event }`; no `blob`, no `retiredByOther`, and no
  `jj`, because arrival is unsupported under colocated jj). Carry over the old rows that survive (the Create, Attach, and
  Join cases, the unavailable, fork, case-collision, and `ReadOnly` rows), drop the step 2a and 2b rows, move the old
  step 5 rows (a dirty file) into `decide.json` as row 6, and move the three old colocated-jj rows into `decide.json` as
  rows 5 and 6 with `jj: true`. A `ReadOnly` create leaves its document unregistered, so its row's `event` is none. Three judgments the contract leaves open are fixed here (decision CB): a `ReadOnly` hub at row 6 follows the owner's row 6 (`create-flip-seeded`, `seeded`), there is no row 4 under colocated jj, and a detached file whose blob changed has `plainCommits` false. The
  old `arrival.json` is not touched.
- [x] `decision-tables/registry-attach.json` (a temporary name; GS-24 merges its rows into `registry.json` and deletes
  it): rows for repair by attach blob with `args: { path, attachBlob, currentBlob, doc, generation }` (key gone and
  `attachBlob` equal to `currentBlob`: repair; key gone and `currentBlob` different: no repair; key present: no
  repair; a document with no attach blob: no repair; decision P) and for re-evaluation that runs only for a registered
  document that lost the tie (`op: "needsReevaluation"`, `args: { path, attachedDoc, blob }`, expected boolean), and
  for the relabel generation rule of decision AD (`op: "relabel"`, `args: { path, oldBlob, newBlob, doc }`: no document
  registered at `(path, newBlob)` keeps the generation; **another** document registered there gives `max + 1`; the
  relabeled document itself already holding the key `(path, newBlob, doc)` keeps its own generation (it is not "another"
  document, so the rule does not count it; GS-2 and GS-3b read this row); a row 6 document gives `max + 1`; each row also expects the attach entry's generation to equal the registered one, as the contract's
  relabel rule says). The new rows are in a new file because the old registry readers panic on an unknown op
  and read a `retired` field that the new rows do not have. `registry.json` is not touched.
- [x] Scenario schema: the `docEdit`, `sync`, `peerRegister`, `peerRelabel`, `bufferOpen`, `bufferType`,
  `bufferSave`, and `fsEvent` steps (decision R), the extension-only step kinds below (decision BT), the per-step
  `peer` tag, and the `expect` shape (`rows`, `doc`, `disk`, `pointer`; a `rows` value is a row or `-` for a file that
  is not a candidate), validated in `fixtures.test.ts`.
  - **Extension-only step kinds** (the shared schema carries them so a generated scenario is replayable, decision BT):
    `{ "restart": true }` (stop the extension and start a new one on the same folder, as a window reload does),
    `{ "kill": true }` (stop the extension without flushing, as a crash does), `{ "bufferClose": { "path" } }` (close
    the buffer without saving), `{ "bufferRevert": { "path" } }` (revert the buffer to the disk text), and `{
    "bufferOverwrite": { "path" } }` (save the buffer over a disk file that changed since the buffer loaded), beside
    the existing `bufferOpen`, `bufferType`, and `bufferSave`. The validator exports the list as a constant
    (`EXTENSION_ONLY_STEPS`: those eight kinds), and a scenario that contains any of them is an extension-only scenario.
    An interpreter that cannot run such a step skips the whole scenario, not the step: the Rust interpreter (GS-5) skips
    it with a reason, and its test asserts the skipped count equals the number of such scenarios. The kinds are
    separate keys, so a step still names exactly one kind.
  - **Dispatcher contract** (the TypeScript interpreter, [GS-4](gs-04-ts-scenario-runner.md), owns it): the
    interpreter keeps a table from step kind to handler, `registerStep(kind, handler)`. An unregistered kind fails the
    scenario loudly, naming the kind. The plan that adds the harness capability a step needs registers that step; this
    plan and GS-4 register only the kinds they can run. GS-4 registers `restart`; GS-13a registers `kill` and the
    buffer steps (the harness `kill()` and `FakeBufferHost` are GS-12a's and GS-12b's, and GS-4 does not depend on
    them). A shrunk generated counterexample that contains `kill` or buffer steps is written to
    `fixtures/scenarios/regression-<seed>.json` and replays in GS-4's interpreter once those handlers exist.
  - `peerRegister` takes an optional integer `gen` (F-97; the contract's step list has it: omit it to take the next
    generation, and set it to register the current document without displacing the peer's own). `peers` is a list whose
    values are `"hub"`, `"clone"`, or `"owner"`; a scenario whose `peers` names `owner` runs the extension-owner harness
    `makeCloneEnv(hub, files, { owner: true })` that GS-17a builds (the contract says so). GS-4 reads the schema, and
    GS-3b's replay skips any scenario that declares `peers`.
  - The validator today requires exactly one of `git`, `write`, `remove`, or `writeBinary` per step and a `verdict` on
    every `expect` (near lines 92 to 95): rewrite it to require exactly one key from the step-kind list (the old four,
    the new steps above, and the contract's step list), allow `peer`, `expect`, and `expectFail` beside it, keep allowing
    the old steps' `expectFail`, and relax the verdict clause to "present on steps of a scenario with no `peers`".
- [x] `fixtures/scenarios/runner-smoke.json` (F-97), with `peers: ["hub", "clone"]` and no `peer` tags (each
  interpreter plays only its own peer and skips steps tagged for the other, so an untagged step runs in both). The step
  order is the order that can run: `git init -b main`, `git config user.email`, `git config user.name`, `git config
  core.autocrlf false`, `git config commit.gpgsign false` (a runner's global signing setting must not fail the
  scenario's commits); `write` `a.qmd` (`"one\n"`); `git add a.qmd`; `git commit -m base`; then `docEdit` `a.qmd`
  (`"one\ntwo\n"`, which needs a document attached to `a.qmd`, so it comes after the commit that tracks the file);
  `sync`; `expect` with `doc` and `disk` both `"one\ntwo\n"`. A `write` step fires no file event of its own (GS-4 and
  GS-5 state it), so a scenario that needs the peer to see an author edit follows the `write` with an `fsEvent`: the
  file ends with `write` `a.qmd` (`"one\ntwo\nthree\n"`), `fsEvent` `{ path, when: "now" }`, `sync`, and an `expect` on
  `doc` and `disk`. GS-4 and GS-5 both run this file.
- [x] `fixtures/scenarios/blob-changed-while-skipped.json` ([contract, Fixtures](../../designs/git-epoch-registry-contract.md#fixtures),
  F-91): `peers: ["hub", "clone"]`. A file's blob changes at a commit while the file is absent from the disk (so a
  decision skips it), and the file then returns with the new blob's text. Steps: init and the four `config` steps (the smoke scenario's, including `commit.gpgsign false`);
  `write` `a.qmd` (`"one\n"`) and `b.qmd`; `git add a.qmd b.qmd`; `git commit -m base`; `sync`; `write` `a.qmd`
  (`"two\n"`); `git add a.qmd`; `remove` `a.qmd` (the index keeps `two`; there is no `sync` between this step and the
  commit, so no delete event reaches an open gate); `git commit -m two` (HEAD's blob for `a.qmd` changes, its working
  copy is absent), with `expect.rows` `{ "a.qmd": "-" }` (the absent-disk rule: not a candidate); then `git restore
  a.qmd` (the file returns with the new blob's text, and the index trigger closes the gate). The last `expect` asserts
  `rows` `{ "a.qmd": "5" }` (**row 5, never row 2**: `blobChanged` is true against the blob at which a row was last
  applied, the disk equals the blob, and the span holds no commit), `disk` `{ "a.qmd": "two\n" }`, `doc` `{ "a.qmd":
  "two\n" }`, and `pointer` `{ "a.qmd": "flipped" }` (the new document is created and the old one keeps its text, which
  `pointer: flipped` pins). The validator checks the shape. **GS-6b-2 runs it first, in the hub interpreter**; GS-5's runner skips it
  through a named skip list until then, and the old runners skip any scenario that declares `peers`, so nothing is red
  here. The TypeScript interpreter takes it up in GS-13a.
- [x] Add `expect.rows` only to the steps of the 11 existing scenarios that **already carry a `verdict`** (the last one
  or two git steps of each), beside it: a step with an `expect` and no `verdict` panics the old Rust runner
  (`scenarios.rs` near line 186) and fails the old TypeScript runner (`scenarios.test.ts` near line 104). The values
  are in [Row expectations for the existing scenarios](#row-expectations-for-the-existing-scenarios) below. **Derivation
  rule:** replay the scenario's steps as one peer that applies a row after every git step (the replay of GS-3b); a
  `write` step counts as the peer's own synced edit; list in `rows` every path that is tracked at HEAD after the step
  (only listed paths are asserted, so a path left out is not checked). A step whose gate would hold the decision (a
  stopped rebase) gets no `rows`.
- [x] `vocabulary.json`: add `discarded` to `events`, add the `actions` list, and add the discard marker's change
  message as the string key `"discardChangeMessage": "git:discarded"` (decision AX; the name is this plan's choice, and
  the contract's Fixtures section leaves it to GS-1). Add `discarded` in every copy of the event list, appended
  **last** in each (the exact-equality tests would fail otherwise): `vocabulary.rs` (`EVENTS: [&str; 10]` becomes 11,
  the enum, and `EventKind::ALL`; `as_str` is `EVENTS[self as usize]`, so the enum's order must equal the JSON's, and the
  vocabulary test zips `ALL` with `EVENTS`, which stops at the shorter list without failing, so also assert the
  lengths), `vocabulary.ts`, and the third copy in `fixtures.test.ts` (near lines 14 to 25, asserted in the
  `vocabulary` describe). **The constant has one owner per language.** This plan adds the Rust constant `pub const
  DISCARD_CHANGE_MESSAGE: &str = "git:discarded";` in `crates/quarto-git-epochs/src/vocabulary.rs` and the JSON key,
  and does not read the TypeScript constant (GS-9 has no dependencies and owns `DISCARD_CHANGE_MESSAGE` in
  `ts-packages/quarto-git-epochs/src/vocabulary.ts`, which may or may not have landed first). Test first: the Rust
  vocabulary test (`tests/integration/vocabulary.rs`) asserts the Rust constant equals `vocabulary.json`'s
  `discardChangeMessage`, and the `vocabulary` describe of `fixtures.test.ts` asserts the key's value is the literal
  `git:discarded`; both fail until the key exists. The test that the three copies (JSON, Rust, TypeScript) agree is
  [GS-24](gs-24-fixtures-cleanup.md)'s. `registry.test.ts` imports `EVENTS` from `vocabulary.ts` and compares it with
  the JSON, so the event list needs no edit there. `held`, `reset`, and `retired` stay until GS-24, and GS-22 and
  GS-23b drop them from the enums only together with the JSON (see those plans). **There is no `discarded-cbor.json`**
  (decision AX: the owner's discard is a change message, not an ephemeral CBOR message). GS-10 commits the one golden
  document that carries the message, and GS-9 owns the metadata reader.
- [x] `decision-tables/plain-commits.json`: rows `{ id, reflog: [subjects], expected }` for an empty reflog (false), a
  span of `commit:`, `commit (amend):`, and `commit (initial):` subjects (true), a span with a `checkout` entry (false),
  and a span with `reset: moving to HEAD` (false). It also has one row each for the three commit kinds that git's
  reflog writes with a different subject and that are **not** plain: `commit (merge): ...`, `commit (cherry-pick): ...`,
  and `commit (revert): ...` (false). The matcher is a prefix match on exactly `commit:`, `commit (amend):`, and
  `commit (initial):`, so a hand-resolved merge or a cherry-pick is not a plain commit and its files are not relabeled
  as an author's edit; these rows pin that against a future loosening of the match. Both languages read the file (GS-2
  and GS-3b).
- [x] Pin the golden documents against line-ending conversion: add `ts-packages/quarto-git-epochs/fixtures/golden/*.bin
  binary` to the repository's root `.gitattributes`, beside the other byte-exact fixture pins. The Automerge documents
  contain NUL bytes, which git's heuristic usually treats as binary, but a Windows checkout with `core.autocrlf=true`
  must never be left to guess about a byte-compared fixture. The JSON fixtures carry CRLF and NUL as escapes, never as
  raw bytes, so they need no pin.
- [x] The old simulated scenario runners (`scenarios.rs` and `scenarios.test.ts`) skip any scenario that declares
  `peers`, so the new scenarios and the new step kinds never reach them. The skip happens **before the run**, as a
  `continue` in the Rust loop and an `it.skip` (or a filter) in the TypeScript one: both loops assert
  `results.len() >= expected` after the run (`scenarios.rs` near line 217, `scenarios.test.ts` near lines 123 to 124), so
  a skip that returns an empty result fails that assertion for `runner-smoke.json` and for
  `blob-changed-while-skipped.json`. Test first: add both files and see both old runners fail on them, then add the
  skip.
- [x] Gate: `npx vitest run` and `npm run typecheck` in `ts-packages/quarto-git-epochs`,
  `cargo clippy -p quarto-git-epochs --all-targets -- -D warnings`, and `cargo nextest run -p quarto-git-epochs` (the Rust
  side must still pass: it reads only the old files, plus the vocabulary change above), plus the Windows cross-check from
  `.claude/rules/cross-platform.md` (this plan edits `vocabulary.rs` and `scenarios.rs`).

## Decide rows

The table below is the source of every `expected` in `decide.json`. It restates the contract's [decision
table](../../designs/git-epoch-registry-contract.md#the-table) and its role, jj, and `ReadOnly` text, and the event names
are the vocabulary's. The hub's roles are `owner` only (the hub has no clone role), so the peers are hub owner,
extension owner, and extension clone.

| Row | Peer and role | `action` | `event` |
|---|---|---|---|
| `-` (not a candidate: `stayDetached`, or `blobChanged` false with `diskEqSynced` true) | any | none | none |
| 1 | hub owner, extension owner, extension clone | `ordinary-sync` | none |
| 2 | hub owner, extension owner | `ordinary-sync` (the merge carries the discard marker) | `discarded` |
| 2 | extension clone | `detach-notice` | `detached` |
| 3 | hub owner, extension owner, extension clone | `relabel` | `moved-forward` |
| 4 | hub owner, extension owner, extension clone | `relabel`, with `arriveIfCanonicalElsewhere` true exactly when `diskEqBlob` is true | `moved-forward` |
| 5 | hub owner, extension owner, extension clone | `arrive` | none: the arrival case names it (`arrival-cases.json`) |
| 5 with `jj: true` | hub owner, extension owner | `create-flip-seeded` (the row 6 action) | `seeded` |
| 5 with `jj: true` | extension clone | `detach-ask` (the row 6 action) | `detached` |
| 6 | hub owner, extension owner | `create-flip-seeded` | `seeded` |
| 6 | extension clone | `detach-ask`, whether or not a canonical document exists (decision BQ) | `detached` |

Notes. A `ReadOnly` hub's row 5 is `arrive` with no event (the arrival rule for `ReadOnly` lives in `arrival-cases.json`),
and its row 6 is the owner's row 6. Row 3 on the hub names `relabel`: the ungated sync that precedes the relabel is part
of the hub's enactment, not a separate action. The `stayDetached` rows give the row `-` for a detached file with an
unchanged blob (including the second decision of a clean detached file), and give row 5 or row 6 for a detached file with
a changed blob; for that row the input is what the caller computes for a detached entry, `diskEqSynced: false` and
`plainCommits: false`, so the relabel rows never apply.

## Row expectations for the existing scenarios

Each is the `expect.rows` to add to the step that already carries the `verdict`. A path absent from `rows` is not
asserted.

| Scenario | Step with the `verdict` | `rows` |
|---|---|---|
| `amend.json` | `commit --amend -m "two again"` (the tree is unchanged) | `a.qmd`: `-` |
| `autocrlf-checkout.json` | `switch main` | `a.qmd`: `5` |
| `binary-changed-by-checkout.json` | `switch main` | `img.png`: `5`, `a.qmd`: `-` |
| `commit.json` | `commit -m two` | `a.qmd`: `3` |
| `file-added-and-removed-by-checkout.json` | `switch main` | `a.qmd`: `-` (`b.qmd` is not in HEAD's tree) |
| `file-added-and-removed-by-checkout.json` | `switch side` | `a.qmd`: `-`, `b.qmd`: `5` (a tree path with no attachment) |
| `pull.json` | `merge --ff-only up` | `a.qmd`: `5` |
| `rebase-stopped.json` | `rebase main` (stopped) | none: the markers hold the gate, so no decision runs |
| `reset-hard.json` | `reset --hard` | `a.qmd`: `2` |
| `save-then-commit.json` | `commit -am saved` | `a.qmd`: `3` |
| `stash-and-pop.json` | `stash` | `a.qmd`: `2` |
| `stash-and-pop.json` | `stash pop` | `a.qmd`: `1` |
| `switch-and-back.json` | `switch main` | `a.qmd`: `5` |
| `switch-and-back.json` | `switch side` | `a.qmd`: `5` |

## Cut line

If the plan outgrows one session, cut between the decision-table fixtures with their validators (`decide`, startup,
baseline, baseline-key, arrival-cases, registry-attach, plain-commits) and the scenarios plus vocabulary changes
(the schema validator, `runner-smoke.json`, `blob-changed-while-skipped.json`, the vocabulary copies, the `.gitattributes`
pin, and the old-scenario `expect.rows` edits and runner skips, which go with the second half).

## Out of scope

Deleting `classify.json`, the retire rows, the old `arrival.json`, or the old `startup.json`, and regenerating
goldens (GS-24). Reading the new files from code: GS-2 (Rust) and GS-3b (TypeScript). The Rust `startup` module and a Rust reader of the
startup fixture (decision BA). The change-metadata reader (GS-9) and the golden document with the message (GS-10).

## Notes from the run

- `fixtures.test.ts` gained a validator per new schema plus semantic checks: each `decide.json` row is evaluated
  against the contract table, `startup-decide.json` expectations are recomputed from the record, and the hashes in
  `baseline.json` and `baseline-key.json` are recomputed. Run first, it failed on the missing files.
- Decided: a text row of `baseline.json` carries an extra field, `checkpointText`, so the validator can recompute
  `checkpointHash` and `diskEqSynced`; readers ignore it. `ReadOnly` arrival rows that differ from the document
  are case `create` with action `create-from-disk-unregistered` and no event (the plan's rule). The extra `forkSyncs` field
  of the carried-over fork rows stays. Rows under `jj: true` exist for all three peers at rows 5 and 6 only.
- Decided: `blob-changed-while-skipped.json` puts its `expect` on `sync` steps that follow the commit and the
  restore, because the interpreters never sync implicitly.
- Decided: the TypeScript `DISCARD_CHANGE_MESSAGE` constant is left to GS-9, as the plan says; only the Rust constant
  was added here.
- Snapshots: none. Fixture changes: 10 existing scenarios modified (`expect.rows` added), 2 scenarios added, 7
  decision tables added, `vocabulary.json` modified.
- End to end: no user-visible surface. Gate output: `npx vitest run` 231 passed, 2 skipped (the two peer scenarios);
  `nextest -p quarto-git-epochs` 92 passed; clippy (host and `x86_64-pc-windows-msvc`) clean; `cargo xtask lint` clean.

## Clears

GS-2, GS-3a, GS-4, and GS-5 can start (the plans whose `depends-on` names GS-1).
