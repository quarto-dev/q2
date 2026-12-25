---
title: "Move the copy button left of code annotation markers in HTML (#1724)"
date: 2026-12-25
description: "The offset rule for annotated code never matched, so the copy button covered the first annotation marker."
status: done
braid:
  strand: bd-gsdfkuej
---

Issue: <https://github.com/quarto-dev/q2/issues/1724>

## Overview

`_bootstrap-rules.scss` offsets the copy button of an annotated block with
`.code-annotated .code-copy-button`. The `code-annotated` class is on the `pre`
(`crates/pampa/src/writers/html.rs`), and `wrap_with_copy_scaffold`
(`crates/quarto-core/src/transforms/code_block_render.rs`) makes the button a
sibling of the source code div, so the rule never matched. The button covered the
first marker and took its pointer events.

The rule now starts from the shared parent, as in quarto-cli#15136:
`.code-copy-outer-scaffold:has(pre.code-annotated) > .code-copy-button`.

Revealjs annotation styling is out of scope (bd-h176qcgp).

## Work items

- [x] Assert the rule in `test_compile_default_css` (`crates/quarto-sass/src/compile.rs`); saw it fail
- [x] Change the selector and the comment that mentions it
- [x] Record the port in `resources/vendored.toml`
- [x] Render the issue's example with `q2` and check the markup and the CSS
