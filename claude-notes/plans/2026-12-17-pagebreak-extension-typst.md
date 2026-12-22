---
title: 'Typst pagebreak shortcode in extension formats'
date: 2026-12-17
description: 'The built-in pagebreak shortcode emits a Typst page break for extension Typst formats such as foo-typst.'
status: done
---

Strand: bd-ujm9ftiz. Issue: [GH #1628](https://github.com/quarto-dev/q2/issues/1628).

## Overview

In a format contributed by an extension (`format: foo-typst`), the `pagebreak` shortcode
wrote a paragraph holding a form feed into the `.typ`, so no page break happened.
The built-in handler (`resources/extensions/quarto/pagebreak/pagebreak.lua`) tested
`FORMAT == 'typst'`, but `lua_format_for` (`crates/quarto-core/src/format.rs`)
passes extension format names through unchanged, so `FORMAT` is `foo-typst` and the
handler fell through to its form-feed fallback. HTML and LaTeX extension formats
worked because those branches use `FORMAT:match(...)`.

The Typst branch now asks `quarto.doc.is_format('typst')`, which also matches the
host's base format (`typst` for `foo-typst`), so the handler emits `#pagebreak()`.

## Work items

- [x] Smoke-all fixture `crates/quarto/tests/smoke-all/typst/extension-format-pagebreak/`
      (a `foo` extension contributing a Typst format, `keep-typ`, requires `#pagebreak()`
      and forbids a form feed); fails before the fix
- [x] Switch the Typst branch of `pagebreak.lua` to `quarto.doc.is_format('typst')`
- [x] Verify end to end with `q2 render` on the issue's reproduction
- [x] File a strand for the same exact-name checks on `docx` and `pptx`
