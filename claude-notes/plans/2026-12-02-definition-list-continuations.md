---
title: "qmd-syntax-helper: keep tab and lazy continuation lines in definitions"
date: 2026-12-02
status: done  # verified 2026-12-15 against main 8a1eeafc2: merged in #1457 (qmd-syntax-helper definition_lists_test.rs)
description: "find_definition_lists stops a definition at its first line when continuation lines are tab-indented or lazy, so the conversion cuts definitions in half."
---

Strand: bd-h7jcw5nk. Issue: <https://github.com/quarto-dev/q2/issues/1429>.

## Overview

`DefinitionListConverter::find_definition_lists`
(`crates/qmd-syntax-helper/src/conversions/definition_lists.rs`) only
counts a line as a continuation of a definition if it starts with four
spaces. Pandoc also accepts tab indentation and lazy lines (for example
two-space lines under a `: ` marker), so those lines were left outside the
extracted range. The converted `:::` block then closed before them, the
file stopped parsing, and a quote that spanned the cut stayed unclosed.

New behaviour: a line also continues the definition when it starts with a
tab, or when it is a non-blank line right after a non-blank line of the
definition (a lazy line). Div fences (`::`) and new `:` markers are never
lazy lines, so a closing `:::` after a definition stays outside the list.

## Work items

- [x] Integration tests in `tests/integration/definition_lists_test.rs`
  covering both examples from the issue, the quote case, and the fence and
  blank-line boundaries
- [x] Accept tab-indented and lazy continuation lines in the scan
- [x] `cargo nextest run -p qmd-syntax-helper`, clippy, `xtask lint`,
  note render
