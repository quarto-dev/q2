---
title: "quarto.project.directory in post-render filters on the Pandoc leg"
date: 2026-12-23
description: Pass the project and output directories to the vendored Lua filters, so a post-render filter sees them in EPUB as it does in HTML.
status: done
---

Strand: bd-gcri21hk · Issue: https://github.com/quarto-dev/q2/issues/1696

## Overview

On formats that Pandoc writes (EPUB, docx, Typst, ...), post-render user
filters run inside Pandoc with the vendored `init.lua`, not in pampa. That
file reads `quarto.project.directory` from the `QUARTO_PROJECT_DIR`
environment variable and `quarto.project.output_directory` from the
`project-output-dir` filter param. q2 set neither, so both were `nil`.

In a project render, q2 now sets both, from the same `ProjectContext` fields
that `host_project` (`crates/quarto-core/src/lmd/dialect.rs`) gives pampa's
filters:

- `PandocWriteStage::prepare` puts `QUARTO_PROJECT_DIR` in the request env, and
  `execute_in` gives it native separators on Windows, like the other paths.
- `insert_project_keys` (`crates/quarto-core/src/pandoc_filters/params.rs`)
  adds `project-output-dir`. `init.lua` joins it onto the project directory, so
  without it `output_directory` would go from `nil` to the project root, which
  is wrong. An absolute value replaces the project directory in that join.

Out of scope: `quarto.project` in single-file Pandoc-leg renders, and
`offset` and `profile` on this leg (bd-bymkyp0f).

## Work items

- [x] End-to-end test: an EPUB book with a probe at `pre-ast` and `post-render`
- [x] Request-env test and filter-param test
- [x] Set the env variable and the param
- [x] Verify
