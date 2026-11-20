---
title: 'Research stub: q2''s differences from Quarto 1 v1.11.6'
date: 2026-11-19
description: 'A measured inventory of how q2''s vendored filter tree differs from the pinned Quarto 1 tag, as input to deciding which patches are q2-only, which could go upstream, and which are behavior-neutral.'
status: draft  # The counts are measured; the classification of each patch is the open work.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Authoritative description of the patches:** the "Ours vs. pinned" section of
`resources/pandoc-filters/README.md` (lines 114-275 as of this writing). This note is a quick
mechanical diff, not a reading of that section.

## Method

`git archive v1.11.6 src/resources/filters src/resources/pandoc/datadir
src/resources/formats/typst/pandoc/quarto` from `external-sources/quarto-cli`, then `diff -r`
against `resources/pandoc-filters/{filters,pandoc/datadir,typst-template}`. Changed-line counts
are the lines beginning with a diff marker. Measured on 2026-11-19. The Q1 filter tree at the tag
has 217 files.

## Files under filters/ that differ (15)

| File | Changed lines | q2 patch markers in file |
|---|---|---|
| `quarto-pre/book-numbering.lua` | 109 | 2 |
| `normalize/astpipeline.lua` | 58 | not counted |
| `main.lua` | 57 | 7 |
| `quarto-post/typst.lua` | 47 | not counted |
| `quarto-post/docx.lua` | 23 | 1 |
| `modules/mediabag.lua` | 21 | not counted |
| `customnodes/floatreftarget.lua` | 16 | 4 |
| `modules/callouts.lua` | 10 | 2 |
| `quarto-post/typst-brand-yaml.lua` | 8 | 1 |
| `quarto-init/resourcerefs.lua` | 6 | not counted |
| `layout/ipynb.lua` | 5 | not counted |
| `crossref/crossref.lua` | 4 | 1 |
| `crossref/format.lua` | 4 | 1 |
| `modules/import_all.lua` | 3 | 1 |
| `quarto-finalize/mediabag.lua` | 2 | not counted |

Total about 375 changed lines. The marker counts come from a grep for `QUARTO2-PATCH` and
`QUARTO-PATCH`; files marked "not counted" either carry no marker or were not matched by that
grep, which is not the same as having no patch.

## Files that exist only in q2

- `filters/quarto2-shim.lua` (755 lines): the wire-format shim that decodes q2's custom nodes into
  Q1 nodes. This is q2's entry into the Q1 chain and is spliced after init and before normalize.
- `filters/quarto2-shim-probe.lua`.
- `filters/modules/crossref_numbering.lua` (32 lines).
- `typst-template/editorial-marks.typ`, and a changed `typst-template/definitions.typ`.

`pandoc/datadir/` matches Q1 byte for byte. The README says the `typst-template/` is "vendored
unmodified" except for the editorial marks (GH #1102).

## Why this matters

- Plan 01 puts these changes on top of the Q1 base as separate commits; each should be judged.
- Plan 07 needs to know which could go upstream.
- The `include_dir!` embedding and the shim's role mean some of these files must exist in the
  consumer, not only in the shared repo.

## Questions

- For each patch: q2-only (depends on q2's wire format or Rust), upstreamable bug fix,
  upstreamable but behavior-changing, or behavior-neutral? A table with one row per patch and the
  reason would drive plan 01.
- Which patches exist because of q2's front-end overlap and would disappear after pruning (plan
  06), versus patches that are intrinsic?
- Does q2 modify any file that Q1 has since changed upstream (post v1.11.6)? A three-way diff
  against current quarto-cli `main` was not done.

## Review findings (2026-11-20)

A reviewer diffed `resources/pandoc-filters/` against `git archive v1.11.6` of the three Q1 paths
with `diff -rq` and a changed-line count. Evidence: verified.

- **15 differing files under `filters/`: holds.** Q1\'s filter tree has 217 files; the vendored copy
  has 220.
- **Three q2-only files under `filters/` hold:** `quarto2-shim.lua` (755 lines),
  `quarto2-shim-probe.lua` (23), `modules/crossref_numbering.lua` (32). The fourth q2-only file is
  `typst-template/editorial-marks.typ`.
- **375 changed lines holds in total.** One per-file figure is off: `floatreftarget.lua` is 18, not
  16. Marker counts match (QUARTO-PATCH or QUARTO2-PATCH: book-numbering 2, main 7, docx 1,
  floatreftarget 4, callouts 2, typst-brand-yaml 1, crossref 1, format 1, import_all 1).
- **Some real patches carry no marker** and the inventory should list them:
  `normalize/astpipeline.lua` (replaces the `juice` call with q2\'s `inline-css` step),
  `quarto-post/typst.lua` (per-instance citeproc replacements, `:32-40,72-89,192-210`),
  `modules/mediabag.lua` and `quarto-finalize/mediabag.lua` (typst-root rebase),
  `quarto-init/resourcerefs.lua` (short-circuits for `single-file-book`), and a comment-only change
  in `layout/ipynb.lua`.
- `pandoc/datadir/` matches Q1 byte for byte.
- **`typst-template/definitions.typ` is also patched** (3 lines, a `QUARTO2-PATCH (GH #1102)` call
  to `editorial-marks.typ()`). The README says "unmodified except the editorial marks", which is
  accurate; it should name `definitions.typ` as the patched file.
- **Some patches are upstream backports, not q2-specific:** `QUARTO-PATCH(upstream PR
  quarto-dev/quarto-cli#14913)` in `main.lua`, `crossref.lua`, `crossref/format.lua`,
  `callouts.lua`, `import_all.lua` and `floatreftarget.lua`; and `#15077` in `main.lua` and
  `docx.lua` (the `post-render-docx-fixups` entry).
- **The three-way-diff question is partly answered.** From v1.11.6 to v1.11.9, 12 filter files
  changed upstream and four overlap q2\'s patched set (`main.lua`, `import_all.lua`,
  `astpipeline.lua`, `docx.lua`); to v1.12.3, 19 changed and five overlap (those four plus
  `floatreftarget.lua`). The hunks were not diffed.
- **The TeX branch changes none of this.** `feature/tex-output` touched no file under `filters/`,
  `pandoc/` or `typst-template/` (verified with `git diff --stat main...HEAD`).
- **The shim\'s packaging cost belongs here.** `quarto2-shim.lua` has 27 top-level locals and pushes
  q2\'s main chunk over the 200-local limit by one (plan 03 findings), which weighs on the "does the
  repo carry q2-only files" question.

## Correction (2026-11-20)

The bullet above that calls the `#14913` patches upstream backports is wrong: PR
quarto-dev/quarto-cli#14913 is **closed, not merged**, closed by its author on 2026-10-07 because
q2 needs a more comprehensive approach. Only `#15077` is a true backport (merged 2026-10-19,
present in v1.11.7 and later). The full catalog, with the kind of seam each patch needs, is plan
[08](08-patches-to-extension-points.md).
