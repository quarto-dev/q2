---
title: '08b - Seam-consumer rows (1 to 3, 5, 6, 7, 9)'
date: 2026-12-01
description: 'Turns the q2 patches that need a seam into extension points: the crossref_numbering mode, composition through the host profile''s assembly, and the inline_css service, with the shared repo leaving each point open and q2 filling it in.'
status: done
id: "8b"
depends-on: ["3b"]
files:
  # in the quarto-pandoc-resources repo
  - filters/main.lua
  - filters/crossref/format.lua
  - filters/customnodes/floatreftarget.lua
  - filters/customnodes/shortcodes.lua
  - filters/layout/ipynb.lua
  - filters/modules/callouts.lua
  - filters/modules/crossref_numbering.lua
  - filters/quarto-init/resourcerefs.lua
  # in q2
  - crates/quarto-core/filter-host/ledger.jsonl
  - crates/quarto-core/filter-host/filters/quarto2-shim.lua
  - crates/quarto-core/src/pandoc_filters/params.rs
  - crates/quarto-core/schemas/pandoc-request.golden.json
  - crates/quarto-core/tests/integration/pandoc_shim.rs
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** `quarto-pandoc-resources` (the seams: the mode, the lazy shortcode filter, the service default), q2 (the profile and `filter-host`)
**Starts when done:** [03b registry and profile seam, q2 side](03b-seam-q2-side.md)
**Blocks:** [08c](08c-q2-rust-rows.md), [07.2](07.2-q1-proof-of-concept.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

## Depends on

- [3b](03b-seam-q2-side.md): the q2-side registry and profile seam.

## Done when

rows 1 to 3, 5, 6, 7 and 9 are landed (shared-repo commits plus q2\'s profile), each row\'s fail-first test
has been seen to fail and then pass, the ledger rows for rows 5 and 9 are appended and the drift and classification tests
pass, the identity oracle (plan 04a) is green, and `pandoc-request.golden.json` is regenerated in each commit that moved
`share_tree_version`. Evidence to record: the repo tip SHA and the q2 SHA of the green run.

Dependents rely on: plan [7.2](07.2-q1-proof-of-concept.md), the landed seam consumers, rows 1 to 3, 5, 6, 7 and 9; plan [8c](08c-q2-rust-rows.md), the seam consumers whose rows it builds on; plan [9](09-gates-and-first-push.md), the seam consumers and their recorded SHAs.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 29: The profile\'s `excluded` table is generated one way from plan 06\'s ledger.
- 37: Row 9 mechanism: split `resourceRefs()` into two members.
- 74: The ledger derives the `excluded` status; "latest corpus" is file order.
- 83: The golden file moves in a fixed order.
- 91: Q2-side gates and reports are explicit.
- 93: Each worker has its own checkout.
- 94: Plans 06a and 06b start after plan 10.
- 128: Each plan that changes the shared repo lands on `main`, then rebases the carry.
- 133: Checkpoints and gates in the seam rows.
- 164: Everything that landed on q2 `main` goes into the shared repo, and none of it is assumed Q1-safe; each q2-originated change has its own catalog row (15 to 21, plan 08a) with a Q1-safety analysis.

## Overview

The catalog (all 21 rows, 19 once plan 00's refresh absorbs rows 13 and 21; the PR 14913 correction; and the dispositions) is in [plan 08a](08a-upstream-fixes.md);
this plan carries designs 2, 3 and 4 and the checklist for rows 1 to 3, 5, 6, 7 and 9. The profile and its fields are in
[plan 03a](03a-seam-shared-repo.md) and [plan 03b](03b-seam-q2-side.md). Plan 03a already defines
`modes.crossref_numbering` and the `_quarto.host.mode(name)` accessor, plus `services`; plan 03b already moves the shim
(row 6). This plan changes only the callers and the profile entries.

Evidence is marked as in plan 08a: verified means a reviewer read the diff against Q1 and the cited code; inferred means deduced.

## The designs for this plan\'s rows

2. **The `crossref_numbering` mode (rows 1, 2, 3).** One tri-state, `internal` (Q1\'s default,
   derived from `enable-crossref`), `external`, `off`. The predicates are derived views:
   `assign_crossref_numbers()` is `internal`, `crossref_present()` is anything but `off`. The shared
   renderers (`floatreftarget.lua`, `callouts.lua`) read one accessor instead of a parameter. q2\'s
   profile derives the mode from the q2-private `crossref-numbering` parameter that Rust already
   emits and includes or excludes the crossref group in its assembly. The fail-fast guard leaves
   `main.lua`; Q1 users never see `crossref-numbering: external`, so the closed PR\'s schema entry
   and its eight "sanctioned" globals (`subrefNumber`, `refPrefix`, `refDelim`, `refHyperlink`,
   `refNumberOption`, `crossrefOption`, `renderEquation`, `nbspString`) become q2-private profile
   details, listed in the contract (plan 03a). Only seven of the eight have guarded arities
   (`ROUTE_N_GLOBAL_ARITY` in `pandoc_shim.rs`); `renderEquation` (arity 4, called from the shim's `route_equation`, which now also passes `alt`) is unguarded, a gap
   the contract work closes. A mode is data, not a function: the shared code owns the meaning, the loader
   validates it, and it can be recorded in the trace. If mixed numbering per kind is ever needed
   (subfloats), the mode can hold a table keyed by kind without becoming a service (inferred).
3. **Composition through the assembly (rows 5, 6, 9).** Whole-step skips are the profile\'s
   assembly: omit `pre-shortcodes-filter`, register and place the shim, omit the `resource_refs_image` member when `ctx.param("single-file-book")` is set, as the patch does (not the whole `resource_refs` member: that would also drop raw-HTML re-anchoring, decision 37). Row 5 first needs a Q1-neutral refactor: `process_shortcodes` builds the filter lazily
   (`_shortcodes_filter = _shortcodes_filter or shortcodes_filter()`), so an entry can be absent
   without breaking `foldcode.lua` (inferred neutral; spike item). At the carried baseline the entry can
   never run, because its flag is never set, so plan 04b records `reach: none` for it and checks it with a
   luaunit test; after this row the profile simply omits it. Row 9 needs plan 05\'s declarative bundles.
4. **A service (row 7).** `inline_css`: the shared filter calls an operation the host implements.
   The shared repo ships `juice` as the default; q2\'s profile supplies the `call inline-css`
   implementation. The host-specific part is only the command line. Once it is a service, the
   `quarto-cli-path` parameter has no other filter consumer (verified: only `astpipeline.lua:53-58`),
   so the shared filter stops reading it. q2\'s `inline_css` implementation in the profile still needs the q2
   binary\'s path, which only Rust knows, so Rust keeps emitting `quarto-cli-path` and the profile reads it
   (`insert_top_level_literals` in `params.rs`; the tests at `pandoc_request_typst.rs:233` and `pandoc_request_prepare.rs:357` that assert the
   key stay as they are).

Image anchoring is not a mode: with declarative bundles the profile omits the member, and q2\'s
profile may read Q1\'s `single-file-book` freely because Q1 never runs q2\'s profile.

## Test specification (first)

- [x] **Neutral for Q1.** (Shared with plan 08a.) For each patch moved into a seam, Q1\'s default list and its luaunit
  tests give identical results before and after, and the list resolved without a profile equals Q1\'s (plan 03a identity
  test); the output side is proved in plan 07.2.
  Done: the identity job and the Quarto 1 differential (49 of 49 identical) on the repo tip; no Quarto 1 default list changed.

- [x] **Parity for q2.** (Shared with plan 08a.) q2\'s output for the docx, pptx, epub, typst, gfm, odt and TeX corpora is
  unchanged by each move, by the replay oracle in identity mode (plan 04a), and every golden passes;
  `pandoc-request.golden.json` regenerates in each commit, because every filter byte change moves `share_tree_version`.
  Done: the replay oracle over all 101 recordings and the goldens pass after each row; the request golden was regenerated in each row.

- [x] **Each mode has a luaunit test** showing it is a no-op or Q1\'s behavior when unset (rows 1 to 3).
  Done: `tests/unit-lua/crossref-numbering.test.lua`.

- [x] **Each service has a default and a test** that the default runs without a profile (row 7).

Per row, the seam (plan 03a\'s contract) and the test that fails before the move:

| Row | Seam | Fails first |
|---|---|---|
| 1 to 3 | `crossref_numbering` mode; q2\'s assembly omits the group | luaunit no-op-when-unset test; plan 03a\'s profile-assertion test |
| 5 | assembly omission after the lazy refactor | the loader test that omits `pre-shortcodes-filter` and calls `process_shortcodes` |
| 6 | `shim` segment through `register` (plan 03b does the move) | plan 03b\'s shim-placement and q2 identity tests |
| 7 | `inline_css` service | the default-runs-without-profile test |
| 9 | member omission (plan 05\'s split) | plan 04b\'s single-file-book fixture |

(The no-op-when-unset test passes today, because the patches are already in the tree, so the test that really fails
first for rows 1 to 3 is the `mode = off` assertion in the checklist below.)
  Already in the repo from plan 03a (`host-profile.test.lua`, the `juice` default); q2's half is `inline_css_goes_through_the_q2_binary`.

## Checklist

- [x] **Golden, report and rebuild (decisions 83 and 91).** Regenerate `pandoc-request.golden.json` last in each row, after the final Lua change, and report the count and one line on each regenerated golden. After landing, run the pull-day rebuild chain of plan 02a or note that `q2 preview` and `q2 mcp` were not refreshed.
  Done: see [Record](#record).

- [x] Row 5: write the lazy `process_shortcodes` refactor in `customnodes/shortcodes.lua` (the file-local `_shortcodes_filter` at lines 203-206, set at line 380) with a Q1 test, then revert both patches (the second is the `crossref/crossref.lua:169-172` chunk; grep first that q2 never reaches it); a third caller, `quarto-pre/llms-conditional-content.lua:55`, also calls `process_shortcodes` (so a profile that omits `pre-shortcodes-filter` breaks `llms-txt: true` documents too): add a test case for it, or record why q2 never reaches it. The row cannot start before plan 03a\'s loader lands: the test uses its loader harness. The test that
  fails first: a loader test whose profile list omits `pre-shortcodes-filter` and runs a `foldcode.lua` path that
  calls `process_shortcodes` (today `_shortcodes_filter` is nil there, `shortcodes.lua:204, 380`).
  Done: repo `2c484389`, q2 "QPR 8b row 5". The ledger row differs from the text above: see [Record](#record).

- [x] Rows 1 to 3 (plan 03a already defines `modes.crossref_numbering` and the `_quarto.host.mode(name)` accessor; this item changes only the callers): `modules/crossref_numbering.lua` reads `_quarto.host.mode("crossref_numbering")` instead of `param("enable-crossref")` in `crossref_present()` and `assign_crossref_numbers()`; first land on `main` the module and its callers, which exist only in the carry (at the pin the four `floatreftarget.lua` sites, `callouts.lua` and `layout/ipynb.lua` read `param("enable-crossref", true)`; the carry rewrites the callers to `crossref_present()`; compare `git diff <pin> q2-carry -- filters`, decision 128), then the four `floatreftarget.lua` sites and `callouts.lua` need no further change. The rebase of `floatreftarget.lua` meets catalog row 16's margintable hunk (plan 08a, decision 164), and `crossref/format.lua`, which row 15's chapter component (`order.chapter`) also patches, is touched by this crossref work too: resolve both by re-expressing, and keep rows 15 and 16 as their own commits. The shim (q2-owned, moving to `filter-host` in plan 03b) also calls `crossref_numbering.assign_crossref_numbers()` in `route_proof`, to decide whether to register index entries itself; add it to the callers list and add an analysis item with a truth-table case: under `mode = external`, `route_proof` must still register index entries (decide nothing about the accessor here; record what the case shows); the `main.lua` crossref gate and the two fail-fast hunks revert (by hunk, not by line number; after plan 05's conflict resolution they sit in the registry, not in the `main.lua` default list), and a profile assertion replaces the guard. The test that fails first sets `enable-crossref` true with the mode `off` and asserts `crossref_present()` is false (a no-op-when-unset test passes today, because the patches are already in the tree); then the truth table of mode (off, external, internal) by `enable-crossref` (set, unset), and plan 03a\'s profile-assertion test.
  Done: repo `0fa09036` and `ee706193`, q2 "QPR 8b rows 1 to 3". `route_proof` under `external` is covered by `test_injected_remark_order_survives_under_external_mode`.

- [x] Row 6: plan 03b moves the shim (its checklist, "Write q2\'s profile and move the shim"); here only confirm that
  plan 03b\'s shim-placement and q2 identity tests pass.
  Done: `pandoc_host_profile` and `pandoc_shim` pass.

- [x] Row 9, after plans 05 and 03b, in two commits: (i) drop the carry\'s row 9 commit (the `if param("single-file-book", false) then return el end` guard in the Image handler of `filters/quarto-init/resourcerefs.lua`, which plan 05 turns into the member `resource_refs_image`; the guard is carry-only, since the pin's Image handler has none, so `main` has nothing to revert) in the rebase, pull the carry tip and regenerate the golden in the same commit (the pull moves `share_tree_version`); plan 04b\'s single-file-book fixture then shows double anchoring (red on a q2 branch that has pulled it; with the guard present it cannot fail); (ii) a q2 commit that adds the conditional `resource_refs_image` omission to q2\'s profile in `filter-host` and regenerates the golden again, last (green).
  Done: q2 "QPR 8b row 9 (i)" (red: `book-epub`, `book-latex`, `book-typst`) and "(ii)" (green), carry `48a5ac34`.

- [x] Rows 5 and 9: append two ledger rows (`crates/quarto-core/filter-host/ledger.jsonl`; schema in plan 03b), as pre-loop exceptions to plan 06b\'s evidence-gated loop. Both carry `verdict = "removed"`, `side = "lua"` (so each derives `inert`), plan 04b\'s current `corpus_id` and plan 00\'s BASELINE-RECORDING-ID as `baseline_share_tree_id`, an `owner`, a `revisit` and a `reason`. Row 5: `entry = "pre-shortcodes-filter"`, `gate` the flag its `flags` field names in Q1\'s `main.lua`, `reach = "none"`, and `evidence` the path of the loader test of the row 5 item above (the entry never runs on any fixture, so no census line backs it; this is the pre-loop exception). Row 9: `entry = "init-metadata-resource-refs/resource_refs_image"`, `gate = { param = "single-file-book" }` and `when = { param = "single-file-book" }` (decision 29), `reach = "q2"`, and `evidence` plan 04b\'s single-file-book fixture and the replay test of the row 9 item above. Then regenerate `excluded` and run the drift and classification tests (the `inert` and `dropped` rule is in plan 03b, decision 74).
  Done, with the deviations in [Record](#record).

- [x] Row 7: write the service with the `juice` default, then q2\'s implementation, which reads `quarto.config.cli_path()` (as `astpipeline.lua` does today; `init.lua` fills it from the same `quarto-cli-path` blob key, so one accessor, not two); Rust keeps emitting the key. The default-runs-without-profile test can only assert a stubbed `pandoc.pipe` / `io` call path (the shared repo\'s CI has no `quarto` binary to run `juice.ts`); the real evidence is the 07.1 and 07.2 differentials with raw-HTML Typst documents.
  Done: repo `main` needed no change (plan 03a's loader already calls the service); q2 "QPR 8b row 7", carry `3aac7daa`.

- [x] **Per-row gate for the rows of this plan.** Every row that edits Lua regenerates `pandoc-request.golden.json` in its own
  commit (`TINYTEX_DIR=/nonexistent Q2_REGENERATE_GOLDEN=1 cargo nextest run -p quarto-core golden_file`) (each Lua byte change moves `share_tree_version`)
  and runs its luaunit tests the way plan 01b\'s luaunit item does (`pandoc lua` with
  `LUA_PATH='tests/unit-lua/?.lua;filters/modules/?.lua;filters/?.lua;;'`; a fresh worker has no Q1 `quarto`). Each row lands on
  the repo\'s `main`; then `q2-carry` is rebased onto `main` with that row dropped (plan 01a; decision 93), this plan owning any
  conflict the rebase meets and resolving it as plan 05 does, by re-expressing the carried patch (decision 128), the identity
  oracle (plan 04a) runs on the carry tip (in q2, after the pull below, because the shim and the profile live in q2 from plan 03b
  on; row 9's oracle run is the state after its step (ii)), q2 pulls with `--from <clone> --ref <carry tip>` (decision 128), and the golden is regenerated last. Render the edited notes with `q2 render --strict` after each tick, and write the
  row\'s repo `main` SHA and q2 SHA beside its tick, so a stopped session names its last green commit (decision 133). Rows 7 and 9
  carry no `QUARTO-PATCH` marker (and row 8\'s second hunk in `typst-brand-yaml.lua:334` calls `typst_root_relative` unmarked);
  step 0 of each is the diff against `git archive <pin> src/resources/filters` (the README gives the command). Rows 7 and 9 touch
  q2\'s profile only (no Rust): run `cargo clippy -p quarto-core -p xtask --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo nextest run -p
  quarto-core` for the drift and classification tests, and the WASM gate (`cd hub-client && npm run build:wasm && npm run
  test:wasm`), because `filter-host` is embedded in the WASM leg. Rows 5 and 1 to 3 change embedded Lua too, so each of them runs
  the WASM gate as well (decision 133).
  Done: see [Record](#record).

- [x] **Session split.** Do rows 5 and 1 to 3 and the ledger and profile edits in one session, and rows 7 and 9 in a second (each of those two runs the full `cargo nextest run -p quarto-core`, about 7 minutes, and the WASM gate); stop only on a ticked row (decision 133).
  Done in one session instead: lane C was waiting on this plan, and context allowed it.

- [x] Record this plan\'s end state: the repo tip SHA and the q2 SHA on which the identity oracle ran green.
  Done: see [Record](#record).

## Record

| Name | Value |
|---|---|
| Repo `main` tip (the end state) | `ee70619376485bed2884bb3584c3f834d3e8f963` |
| Carry tip pulled into q2 | `48a5ac343e44c0918b32fb27726f36793997b1aa` (13 carry commits) |
| q2 commit the identity oracle ran green on | "QPR 8b row 9 (ii)" (named by subject, which survives a rebase) |

### Results

- **Failing first:** the lazy-shortcode tests failed on a nil filter; the mode test failed against the carry's module
  (`off` with `enable-crossref` unset reported presence); the `inline_css` test failed with no `services`; row 9 (i)
  failed the identity oracle for `book-epub`, `book-latex` and `book-typst`.
- **Gates:** `cargo clippy -p quarto-core -p xtask --all-targets -- -D warnings`, `cargo fmt --all -- --check`,
  `cargo nextest run -p quarto-core -p xtask`, `cargo xtask lint`, and the WASM gate after rows 5, 1 to 3, 7 and 9
  (615 of 615 each).
- **Quarto 1:** `scripts/q1-differential` 49 of 49 identical after rows 5 and 1 to 3, with a new shortcode and
  code-folding fixture; `scripts/check-identity`, `scripts/check-host-contract` and `scripts/run-luaunit` pass.
- **Golden:** `pandoc-request.golden.json` regenerated in each row; only `share_tree_version` and `job_id` changed.
  No snapshot files changed.
- **End to end:** `q2 render d.qmd --to docx`, `--to typst` and `--to gfm` on a document with a crossref figure, a
  callout, an escaped shortcode and a styled raw HTML table, and `q2 render --to typst` on a book with an image in a
  chapter subdirectory, all with `TINYTEX_DIR=/nonexistent`. Inspected: "See Figure 1.", `{{< meta title >}}` stays
  literal, the Typst table cell carries `weight: "bold"` and `fill: rgb("#ff0000")` from the CSS, and the book's
  `.typ` has `image("ch/img.png")` once.
- **Not refreshed:** the `q2 preview`, `q2 mcp` and docs embeds. Only `q2` and the WASM were rebuilt.

### Choices and deviations

- **Row 5's ledger row is `side = rust`, so it derives `dropped`, not `inert`.** `has_shortcodes` is true for an
  escaped shortcode in code, so no render test can assert that the flag stays false. The entry is left out because
  Rust resolves shortcodes, which `shortcode_pandoc_escapes` pins.
- **Row 9's gate check.** A `gate` on the same parameter as the row's `when` is allowed to be supplied, since the
  exclusion applies only then. The replay mutation for the old carry guard now removes the excluded row.
- **Without a profile nothing is `external`.** The carry's default for it is gone; the identity test expects the
  crossref segment to differ for the external formats.
- **Comments in `floatreftarget.lua`** keep the line numbers that the recordings' `stderr.txt` holds. A later row
  that changes line counts above a warning needs the same care, or a normalizer.
- **The Quarto 1 differential can't hold an `ipynb` fixture:** each render writes random cell ids. The one tried
  differed only in an id and was not committed.
- `CONTRACT.md` now names q2's `dev-docs/filter-host.md`, which plan 03b left open.

## Evidence that each Q1-neutral refactor is neutral

The evidence method (smoke documents, the environment recipe, the before and after differential render in Q1) is in
[plan 08a](08a-upstream-fixes.md), "Evidence that each Q1-neutral refactor is neutral". The seams of this plan use it as
follows: lazy shortcode filter: shortcode documents in every format including a `foldcode` document; accessor and service
seams: Typst documents with raw HTML tables (the `juice` path), book documents and crossref documents; mode derivation:
`enable-crossref` set and unset, asserting `assign_crossref_numbers()` equals the old gate.

## Ordering against plan 08a

This plan does not depend on [08a](08a-upstream-fixes.md): it uses nothing 08a creates, only 08a\'s Q1-neutrality method (the
"Shared with plan 08a" items). The two plans do edit `floatreftarget.lua` and `crossref/format.lua`: rows 15 and 16 (08a) and
rows 1 to 3 (this plan) touch the same hunks. Whichever lands second re-expresses the other\'s hunk and keeps rows 15 and 16 as
their own commits; the order is a hot-file chain for `/epic-lanes chains`, not a dependency. Dropped as a declared edge after
the independent review of the plan set (2026-12-22).

## Open design questions

None.
