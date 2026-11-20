---
title: 'Research stub: verification status of the filter survey'
date: 2026-11-19
description: 'States which claims of the 92-entry Q1 filter survey were checked against code on 2026-11-19, which were not, and a sampling plan for spot-checking the rest before any decision rests on a row.'
status: draft  # Stub for a review session. The survey rows are unverified model output.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Survey:** [`../../research/2026-10-05-q1-lua-filter-survey.md`](../../research/2026-10-05-q1-lua-filter-survey.md)
and its directory (rubric, `out-A..D.txt` per-entry tables, `out-E-portability.md`,
`q1-list.txt`)

## What the survey is

Four subagents classified Q1's 92-entry filter list for non-HTML formats against the rubric in the
survey directory (layer, matching Rust transform, gate, interference risk, provides and needs,
verdict, confidence, evidence with file and line citations). A fifth pass classified the
portability of the front-end rows to a pampa-hosted Lua stage. The survey note itself says the
agents' claims are model output and must be spot-verified before acting on any single row. The
earlier [static audit](research-initial-audit.md) is a separate, overlapping source.

## Checked on 2026-11-19

- The list has 92 entries and, after the spike renamed one, no duplicates; the original has two
  entries named `"manuscript filtering"`.
- `common/log.lua` redefines `error` as a non-throwing logger.
- `crossref_index.rs:461` defers subfloats (`parent: None`).
- The seven gate parameters the survey calls "never set by Rust" are each read once in Lua and
  appear nowhere in q2's `pandoc_filters/*.rs`.
- `flags` gating: 18 `flags =` lines in `main.lua` and 22 across the filter tree; the survey's
  "gates 19 downstream entries" figure is plausible and not re-derived.
- q2's drift from Q1 v1.11.6 (the [patch inventory](research-q2-patch-inventory.md)).
- The Q1 packaging and cross-project consumer documents.

## Not checked

- Every per-entry row in `out-A..D.txt` (about 92 rows plus bundle members).
- The "about 18 inert entries" count and the four tail entries that "would activate silently".
- The portability table (26 rows) and the claim that pampa lacks the listed runtime pieces.
- That `crossref-preprocess-floats` is the only provider of `float.parent_id`
  (see the [subfloat stub](research-subfloat-numbering-gap.md)).
- The Tier-2 list (see the [Tier-2 stub](research-tier2-front-end-features.md)).
- Whether any row's file and line citation still matches the vendored tree.

## A sampling plan

1. Prioritize rows that would drive a decision: every `EXCL-1`, `EXCL-2`, `SPLIT`, and `UNSURE`
   row first, then a random 10 percent of `KEEP-B` and `KEEP-I` (the earlier 2026-07-09 catalog used a
   10 percent spot-check, which passed).
2. For each sampled row: open the cited Lua at the cited line, confirm what the filter does, confirm
   the gate in `params.rs`, and confirm the Rust equivalent exists (or not). Record agree, disagree,
   or partly.
3. Where a row's verdict depends on runtime behavior ("inert because the gate is never set"), settle
   it with the census (plan 04) rather than by reading.
4. Record the results as a ledger beside this note, and fix the survey note's claims where rows are
   wrong. If the disagreement rate is high, regenerate the affected slice with a stricter rubric
   instead of patching.

## Questions

- What disagreement rate would make the survey unusable as a starting point?
- Should the spot-check be done by a fresh session or agent, to avoid anchoring on the survey?
- Does the rubric need a field that records the evidence class (read the code, ran the census,
  inferred)?

## Spot-check results (2026-11-20)

A read-only reviewer checked about 38 rows against the Lua source at Q1 v1.11.6 and q2\'s vendored
copy. About 38 of 92 rows is 41 percent; the sample covered every verdict class. Evidence is marked:
verified means the reviewer read or ran it; partial means read but not fully traced.

**Environment facts.** The local `external-sources/quarto-cli` is at `v1.11.5-1` (ahead 34, behind
264 of its origin), not v1.11.6; the reviewer used `git archive v1.11.6`. The installed `q2` is
0.39.0 (built 2026-11-04) and was not rebuilt.

**The survey is stale.** It dates from 2026-10-05, and later q2 changes bear on its rows:

- `08a1d37da` (2026-10-21): a Rust `image-alt-normalize` transform (`pipeline.rs:2617`), the new
  `crates/quarto-core/src/pandoc_filters/image_alt_encode.rs`, and a `post-render-docx-fixups`
  entry at `main.lua:559`. `q1-list.txt` has 92 entries and no such entry, so the registry has at
  least 93 (not recounted).
- `1c980ef69` (2026-10-31): a Rust presenter (`crates/quarto-core/src/presenter/`) that emits cell
  markdown with `.cell` attributes. This changes the "Rust none" claim for cell options.

**Results by verdict:**

| Verdict | Result |
|---|---|
| KEEP-B (`post-landscape-div`, `post-choose-cell_renderings`, `pre-bibliography-formats`, `finalize-metaCleanup`, `post-render-html-fixups`) | Right on function and gate. epic is inside `isHtmlOutput` (`_format.lua:150-158`). |
| KEEP-I (`flags`, `init-quarto-meta-init`, `normalize-capture-reader-state`, `quarto2-wire-shim`, `post-postMetaInject`, `finalize-bookCleanup`) | Right on function. `flags` has a wrong count (below). The Rust feed of `quarto_pandoc_reader_opts` was not re-checked. |
| EXCL-1 (`init-knitr-syntax-fixup`, `pre-server-shiny`, `pre-llms-conditional-content`, `pre-combined-hidden` hidden part, `pre-contents-shortcode-filter`, both manuscript entries, `layout-lightbox`, `post-code-options`, `post-render-dashboard`, `finalize-wrapped-writer`, `quarto2-layer1-census`) | Right: each gate parameter is never set by Rust, or Rust acts first. |
| EXCL-1 `normalize-draft` | **Partly wrong.** The survey says HTML-only and Rust-owned, but the filter is live for epub: `isHtmlOutput` includes epub, and Rust `draft-alert` is excluded from the Pandoc leg (`pipeline.rs:3213`). The survey had marked epub UNSURE. |
| EXCL-2 `astpipeline-process-list-tables` | **Wrong premise.** See the list-tables resolution in the Tier 2 note. |
| EXCL-2 `strip-notes-from-hidden`, `forward_cell_subcaps` | Function right. The "Rust has none" claim is unconfirmed for both; the presenter may now cover subcaptions (not traced). |
| EXCL-2 `code_filename`, `post-cell-cleanup`, `pre-code-annotations` | Right on function. `code_filename` showed no double-wrap and no filename header in typst or native output on a test fixture. |
| SPLIT (`astpipeline-process-tables`, `normalize`) | Right. Rust leaves a raw HTML table as `RawBlock`; Lua turns it into a `Table` (verified by fixture). |
| UNSURE (authors normalization) | Output looks sane on one two-author fixture; idempotence not proven. |
| Inferred rows (`layout-columns`, `layout-panels`, `columns-preprocess`, tail builders) | A few opened; no wrong calls found. |

**Disagreement rate.** Four rows partly wrong or open and one wrong on its premise, out of about 38
(13 percent). One gap is not a single row: `engine_escape` is listed as "Rust none", but pampa
deliberately declines that feature and the Lua undoes the decline (Tier 2 note).

**Parameters versus options.** The survey\'s "Rust never sets the gate parameters" holds for the
real `param()` gates. It also lists `code-annotations`, `tbl-colwidths`, `fig-pos` and `fig-env` as
parameters; those are read through `option()` or attributes, so "never set" does not make them
inert.

**The `flags` figure.** "`flags` gates 19 entries" is wrong: 18 `flags =` lines in `main.lua` (in
both q2\'s copy and v1.11.6, and the survey\'s own line list has 18 numbers). The 22 hits across the
tree split as 18 in `main.lua`, 3 in `crossref/crossref.lua` (lines 173, 183, 195, a standalone
list), 1 in `normalize/flags.lua:8` (`flags = {}`) and 1 in `ast/runemulation.lua:173` (plumbing),
so 21 gate definitions exist and 18 are in the main chain. An entry is skipped unless a named flag
is literally true (`ast/runemulation.lua:62`). The 18, in `main.lua` order: `pre-shortcodes-filter`
(q2 flag), `pre-contents-shortcode-filter`, `strip-notes-from-hidden`,
`pre-llms-conditional-content`, `pre-combined-hidden` (two flags), `pre-table-captions`,
`pre-llms-save-code-annotations`, `pre-code-annotations`, `pre-unroll-cell-outputs`,
`pre-scope-resolution`, `pre-font-fallback`, `post-cell-cleanup`, `post-choose-cell_renderings`,
`post-landscape-div`, `post-render-pandoc3-figure`, `layout-lightbox`,
`crossref-preprocessTheorems`, `crossref-resolveRefs`. `flags.lua` sets 22 distinct flag names; six
are read by no gate (`has_shortcodes`, `has_gt_tables`, `has_list_tables`,
`has_longtable_no_caption_fixup`, `has_raw_html_tables`, `has_partial_raw_html_tables`). q2 replaced
the `has_shortcodes` gate with `q2_lua_shortcodes_disabled` (`main.lua:319-327`, `crossref.lua:171-173`),
which nothing sets, so that entry is always skipped by design.

**Still unchecked:** about 54 rows, mostly the lower-risk KEEP and inferred layers, and the answer
to the question above about what rate would make the survey unusable. The user decides that.
