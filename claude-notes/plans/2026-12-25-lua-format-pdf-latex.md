---
title: 'Lua FORMAT is latex for PDF output (GH #1721)'
date: 2026-12-25
description: 'Lua filters and shortcodes see the Pandoc writer name, latex, under format pdf, as in Quarto 1.'
status: done
braid:
  strand: bd-h03qpvxb
---

Issue: <https://github.com/quarto-dev/q2/issues/1721>

## Overview

Pandoc sets the Lua global `FORMAT` to the name of the writer, so Quarto 1 gives
`latex` for `format: pdf`. q2 gave `pdf`, and a filter that tests
`FORMAT == 'latex'` skipped its LaTeX branch without a message.

Two helpers in `crates/quarto-core/src/format.rs` choose the value, and both now
map `pdf` and extension formats such as `acm-pdf` to `latex`:

- `Format::lua_format` (user filters and lmd cells). `pdf-engine: context` still
  gives `context`.
- `lua_format_for` (Lua shortcodes and `when-format`), which has only the format
  string.

`Format::base_format` stays `pdf`. `quarto.doc.is_format` and `when-format` treat
`latex` and `pdf` alike, so their answers don't change.

## Work items

- [x] Unit tests for both helpers, and their agreement on `pdf` and `acm-pdf`
- [x] Regression test: a user filter and a Lua shortcode under `format: pdf`
- [x] Map `pdf` to `latex` in both helpers
- [x] End-to-end check with `q2 render`
