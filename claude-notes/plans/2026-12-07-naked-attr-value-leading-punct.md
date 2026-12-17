---
title: "Naked attribute values with a leading punctuation character"
date: 2026-12-07
status: done  # verified 2026-12-15 against main 8a1eeafc2: merged in #1489 (scanner.c parse_language_specifier; test_attr_naked_value_leading_punct.rs, corpus inline-attributes.txt)
description: "GH #1462: accept leading minus, dot and underscore in naked attribute values, as pandoc does."
---

Strand: bd-8yg2y8ql. Issue: https://github.com/quarto-dev/q2/issues/1462

## Overview

`parse_language_specifier` in
`crates/tree-sitter-qmd/tree-sitter-markdown/src/scanner.c` required a letter
(or a digit, for naked values) as the first character, and the main scan
switch routed `-` and `_` to list-marker and thematic-break handling first.
Now, when `NAKED_VALUE_SPECIFIER` is the only specifier valid, `-`, `.` and
`_` are claimed before the switch and accepted as a first character.

## Work items

- [x] Corpus tests in `inline-attributes.txt`
- [x] pampa integration test `test_attr_naked_value_leading_punct`
- [x] Scanner change
