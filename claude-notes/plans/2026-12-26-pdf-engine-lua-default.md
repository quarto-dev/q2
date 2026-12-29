---
title: 'quarto.doc.pdf_engine() reports the default engine (GH #1714)'
date: 2026-12-26
description: 'With no pdf-engine set, Lua filters and shortcodes see lualatex for LaTeX formats, the engine that builds the PDF.'
status: done
braid:
  strand: bd-yqluhwii
---

Issue: <https://github.com/quarto-dev/q2/issues/1714>

## Overview

`pdf_engine` in `crates/quarto-core/src/cite_method.rs` gives Lua the value of
`quarto.doc.pdf_engine()`. When the metadata had no `pdf-engine`, it returned
`pdflatex` for every format. q2 builds LaTeX PDFs with `DEFAULT_PDF_ENGINE`
(`lualatex`), and that default joins the metadata only after user filters run.

`pdf_engine` now takes the format. With no `pdf-engine`, it returns
`DEFAULT_PDF_ENGINE` for `pdf`, `latex` and `beamer`, as Quarto 1 does. Other
formats keep Quarto 1's `pdflatex` fallback. A `pdf-engine` that the document
sets still wins.

## Work items

- [x] Regression test: a user filter and a Lua shortcode under `format: pdf`
- [x] Unit test for the default of each format
- [x] Pass the format to `pdf_engine` from `lua_options_for_document`
- [x] End-to-end check with `q2 render`
