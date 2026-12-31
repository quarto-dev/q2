---
title: 'Diagnose a positional shortcode argument after a named one'
date: 2026-12-30
description: 'Adds Q-2-69, which says that positional shortcode arguments must come before named ones, in place of a generic parse error or a wrong line-break error.'
status: done
braid:
  strand: bd-kjss5rfc
  priority: P3
  labels: [pampa]
---

Issue: <https://github.com/quarto-dev/q2/issues/1837>

## Overview

The grammar takes a shortcode's positional arguments first and its named ones
after them (`shortcode` in `grammar.js`). A maintainer decided on the issue to
keep that order and only improve the diagnostic.

**Before.** `{{{< echo k=val pos >}}}`{shortcodes="false"} was a "Parse error: unexpected character
or token here". With `"p"` or `3` as the misplaced argument, the error was
Q-2-27, "Line Break Before Shortcode Close", although there is no line break.

**After.** Both are Q-2-69, "Positional Shortcode Argument After Named
Argument", pointed at the argument, with a hint that shows the right order.

## Details

- The error comes from the table built from
  `crates/pampa/resources/error-corpus/`. After a named argument the parser is
  in one state on the same line, another on the next line, and a third in an
  escaped shortcode. Each has one entry per kind of lookahead token.
- Q-2-27 and Q-2-28 share a table key with a quoted or numeric argument. The
  Q-2-69 entries there have a `guard` that requires an argument to start at the
  error, so real line breaks keep their code.
- `desynchronizes` is set, as for Q-2-52. Otherwise recovery
  from a misplaced path inside a div also reports valid closing fences.
- Not covered: an escaped shortcode that wraps right before the misplaced
  argument. It fails on the named argument's value, in a state that Q-2-28
  claims, and a guard can't look past the end of that line. It still reports
  Q-2-28.

## Work items

- [x] Tests in `crates/pampa/tests/integration/test_shortcode_argument_order.rs`
- [x] Corpus entry `Q-2-69.json` and the regenerated table
- [x] Catalog entry, docs page and sidebar line
