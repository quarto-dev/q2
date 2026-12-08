---
title: Callout-prefixed Div ids that are not built-in callouts
date: 2026-12-08
description: Fix the typst crash on a Div with a callout crossref id (nte-, wrn-, ...) that is not a built-in callout (GH 1484).
status: done
---

Strand: bd-4wayz0sf. Issue: https://github.com/quarto-dev/q2/issues/1484

## Overview

`classify_div()` in `crates/quarto-core/src/transforms/float_ref_target.rs`
accepted any registered prefix, so `{#nte-c .callout-mytype}` and `{#nte-p}`
became `FloatRefTarget`s. The callout categories have no `caption_location`,
so the Lua float filters crashed. Q1 skips non-float categories there. Also,
`extract_callout_type()` in `callout.rs` ignored a bare `.callout` class, which
Q1 treats as a default note callout.

## Work items

- [x] `classify_div()` skips the callout prefixes (`nte`, `wrn`, `tip`, `imp`, `cau`).
- [x] `extract_callout_type()` maps a bare `.callout` to `note`.
- [x] Unit tests in both files, plus a typst render regression.
- [x] Regenerate `parity/callouts__docx.txt`: the plain `.callout` Exercise block is now a real callout, as in Q1.
