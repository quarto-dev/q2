---
title: 'Research: q2''s differences from Quarto 1 v1.11.6'
date: 2026-11-19
date-modified: 2026-11-20
description: 'A measured inventory of how q2''s vendored filter and template trees differ from the pinned Quarto 1 tag, with a Quarto 1 head column. The classification, the Q1-safety analysis and the design for each patch are in plan 08a.'
status: draft  # Counts re-measured against q2 main; classification, Q1-safety analysis and designs are in plan 08a.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**What to do with each patch:** [plan 08a](08a-upstream-fixes.md), which holds the catalog,
the Q1-safety analysis and the dispositions. This note is the mechanical diff behind it.

**Scope rule (decision 164).** Everything that has landed on q2 main before the epic lands goes into the
shared repo, and Quarto 1 picks it up through the repo. None of it is assumed Q1-safe: each q2-originated
change gets its own catalog row and its own analysis, and a worker who finds that Q1 output changes stops
and asks the user (decisions 130 and 142).
**Authoritative prose description of the patches:** the "Ours vs. pinned" section of
`resources/pandoc-filters/README.md`.

## Method

`git archive v1.11.6 src/resources/filters src/resources/pandoc/datadir
src/resources/formats/typst/pandoc/quarto src/resources/formats/pdf/pandoc
src/resources/formats/beamer/pandoc` from `external-sources/quarto-cli`, then `diff -rq` and a
changed-line count (`diff` lines starting with `<` or `>`) against
`resources/pandoc-filters/{filters,pandoc/datadir,typst-template,latex-template,beamer-template}`.
The Q1 filter tree has 217 files and the vendored copy 220. The local `external-sources/quarto-cli` is
not at the tag, so the tag was read with `git archive`. The "Q1 head" column compares against Quarto 1's
head commit (the base plan 00 refreshes to), read the same way.

## Files under filters/ that differ (18)

| File | Changed lines | q2 patch markers | In Q1 head? |
|---|---|---|---|
| `quarto-pre/book-numbering.lua` | 109 | 2 | not in Q1 head |
| `normalize/astpipeline.lua` | 58 | none (replaces the `juice` call with `inline-css`) | not in Q1 head |
| `main.lua` | 57 | 7 | not in Q1 head |
| `quarto-post/typst.lua` | 47 | none (per-instance citeproc replacements) | not in Q1 head |
| `customnodes/floatreftarget.lua` | 26 | 4, plus an unmarked margintable hunk | not in Q1 head |
| `quarto-post/docx.lua` | 23 | 1 | already in Q1 head (row 13) |
| `crossref/format.lua` | 22 | 2 | not in Q1 head |
| `modules/mediabag.lua` | 21 | none (typst-root rebase) | not in Q1 head |
| `quarto-post/latex.lua` | 18 | 2 | not in Q1 head |
| `quarto-post/typst-css-property-processing.lua` | 13 | none (a "q2 (bd-znmicp5y)" comment) | not in Q1 head |
| `modules/callouts.lua` | 10 | 2 | not in Q1 head |
| `layout/pandoc3_figure.lua` | 10 | 1 | not in Q1 head |
| `quarto-post/typst-brand-yaml.lua` | 8 | 1 | not in Q1 head |
| `quarto-init/resourcerefs.lua` | 6 | none (short-circuits for `single-file-book`) | not in Q1 head |
| `layout/ipynb.lua` | 5 | none (comment only) | not in Q1 head |
| `crossref/crossref.lua` | 4 | 1 | not in Q1 head |
| `modules/import_all.lua` | 3 | 1 | not in Q1 head |
| `quarto-finalize/mediabag.lua` | 2 | none | not in Q1 head |

About 442 changed lines in total. Marker counts (`QUARTO-PATCH` or `QUARTO2-PATCH`) are from a grep;
a file without a marker can still carry a real patch, and six here do.

## Template trees that differ

The earlier scope stopped at `filters/`, `pandoc/datadir` and `typst-template/`. The TeX work added
q2-only changes to the two TeX template trees, so they join the scope:

| File | Change | In Q1 head? |
|---|---|---|
| `latex-template/template.tex` | KOMA-Script `\komascript_documentmetadata_test:` guard under `$if(pdfstandard)$` (backport of quarto-cli#15154) | already in Q1 head, byte-identical |
| `latex-template/hypersetup.latex` | `pdfauthor` joins the `author-meta` list with `; ` | not in Q1 head |
| `beamer-template/hypersetup.latex` | the same `pdfauthor` join | not in Q1 head |
| `latex-template.sha256`, `beamer-template.sha256` | manifest hashes follow the patched files | follow the two rows above |

## New catalog rows (decision 164)

Plan 08a's catalog numbers these rows 15 to 21 and carries them. The Q1-head column is the only
Quarto 1 evidence here; none of the rows is labeled Q1-safe, and the Q1-safety analysis is plan 08a's.

| Row | File | Change | In Q1 head? | Q1-safety |
|---|---|---|---|---|
| 15 | `crossref/format.lua` | `order.chapter`: Rust sends the chapter component of the number, and `formatNumberOption` uses it instead of the `section` logic | not in Q1 head | Q1-safe when `order.chapter` is unset (the test in plan 08a row 15 proves it); not allow-listed |
| 16 | `customnodes/floatreftarget.lua` | wraps the longtable fix-up of a margin table float in `margintable` | not in Q1 head | ruled: guarded fix, plain case allow-listed, `tbl-colwidths` case identical (decision 130; quarto-cli#15561) |
| 17 | `layout/pandoc3_figure.lua` | keeps an implicit figure's `fig-alt` as the `alt` attribute | not in Q1 head | dropped (decision 168): q2's encoder moves a figure image's alt into `fig-alt` for the TeX family (quarto-dev/q2#1680), and the filter is Q1's original |
| 18 | `quarto-post/latex.lua` | numbered callout titles honor `crossref-<type>-title`; the simple box falls back to the localized `callout-<type>-title`, which changes Quarto 1 output for a non-English `lang` | not in Q1 head | ruled: lands unguarded as a declared Q1 bug fix, allow-listed (decision 130; quarto-cli#15557) |
| 19 | `quarto-post/typst-css-property-processing.lua` | annotates each body's head rows and the foot rows | not in Q1 head | ruled: lands unguarded as a declared Q1 change, allow-listed (decision 130; quarto-cli#15560) |
| 20 | `latex-template/hypersetup.latex`, `beamer-template/hypersetup.latex` and the two `.sha256` manifests | `pdfauthor` list join | not in Q1 head | Q1-safe (byte-identical Q1 renders, plan 08a row 20); not allow-listed |
| 21 | `latex-template/template.tex` | KOMA guard | already in Q1 head, byte-identical | drops at the refresh, as row 13 does |

## Files that exist only in q2

- `filters/quarto2-shim.lua` (828 lines): the wire-format shim that decodes q2\'s custom nodes into
  Q1 nodes; q2\'s entry into the Q1 chain, spliced after init and before normalize. Its growth (the
  chapter component, LaTeX reference branches, `sec` reference numbers, equation `alt`) and its q2-only
  routing are q2-owned, not catalog rows.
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

## What the TeX work changed

The TeX output epic, now on q2 main, added rows 16, 18, 20 and 21 and the unmarked parts of rows 15, 17
and 19 to the trees above. It touched no file under `pandoc/datadir`, which still matches Quarto 1 byte
for byte.

## Packaging cost

`quarto2-shim.lua` has 27 top-level `local` declarations and pushes q2\'s patched `main.lua` over the
200-local limit by one when inlined with Q1\'s `buildFilter`; Q1 v1.11.6 inlines at 175. So the shim
cannot sit in the `-- [import]` list of a tree that Q1 packages (plan 03).

## Questions

- For each patch: which seam, and is it Q1-safe as written? Plan 08a analyzes each row, including rows 15 to 21; none is assumed safe.
- Which patches exist only because of q2\'s front-end overlap and would disappear after pruning
  (plan 06), versus patches that are intrinsic?
- (Answered in plan 00: the three-way diff against v1.11.9 and v1.12.3 was run for the overlapping files,
  with the `merge-file` results reported by an agent and not re-run.)

## Issue-sweep candidates and the other commits (checked 2026-12-22)

Q1 is `fff52fa75`; q2 is the installed `2.0.55-nightly.20261221` and `main` at `41804b68f`.

- **quarto-cli#14906 (`DecoratedCodeBlock` filename in docx and pptx): not a row.** Q1 and q2 render the same: a code block with
  `filename="hello.py"` keeps the name in HTML, LaTeX and EPUB and drops it in docx and Typst (both checked by render; pptx follows
  the issue). Q1's `decoratedcodeblock.lua` registers only a fallback, a markdown, a LaTeX and an HTML renderer, and no pull request
  links the issue. A fix is a new Q1 feature. If it is written, it lands in the shared repo directly and needs a Q1 owner, not a catalog row.
- **quarto-cli#14111 (inline math alt text): not a row.** The issue is open with no Q1 Lua fix. q2's reader already accepts `$a${alt="a"}`
  and Q1 needs a new syntax, so a shared fix has nothing to carry yet.
- **quarto-cli#15475 (single-file book: chapter `author` and `date` dropped): not a row, and q2 has a wider gap.** q2's docx single-file book
  shows none of a chapter's subtitle, author, date or abstract (only the book author), where Q1 shows the subtitle and abstract. The work
  is q2 Rust, already tracked by bd-ock6cyiy. If q2 later adopts Q1's `projects/book/pandoc/title-block.md`, it inherits the
  `authors:` versus `author:` bug unless the shared repo fixes the template.
- **The 233 commits.** Path-filtering for the shared repo's inputs (`resources/pandoc-filters`, `pandoc_filters/`, the pampa Lua runtime, filter
  resolution) leaves 22 commits. Every vendored-file change maps to a catalog row (15 `format.lua`, 16 `floatreftarget.lua`, 17 `pandoc3_figure.lua`,
  18 `latex.lua`, 19 `typst-css-property-processing.lua`, 20 `hypersetup.latex`, 21 the KOMA guard), to the new TeX template trees, or to the q2-owned
  `quarto2-shim.lua`. The pampa Lua API additions (`quarto.utils.dump`, `quarto.doc.attach_to_dependency`, `quarto.doc.language`,
  `add_html_dependency` attributes, located `warn`) touch no shared file. Hub-client, preview, engines, listings, website and docs
  commits touch none of these paths. The CI commits (rust-cache keys, `docs --strict`, the macOS leg) matter only to plans 02b and 09: their
  workflows must follow the cache-key and toolchain conventions of #1575 and #1634.
