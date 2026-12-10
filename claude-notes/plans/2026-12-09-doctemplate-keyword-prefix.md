---
title: 'doctemplate: variables whose names start with a keyword'
date: 2026-12-09
description: 'Template variables such as iframe, forest or elsewhere lex as variables instead of failing as a keyword prefix.'
status: done
braid:
  strand: bd-mltsib52
  priority: P2
  labels: [doctemplate]
---

**Issue:** <https://github.com/quarto-dev/q2/issues/1543> · **Strand:** bd-mltsib52

## Overview

Current behaviour: the external scanner in
`crates/tree-sitter-doctemplate/grammar/src/scanner.c` (`scan()`) emits the
`for`, `if`, `else`, `elseif`, `endif` and `endfor` keyword tokens as soon as
the keyword's characters match. A variable whose name merely starts with a
keyword, such as `$iframe$`, `$forest$` or `$elsewhere$`, therefore lexes as
the keyword and the template fails to compile.

New behaviour: after matching a keyword, the scanner returns `false` when the
next character could continue a `variable_name` (`[A-Za-z0-9._-]`), so the
regular lexer reads the whole name as a variable. Keywords followed by `(`,
`$`, `}` or whitespace are unchanged. This matches Pandoc.

## Work items

- [x] Failing regression tests in
  `crates/quarto-doctemplate/tests/integration/integration_tests.rs`
- [x] Tree-sitter corpus case in
  `crates/tree-sitter-doctemplate/grammar/test/corpus/template.txt`
- [x] Whole-word check (`END_KEYWORD()`) after each keyword in `scanner.c`
- [x] Verify: crate tests, corpus tests, clippy (host and Windows), `xtask lint`
