---
title: "code-fold: code-summary keeps its markdown"
date: 2026-12-09
description: "Parse a folded cell's code-summary as markdown, as Quarto 1 does, through the Jupyter presenter, the fence parser and the fold renderer (GH #1519)."
status: done
---

Strand: `bd-f7fv29ky`. Issue: <https://github.com/quarto-dev/q2/issues/1519>.

## Overview

**Before.** `#| code-summary: "How `x` is **made**"` rendered as
`<summary>How x is made</summary>`. Quarto 1 renders
`<summary>How <code>x</code> is <strong>made</strong></summary>`: its
`quarto-post/foldcode.lua` runs the summary through
`string_to_quarto_ast_inlines`.

The markup was lost in three places:

1. **Jupyter presenter** (`presenter/options.rs`). Cell options resolve
   with document-metadata interpretation, so the summary arrives as
   `PandocInlines`; `config_strings` flattened it to plain text before
   writing `code-summary="…"` into the source fence.
2. **Fence parser** (`tree-sitter-qmd` scanner). knitr keeps the raw
   string, but a backtick fence whose info string contains a backtick
   was not a fence (the CommonMark rule), so the whole cell became a
   paragraph of inline code. Pandoc accepts backticks inside a `{…}`
   attribute block that ends the line.
3. **Fold renderer** (`transforms/code_block_render.rs`).
   `make_fold_open` HTML-escaped the string (the follow-up its doc
   comment named).

**After.** The presenter writes `PandocInlines` back as markdown
(`pampa::writers::qmd::write_inlines_fragment`) and escapes `"` and `\`
in fence attribute values. The scanner accepts backticks inside a closed
`{…}` block followed only by whitespace (quote-aware for `}`). Generate
parses the block's summary as markdown, anchored at the attribute
value's span (as `fig-cap` is), and keeps a front-matter default's
inlines; `CodeBlockDecoration::summary` is now `Option<Inlines>`. Render
emits the opener as Q1 does, a `Plain` bracketing the inlines with raw
`<details><summary>` / `</summary>`. The preview's fold Div carries the
summary as its first `Plain` child, which `Div.tsx` renders inside
`<summary>`.

Not ported: Q1 also resolves shortcodes in the summary
(`process_shortcodes`). Generate runs after shortcode resolution, so a
shortcode in a summary stays unresolved, as before.

## Work items

- [x] Scanner: backticks inside a closing `{…}` block; corpus tests in
      `test/corpus/code_block.txt`.
- [x] Generate: parse the block summary as markdown; doc default keeps
      inlines; unit tests.
- [x] Render: `Plain` opener and preview Div summary child; tests via
      the HTML writer.
- [x] Presenter: Jupyter summary as markdown, attribute escaping; tests.
- [x] Preview `Div.tsx`: render the summary child; vitest.
- [x] End-to-end check with knitr and with the issue's repro.
