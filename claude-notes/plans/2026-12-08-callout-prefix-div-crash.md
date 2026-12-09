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
so the Lua float filters crashed. Q1 skips non-float categories there.

A bare `.callout` already renders as Q1's gray, icon-less callout through its existing path; an earlier draft of
this fix changed that and was reverted (it altered docx/epub/typst parity
output).

## Work items

- [x] `classify_div()` skips the callout prefixes (`nte`, `wrn`, `tip`, `imp`, `cau`).
- [x] Unit test and a typst render regression. No parity references change.
