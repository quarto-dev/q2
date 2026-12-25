---
title: '08c - q2 Rust rows (12 and 14) and the end of the patch work'
date: 2026-12-01
description: 'Lands the two patch rows that touch q2 Rust: the book-numbering revert with an epub appendix stamp as a post-merge pass, and the Typst editorial-marks partial with a host-set variable. Ends the patch work with the Q1 differential and the inputs to Gate 5.'
status: done
id: "8c"
depends-on: ["3b", "8b"]
files:
  # in q2
  - crates/quarto-core/src/project/book/merge.rs
  - crates/quarto-core/src/project/book/links.rs
  - crates/quarto-core/src/project/book/images.rs
  - crates/quarto-core/src/project/book/single_file_render.rs
  - crates/quarto-core/src/transforms/crossref_index.rs
  - crates/quarto-core/src/transforms/crossref_render.rs
  - crates/quarto-core/src/pandoc_target/hooks.rs
  - crates/quarto-core/src/pandoc_target/tex_pdf_standard.rs
  - crates/quarto-core/schemas/pandoc-request.golden.json
  - crates/quarto-core/tests/integration/main.rs
  - crates/quarto-core/tests/integration/book_numbering_lua.rs
  # in the quarto-pandoc-resources repo
  - filters/quarto-pre/book-numbering.lua
  - scripts/ci/q1-declared-partials.txt
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 (Rust in `crates/quarto-core`), `quarto-pandoc-resources` (the revert, the shared partial and the conditional include)
**Starts when done:** [03b registry and profile seam, q2 side](03b-seam-q2-side.md), [08b seam consumers](08b-seam-consumers.md)

**Blocks:** [07.2](07.2-q1-proof-of-concept.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

## Depends on

- [3b](03b-seam-q2-side.md): the q2-side registry and profile seam.
- [8b](08b-seam-consumers.md): the seam consumers whose rows it builds on.

## Done when

rows 12 and 14 are landed and verified end to end through the `q2` binary, the Q1 differential below is
re-run and recorded with every difference on the allow-list, and the end-state SHAs (`git rev-parse HEAD` for q2 and the
repo tip SHA) are recorded in this plan as the inputs to Gate 5 (plan 09 runs `cargo xtask verify` with the WASM leg
on them).

Dependents rely on: plan [7.2](07.2-q1-proof-of-concept.md), the landed q2 Rust rows 12 and 14; plan [9](09-gates-and-first-push.md), the q2 Rust rows and the end-state SHAs for Gate 5.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 2: Scope: five trees, mirroring Q1\'s `src/resources/` exactly.
- 16: Baseline freeze rule.
- 40: The Q1 differential runs at the end of each of plans 05, 03b and 08c.
- 52: A Typst partial the repo adds is a declared Q1 change, enforced in CI.
- 73: Row 12\'s epub appendix stamp is a post-merge epub-only pass.
- 90: Row 14\'s fallback is pre-approved, and the byte check runs first.
- 91: Q2-side gates and reports are explicit.
- 93: Each worker has its own checkout.
- 128: Each plan that changes the shared repo lands on `main`, then rebases the carry.
- 133: Checkpoints and gates in the seam rows.
- 142: A red differential has a fixed triage.
- 164: Everything that landed on q2 `main` goes into the shared repo, and none of it is assumed Q1-safe; rows 15 to 21 (plan 08a) each carry a Q1-safety analysis.
- 165: The TeX family (latex and beamer) joins the oracle: the replay corpus, the census, the leave-one-out corpus and the Q1 differentials.

## Overview

The catalog (all 21 rows, 19 once plan 00's refresh absorbs rows 13 and 21, and the PR 14913 correction) is in [plan 08a](08a-upstream-fixes.md); the seam consumers are in
[plan 08b](08b-seam-consumers.md). This plan carries designs 5 and 7 and the two rows that change Rust. Rows 12 and 14
are user-visible, so each needs an end-to-end `q2` render (AGENTS.md), not only the replay oracle.

Row 13 is gone at Q1\'s head: v1.11.7\'s `render_docx_fixups()` is byte-identical to the backport (PR 15077), so plan 00
drops the patch and nothing is left to do here (catalog row 13 in plan 08a).

## The designs for this plan\'s rows

5. **Row 12: revert, no seam.** The options were an accessor `book_item_info(header)`, a member replacement, or shim translation.
   The deciding fact: q2 **can** populate `currentFileMetadataState()` (verified).
   `crates/quarto-core/src/project/book/merge.rs:115` (`marker_blocks`, defined at line 115; `file_metadata_marker_text` is at
   line 104) already emits Q1\'s exact comment markers; `file_metadata()` is member 1 of the same
   `pre-combined-figures-theorems-etc` bundle as `book_numbering` (`main.lua:406,408`); and q2 already relies on it
   (`resolve_book_file_targets` runs with `single-file-book`, and `links.rs` tracks the file positionally from the markers). The
   attribute route was chosen to avoid "scanning backward through preceding markers" (`merge.rs:138-141`) and because the Lua
   tests used no markers. The only real difference is the epub appendix mark: q2 types appendix chapters "chapter" and the divider
   "appendix" (`merge.rs:32-37`), and Q1\'s epub rule never fires. **That is a wrong-table bug in Q1** (verified with a real Q1
   build): Q1 keeps a positional flag, `fileMetadataState.appendix`, which `common/filemetadata.lua` sets when it parses the item
   typed `"appendix"`, but the rule reads `file.appendix` (the per-item JSON) instead of `currentFileMetadataState().appendix`. A
   one-line Lua change fixes it with no TypeScript change: 0 `epub:type="appendix"` marks before, exactly one after, on a minimal
   book. It is filed as [quarto-cli#15408](https://github.com/quarto-dev/quarto-cli/issues/15408); see the epic\'s Q1 bug ledger.
   **Two stages:** (1) now, revert the patch and have q2 stamp `epub:type="appendix"` on appendix-chapter H1s for epub targets, so
   q2\'s epub output is unchanged; (2) when the one-line fix lands in the repo (a fix-class commit after the identity gate, on
   plan 07.2\'s allow-list), q2 gets the mark from the shared Lua, because q2\'s merge already emits the divider typed
   `"appendix"` and the positional flag flips on it (inferred; needs the book fixture), and the Rust stamp is dropped. Stage 1
   needs a q2 book fixture (typst and epub) with the Lua reverted; expect Typst and epub unchanged (not run).

   **Where the stage-1 stamp lives (decision 73).** `merge_book_chapters(chapters, meta, book_config)` in
   `crates/quarto-core/src/project/book/merge.rs` is target-agnostic and has no format argument; its callers are
   the call in `render_book_core` (`single_file_render.rs`, which also renders docx books) and the tests in `links.rs`, `images.rs`, `merge.rs` and `crossref_index.rs`. The stamp is a **post-merge, epub-only pass**:
   `fn stamp_epub_appendix(&mut Pandoc)`, called from that `render_book_core` call site when the target is epub (docx books take the same path and are untouched). `merge_book_chapters`
   and its callers keep their signature, and the merge stays format-neutral. The rejected alternative was an `epub: bool`
   parameter on `merge_book_chapters`.
7. **Row 14 (the Typst editorial marks): a shared partial with a conditional include.** Facts (verified): `editorial-marks.typ`
   defines eight Typst functions (`quarto-insert`, `-delete`, `-highlight`, `-edit-comment` and their `-block` variants). Only
   q2\'s Rust `EditorialMarksTypstTransform` calls them, for q2-only `[++ ]`, `[-- ]`, `[!! ]` and `[>> ]` syntax (GH #1102,
   commit `bab2b1bc1`, by Carlos Scheidegger), so nothing in Q1 emits a call. An unconditional include is behavior-inert for Q1
   but **not byte-neutral**: pandoc inlines the partial into every Typst document, so every Q1 `.typ` output would gain 71 lines.
   Verified with pandoc 3.13: a partial named in a false `$if(var)$` branch is still resolved at template-compile time (a missing
   file is an error even when the branch is not taken), but with the file present and the variable unset the output contains no
   trace of it. So the repo ships the partial and `definitions.typ` carries `$if(editorial-marks)$$editorial-marks.typ()$$endif$`,
   **glued to the last directive of the file** (`...$endif$$if(editorial-marks)$$editorial-marks.typ()$$endif$` and then the final
   newline). On its own lines the guard adds a blank line at the end of `definitions.typ` and another further down in every Q1
   `.typ` output (verified: all 10 Typst renders of the differential changed); glued, Q1\'s Typst output is byte-identical
   (verified, 10 of 10). q2 sets the variable on every Typst render through a metadata hook (the mechanism
   `pandoc_target/tex_pdf_standard.rs`, called from `tex.rs::prepare_ast`, already uses for `pdfstandard`, and `hooks.rs` for
   `css`; verified present, not yet written). The name is `editorial-marks`, not `quarto-editorial-marks`: templates here do not
   prefix variables, and the name is unlikely to collide. Always-on keeps q2\'s output unchanged; setting it only when the
   transform emitted a mark would shrink most Typst outputs by 71 lines but change the Typst snapshots that embed the template
   (for example `book_refactor_guard`), so that is separate work. Q1 never sets the variable, so its output is unchanged given the
   Q1 change below. The partial does not ship "unused" in an unpatched Q1: Q1 stages only the seven partials in the partial list
   in `format-typst.ts` (lines 139-145 at the pin), and the `definitions.typ` reference makes pandoc look
   for an eighth at parse time (verified with pandoc 3.13: exit 97, "Could not find data file 'templates/editorial-marks.typ'",
   with the variable unset). The Q1 adoption change (07b) adds `"editorial-marks.typ"` to that list. The alternative, inlining the
   71-line body into `definitions.typ` behind `$if(editorial-marks)$` (verified byte-identical for Q1 and q2 when the closing
   `$endif$` follows the last `}` on the same line), was declined, to keep the partial separate. The two checks this row carried
   are answered: the glued guard emits zero bytes for Q1, and `typst-gather.toml` discovery and `tools/copy-typst-partials.ts`
   tolerate the extra partial, so the `format-typst.ts` list is the only Q1 change (plan 07.2, step 7). One check remains: q2\'s
   Typst output with `editorial-marks` set must equal today\'s carried form, which puts `$editorial-marks.typ()$` on its own line
   (`definitions.typ:259-260`); compare q2\'s Typst recordings and snapshots after the change (not run). The replay oracle runs
   it: with the guarded template swapped in and `--metadata editorial-marks=true` added (plan 04a), the 6 Typst recordings must
   replay byte-identical to `reference/`; without the flag they lose the 71 lines, which is the check\'s negative control. This
   makes `editorial-marks.typ` one of the repo-only files inside a mirrored tree (epic decision 2). If q2\'s bytes differ once the
   glued form is used (the glued form drops the blank line and the `$--` comment line at `definitions.typ:257-259`, and blank-line
   handling in pandoc templates cannot be predicted by reading), put a newline inside the `$if$` body; this fallback is
   pre-approved (decision 90).

## Test specification (first)

- [x] **Neutral for Q1.** (Shared with plan 08a.) Q1\'s default list and its luaunit tests give identical results before
  and after; the output side is proved in plan 07.2.
- [x] **Parity for q2.** q2\'s output for the docx, pptx, epub, typst, gfm, odt and TeX corpora is unchanged by each move, by the
  replay oracle in identity mode (plan 04a), and every golden passes. The recorded-request tests need care (verified by reading;
  the test names and lines are to be re-checked): row 14 rewrites a line of `definitions.typ`, and the typst recorded-request test
  (`typst_request_matches_the_recorded_native_run`, `pandoc_request_prepare.rs:647`, line number verified; re-check it before
  editing) compares the live staged template bytes with the recording\'s `pandoc-typst-template/`, so it would fail. At that step
  the test swaps the compared template directory, the way plan 04a\'s replay swaps the share tree with `--share-dir`; recapturing
  the recording would break the baseline freeze (decision 16). Setting the variable also changes the recorded request\'s input AST
  meta or params, so the input and golden side moves as well as the template bytes. `pandoc-request.golden.json` regenerates in
  each commit that changes a filter byte, because every filter byte change moves `share_tree_version`.
- [x] **Baseline ids.** Main re-recorded the pandoc recordings after the baseline was written: the 24 recordings now all reference one share tree, and `share/` holds two trees. Take `BASELINE-SHARE-VERSION` and `BASELINE-RECORDING-ID` (plan 00) after the rebase onto `main`, and run row 14's replay checks against those recordings, not against the ids this plan was written with.
- [x] **Fix-class commits** (the epub fix once it lands) carry a test that flips when they land, and an entry in plan 04a's `expected-diffs.toml` (decision 142).

Per row, the seam (plan 03a\'s contract) and the test that fails before the move:

| Row | Seam | Fails first |
|---|---|---|
| 12 | none (revert plus a Rust stamp) | the `merge.rs` unit test and the book fixture |
| 14 | shared partial plus a host-set variable (`CONTRACT.md`, decision 52) | the Typst replay with and without `editorial-marks` |

## Checklist

- [x] **Row 14 starts with the byte check (decision 90).** Before regenerating anything, render a fixture with pandoc 3.13 and the glued `$endif$$if(editorial-marks)$` form and compare q2\'s Typst bytes with the recorded request. If they differ, put a newline inside the `$if$` body (pre-approved; Q1 stays identical because the body is emitted only when the variable is set) and say so here. The recorded-request test also asserts that the request meta carries `editorial-marks=true` and fails when the hook is removed (negative control).
- [x] **Row 12 target check.** Before promising "when the target is epub", check that the target or format is available at the `merge_book_chapters` call in `render_book_core` (`single_file_render.rs`; a book-render path that also serves docx). If it is not, decision 73\'s promise that callers keep their signature needs a format argument at that call site, and that is the user\'s decision: stop and ask.
- [x] After landing, run the pull-day rebuild chain of plan 02a or note that `q2 preview` and `q2 mcp` were not refreshed (decision 91).
- [x] Row 12 (decision 73): revert `filters/quarto-pre/book-numbering.lua` to the pinned commit (the README\'s phrase "additive, not a
  replacement" in `resources/pandoc-filters/README.md`, book-numbering entry, is corrected at the next refresh; plan 08a\'s
  catalog says "revert"). Add `fn stamp_epub_appendix(&mut Pandoc)` in `crates/quarto-core/src/project/book/` and call it from
  the `merge_book_chapters` call in `render_book_core` when the target is epub; `merge_book_chapters` and its callers (the tests in `links.rs`, `images.rs`, `merge.rs` and `crossref_index.rs`) keep their signature. Delete `crates/quarto-core/tests/integration/book_numbering_lua.rs` (its header says it
  tests exactly the attribute-read path; unregister its `pub mod` line in `tests/integration/main.rs`) or rewrite its fixtures to carry the
  file-metadata markers; the `merge.rs` unit tests that assert `quarto-book-item-appendix`,
  `-number` and `-depth` keep passing, because the stamped attributes do not change. The `quarto-book-item-*` attributes that survive: keep
  `-type`, `-depth`, `-number`, `-file` and `-appendix`. Rust readers exist for each: `links.rs` reads `-file`, and `CrossrefIndexTransform` (`crossref_index.rs`) and `crossref_render.rs` read `-type`, `-number` and `-appendix` for merged-book numbering (docx whole-book support). The unit test
  asserts `epub:type="appendix"` on the appendix-chapter H1 only, not on the divider. Verify with plan 04b\'s book fixture (typst
  and epub). Report the golden and snapshot count (the `pandoc_request_books` golden JSON
  `crates/quarto-core/tests/integration/pandoc_request_books/pandoc-input.golden.json`, which carries the stamped attributes, and
  `book_refactor_guard`). Drop the stamp when the fix for quarto-cli#15408 reaches the repo.
- [x] Row 14: add the shared partial and the conditional include, list `editorial-marks.typ` in `scripts/ci/q1-declared-partials.txt` in the same commit (plan 01b\'s Typst-partial check fails otherwise, because Q1\'s list at the pin lacks it), the q2 metadata hook (in `typst::prepare_ast` in `crates/quarto-core/src/pandoc_target/typst.rs`, setting `editorial-marks: true`; the recorded Typst request in `pandoc_request_prepare.rs` moves as well as the template bytes, so regenerate its golden), and the byte-diff
  check of Q1 Typst output with the one-line `format-typst.ts` partial-list addition applied (plus a negative
  control: without it the Q1 Typst render must fail, so the check cannot pass vacuously).
- [x] **Per-row gate for the rows of this plan.** Every row that edits Lua runs the WASM gate (`cd hub-client && npm run
  build:wasm && npm run test:wasm`) after its q2 pull, because the Lua is embedded in the WASM build (decision 133), and
  regenerates `pandoc-request.golden.json` in its own commit (`TINYTEX_DIR=/nonexistent Q2_REGENERATE_GOLDEN=1 cargo nextest run -p quarto-core
  golden_file`) (each Lua byte change moves `share_tree_version`). Rows that touch Rust (12 and 14) run `cargo clippy -p
  quarto-core -p xtask --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo nextest run -p quarto-core -E 'test(project::book::)'` for the row 12
  unit tests (they sit in the lib binary, not in `integration`; name them `stamp_epub_appendix_*`, to be created) and `cargo
  nextest run -p quarto-core -E 'binary(integration) & test(<module>::)'` for the integration tests (new tests go in
  `tests/integration/<name>.rs`, registered alphabetized in `main.rs`; `.claude/rules/integration-tests.md`) and the Windows
  cross-check `cargo clippy -p quarto-core -p xtask --all-targets --target x86_64-pc-windows-msvc -- -D warnings`, and report the
  count and list of changed snapshots with one line on each (AGENTS.md). Row 14 also edits
  `crates/quarto-core/tests/integration/pandoc_replay_identity.rs` (plan 04a) to pass `--metadata editorial-marks=true` for the
  six Typst recordings, and shows the identity replay red without it, because plan 04a defers that argument to this row. Row 14
  also runs its `(not run)` blank-line check on the glued `$endif$$if(editorial-marks)$` form first, before claiming the Typst
  replay is identical. Rows 12 and 14 are user-visible, so each records an end-to-end `cargo run --bin q2 -- render` with the
  exact invocation, a snippet and a note that the output was inspected (row 12: a book `--to epub`, then `unzip -l <epub>` to find
  the chapter members, and `unzip -p <epub> 'EPUB/text/*.xhtml'` (member layout unverified) piped to `grep
  'epub:type="appendix"'`; row 14: a `.qmd` with a `[++ x ++]` mark `--to typst`, grep the `.typ` for the mark\'s markup). Each
  row lands on the repo\'s `main`; then `q2-carry` is rebased onto `main` with that row dropped (plan 01a; decision 93), this plan
  owning any conflict the rebase meets and resolving it as plan 05 does, by re-expressing the carried patch (decision 128), the
  identity oracle (plan 04a) runs on the carry tip (in q2, after the pull below, because the shim and the profile live in q2 from
  plan 03b on), q2 pulls with `--from <clone> --ref <carry tip>` (decision 128), and the golden is regenerated last. Render the
  edited notes with `q2 render --strict` after each tick, and write the row\'s repo `main` SHA and q2 SHA beside its tick, so a
  stopped session names its last green commit (decision 133).
- [x] **Q1 differential (decision 40).** When this plan is done, re-run the 07.1 differential with `--q1-patch
  format-typst-partials`, because the after tree fails every Typst render without it (`scripts/q1-differential`: a real Q1 dev
  tree, before and after, typst, docx, latex, html, epub, pptx and gfm plus a book), widened to revealjs, JATS, beamer and one extension (latex and beamer join the oracle, decision 165, in addition to `tex_goldens` and the Q1 smoke tier),
  and record the result in this plan; every difference is on the allow-list. Each q2-originated catalog row (15 to 21, plan 08a, decision 164) has its own Q1-safety evidence in that plan; this run is where the combined effect shows. A difference that comes from one of those rows is not added to the allow-list by the worker: stop and ask the user (widening the allow-list is a new ruling, decisions 130 and 142). About a minute per tree. It is the only check that
  can see construction-order and key-order dependence, which the replay corpus cannot. The "after" tree is the repo\'s `main` tip at
  the end of this plan (never the `q2-carry` tip, which holds q2 patches that Q1 does not take); record its SHA here.
- [x] Reconcile PR 14913: record that Q1 gets the seams through plan 07.2; any upstream PR is the user\'s
  to open from the finished design.
- [x] Record this plan\'s end state for Gate 5 by appending to `09-evidence/gate5.md`: `git rev-parse HEAD` (q2), the repo tip SHA and `git rev-parse HEAD:resources/pandoc-resources` (the verify run itself is plan 09\'s Gate 5 item).

## Record

| Name | Value |
|---|---|
| q2 commit with the identity oracle green (Gate 5 input) | `d9514c9e9` ("QPR 8c: collapse the appendix stamp's nested if (clippy)") |
| `HEAD:resources/pandoc-resources` | `e51b4ab65ef6f8dcb449051c01ee7770b04a6bb9` |
| Repo `main` tip (row 14; row 12 is carry-only) | `5f414e9c00c81d60885de06829fe76470ee33cf1` |
| Carry tip pulled into q2 (row 6 only) | `9d0c0cb548ec46cab9d0be32402893fb3b3f7214` |

### Results

- **Failing first:** the two `stamp_epub_appendix_*` tests failed against an empty stub; the Typst request test failed on a
  missing `editorial-marks`; `without_q2_inputs_typst_and_the_epub_book_differ` reported 0 of 19 differences before the pull.
- **Row 14 blank line (decision 90):** the glued form with no newline in the body dropped one blank line from every q2 Typst
  output. The body now starts with two newlines, because pandoc swallows the one after `$if()$`. A host that leaves
  the variable unset still gets none.
- **Gates:** `cargo fmt --all -- --check`, `cargo clippy -p quarto-core -p xtask --all-targets -- -D warnings`,
  `cargo nextest run -p quarto-core -p xtask` (10286 passed, 36 skipped; the same count as plan 8a's end state, with 3 tests
  added here and 3 removed with `book_numbering_lua.rs`), `cargo xtask lint`, and the WASM gate (615 of 615).
  `scripts/verify-vendored-pandoc-filters-at-pin` still reports files that plans 03a and 05 changed or added
  (`normalize.lua`, the loader and registry modules) and that it does not list.
  In the shared repo: `check-host-contract`, `check-identity`, `check-trees`, `check-loader-silent`, `check-param-keys`,
  `run-luaunit` and the 144 script tests passed on `main` with the first row 14 commit.
- **Windows:** the cross-check can't run from macOS, because `wasmtime`, `tree-sitter` and `aws-lc-sys` build C for the
  target. This plan adds no platform-specific code.
- **Quarto 1:** `scripts/q1-differential --q1-patch format-typst-partials` on `main` `5f414e9c`, pin `4550edb47`,
  pandoc 3.13: 50 comparisons, 39 identical, 12 allow-listed differences (all from plan 8a's rows), 0 unlisted. Negative control: without the patch, the Typst render fails with exit 97,
  "Could not find data file 'templates/editorial-marks.typ'".
- **Golden:** `pandoc-request.golden.json` regenerated (`share_tree_version` and `job_id` only). The book input golden
  `pandoc_request_books/pandoc-input.golden.json` gained `meta.editorial-marks`. No snapshot files changed.
- **End to end** (`target/debug/q2`, output inspected):
  - `q2 render . --to epub` on a book with one appendix: `<section id="extra-material" class="level1" epub:type="appendix" …>`,
    exactly one mark.
  - `q2 render d.qmd --to typst` on `A [++ added ++] word.`: the `.typ` holds `#let quarto-insert(…)` and
    `A #quarto-insert()[added ++]; word.`, and the PDF compiles.
- **Not refreshed:** the `q2 preview`, `q2 mcp` and docs embeds. Only `q2` and the WASM were rebuilt.
- **PR 14913:** Quarto 1 gets the seams through plan 07.2. Any upstream pull request is the owner's to open from the
  finished design.

### Choices and deviations

- **The replay adds what q2 now sends** instead of using `expected-diffs.toml`, which is for fix-class commits:
  `--metadata editorial-marks=true` on Typst recordings, and `epub:type` on the recorded EPUB book input.
- **`book_numbering_lua.rs` is deleted:** it tested only the reverted attribute reads.
- **No epub fix landed**, so there is no fix-class commit and the Rust stamp stays until quarto-cli#15408 reaches the repo.
- **`resources/pandoc-filters/README.md`** still calls the book-numbering patch additive; it is corrected at the next
  refresh, as this plan says.

## Evidence for rows 12 and 14

- **Row 12 and the epub repro (run).** A minimal book (`index.qmd`, `intro.qmd`, `appendix-a.qmd`) rendered to epub with the same
  recipe (plan 08a, "Evidence that each Q1-neutral refactor is neutral"): 0 `epub:type="appendix"` marks as shipped; with line 111
  of `quarto-pre/book-numbering.lua` changed to read `currentFileMetadataState().appendix`, exactly one, on `<section
  id="extra-material" ...>`.
- **Row 14:** the replay of the 6 Typst recordings with and without `editorial-marks` (design 7), the 10-of-10 byte
  identity of Q1 Typst output with the glued guard, and the exit-97 negative control.

**Margin-citation `Cite` retention (note from the request-building review).** `keep_resolved_cites` is a pampa Lua option, not a catalog row: it changes only whether citeproc leaves `Cite` nodes in the AST at the pandoc cut. The row's evidence is plan 04b's latex and beamer margin-citation fixtures, whose recordings differ with and without it.

## Open design questions

None. If q2\'s Typst bytes differ with the glued form (design 7), the fallback is a newline inside the `$if$` body, which is
pre-approved (decision 90).
