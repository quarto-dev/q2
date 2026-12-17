---
title: 'Typst: root-relative bibliography paths for subdirectory documents'
date: 2026-12-17
description: 'GH #1627: write the bibliography and csl paths into the .typ root-relative, so typst compile finds them from a document in a subdirectory.'
status: done
---

Strand: bd-zj5ibtph. Issue: [quarto-dev/q2#1627](https://github.com/quarto-dev/q2/issues/1627).

## Overview

`format_paths` marks `bibliography`/`csl` files as project-relative paths
(`sub/refs.bib`), and the typst template writes that string into
`#bibliography(...)`. Typst resolves a relative path against the `.typ`'s
directory, so a document in `sub/` looked for `sub/sub/refs.bib` and the
compile failed.

`prepare_ast` in `crates/quarto-core/src/pandoc_target/typst.rs` now
rewrites each marked project-relative entry to `/sub/refs.bib`, which
`typst compile --root <project>` resolves against the project directory.
This is the convention of `typst_root_relative` (images) and of the book's
`rebase_typst_bibliography_paths`. Under `citeproc: true` the paths are
left alone, because Pandoc's citeproc reads them from Pandoc's working
directory (the same exception `bibliography-formats.lua` makes). That case
still fails for a subdirectory document with margin citations; it is
filed as bd-jg8doekw.

## Work items

- [x] Unit tests for the rewrite (scalar, array, unmarked, outside the project, `citeproc: true`)
- [x] Integration test: subdirectory document renders to PDF, `.typ` has `/sub/refs.bib`
- [x] Fix in `prepare_ast`
- [x] quarto-core tests, clippy, `cargo xtask lint`, end-to-end render of the issue's reproduction
