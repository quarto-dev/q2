---
title: "Math scripts bind to the last symbol before them"
date: 2026-12-26
description: "quarto-math used the whole preceding run as the base of a subscript, superscript or prime."
status: done
---

Strand: bd-t4ciu0fk. Issue: <https://github.com/quarto-dev/q2/issues/1745>.
Related: bd-0mzhnxft, the same cause for primes.

## Overview

mitex puts a run of plain text such as `x = c` in one `ItemText`, and a script
that follows takes that whole item as its base. `attach` in
`crates/quarto-math/src/normalize.rs` kept it, so `x = c_1` became (x = c)₁.

`attach` now uses only the last symbol of mitex's base and puts the earlier ones
in the enclosing row, ahead of the `Scripts` node. A number counts as one symbol
(`10^3`), a combining mark stays with its letter, and a braced group stays whole
(`{a+b}^2`). The change is in the shared AST, so MathML, OMML and Typst all get
it.

One side effect: a space before a script no longer hides the base, so
`E^\circ _{cell}` folds into one node with both scripts.

## Work items

- [x] Structural tests in `tests/integration/normalize.rs`; watch them fail
- [x] Fixtures `scripts/base-*.tex`
- [x] Split the base in `attach`
- [x] Review the changed MathML, OMML, Typst and AST snapshots
- [x] Render the issue's document with `q2 render` (HTML and revealjs)
