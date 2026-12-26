---
title: 'MathML: keep closing punctuation on the line of the math before it'
date: 2026-12-26
description: 'Converted inline math and the closing punctuation right after it share a no-break span, so a line cannot start with a comma or parenthesis.'
status: done
braid:
  strand: bd-hn1wizqy
---

## Overview

Issue: <https://github.com/quarto-dev/q2/issues/1777>

With `html-math-method: mathml`, `MathMlStage`
(`crates/quarto-core/src/stage/stages/math_ml.rs`) replaces inline math with a
span around `<math>`. Browsers allow a line break after that box, even before
punctuation, so a line can start with a comma, a period or a closing
parenthesis.

The stage now runs a second pass over every inline list. When converted inline
math is directly followed by a `Str` that starts with closing punctuation, both
go in one `<span style="white-space: nowrap">`. Text after the punctuation stays
outside. Display math, math followed by anything else, and TeX left for MathJax
are unchanged.

Not covered: Chrome also breaks after an opening parenthesis before math and
inside words such as `$n$-th`, and before punctuation that follows math inside
emphasis (`*at $k$*,`). That is bd-qz8ujy85.

## Work items

- [x] Failing unit tests, and an integration test in `math_mode_pipeline.rs`
- [x] Second pass in `convert_document`
- [x] Check the rendered page with `q2 render` and Chrome
