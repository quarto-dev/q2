---
title: "HTML writer: U+FE0E after ↩ and ↔ in text"
date: 2026-12-09
description: "Port Pandoc's iOS anti-emoji workaround to q2's HTML writer, for prose only (GH #1523)."
status: done
---

Strand: `bd-7n78t38x`. Issue: <https://github.com/quarto-dev/q2/issues/1523>.

## Overview

**Before.** q2's HTML writer wrote `↩` (U+21A9) and `↔` (U+2194) in text
as they are. Pandoc's HTML writer, and so Quarto 1, appends U+FE0E
(VARIATION SELECTOR-15, "text presentation") after each, unless the source
already has one there, so that iOS shows the text glyph instead of a
colorful emoji. q2 already did this for the footnote back-link, but by
baking `"↩︎"` into the AST in `footnotes_resolve.rs`, not in the writer.

**After.** `Inline::Str` text goes through a new `escape_html_text`
(`crates/pampa/src/writers/html.rs`), which is `escape_html` plus Pandoc's
rule: append U+FE0E after a character in `needs_variation_selector`
(`↩`, `↔`) unless the next character already is U+FE0E. Both `Str` write
sites use it: the plain/source-location path and the attribution-run path.
The AST is unchanged; filters and other formats see the source text.

## Pandoc reference

`external-sources/pandoc/src/Text/Pandoc/Writers/HTML.hs`, `strToHtml` and
`needsVariationSelector` (commit `f11d0c9dc`, jgm/pandoc#5469).

## Decisions

- **Prose only, not code.** Pandoc also routes unhighlighted inline
  `Code` (and GladTeX math) through `strToHtml`, so those get the selector
  too. q2 deliberately does not: code is written exactly as the source has
  it, so copied code has no invisible characters. Attribute values (link
  titles, `data-*`) don't get it either, as in Pandoc.
- **Footnote back-link left as is.** Its AST text already carries U+FE0E,
  and the writer does not double it. Moving the selector out of the AST
  into the writer (as Pandoc does) is a possible later cleanup, not done
  here.

## Work items

- [x] `escape_html_text` + `needs_variation_selector` in the HTML writer
- [x] Unit tests in `writers::html::tests`: added after both arrows, not
  doubled, repeated/adjacent arrows, inside emphasis, not in inline code or
  code blocks, not in attributes
- [x] End-to-end check of the issue's repro with `q2 render`, including a
  footnote (back-link has exactly one selector)
- [x] `cargo xtask verify`
