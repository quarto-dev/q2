---
title: 'Research: q2''s differences from Quarto 1 v1.11.6'
date: 2026-11-19
date-modified: 2026-11-20
description: 'A measured inventory of how q2''s vendored filter tree differs from the pinned Quarto 1 tag. The classification and the design for each patch are in plan 08.'
status: draft  # Counts verified 2026-11-20; classification and designs are in plan 08.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**What to do with each patch:** [plan 08](08-patches-to-extension-points.md), which holds the catalog,
the Q1-safe check and the dispositions. This note is the mechanical diff behind it.
**Authoritative prose description of the patches:** the "Ours vs. pinned" section of
`resources/pandoc-filters/README.md`.

## Method

`git archive v1.11.6 src/resources/filters src/resources/pandoc/datadir
src/resources/formats/typst/pandoc/quarto` from `external-sources/quarto-cli`, then `diff -rq` and a
changed-line count against `resources/pandoc-filters/{filters,pandoc/datadir,typst-template}`.
Measured 2026-11-19 and re-measured 2026-11-20 (the 15-file and 3-file figures hold; the Q1 filter
tree has 217 files and the vendored copy 220). The local `external-sources/quarto-cli` is at
`v1.11.5-1` (ahead 34, behind 264 of its origin), so the tag was read with `git archive`.

## Files under filters/ that differ (15)

| File | Changed lines | q2 patch markers |
|---|---|---|
| `quarto-pre/book-numbering.lua` | 109 | 2 |
| `normalize/astpipeline.lua` | 58 | none (replaces the `juice` call with `inline-css`) |
| `main.lua` | 56 | 7 |
| `quarto-post/typst.lua` | 47 | none (per-instance citeproc replacements, lines 32-40, 72-89, 192-210) |
| `quarto-post/docx.lua` | 23 | 1 |
| `modules/mediabag.lua` | 21 | none (typst-root rebase) |
| `customnodes/floatreftarget.lua` | 18 | 4 |
| `modules/callouts.lua` | 10 | 2 |
| `quarto-post/typst-brand-yaml.lua` | 8 | 1 |
| `quarto-init/resourcerefs.lua` | 6 | none (short-circuits for `single-file-book`) |
| `layout/ipynb.lua` | 5 | none (comment only) |
| `crossref/crossref.lua` | 4 | 1 |
| `crossref/format.lua` | 4 | 1 |
| `modules/import_all.lua` | 3 | 1 |
| `quarto-finalize/mediabag.lua` | 2 | none |

About 375 changed lines in total. Marker counts (`QUARTO-PATCH` or `QUARTO2-PATCH`) are from a grep;
a file without a marker can still carry a real patch, and five here do.

## Files that exist only in q2

- `filters/quarto2-shim.lua` (755 lines): the wire-format shim that decodes q2\'s custom nodes into
  Q1 nodes; q2\'s entry into the Q1 chain, spliced after init and before normalize.
- `filters/quarto2-shim-probe.lua` (23 lines).
- `filters/modules/crossref_numbering.lua` (32 lines).
- `typst-template/editorial-marks.typ`, plus a patched `typst-template/definitions.typ` (3 lines, a
  `QUARTO2-PATCH (GH #1102)` call to `editorial-marks.typ()`).

`pandoc/datadir/` matches Q1 byte for byte. The README says `typst-template/` is "vendored unmodified"
except for the editorial marks; it should name `definitions.typ` as the patched file.

## Which patches are upstream backports

Only one. **PR quarto-dev/quarto-cli#14913 (`crossref.numbering: external`) is closed, not merged**
(closed 2026-10-07 by its author, who wrote that the work needs a more comprehensive approach); the
eight patches that carry its label are q2-carried. **PR #15077 (docx `fig-alt`) is merged**
(commit `c1800b927`, 2026-10-19) and is in v1.11.7 and later. See plan 08.

## Upstream drift

Between v1.11.6 and v1.11.9, 12 filter files changed upstream and four overlap q2\'s patched set
(`main.lua`, `import_all.lua`, `astpipeline.lua`, `docx.lua`). Against v1.12.3, 19 changed and five
overlap (those four plus `floatreftarget.lua`). The hunks were diffed on 2026-11-20 and are described
in [plan 00](00-absorb-q1-head.md), which refreshes q2\'s tree to Q1\'s head (the base the epic chose);
the docx backport is byte-identical upstream, so patch row 13 is gone at head.

## What the TeX branch changed

`feature/tex-output` touched no file under `filters/`, `pandoc/` or `typst-template/`, so every
figure above holds on the planning baseline.

## Packaging cost

`quarto2-shim.lua` has 27 top-level `local` declarations and pushes q2\'s patched `main.lua` over the
200-local limit by one when inlined with Q1\'s `buildFilter`; Q1 v1.11.6 inlines at 175. So the shim
cannot sit in the `-- [import]` list of a tree that Q1 packages (plan 03).

## Questions

- For each patch: which seam, and is it Q1-safe as written? Answered in plan 08.
- Which patches exist only because of q2\'s front-end overlap and would disappear after pruning
  (plan 06), versus patches that are intrinsic?
- (Answered in plan 00: the three-way diff against v1.11.9 and v1.12.3 was run for the overlapping files,
  with the `merge-file` results reported by an agent and not re-run.)
