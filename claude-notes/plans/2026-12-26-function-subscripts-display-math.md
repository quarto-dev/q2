---
title: 'Side scripts for ordinary functions in display math'
date: 2026-12-26
description: 'In display math, keep the scripts of functions such as log and sin beside the name instead of stacking them, in both MathML and OMML.'
status: done
braid:
  strand: bd-c4nevsns
---

## Overview

Issue: <https://github.com/quarto-dev/q2/issues/1747>

`$$\log_2 n$$` was written as `munder`, so the 2 sat under "log". Function
rows in `crates/quarto-math/spec/overrides.json` with no `limits` defaulted to
`auto`, which means "under and over in display math". That is right for `\sum`
but wrong for most functions, which TeX defines with `\nolimits`.

Now a function row defaults to `sub-sup` (`func_limits` in
`src/spec/semantics.rs`), and `\operatorname{...}` gets the same placement in
`src/normalize.rs`. `\Pr`, `\det` and `\gcd` take limits in display math in
TeX, so their rows say `auto` explicitly. The rows that were `und-ovr` (`\lim`,
`\max`, ...) don't change. The fix is in the spec, so the MathML and OMML
writers both pick it up without changes.

## Work items

- [x] Failing tests in `tests/integration/mathml.rs`
- [x] Matching tests in `tests/integration/omml.rs`
- [x] Default for function rows, `\operatorname`, and the three `auto` rows
- [x] Regenerate `commands.json` with `cargo xtask gen-math-spec`
- [x] Update the AST snapshots
- [x] Render the issue's example with `q2`
