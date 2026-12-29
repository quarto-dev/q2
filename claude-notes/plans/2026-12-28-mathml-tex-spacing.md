---
title: 'TeX spacing in MathML'
date: 2026-12-28
description: 'Give the MathML writer TeX atom classes, so function names, ordinary symbols, bars and signs are spaced as TeX spaces them.'
status: done
braid:
  strand: bd-n6mibah4
---

## Overview

Issue #1785 (`\bmod` without space) was one case of a wider gap. MathML Core
spaces operators from a dictionary that knows no TeX atom classes:

- U+2061 (function application) has zero space, so `O(n \log n)` read
  "O(nlogn)". Pandoc's texmath has the same problem.
- An operator the dictionary lacks gets 5mu on each side, so about 60 ordinary
  symbols (`\infty`, `\top`, `\sharp`) had stray gaps, as did typed `|`
  and `/`.
- `\mathbin`, `\mathrel` and their siblings were ignored.

Strands: bd-n6mibah4 (functions), bd-5ymx1ekd (symbol classes), bd-fdfuanzw
(the `\mod` family), bd-jqxws2j8 (arrows written as ASCII).

## Design

`src/mathclass.rs` holds the classes and the rules; `Writer::sequence` in
`src/mathml.rs` applies them once per row.

- **Class by character**, so a typed `∞` and `\infty` agree. A spec row
  carries a `class` only where the command disagrees with its character
  (`\bot`, `\triangle`, `\lvert`, `\colon`).
- **The dictionary stays in charge where it is right.** The writer adds a thin
  `mspace` only beside Op and Inner atoms, and `lspace`/`rspace` only where
  the dictionary is wrong. Ordinary symbols become `mi`, as in texmath.
- **Bin becomes Ord without two operands**, as in TeX: the sign in `x = -y` is
  `form="prefix"`.
- **MathML only.** Word and Typst space math from their own classes; those
  writers look through `NodeKind::Class`.

TeX keeps the space around Op atoms in script style and drops the space around
Rel and Inner atoms. The writer does this for the space it adds; dictionary
space in scripts (`x_{i=1}`) is unchanged.

## Not done

- `\times`, `\cdot` and others get the dictionary's 3mu rather than 4mu.
- amsmath's extra space around `\iff`, `\implies` and `\impliedby`.
- Delimiter sizes (`\bigl`) are still dropped.

## Work items

- [x] Failing tests in `tests/integration/mathml_spacing.rs`
- [x] Function spacing, symbol classes, class commands, signs, brace groups
- [x] `\mod`, `\pmod`, `\pod` with amsmath's widths
- [x] Glyphs instead of Typst shorthands and escapes in the spec
- [x] Measure every symbol, function and big operator against KaTeX in Chromium
