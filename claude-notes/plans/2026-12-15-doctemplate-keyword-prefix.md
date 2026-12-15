---
title: 'Doctemplate: variable names that start with a keyword'
date: 2026-12-15
description: 'Fixes GitHub issue 1543: template variables such as iframe, forest and elsewhere parse as variables, not as the if, for and else keywords.'
status: done
braid:
  strand: bd-5heli6xn
---

Strand: `bd-5heli6xn`. Issue: <https://github.com/quarto-dev/q2/issues/1543>.

## Overview

**Current behaviour.** The external scanner of the doctemplate grammar
(`crates/tree-sitter-doctemplate/grammar/src/scanner.c`, `scan()`) emits the
`for`, `if`, `else`, `elseif`, `endif` and `endfor` keyword tokens as soon as
it has matched the keyword's letters. It never looks at the character that
follows, so `$iframe$` lexes as the `if` keyword followed by `rame`, and the
template fails to compile. Names that diverge from a keyword before its end
(`$endpoint$`) already work, because the scanner then returns `false` and the
internal lexer reads a variable name.

**New behaviour.** A keyword is emitted only when the next character cannot
continue a variable name (`[A-Za-z0-9._-]`), matching Pandoc. Otherwise the
scanner returns `false`, and `$iframe$`, `$forest$`, `$elsewhere$`,
`$elseiffy$`, `$endifx$` and `$endforx$` parse as variables.

## Work items

- [x] Failing tests in `crates/quarto-doctemplate/src/parser.rs`
- [x] Word-boundary check in `scanner.c`
- [x] Tree-sitter corpus case in `grammar/test/corpus/template.txt`
- [x] Verify: nextest, clippy (host; Windows cross-check cannot build tree-sitter C from macOS), xtask lint, notes render
