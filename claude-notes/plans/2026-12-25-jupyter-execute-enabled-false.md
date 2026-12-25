---
title: 'Jupyter cells run although execution is disabled (bd-n7qvxw0x)'
date: 2026-12-25
description: 'The Jupyter text engine now honours execute enabled false: it shows the cells and starts no kernel.'
status: done
braid:
  strand: bd-n7qvxw0x
---

Issue: <https://github.com/quarto-dev/q2/issues/1731>

## Overview

- **Before:** `execute_qmd_with`
  (`crates/quarto-core/src/engine/jupyter/text_execute.rs`) read only the
  `eval` option, so a document with `execute: enabled: false` started its
  kernel and ran every cell.
- **After:** nothing runs. Every cell Jupyter owns presents as an
  `eval: false` cell does (its code, no output; `echo` and `include` still
  apply), even with a cell-level `eval: true`, as the knitr hook does. No kernel
  is looked up or started, so a missing kernel is not reported.

Inline spans stay as written, because nothing runs. Knitr differs: it still
evaluates inline R expressions under `enabled: false`
(`inline_with_execution_disabled_is_recorded_like_any_span` pins that).

`--no-execute` (issue 1730) is out of scope.

## Work items

- [x] Failing tests: cells shown and no kernel looked up; no `Q-18-5` for a
      language without a kernelspec
- [x] Skip kernel selection and leases when execution is off
- [x] Document `enabled: false` in the computations guide
- [x] End-to-end render through `q2`
