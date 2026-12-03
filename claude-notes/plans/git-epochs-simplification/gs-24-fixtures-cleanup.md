---
title: 'GS-24: Fixtures cleanup: delete the old fixtures, rename the new ones, regenerate the goldens'
date: 2026-12-01
description: Removes the fixture data that only the deleted code read, merges the registry rows and readers into one, renames the temporary arrival and startup fixtures, drops the old verdict expectations from the scenarios, makes make-golden.mjs keep the manifest entries it does not write, strips the retired maps from the manifest, and regenerates the golden documents that the unit suites own. There is no CBOR fixture to delete.
status: done
depends-on: [gs-22, gs-23b]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-24"
files: ["crates/quarto-git-epochs/tests/integration/vocabulary.rs", "ts-packages/quarto-git-epochs/src/fixtures.test.ts", "ts-packages/quarto-git-epochs/scripts/make-golden.mjs", "vscode-sync-experiment/e2e/tests/cross-client/registry-crosscheck.e2e.ts", "crates/quarto-hub/src/index.rs", "ts-packages/quarto-git-epochs/fixtures/decision-tables/arrival.json", "ts-packages/quarto-git-epochs/fixtures/decision-tables/registry.json", "ts-packages/quarto-git-epochs/fixtures/decision-tables/startup.json", "ts-packages/quarto-git-epochs/fixtures/vocabulary.json", "ts-packages/quarto-git-epochs/src/vocabulary.ts", "vscode-sync-experiment/src/core/clone/clone-sync.ts", "ts-packages/quarto-git-epochs/fixtures/scenarios/rebase-stopped.json", "ts-packages/quarto-git-epochs/src/scenarios.test.ts", "crates/quarto-git-epochs/tests/integration/scenarios.rs", "ts-packages/quarto-git-epochs/fixtures/golden/ge05-registry-ops.bin", "ts-packages/quarto-git-epochs/fixtures/golden/from-rust-registry-ops.bin", "ts-packages/quarto-git-epochs/fixtures/golden/from-hub-run.bin", "ts-packages/quarto-git-epochs/fixtures/golden/retire.bin", "ts-packages/quarto-git-epochs/fixtures/decision-tables/classify.json"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-22](gs-22-rust-cleanup.md), [GS-23b](gs-23b-package-cleanup.md) (`depends-on: [gs-22, gs-23b]`) · **Branch:** `gs/24-fixtures-cleanup`.

## Goal

With both implementations off the old code, the data that served it can go. [GS-1](gs-01-fixtures.md) added the new
files beside the old ones for exactly this reason.

## Checklist

- [x] Delete `fixtures/decision-tables/classify.json`.
- [x] **Delete the old `arrival.json` and rename `arrival-cases.json` to `arrival.json`** (decision X; the epic and the
  contract both say GS-24 does the rename). Update the readers that GS-2 (Rust) and GS-3b (TypeScript) added. There is no
  `stay-live` row: `stay-live` is an action value (in `ext-step2a-attached-canonical-dirty`, near line 370), which goes
  with the old file. The contract's sentence that the new file "sits beside the old one" is then stale: GS-26 fixes it.
- [x] **Merge the registry fixture and its readers into one.** The readers GS-2 (Rust, `crates/quarto-git-epochs/tests/
  integration/registry.rs`) and GS-3b (TypeScript, `registry.test.ts`) wrote for `registry-attach.json` are repointed to
  `registry.json`, and the two dispatches become one. Today each old reader matches a closed set of ops (`moveForward`,
  `canonical`, `create`, `union`, `putDelete`, `retire`, `repair`) and panics on anything else (`registry.rs` near
  lines 55 to 199: `other => panic!("row {id}: unknown op {other}")`; `registry.test.ts` near line 28), so merging rows
  without merging the readers turns a suite red. The merged dispatch knows `relabel` (the old `moveForward` rows are
  renamed to it, with the generation rule of decision AD), `needsReevaluation`, the new `repair` rows
  (`{ path, attachBlob, currentBlob, doc, generation }`), and the surviving `canonical`, `create`, `union`, and
  `putDelete` ops. Then remove from `registry.json` every row that depends on `retired`: the retire rows,
  `canonical-skips-retired` and `canonical-none-when-all-retired` (op `canonical`), and the three old `repair` rows
  (`{attached, headBlob}` args), which the new `repair` rows replace. `build(r.entries, r.retired)` (`registry.test.ts`
  near line 44, `registry.rs` near line 73) reads `retired` from every row: the merged rows carry none, so both
  readers stop reading it. Then move the rows of `registry-attach.json` into `registry.json`, delete
  `registry-attach.json`, and delete its validator in `fixtures.test.ts`.
- [x] **The startup fixture.** Delete the old `startup.json` (its readers, the Rust `tests/integration/startup.rs` and the
  old `startupDecision` test, went with GS-22 and GS-23b) and rename `startup-decide.json` to `startup.json`. Only the
  TypeScript reader that GS-3b wrote and the validator in `fixtures.test.ts` change; there is no Rust reader (decision
  BA). The new file's rows carry `files` entries and no `docMatches` and no attach map, as GS-1 wrote them; the old test
  "startup rows cover the three cases" (`expected` in `reconcile`, `arrive-differing`, `arrive-all`) goes with the old file.
- [x] **There is no CBOR fixture to delete.** `fixtures/discarded-cbor.json` was never written (decision AX: the discard
  marker is a change message). Confirm with `ls` and `grep -rn "discarded-cbor" ts-packages crates` that no file and no
  reference exists; the goldens that GS-10 added (a document saved by the hub's sync with the message) stay and are not
  regenerated here.
- [x] Remove the `verdict` expectation from every scenario step (the `rows` expectations stay), and remove `held`,
  `reset`, and `retired` from `vocabulary.json` **and, in the same commit, from `vocabulary.rs`, `vocabulary.ts`, and the
  event list of `fixtures.test.ts` (near lines 14 to 25)**: the vocabulary tests assert exact equality between the JSON
  and both enums, and GS-22 and GS-23b left the names in place for that reason, so all four files change together or a
  suite is red. The names are not free: the extension types `CloneEvent` with `Extract<EventKind, ...>`
  (`clone-sync.ts` near line 49; GS-23a removed the three names from it), and the demo and e2e journals read event strings, so the gate below
  runs the extension's vitest and typecheck too. `discarded`, `actions`, and `discardChangeMessage` stay.
- [x] **The cross-language equality test for `DISCARD_CHANGE_MESSAGE`.** Three definitions exist: GS-9's TypeScript
  constant in `vocabulary.ts`, GS-1's `discardChangeMessage` key in `vocabulary.json`, and GS-1's Rust constant in
  `vocabulary.rs`. No earlier plan compares all three (GS-9 may not read the JSON, and GS-1 does not read the TypeScript
  constant), so this plan owns the test, in the place where the vocabulary tests become exact. In
  `crates/quarto-git-epochs/tests/integration/vocabulary.rs`, assert that the JSON key equals the Rust constant and both
  equal the literal `git:discarded`; in the `vocabulary` block of `ts-packages/quarto-git-epochs/src/fixtures.test.ts`
  (near line 101), assert that the JSON key equals the TypeScript constant and the same literal. Each side pins the
  same literal, which makes the three definitions equal. Test first: change the literal in one place, see the matching
  test fail, and restore it. No other change.
- [x] **Keep `expectFail`; replace the one `verdict: none` (decision BR).** A step's `expectFail` marks a git command that
  fails by design: `git rebase main` in `rebase-stopped.json` (near line 102) stops for conflicts, which is the marker
  case of decision S. The scenario runners keep their support for it (`scenarios.test.ts` near lines 55 to 57 and
  `scenarios.rs` near line 98), and so do the validators' allowance for the property. Change only that step's
  expectation, from `{"verdict": "none"}` (a `classify` concept that this plan deletes) to `{"rows": {}}`: no row is
  decided while the marker holds the gate closed. Confirm with `grep -rn expectFail fixtures/scenarios` that the
  rebase step is the only user and that no other step still carries a `verdict`. Document `expectFail` in a
  comment on the scenario-step validator in `fixtures.test.ts` (where GS-1 describes the step kinds), with the reason: a
  step may run a git command that is expected to fail, such as a stopped rebase, and the runner then asserts that it
  failed. ([GS-26](gs-26-docs.md) adds one sentence to the package README's scenario paragraph.)
- [x] **`make-golden.mjs` keeps the manifest entries it does not write (F-108). This plan owns every edit of the script**
  (GS-23b only confirms that the script imports nothing it removes).
  `ts-packages/quarto-git-epochs/scripts/make-golden.mjs` starts the manifest with `const manifest = {}` (line 60) and rewrites `manifest.json` with only its own entries, so it drops
  `ge05-registry-ops.bin`, `from-rust-registry-ops.bin`, and `from-hub-run.bin`, and the "each binary has a manifest
  entry" test (`fixtures.test.ts` near lines 110 to 115) then fails. Test first: run the script as it is and see that
  test fail with the three missing keys (`git checkout` the manifest afterwards). Fix: read the existing
  `golden/manifest.json` into `manifest` (an empty object when the file is absent) and overwrite only the keys the
  script writes (the `docs` map and the two `indexDocs`). Then stop creating the `retired` map: `base()` (near line 16)
  creates `d.retired = {}` today, and the manifest writes `retired: dump('retired')` near line 70; both go. **Keep
  `retire.bin` as the one sidecar golden that holds a `retired` map**, so that readers are tested to ignore it (the
  contract's Fixtures section): its `docs['retire']` builder sets `d.retired = {}` explicitly and puts one key in it (the
  name stays, because GS-22's `golden.rs` and GS-23b's `registry.test.ts` read it by that name; if either named another
  file, follow it). Its manifest entry is `{ "entries": [...] }` like every sidecar's. Regenerate the `.bin` files in the
  script's `docs` map and the manifest, run the script twice, and check that the second run changes nothing and that
  `jq 'keys'` still lists all three non-script keys.
- [x] **Strip `retired` from the three non-script manifest entries, here.** No earlier plan edits them (GS-22 and GS-23b
  only stop asserting `retired`; GS-23a changed the e2e spec that writes `from-hub-run.bin`'s entry, and GS-25b runs it). After the regeneration below, run
  `jq 'del(.["ge05-registry-ops.bin"].retired, .["from-rust-registry-ops.bin"].retired, .["from-hub-run.bin"].retired)'
  golden/manifest.json`, write the result back with a trailing newline, and check that no entry of the manifest has a
  `retired` key (`jq '[.[] | has("retired")] | any'` prints `false`). In
  `vscode-sync-experiment/e2e/tests/cross-client/registry-crosscheck.e2e.ts` is GS-23a's: it already changed `manifest[FILE]`
  (near line 69) to `{ entries }`, so GS-25b's `UPDATE_GOLDEN` run does not put the key back. This plan does not edit that
  file; check with `grep -n retired` that GS-23a's edit landed.
- [x] **The decode tests compare only `entries`.** `fixtures.test.ts` (near lines 116 to 128) asserts `toEqual({ entries,
  retired })` and `dump('retired')` throws when the map is absent: compare only `entries` for every sidecar entry, and
  read no `retired` map. The same holds for the two other readers of every sidecar entry: `registry.test.ts` near line
  147 (`reads the logical entries of every sidecar golden document`) and the manifest loop in `golden.rs` (near lines 50
  to 65). GS-22 and GS-23b should already have changed them; if either still compares `retired` for a manifest entry,
  change it here. The reader tests that assert a reader ignores the `retired` map of `retire.bin` read the `.bin`
  directly and stay.
- [x] **Two other goldens are owned by their own tests, and a third is not regenerated here.** `ge05-registry-ops.bin`
  (`registry.test.ts` near lines 176 to 190) and `from-rust-registry-ops.bin` (`golden.rs` near lines 127 to 155)
  build their documents with `retire`; GS-22 and GS-23b changed those tests to stop using it, so regenerate each by its
  own test with `UPDATE_GOLDEN`, and name the owners in the commit message. `from-hub-run.bin` is written only by
  `vscode-sync-experiment/e2e/tests/cross-client/registry-crosscheck.e2e.ts` (near lines 66 to 70) with
  `UPDATE_GOLDEN=1`, which needs a real hub, Playwright, and a rebuilt `q2`: **GS-24 does not regenerate it, and GS-25b
  does.** Until then it keeps the manifest entry GS-23a left (without `retired`, after the step above), and the decode
  tests, which compare only `entries`, accept it.
- [x] **Do not touch `golden/index-v4.json`.** It is not written by `make-golden.mjs`, and it has readers that no plan
  changes: `crates/quarto-hub/src/index.rs` (near line 1034) and `ts-packages/quarto-automerge-schema/src/__tests__/
  v4.test.ts` (near line 15). "Regenerate every `.bin`" means the sidecar `.bin` files, not this file.
- [x] `fixtures.test.ts` cleanup beyond startup and registry: the `classify.json` validator (near lines 37 to 47, which
  fails when the file is deleted), the arrival validator keyed to `expected.step` in `['1','2a','2b','3','4','5']`, the
  startup three-case set check, the `verdict` check at near line 95 once scenarios lose `verdict`, and the event list near
  lines 14 to 25 (changed with the vocabulary in the item above; GS-23b does not edit it, so that the exact-equality test
  stays green until the JSON changes here).
- [x] Report the counts of added, changed, and removed fixture and golden files in the commit message, as `AGENTS.md`
  asks.
- [x] Gate: `npx vitest run` and `npm run typecheck` in `ts-packages/quarto-git-epochs`, `npx vitest run` and
  `npm run typecheck` in `vscode-sync-experiment` (the typecheck covers its `e2e` and `demo` projects, which consume the
  event names this plan removes),
  `cargo clippy -p quarto-git-epochs --all-targets -- -D warnings` (the Rust test files `golden.rs`, `registry.rs`, and
  `arrival.rs` change), and `cargo nextest run -p quarto-git-epochs -p quarto-hub`. These cover every
  golden except `from-hub-run.bin`, which only GS-25b's e2e run regenerates.

## Out of scope

Anything that is not shared fixture data. Regenerating `from-hub-run.bin` (GS-25b).

## Notes from the run

- **Old `arrive` still lives.** The extension's re-evaluation path (`arriveFile` in `clone-sync.ts`) still calls the
  old `arrive`, so deleting the old `arrival.json` would have left it without table-driven tests. Decision: the 23
  rows of the old file that still describe steps 1, 3, 4, and 5 moved into `arrival.test.ts` as local data. The six
  rows for steps 2a and 2b (and `retiredByOther`) are gone. Whoever removes `arrive` removes that table with it.
- **Merged registry fixture.** The three old `moveForward` rows are now `relabel` rows (`relabel-carries-generation`,
  `relabel-onto-the-same-blob-keeps-the-entry`, `relabel-absent-old-entry-gets-max-plus-one`) with
  `registeredGeneration` and `attachGeneration` (the same-blob row has none: Rust plans nothing, and the TypeScript
  check runs only when the field exists). `registry.json` now holds 22 rows; no row has a `retired` key. The Rust
  readers merged into `registry.rs` (`registry_attach.rs` deleted, `main.rs` updated); the TypeScript readers merged
  into `registry.test.ts` (`registry-attach.test.ts` deleted; its "relabel edges" tests moved).
- **Tolerance golden.** `a_retired_map_in_an_older_sidecar_is_ignored` (Rust) read `from-rust-registry-ops.bin`, which its
  own test regenerates without a `retired` map. It now reads `retire.bin`, the one golden that keeps the map, and
  asserts that no manifest entry lists `retired`. A TypeScript twin test reads `retire.bin` too.
- **Scenario runners.** With no `verdict` in the fixtures, the simulated runner in `scenarios.test.ts` replays through
  `decide` and asserts nothing about the verdict (a stopped rebase still has to fail). `ScenarioExpect.verdict` left
  `scenario-runner.ts`.
- **Hub test path.** `crates/quarto-hub/tests/integration/git_epochs.rs` read `arrival-cases.json`; it reads
  `arrival.json` now.
- **No CBOR fixture.** `grep -rn discarded-cbor ts-packages crates` finds nothing.
- **expectFail.** `rebase-stopped.json` is the only user (a test pins that); its step expects `{"rows": {}}`.
- **make-golden.mjs.** Failing first: the unfixed script left 9 manifest keys for 12 binaries and "each binary has a
  manifest entry" failed. Fixed to read the existing manifest. Two runs give identical `.bin` bytes; the manifest keeps
  all 12 keys. Regenerated by the script: 7 sidecar `.bin` files (they lost the empty `retired` map; `retire.bin`
  gained an explicit one); by `registry.test.ts` (`UPDATE_GOLDEN=1`): `ge05-registry-ops.bin`; by `golden.rs`
  (`UPDATE_GOLDEN=1`): `from-rust-registry-ops.bin`. `from-hub-run.bin` is untouched (GS-25b).
  `index-v4.json` untouched.
- **Counts.** Fixture and golden files: 6 removed (`classify.json`, `registry-attach.json`, `arrival-cases.json` and
  `startup-decide.json`, which became `arrival.json` and `startup.json` by rename, and the two old files they replaced);
  `registry.json`, `vocabulary.json`, 13 scenario files, 7 sidecar `.bin` files, `retire.bin`,
  `ge05-registry-ops.bin`, `from-rust-registry-ops.bin`, and `manifest.json` changed; none added.
- **Gate.** `npx vitest run` and typecheck in the package: 475 passed, 75 skipped (the model tests' existing skips).
  `vscode-sync-experiment`: typecheck green; vitest 763 passed, 3 failed, of which two in
  `keystrokes-during-pause.test.ts` fail identically on the base commit (`f1944ecd2`), and
  `arrival.test.ts > binary files compare by byte hash` timed out only in the loaded full run and passes alone.
  `cargo clippy -p quarto-git-epochs --all-targets -- -D warnings` (host and `x86_64-pc-windows-msvc`) clean;
  `cargo nextest run -p quarto-git-epochs -p quarto-hub`: 691 passed. `cargo xtask lint` clean.


## Clears

GS-25a, GS-25b, and GS-25c (the plans whose `depends-on` names GS-24). GS-25a also waits for GS-11, GS-19a, and GS-19b; GS-25b for GS-11, GS-20a, GS-20b, and GS-21; GS-25c for GS-11 and GS-17b.
