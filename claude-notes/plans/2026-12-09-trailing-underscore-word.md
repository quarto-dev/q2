---
title: "Trailing underscore on a word stays literal (GH #1541)"
date: 2026-12-09
description: "A `_` run directly after a word, before punctuation or closing markup, no longer opens emphasis."
status: done
---

Strand: bd-tdr870sq. Issue: <https://github.com/quarto-dev/q2/issues/1541>.

## Overview

Current behaviour: in `class_,`, `(class_)`, `**class_**` or
`[class_](url)`, the internal lexer ends the `pandoc_str` at `class`
(PANDOC_REGEX_STR keeps `_` only when a letter or digit follows), so
the `_` reaches `parse_thematic_break_underscore` in
`crates/tree-sitter-qmd/tree-sitter-markdown/src/scanner.c`, which
opens emphasis because no whitespace follows. The emphasis never
closes: Q-2-5, or a generic parse error inside link and span text.

New behaviour, matching Pandoc (no emphasis opens right after a
string): the external scanner, at the start of a word, reads ahead the
same way it already does for a word-final apostrophe (GH #943). When
the word ends in a `_` run that is followed by neither a letter, a
digit nor whitespace, and no underscore emphasis is open, `word_` is
emitted as one LITERAL_STR. A new serialized counter,
`Scanner.underscore_emphasis_depth`, kept like `single_quote_depth`,
leaves the run to the emphasis closer inside `_..._` or `__...__`, so
`_emph_,` and `_a class_,` still close.

## Work items

- [x] Corpus tests: `test/corpus/trailing-underscore.txt`
- [x] Scanner: `scan_word_literal_tail` (was `scan_word_then_apostrophe`),
  `underscore_emphasis_depth` counter
- [x] pampa tests: `tests/integration/test_trailing_underscore.rs`
- [x] Docs: note in `docs/guides/authoring/migrating-markdown.qmd`
