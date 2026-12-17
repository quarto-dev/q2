---
title: "Add quarto.utils.dump to the Lua API"
date: 2026-12-08
status: done
description: "Filters that call quarto.utils.dump no longer stop the page (GH 1503)."
---

Strand: bd-zljiiabl. Issue: https://github.com/quarto-dev/q2/issues/1503

## Overview

Quarto 1 has `quarto.utils.dump(value)`, which prints a Lua value for
debugging. q2 left the field `nil`, so any filter that calls it (for example
quartodoc's `interlinks` filter, on a cross reference with zero or several
matches) failed with `attempt to call a nil value (field 'dump')`.

`register_quarto_utils` in `crates/pampa/src/lua/quarto_api.rs` now registers
`dump`. It formats its arguments with `stringify_log_args` and writes them to
stderr, the same way `quarto.log.output` does. The issue says the exact output
format matters less than the call not raising an error.

## Work items

- [x] Unit tests in `quarto_api.rs`: `dump` is a function and accepts tables,
  strings, nil, and Pandoc userdata
- [x] Register `quarto.utils.dump` in `register_quarto_utils`
