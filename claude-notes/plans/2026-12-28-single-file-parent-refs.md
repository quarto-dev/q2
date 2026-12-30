---
title: "Keep `../` in image and link paths when rendering a single file"
date: 2026-12-28
description: "A single file rendered next to its source keeps a leading `../` in image and link targets in HTML and docx (GH #1757)."
status: done
braid:
  strand: bd-rwqa7wye
---

Issue: <https://github.com/quarto-dev/q2/issues/1757>.

## Overview

**Before:** without a `_quarto.yml`, the project root is the document's own
folder. `resolve_static_resource_href` (`transforms/navigation_href.rs`) clamps
`..` at that root, so `../output/x.svg` became `output/x.svg`. The HTML image
and link were broken, and pandoc could not find the image for docx.

**After:** when a single file is rendered next to its source, a relative
target keeps the `..` that climbs above the document's folder. The output sees
the same parent folders as the source, so the path the author wrote is right.

**Unchanged:** projects, `.qmd` link targets, a leading `/`, the hub-client
preview (VFS-root mode), and `--output-dir`, which the issue leaves out. Typst
is GH #1809. Its render of such an image still fails, but now with Typst's own
"would escape the project root" error (`Q-21-3`) instead of the output sink's.

## Work items

- [x] Tests: `tests/integration/single_file_parent_refs.rs` and a unit test in
      `navigation_href.rs`
- [x] `ResourceResolverContext::keeping_parent_refs`, set in
      `render_to_file.rs` from `ProjectContext::is_single_file_beside_source`
- [x] `resolve_static_resource_href` keeps the `..` when the resolver does
- [x] `enqueue_resource_copies` drops an intent whose source and destination are
      the same path. `OutputSink::copy` checks the allowed roots first, so
      `../output/x.svg` would otherwise fail the render. A missing source still
      warns (`Q-5-6`).
