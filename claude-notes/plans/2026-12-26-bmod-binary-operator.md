---
title: 'Space around `\bmod` in math'
date: 2026-12-26
description: 'Treat the TeX command for binary mod as a spaced binary operator instead of a function name.'
status: done
braid:
  strand: bd-2jftmyqd
---

## Overview

Issue: <https://github.com/quarto-dev/q2/issues/1785>

`crates/quarto-math/spec/overrides.json` gave `\bmod` the kind `func`, the same
as `\log`. The MathML writer therefore emitted `mod` followed by U+2061
(function application), and `k \bmod 8` read as "kmod8".

`\bmod` now has its own kind, `bin-op` (`Semantics::BinOp`). `normalize.rs`
lowers it to a row of existing nodes: space, upright text, space. TeX sets 5mu
(5/18 em) on each side, in script style too, so the space is a constant.

The lowering happens before the writers, so all three change:

| Writer | Before | After |
| --- | --- | --- |
| MathML | `<mi>mod</mi><mo>&#x2061;</mo>` | `<mtext>mod</mtext>` between two `mspace` elements |
| Typst | `mod` | `thick "mod" thick` |
| OMML | function with an empty body | upright text run between two space runs |

`\operatorname{mod}` stays a function, because the author asked for one.
`\mod`, `\pmod` and `\pod` are out of scope.

## Work items

- [x] Failing tests for MathML, Typst and the normalized tree, plus a corpus fixture
- [x] `Semantics::BinOp`, its lowering, and the override row
- [x] Regenerate `commands.json` with `cargo xtask gen-math-spec`
- [x] OMML assertion and the fixture's four snapshots
- [x] Render the issue's example with `q2`
