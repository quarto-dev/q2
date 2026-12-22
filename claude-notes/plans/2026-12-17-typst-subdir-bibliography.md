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

### The hub compile root

The browser compile (`DownloadController` in `hub-client`) passed `root: '/'`
to the typst host, but the hub mounts the project at the request's
`project_root` (for example `/project`). The recorded `.typ` now says
`/refs.bib`, which resolved to `/refs.bib` in the virtual filesystem, outside
the project, and typst refused it. That broke the `citations` cases in the
`typst-host` parity and session tests. The controller now passes
`request.project_root` as the compile root, as native passes
`--root <project dir>`. The `typst-host` fixtures mount each recording at
`/doc` and compile (and run native typst) with that as the root. Nothing the
compile reads sits outside the project: the `.typ` inlines the template, so
the share tree at `/__q2_share__/pandoc-share` is used by pandoc only.

### #1589's copy step is redundant

#1589 copied `bibliography:` and `csl:` beside the `.typ` in
`.quarto/preview-out/<uuid>/`, because the `.typ` spelled the paths relative
to itself. With root-relative paths, and the preview compiling with the
project directory as its root, typst reads the original files. The copy step
in `resource_collector.rs` is removed. #1589's request-directory tests stay,
without the assertion that the copies exist: they check that the render
compiles to a PDF.

## Work items

- [x] Unit tests for the rewrite (scalar, array, unmarked, outside the project, `citeproc: true`)
- [x] Integration test: subdirectory document renders to PDF, `.typ` has `/sub/refs.bib`
- [x] Fix in `prepare_ast`
- [x] quarto-core tests, clippy, `cargo xtask lint`, end-to-end render of the issue's reproduction
- [x] Hub: compile with `request.project_root` as the typst root; a real-wasm test (`pdfChain.wasm.test.ts`) renders a subdirectory document with a front-matter bibliography, and fails with the old `root: '/'`
- [x] `typst-host` fixtures and parity test use the `/doc` mount as the compile root
- [x] Remove #1589's copy step and its copy assertion; the preview tests still compile to a PDF
- [x] Real `q2 preview` requests (`POST /api/preview/pdf`) for a subdirectory document with a front-matter bibliography, and for a `bibliography:`/`csl:` pair from `_quarto.yml`, return a PDF with the citations
