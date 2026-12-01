---
title: 'Research: where the Lua is unreachable on q2''s pandoc leg (the gap list)'
date: 2026-11-30
description: 'For each Tier 2 feature, whether Quarto 1''s Lua filter can act on what q2''s Rust hands to pandoc, with the evidence, the runs that show it, and the resulting list of gaps that are q2''s to fix.'
status: draft  # Started 2026-11-30 from one typst probe session with q2 0.47.0; most rows are inferred from the earlier research notes and are marked.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Related:** [Tier-2 front-end features](research-tier2-front-end-features.md),
[04a replay mode](04a-replay-mode.md), [04b corpus](04b-corpus.md), [06a census](06a-census.md), [06b leave-one-out](06b-leave-one-out.md)

## Why this note exists

The Tier 2 principle (epic, decision 30 and the research note) is "keep the Quarto 1 Lua in q2\'s list for now; port
the feature to Rust later". Keeping an entry preserves a feature only when the Lua can act on what Rust hands to
pandoc. This note lists where it cannot. Those are gaps that exist today whatever the epic does, and they are q2\'s
to fix (the user, 2026-11-30: "where it is not reachable, that\'s our responsibility"). The fixes are outside the
epic but land before the q2 PR, on the same branch after the epic closes, each with a per-feature ruling (epic,
decision 49).

Evidence: **verified** means it was run or the code was read; **inferred** means deduced. The first runs used the
`q2` on PATH, version 0.47.0, built on 2026-11-24, typst output only (`q2 render X.qmd --to typst -M keep-typ:true`).
Round 4 (2026-11-30) repeated them on a scratch build of `origin/main` (`12161d124`, 0.48.0), typst and docx, with
engine-free `.cell` Divs: no row changed, so neither #1417 (`b0af9612d`, `fig-cap` on unlabeled cells) nor the HTML
ports moved any of them.

## The three classes

1. **Unreachable shape.** Rust reshapes a block before the Lua runs, so the shape the Lua looks for never arrives.
   The known cause is `float-ref-target-sugar`, which turns a labeled cell Div into a float that keeps its options as
   unused attributes.
2. **Starved input.** The Lua reads a document-level option as a filter parameter, Quarto 1 forwards it, and q2 does not.
3. **Reachable.** The Lua acts on q2\'s output.

## Gap list

| Feature | Class | Evidence |
|---|---|---|
| `tbl-cap` on a labeled cell, `::: {#tbl-x .cell tbl-cap=...}` | 1 | Verified. Typst has no caption text, docx has none, and HTML has `data-tbl-cap` plus the `quarto-uncaptioned` class. |
| `tbl-cap` on an unlabeled cell | 3 for docx, epub and pptx; gap in typst | Verified: the docx caption is present; the typst output has no caption (not in the earlier notes, which say Q1 typst prints it for the labeled shape). |
| `forward_cell_subcaps` on a labeled cell | 1 | Verified 2026-11-24: no output change on 22 recordings, and `@tbl-two-1` stays unresolved in q2. Round 4 on `main`: with `tbl-subcap` the unlabeled cell shows the subcaption in typst and docx; the labeled twin shows neither caption nor subcaptions, and the label lands on an empty element. |
| `fig-cap` on an engine-free `.cell` | unclear | Verified in round 4: no caption text in typst for either shape; docx shows "Figure 1" with no text for the labeled one. An engine-free `.cell` may not be the shape a Jupyter cell produces, so an executed twin (needs an engine) decides it. |
| `tbl-colwidths` as a document-level option (`tbl-colwidths: [30,70]` in YAML) | 2 | Verified: the typst output is byte-identical with and without the option, on a captioned table, and again on `main` in typst and docx (round 4). Quarto 1\'s behavior was not run (the plans say it forwards the param). |
| `tbl-colwidths` as a table or cell attribute | 3 | Verified: `(30%, 70%)` appears for an unlabeled cell, a labeled cell with `tbl-cap`, and a plain table with a caption attribute. |
| `code-fold`, `code-summary`, `html-table-processing`, `fig-pos`, `fig-env`, `fig-align`, and others | 2 | Verified by a parse of every `param(...)` read (75 keys) against the Rust literals (plan 06). Round 4 document-level twins on `main` (typst and docx, bytes with and without the option): **no effect** from `tbl-colwidths`, `fig-pos`, `fig-align: right`, `fig-env`, `code-fold`, `code-summary`, `html-table-processing`, `lightbox`, `fig-responsive`, `layout-valign`, and `fig-cap-location` in typst; **an effect** from `cap-location`, `tbl-cap-location: bottom`, `fig-cap-location` in docx and `number-sections` in typst. Several no-effect options are TeX-only or HTML-only by design (`fig-pos`, `fig-env`, the `code-*` pair, `html-table-processing`, `lightbox`), and TeX cannot be reached through the q2 CLI on `main`. The non-HTML, non-TeX ones that look starved are the document-level `tbl-colwidths` and `fig-align` in typst (inferred; Quarto 1\'s output decides). |
| `layout-ncol` on a labeled cell versus an unlabeled one | 3, by two paths | Verified: the unlabeled shape goes through the Lua grid (`columns: (1fr, 1fr)`, `rect(...)` panels) and the labeled shape through a different Rust grid (`columns: 2, gutter: 2em`). Neither was compared with Quarto 1. |
| Code annotations and the OL to DL step | 3 | Verified 2026-11-24 (Lua only). |
| Raw HTML table to `Table` | 3 | Verified 2026-11-24. |
| `layout-panels`, `columns-preprocess` | 3 | Verified 2026-11-24 for `layout-ncol=2` and `.column-margin` in typst and docx. |
| Late `fig-alt` consumers | 3 | Verified 2026-11-24. |
| Citation and license metadata (`normalize`) | 3, small effect | Verified 2026-11-24: only the docx `docProps/custom.xml` differs. |
| Line numbers | probably 3 | Inferred. Rust feeds `code-line-numbers` for typst only. |
| `strip-notes-from-hidden` | probably 3 | Inferred. |
| `code_filename` | 3 on latex, html and markdown only | Read from `customnodes/decoratedcodeblock.lua`; typst and docx do not use the filename. |

## What `main` already did

- `fig-alt` normalization is Rust (`image-alt-normalize`); the Lua only consumes it late.
- List-tables are Rust (pampa); `main` has since added row attributes, colspan warnings and header-cols (#1358,
  #1390, #1400, #1405).
- #1328 (2026-11-25) ported code folding, line numbers, annotations and code tools to HTML, RevealJS and Dashboard,
  and #1354 added RevealJS layout panels. Those formats do not use the pandoc leg, so the typst and docx Lua is
  unchanged by them (inferred; the commit message names no non-HTML format).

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
