---
title: 'render: --output-dir replaces the project output directory at discovery'
date: 2026-12-01
description: 'q2 render --output-dir was a second output root next to ProjectContext.output_dir, patched in per consumer (#1382). Apply it once, at project discovery, as Quarto 1 does, so every consumer agrees.'
status: in-progress
---

**Braid:** bd-output-dir-second-root-9qa9bb3c
**Issue:** <https://github.com/quarto-dev/q2/issues/1438> (follow-up to #1133 / #1382)
**Triage:** `claude-notes/issue-reports/1438/triage.md`

## Overview

The CLI used to put `--output-dir` into `RenderToFileOptions.output_dir`,
which holds a *page* directory, while `ProjectContext.output_dir` kept the
configured `_site`. #1382 taught the fallback resolver and the render
report to prefer the option, but every other reader of
`project.output_dir` was left behind. Those readers include the dashboard
and reveal.js `logo`, listing item images, `project.resources`, feeds,
search, the Lua `quarto.project.output_directory`, pre/post-render
scripts and the engine context. Using the option as a page directory also
flattened nested pages (`docs/a.qmd` → `out/a.html`).

New behaviour: `ProjectContext::discover_with_output_dir` takes the flag
and replaces the project output directory (and `config.output_dir`)
before the input walk and the engine registry are built. That matches
Quarto 1, which writes the flag into `project.output-dir` in
`project-context.ts`. The CLI passes the flag only there.
`RenderToFileOptions.output_dir` keeps its one meaning, a per-page
directory.

## Work items

- [x] Failing tests first (`render_once_tests`): dashboard logo (the
      issue), nested page keeps its subdirectory, full project render
      mirrors the `_site` tree (logos, listing image, `project.resources`);
      the test from #1382 (`output_dir_flag_overrides_project_output_dir`)
      is unchanged
- [x] `ProjectContext::discover_with_output_dir` (+ unit tests: override,
      exclusion of the override dir from the input walk, single file)
- [x] CLI: pass `--output-dir` to discovery (single-doc, project, and the
      post-pre-render re-discovery); stop setting the render option
- [x] Revert #1382's per-consumer special cases (fallback resolver,
      `RenderReport.output_dir`)
- [x] `output_dir_images_e2e`: expectations move to `<out>/sub/a.*`
      (Q1 parity; the old ones encoded the flattening)
- [x] Refresh the stale `render_corpus_diff` rationale
- [x] Verification: full `cargo xtask verify` green. Windows clippy cross-check not possible from macOS (ring, aws-lc-sys, tree-sitter build C)

## Not changed

- `q2 preview`'s download route still uses `RenderToFileOptions.output_dir`
  as a request directory. It renders source-mirroring formats only
  (pdf/typst/docx), whose resolver roots at the project dir.
- Copy-intent sites (`footer_logo.rs`, `listing_generate.rs`,
  `website_post_render.rs`) still build `project.output_dir.join(rel)`,
  which is now correct. Routing them through the resolver was considered
  and rejected: for typst/docx the resolver's site root is the project
  dir, so a resolver-built destination would equal the source.
