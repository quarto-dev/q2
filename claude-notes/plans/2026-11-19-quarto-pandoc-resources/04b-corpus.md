---
title: '04b - Corpus, fixtures, mutation check and the recording-set manifest'
date: 2026-12-01
description: 'Builds the fixture corpus the identity and pruning oracles need (with gfm and odt), the reachability twins, the mutation check that shows the oracle is not blind, and the recording-set manifest whose hash is the corpus_id the pruning ledger carries.'
status: draft
id: "4b"
depends-on: ["4a", "2a"]
files:
  # in q2; the synthetic-fixture script is not named yet
  - crates/xtask/src/capture_pandoc_recordings.rs
  - crates/quarto-pandoc-recording/tests/integration/recordings.rs
  - crates/quarto-core/tests/integration/main.rs
  - crates/quarto-core/tests/fixtures/pandoc-recordings/sources/
  - crates/quarto-core/tests/fixtures/pandoc-recordings/recordings/
  - crates/quarto-core/tests/fixtures/pandoc-recordings/recordings/corpus-manifest.json
  - claude-notes/plans/2026-11-19-quarto-pandoc-resources/research-reachability-gaps.md
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 (fixtures, recordings, Rust tests, the synthetic-fixture script)
**Starts when done:** [04a](04a-replay-mode.md), [02a](02a-q2-consumes-repo.md)
**Blocks:** [03b](03b-seam-q2-side.md), [06a](06a-census.md), [06b](06b-leave-one-out.md), [08a](08a-upstream-fixes.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

## Depends on

- [4a](04a-replay-mode.md): the replay options and the identity driver `pandoc_replay_identity`.
- [2a](02a-q2-consumes-repo.md): the subtree switch, after which the identity driver is re-run.

## Done when

the corpus, comparison rules and mutation-check results are recorded in this plan; every must-keep filter fails when removed, including the `post-render-docx-fixups` mutation (disabling the `Image` handler\'s `image.caption` line in `docx.lua` fails the identity driver, which needs the `alt=` docx fixture; a green identity run before that fixture exists does not count, decision 102); every capture shows only added directories under `crates/quarto-core/tests/fixtures/pandoc-recordings/recordings` and carries plan 00\'s baseline share-tree id; the identity driver passes over the whole corpus (also re-run after plan 02a\'s switch); the recording-set manifest and its hash (`corpus_id`) are emitted. Record `git rev-parse HEAD` (q2) and the baseline share-tree id here (decision 61).

Dependents rely on: plan [3b](03b-seam-q2-side.md), the corpus and identity driver that prove the profile changes no output; plan [6a](06a-census.md), the corpus and `corpus-manifest.json`; plan [6b](06b-leave-one-out.md), the corpus for the real leave-one-out runs; plan [8a](08a-upstream-fixes.md), the corpus the oracle runs over; plan [9](09-gates-and-first-push.md), the corpus and its `corpus_id`.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 37: Row 9 mechanism: split `resourceRefs()` into two members.
- 45: Where the Tier 2 Lua is unreachable is q2\'s responsibility, and the plans keep the Lua for now.
- 61: Gate evidence is bound to commits.
- 74: The ledger derives the `excluded` status; "latest corpus" is file order.
- 84: No repo commit is pulled into q2 before plan 04b is done.
- 102: The `post-render-docx-fixups` mutation is a done-condition of plan 04b.
- 109: The corpus manifest test has a per-format floor.
- 126: The census writes `census.jsonl`; the loop driver writes `reach`.
- 135: Plan 04b\'s cached smoke set is a breadth check only.
- 145: The documents the epic leaves behind stand without the epic.

## Overview

Plan [04a](04a-replay-mode.md) builds the replay machinery (the share-tree and template swap, `--param`, `--stderr-out`, the identity driver and the request-manifest trace commit). This plan builds what the machinery is run on: the corpus of recorded documents covering the formats and features that matter, the reachability twins, a mutation check that removes filters known to matter and confirms the oracle fails, and the manifest that names the corpus for plan 06b\'s ledger. It is also where plan 02a\'s template rename is proved by output: after 02a\'s switch the identity driver is run over the recordings with the renamed template directories.

The baseline freeze of plan 04a applies: the fixtures this plan adds are captured against the carry-identical tree (plan 02a\'s switch changes no byte), with the share-tree id of plan 00\'s baseline. A fixture captured after a refactor would record the refactored behavior and prove nothing. No repo commit is pulled into q2 before this plan is done: plan 05 replays with `--share-dir` and plan 03b starts after this plan (decision 84). Report the count of added recording directories and one line on each capture (AGENTS.md).

## The corpus: known gaps and the TeX oracle

- **Subfloats:** a figure containing two subfigures and a table equivalent. Without one,
  leave-one-out ranks `crossref-preprocess-floats` inert for q2, because for external-numbering
  formats the crossref group does not run at all
  ([subfloat note](research-subfloat-numbering-gap.md)).
- **Raw HTML tables** from an engine (`astpipeline-process-tables` is live Lua-only work),
  **doubled-brace engine text** (`engine_escape` undoes pampa\'s decision, [Tier 2 note](research-tier2-front-end-features.md)),
  an **epub draft** document (`normalize-draft` is live for epub), and **docx** for
  `post-render-docx-fixups`.
- **TeX.** The tex branch already has an oracle for TeX output: `tex_goldens/*` (15 modules plus
  `mod.rs`; 53 snapshots under `crates/quarto-core/tests/integration/snapshots/tex_*`), which render
  real `.tex` through the full Q1 chain, and the 62-document Q1 LaTeX smoke tier at
  `crates/quarto/tests/smoke-all/tex/q1/` (a `manifest.toml` with 62 fixtures; a copy under
  `claude-notes/research/2026-11-22-q1-latex-smoke-corpus/corpus/`), run by
  `crates/quarto/tests/integration/{tex_q1_ported,tex_smoke_layout,tex_engines,tex_failures,
  tex_output_opt_ins,tex_pdf_render,tex_success_warnings}.rs`. Reuse these fixtures for the TeX
  family instead of building a second corpus ([parity note](research-q1-parity-testing.md)). Plan 00
  refreshes both at Q1\'s head.

## Settled choices

- **Corpus breadth versus cost.** Commit the hand-authored set (about 40 recordings at roughly 0.1 MB each; the shared tree is
  stored once). For plan 06b only, build a second set from Q1\'s engine-free non-HTML smoke documents (451 of 555 non-HTML
  documents in the local checkout contain no engine block) and cache it outside git, keyed by the baseline share-tree id; its
  references regenerate from the stored share tree and the recorded input. Do not commit that set. It is a breadth check only: it
  is excluded from `corpus_id`, and no ledger row cites it as evidence (decision 135). Engine-dependent fixtures are unnecessary
  so far, since a hand-written `.cell` Div reproduces the presenter\'s output closely enough for every live entry found; q2\'s
  `--replay <TRACE>` is the fallback if one is needed. The claim that the Julia-engine tests fail on the reference machine is
  **not verified** (they write the shared Julia transport file in the user cache, so they were not run).

## Fixture classes

- **Two fixture classes.** *q2-reachable* fixtures are rendered through q2 from a `.qmd`. *Synthetic* fixtures are recordings
  whose `pandoc-input.json` is hand-edited (about ten lines of script; native pandoc produces the reference at the baseline, so
  the freeze rule holds). It works: adding `fig-alt` to two `Image` nodes in `images-docx` made `descr="SYNTHETIC ALT"` appear in
  the docx only when `post-render-docx-fixups` ran. A synthetic fixture proves that the oracle can see an entry; it does not prove
  that q2 needs it. The mutation check names the class that satisfies each entry. Of the five entries that decision 27 names, `post-render-docx-fixups`
  is q2-reachable (plan 04a, "What already exists") and takes a q2-reachable fixture; `pre-contents-shortcode-filter` and
  `pre-combined-hidden` are satisfied by a synthetic fixture; `pre-shortcodes-filter` has `reach: none` (its gate is never set);
  and `crossref-preprocessTheorems` has no fixture yet. Plan 06b counts only q2-reachable fixtures as evidence for `kept`, so an
  entry that only a synthetic fixture exercises is q2-dead: removable, and listed as excluded with the reason "Rust pre-empts".
  The risk accepted: if Rust stops pre-empting a shape, a removed entry could regress silently; the checklist below adds a Rust
  test per pre-empted shape to close it. Plan 07.2 proves the Q1-neutrality of the four unreachable entries with Q1\'s own
  pipeline, where Rust does not pre-empt them.

## Test specification (first)

- [ ] **Corpus determinism.** Rendering each corpus document twice yields identical Lua-stage output
  under the same list.
- [ ] **Oracle calibration (mutation check).** For each filter known to matter (`tbl-cap`, `fig-alt`,
  the docx callout and table spacing fixup, code annotations, `post-render-docx-fixups`), removing it makes the oracle fail. This plan runs before the registry exists, so "removing" means a scratch
  `--share-dir` copy with the entry deleted from `main.lua`\'s list, or, for a member, a content mutation inside
  the filter (deleting `docx.lua` is too blunt to calibrate anything); record the edit per filter in a table here. Where it does not, the corpus is blind there and needs a fixture before any
  pruning or identity claim is trusted. Fixture shapes that work (verified): `tbl-cap` on an
  **unlabeled** `::: {.cell tbl-cap="..."}` wrapping a table (docx, epub and pptx change on removal;
  the labeled shape `#tbl-x .cell tbl-cap=` never reaches the Lua, because Rust turns the Div into a
  float first, so a check written with it passes vacuously); code annotations as a plain `python` fence
  with `# <1>` markers plus a two-item ordered list (all four formats change); `fig-alt` as a
  standalone image with `alt=`, judged through the late consumers in `post-render-typst-fixups` and
  `post-render-docx-fixups` (removing the `quarto_pre_figures` member changes nothing). The
  `post-render-docx-fixups` check needs a q2-rendered docx fixture whose image carries `alt=` (see plan 04a, "What
  already exists"); the existing 24 recordings miss it because their images carry only `width`.
- [ ] **Corpus floor (decision 109).** The manifest test passes on the built corpus and fails when one recording of any format is dropped from the manifest, which changes `corpus_id` consistently, so only the floor catches it; the per-format counts are written into the test.
- [ ] **Identity after the switch.** With plan 02a\'s switch in place (the subtree, the renamed template
  directories), the identity driver of plan 04a passes over the 24 baseline recordings and every recording
  this plan adds: the template rename is proved by output, not only by hash (plan 02a, "Staged templates").

## Checklist

- [ ] Re-run the identity driver (plan 04a) over the 24 baseline recordings after plan 02a\'s switch and record
  the result here (the output proof of the template rename).
- [ ] Add `gfm` and `odt` through the per-fixture `formats` field and the `--only <fixture>` option plan 00 adds to
  the capture xtask (`FORMATS` at `capture_pandoc_recordings.rs:28` stays the default; adding gfm and odt to the
  global list would give 36 recordings and re-capture the baseline; the external-numbering branch beyond docx and
  pptx; no HTML slide format, and TeX stays covered by its goldens), and update the hard-coded 6-by-4 count in
  `crates/quarto-pandoc-recording/tests/integration/recordings.rs:24`. Write the fixture-by-format table in this plan
  before capturing (which fixtures run in which of docx, pptx, epub, typst, gfm and odt; about 40 recordings in all).
  Done-condition for every capture in this plan: `git status --porcelain
  crates/quarto-core/tests/fixtures/pandoc-recordings/recordings` shows only added directories, and each new
  recording\'s `meta.json` carries the share-tree id of plan 00\'s baseline under the key `share_tree` (a 16-hex recording-tree id, not the 64-hex `share_tree_version` of the request golden).
- [ ] Add the **fixtures** the oracle needs, captured against the tree whose share-tree id equals the baseline\'s (the
  carry-identical tree): a docx table plus callout and an image with `fig-alt`; a subfloat figure and table; a single-file book
  with a part and an appendix (typst and epub); a typst margin citation with `citeproc: true`; a typst raw-HTML-table cell
  (override `quarto-cli-path`); a doubled-brace document; an epub `draft: true` document; code annotations in typst; and `tbl-cap`
  on an executed cell (the unlabeled shape, see the mutation check). Live fixtures for eleven more entries, each a few lines of
  qmd, were also found and are kept in scratch: a `::: {.hidden}` Div holding a footnote (`strip-notes-from-hidden`); `:::
  {.landscape}` (`post-landscape-div`); an empty `::: {.cell}` (`post-cell-cleanup`); a `.cell` with
  `renderings='["light","dark"]'` and two `cell-output-display` children (`post-choose-cell_renderings`); `layout-ncol=2` with two
  images (`layout-panels`); a raw ```` ```{=html} <table>```` block (`astpipeline-process-tables`); a captioned image or
  `.lightbox` image (`post-render-pandoc3-figure`); a `#fig-both` holding `#fig-l` and `#fig-r` (`crossref-preprocess-floats`); a
  `{.definition-list}` Div (plan 00); a standalone image with its alt un-respelled (the Para image handler); and one fixture that
  sets a flag-gated feature (a code annotation, lightbox or hidden content), because dropping the `flags` entry changes no output
  on the existing corpus.
- [ ] Build the corpus from the recordings (callouts, citations, crossrefs, images, shortcodes,
  tables) plus the gaps above, and from Q1\'s non-HTML smoke-all `.qmd` files that need no R or Python
  engine. Add the TeX oracle (above).
- [ ] **Reachability twins (decision 45).** For every cell-attribute fixture add a **labeled twin** (the same content with an id
  such as `#tbl-x`, which makes Rust build a float before the Lua runs), and for every document-level option the Lua reads as a
  parameter add a **document-level-option twin** (the option in YAML, compared with the option removed). A fixture whose twin
  shows no Lua effect goes on the gap list in [research-reachability-gaps.md](research-reachability-gaps.md); those gaps are q2\'s
  to fix and do not block this plan. The first runs (typst, q2 0.47.0) found `tbl-cap` and `forward_cell_subcaps` unreachable on
  labeled cells and a document-level `tbl-colwidths` starved; they were repeated on `main` (0.48.0, typst and docx) with the same
  result and measured the document-level options (the table is in the reachability note). Twins run through the q2 CLI cannot show
  TeX-only options: `q2 render --to latex` or `pdf` is not supported on `main`, so `fig-pos` and `fig-env` are judged by the
  `tex_goldens` route only.
- [ ] **Measure the gaps in Quarto 1.** For each twin that shows a gap, render the same fixture with Quarto 1 (the
  environment recipe in plan 08a (the shared environment recipe; no dependency); Q1 dev build, same format) and record in the gap list whether Q1\'s output differs
  and how. This turns the rows that are gaps "by the plan\'s description" (the starved-input rows: a document-level
  `tbl-colwidths`, `fig-pos`, `fig-env`, `fig-align`, `html-table-processing`) into measured differences, and shows
  which of them matter on non-HTML formats. Nothing was run for this yet.
- [ ] Run the mutation check and add fixtures until every must-keep filter fails when removed. Add a q2-reachable docx fixture
  with `![](x.png){alt="..."}` for `post-render-docx-fixups`. Add a single-file-book fixture (epub, and typst if useful; the
  marker, one image, a raw `<img>` block and a raw inline `<img>`, params `single-file-book: true`) for the row 9 split (decision
  37): it must show the double anchoring when both members run, so it can fail. Docx is not possible: q2 rejects a docx book with
  Q-5-33 ("Book projects render only to html, typst, and epub"; verified on `main`). An epub book recording was captured with
  `QUARTO_PANDOC=scripts/pandoc-capture.sh` and `pandoc-recording rewrite`; its share tree id equaled the baseline\'s at v1.11.6
  (`3d7e7579d6444f8b`; plan 00\'s refresh gives a new id, which every capture here must match), and with the `single-file-book`
  guard in `quarto-init/resourcerefs.lua` removed the markdown image became `../sub/sub/a.png`, the chapter directory prepended
  twice. Build synthetic fixtures (a recording with a hand-edited `pandoc-input.json`, captured at the baseline; write the roughly
  ten-line script as an item of this plan, because no tool does it today) for `pre-contents-shortcode-filter` (a `quarto-internal`
  `contents-shortcode` raw inline plus a target span) and `pre-combined-hidden` (a `content-hidden` span with `when-format`),
  which a build showed satisfy their checks. Record `reach: none` for `pre-shortcodes-filter` (its check is a luaunit test that
  nothing assigns the flag and that the profile omits the entry), and record that a synthetic fixture for
  `crossref-preprocessTheorems` was not found in five attempts (its flag `has_theorem_refs` is computed after `normalize` has
  already turned the `Div` into a `Theorem` node; inferred), so it stays unproved.
- [ ] **Rust tests that the pre-empted shapes stay pre-empted** (about 15 lines each, in the existing `integration` binary, on the
  AST handed to `PandocWriteStage` before the `image_alt_encode` call in `stage/stages/pandoc_write.rs` (line 941)): no
  `quarto-internal` `RawInline` and a `contents` shortcode (written with doubled braces and `<`) yields the Q-16-3 warning; no
  `Span`, `CodeBlock` or `Div` with class `content-hidden` or `content-visible` reaches pandoc (a `.hidden` Div does, which is why
  `strip-notes-from-hidden` matters, so assert only the first two classes); no `Div` whose id prefix is in the theorem table
  survives; no `Span.quarto-shortcode__` and no `{{<` text outside code reaches pandoc. They close the risk the class decision
  accepts.
- [ ] Add a floor to the manifest test: each format has at least as many recordings as this plan built for it, with the per-format counts written into the test (decision 109), so a smaller but internally consistent corpus fails instead of silently changing `corpus_id`. The test also fails when a format in `FORMATS` (`capture_pandoc_recordings.rs`) or in any fixture's `formats` field has no row in the counts table, so a new format added without recordings fails instead of passing (decision 145).
- [ ] Emit `recordings/corpus-manifest.json` (not the per-recording `manifest.json` or the share tree\'s `<id>.manifest.json`): an array of `{recording, fixture, format, class, share_tree}` sorted by `recording`, with `class` one of `q2-reachable` or `synthetic` (decision 126), and its sha256 of the canonical JSON as the `corpus_id` that plan 06b\'s ledger rows carry (the ledger schema is plan 03b\'s, decision 74; the corpus ordering rule there reads file order, not the hash); the manifest carries no `reach`, which belongs to ledger entries. Plan 06a and plan 06b read it.
- [ ] Record the corpus, comparison rules and mutation-check results here.
- [ ] Every new Rust test and the identity runs are modules of the existing `integration` binaries
  (`tests/integration/main.rs`, alphabetical; `.claude/rules/integration-tests.md`); no new top-level `tests/<name>.rs`.
