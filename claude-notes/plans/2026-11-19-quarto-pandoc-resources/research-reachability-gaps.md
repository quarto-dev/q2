---
title: 'Research: where the Lua is unreachable on q2''s pandoc leg (the gap list)'
date: 2026-11-30
description: 'For each Tier 2 feature, whether Quarto 1''s Lua filter can act on what q2''s Rust hands to pandoc, with the evidence, the runs that show it, and the resulting list of gaps that are q2''s to fix.'
status: draft
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Related:** [Tier-2 front-end features](research-tier2-front-end-features.md),
[04a replay mode](04a-replay-mode.md), [04b corpus](04b-corpus.md), [06a census](06a-census.md), [06b leave-one-out](06b-leave-one-out.md)

## Why this note exists

The Tier 2 principle (epic, decision 30 and the research note) is "keep the Quarto 1 Lua in q2\'s list for now; port
the feature to Rust later". Keeping an entry preserves a feature only when the Lua can act on what Rust hands to
pandoc. This note lists where it cannot. Those are gaps that exist today whatever the epic does, and they are q2\'s
to fix (the user: "where it is not reachable, that\'s our responsibility"). The fixes are outside the
epic but land before the q2 PR, on the same branch after the epic closes, each with a per-feature ruling (epic,
decision 49).

Evidence: **verified** means it was run or the code was read; **inferred** means deduced. The first runs used the
`q2` on PATH, version 0.47.0, typst output only (`q2 render X.qmd --to typst -M keep-typ:true`).
They were repeated on a scratch build of `origin/main` (`12161d124`, 0.48.0), typst and docx, with
engine-free `.cell` Divs: no row changed, so neither #1417 (`b0af9612d`, `fig-cap` on unlabeled cells) nor the HTML
ports moved any of them. The TeX output epic, the `<ref>-cap` handling and the language-term params landed
afterwards, so every row below is a candidate for a re-run that includes latex and beamer.

## The three classes

1. **Unreachable shape.** Rust reshapes a block before the Lua runs, so the shape the Lua looks for never arrives.
   The known cause is `float-ref-target-sugar`, which turns a labeled cell Div into a float that keeps its options as
   unused attributes.
2. **Starved input.** The Lua reads a document-level option as a filter parameter, Quarto 1 forwards it, and q2 does not.
3. **Reachable.** The Lua acts on q2\'s output.

## Gap list

| Feature | Class | Evidence |
|---|---|---|
| `tbl-cap` on a labeled cell, `::: {#tbl-x .cell tbl-cap=...}` | 1 when measured; closed in Rust since | The measured result was: Typst and docx had no caption text, and HTML had `data-tbl-cap` plus the `quarto-uncaptioned` class. `take_cap_attribute` in `float_ref_target.rs` now reads `tbl-cap`, `fig-cap` and `lst-cap` off a div float into the caption slot (the attribute outranks the table's own caption), at construction and so for every format. Only HTML smoke fixtures (`float-cap-attr/`) cover it. **Re-run 2026-12-22** (q2 `2.0.55-nightly.20261221` against Q1 `fff52fa75`, engine-free `::: {#tbl-x .cell tbl-cap=...}` with a table, `--to typst`, `docx`, `latex`): the caption is present in all three, and q2's typst body tail, LaTeX body and docx text equal Q1's. Class 3, closed. |
| `tbl-cap` on an unlabeled cell | 3 for docx, epub and pptx; gap in typst | Verified: the docx caption is present; the typst output has no caption (not in the earlier notes, which say Q1 typst prints it for the labeled shape). |
| `forward_cell_subcaps` on a labeled cell | 1 for `tbl-subcap`; re-check `fig-subcap` | A Jupyter `fig-subcap` cell is now a group in the presenter, and a subfloat's `fig-pos` and `fig-env` are hoisted to its parent (`hoist_subfloat_options`). No handling of `tbl-subcap` on a labeled cell was found in `crates/quarto-core/src/transforms`. Measured earlier: no output change on 22 recordings, and `@tbl-two-1` stays unresolved in q2. On `main`: with `tbl-subcap` the unlabeled cell shows the subcaption in typst and docx; the labeled twin shows neither caption nor subcaptions, and the label lands on an empty element. **Re-run 2026-12-22** (labeled `.cell` with `tbl-cap` and `tbl-subcap='["Sub one", "Sub two"]'`, two tables, `layout-ncol=2`, engine-free): the group caption is present in typst, docx and LaTeX and the subcaptions are absent in all three, in q2 and in Q1 alike, with the outputs equal. An engine-free cell cannot show a q2 difference for `tbl-subcap`; an executed (Jupyter or knitr) twin is the test that decides the row, so it stays open. |
| `fig-cap` on an engine-free `.cell` | unclear; the labeled shape is likely closed | Measured earlier: no caption text in typst for either shape; docx showed "Figure 1" with no text for the labeled one. `take_cap_attribute` now consumes `fig-cap` on a labeled div float (see the `tbl-cap` row), so the labeled shape needed a re-run. **Re-run 2026-12-22** (the same setup, `::: {#fig-y .cell fig-cap=...}` with an image): the caption is present in typst, docx and LaTeX, equal to Q1's. The labeled engine-free shape is closed. An engine-free `.cell` may not be the shape a Jupyter cell produces, so an executed twin (needs an engine) still decides the Jupyter shape. |
| `tbl-colwidths` as a document-level option (`tbl-colwidths: [30,70]` in YAML) | 2 | Verified: the typst output is byte-identical with and without the option, on a captioned table, and again on `main` in typst and docx. Quarto 1\'s behavior was not run (the plans say it forwards the param). |
| `tbl-colwidths` as a table or cell attribute | 3 | Verified: `(30%, 70%)` appears for an unlabeled cell, a labeled cell with `tbl-cap`, and a plain table with a caption attribute. |
| `code-fold`, `code-summary`, `html-table-processing`, `fig-pos`, `fig-env`, `fig-align`, and others | 2 | Verified by a parse of every `param(...)` read (75 keys) against the Rust literals (plan 06). Document-level twins on `main` (typst and docx, bytes with and without the option): **no effect** from `tbl-colwidths`, `fig-pos`, `fig-align: right`, `fig-env`, `code-fold`, `code-summary`, `html-table-processing`, `lightbox`, `fig-responsive`, `layout-valign`, and `fig-cap-location` in typst; **an effect** from `cap-location`, `tbl-cap-location: bottom`, `fig-cap-location` in docx and `number-sections` in typst. Several no-effect options are HTML-only by design (the `code-*` pair, `html-table-processing`, `lightbox`). TeX is now reachable through the q2 CLI, so the TeX family joins the twins (decision 165). Since the measurement, `fig-pos` and `fig-env` are forwarded to the filters for the TeX family (`tex_params.rs`), and `code-summary` and the localized `callout-*`, `crossref-*` and `environment-*` terms are forwarded as top-level params (`insert_language_filter_params`); re-measure those. The non-HTML options that still look starved are the document-level `tbl-colwidths` and `fig-align` in typst (inferred; Quarto 1\'s output decides). |
| `layout-ncol` on a labeled cell versus an unlabeled one | 3, by two paths | Verified: the unlabeled shape goes through the Lua grid (`columns: (1fr, 1fr)`, `rect(...)` panels) and the labeled shape through a different Rust grid (`columns: 2, gutter: 2em`). Neither was compared with Quarto 1. |
| Code annotations and the OL to DL step | 3 | Verified (Lua only). |
| Raw HTML table to `Table` | 3 | Verified. |
| `layout-panels`, `columns-preprocess` | 3 | Verified for `layout-ncol=2` and `.column-margin` in typst and docx. |
| Late `fig-alt` consumers | 3 | Verified. |
| Citation and license metadata (`normalize`) | 3, small effect | Verified: only the docx `docProps/custom.xml` differs. |
| Line numbers | probably 3 | Inferred. Rust feeds `code-line-numbers` for typst only. |
| `strip-notes-from-hidden` | probably 3 | Inferred. |
| `code_filename` | 3 on latex, html and markdown only | Read from `customnodes/decoratedcodeblock.lua`; typst and docx do not use the filename. |

## Document-level option twins, measured in both (2026-12-23)

Each option was set in the YAML of one document (captioned table and figure, code block, `layout-ncol=2` pair, raw HTML table) and compared with the document without it, in q2 (`2.0.55`, this branch) and in Quarto 1 (`fff52fa75`), for typst, docx and latex. The compared text is the `.typ`, the `.tex`, or `word/document.xml`. "Effect" means the option changes that output.

| Option | typst (q2, Q1) | docx (q2, Q1) | latex (q2, Q1) | Gap |
|---|---|---|---|---|
| `tbl-colwidths` | none, effect | none, effect | none, effect | yes |
| `html-table-processing: none` | none, effect | none, effect | none, effect | yes |
| `fig-align: right` | none, none | none, effect | none, effect | docx, latex |
| `fig-pos`, `fig-env` | none, none | none, none | effect, effect | no |
| `fig-cap-location`, `tbl-cap-location`, `cap-location`, `number-sections` | effect, effect | effect, effect | effect, effect | no |
| `code-fold`, `code-summary`, `lightbox`, `layout-valign`, `fig-responsive` | none, none | none, none | none, none | no |

This measures whether an option does something, not whether q2 and Q1 then agree. A labeled cell with `renderings='["light","dark"]'` keeps both images in q2 and in Q1 for typst, docx and latex, so it is not a q2 gap.

## What `main` already did

- `fig-alt` normalization is Rust (`image-alt-normalize`); the Lua only consumes it late.
- List-tables are Rust (pampa); `main` has since added row attributes, colspan warnings and header-cols (#1358,
  #1390, #1400, #1405), cell attributes, `footer-rows` and table sections in HTML (#1597), and multiple
  table bodies (#1334, #1629). The vendored `typst-css-property-processing.lua` carries a q2 patch that
  annotates the body head rows and foot rows these produce.
- #1328 (2026-11-25) ported code folding, line numbers, annotations and code tools to HTML, RevealJS and Dashboard,
  and #1354 added RevealJS layout panels. Those formats do not use the pandoc leg, so the typst and docx Lua is
  unchanged by them (inferred; the commit message names no non-HTML format). Code-fold summaries keep their
  markdown (#1538), also HTML only.

## How the rest will be found

The corpus only has some labeled-cell variants, and plan 06 notes it has no book fixture. Plan 04 now adds a
**labeled twin** for every cell-attribute fixture and a **document-level-option twin** for every option the
Lua reads; each fixture that shows no Lua effect on its twin goes on this list. The runs above are the pattern:

```bash
# a labeled twin differs from the unlabeled fixture only in the id and a caption
q2 render lab.qmd --to typst -M keep-typ:true      # then grep the .typ for the caption text
q2 render doc.qmd --to typst                        # YAML option set, compare bytes with the option removed
```

## Open

- How each gap is fixed (a Rust port, or forwarding the option to the Lua) and in what order: the user\'s, per
  feature, after the epic closes (decision 49). This list seeds the follow-on plan. The epic\'s gates do not depend
  on any of them.
- Quarto 1\'s output was not run for the starved-input rows. Plan 04 has a checklist item for it ("Measure the gaps in
  Quarto 1"), which turns a row from "gap by the plan\'s description" into a measured difference.
