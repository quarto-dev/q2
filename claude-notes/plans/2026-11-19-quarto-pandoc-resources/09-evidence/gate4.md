---
title: 'Gate 4 evidence'
description: 'The Quarto 1 proof of concept: versions, the repo commit, the six split ids, the differential report and the per-row safety evidence.'
---

Plan [07.2](../07.2-q1-proof-of-concept.md), run on 2026-12-23. The diff summary is [Q1-DIFF.md](Q1-DIFF.md).

| Field | Value |
|---|---|
| Quarto 1 commit | `4550edb47a9e666dfdb4cfa4e19ce96706a04899` (`v1.12.4`) |
| Deno | v2.9.8 |
| pandoc | 3.13 |
| `git-filter-repo` | 2.47.0, build `a40bce548d2c` |
| Shared repo commit | `5f414e9c00c81d60885de06829fe76470ee33cf1` |
| Shared repo base commit (byte identity) | `8762a612` |

## Split ids the first release must reproduce

| Tree | Split commit |
|---|---|
| `filters` | `a6309464fd74bdd70c468001a54f43585e30fdae` |
| `pandoc/datadir` | `6b917466f235764621680034f633753f71334f5a` |
| `formats/typst/pandoc/quarto` | `c6707b891e967f46a0549253f1a00751c0f93159` |
| `formats/pdf/pandoc` | `659a2c4abde97097abcce23db0e90aef5575c310` |
| `formats/beamer/pandoc` | `ad1973b3ab1744626258d6158754d3b69a99467a` |
| `tests/unit-lua` | `a6fb2f3421654345bc3d7927c97a16927d2c637d` |

## Differential

Command: `scripts/q1-differential --repo <repo> --q1-root <proof branch> --q1-patch format-typst-partials`.

```text
deno:   v2.9.8
pandoc: pandoc 3.13
quarto: 4550edb47a9e666dfdb4cfa4e19ce96706a04899 (quarto-cli pin)
repo:   5f414e9c00c81d60885de06829fe76470ee33cf1 + format-typst-partials
ALLOWED   tests/docs/callouts.qmd [docx]: callouts.docx!docProps/custom.xml
ALLOWED   tests/docs/crossrefs/all-docx.qmd [docx]: all-docx.docx!docProps/custom.xml
ALLOWED   scripts/ci/fixtures/mixed.qmd [docx]: mixed.docx!docProps/custom.xml
ALLOWED   scripts/ci/fixtures/row16-margin-table.qmd [latex]: row16-margin-table.tex
ALLOWED   scripts/ci/fixtures/row17-implicit-figure-alt.qmd [docx]: row17-implicit-figure-alt.docx!docProps/custom.xml
ALLOWED   scripts/ci/fixtures/row18-callout-lang.qmd [latex]: row18-callout-lang.tex
ALLOWED   scripts/ci/fixtures/row19-table-foot-bodyhead.qmd [typst]: row19-table-foot-bodyhead.pdf
ALLOWED   scripts/ci/fixtures/row19-table-foot-bodyhead.qmd [typst]: row19-table-foot-bodyhead.typ
ALLOWED   scripts/ci/fixtures/extension [docx]: extension/index.docx!docProps/custom.xml
ALLOWED   scripts/ci/fixtures/book [docx]: book/_book/Raw-image-book.docx!docProps/custom.xml
ALLOWED   scripts/ci/fixtures/shortcodes-fold.qmd [docx]: shortcodes-fold.docx!docProps/custom.xml
ALLOWED   scripts/ci/fixtures/row11-margin-citation.qmd [typst]: row11-margin-citation.typ
50 comparisons: 39 identical, 0 failed the same way on both sides, 12 allow-listed differences, 0 unlisted differences
with patch exit 0
```

Negative control, the same run without `--q1-patch`: exit 1, 32 identical, 12 allow-listed, 17 unlisted. All 17 come from the
nine Typst renders, each failing with "Could not find data file 'templates/editorial-marks.typ'" and pandoc exit code 97.

## Rows 15 to 21 (decision 164)

| Row | Evidence |
|---|---|
| 15 | `crossref-format.test.lua`, passing in Quarto 1's runner; every crossref fixture identical |
| 16 | `row16-margin-table.qmd`: declared change (decision 130). The only change is one `margintable` pair on the plain table; the `tbl-colwidths` table is unchanged, and the document compiles to PDF |
| 17 | Dropped (decision 168); `row17-implicit-figure-alt.qmd` differs only in the row 22 docx properties |
| 18 | `row18-callout-lang.qmd`: declared change (decision 130) |
| 19 | `row19-table-foot-bodyhead.qmd`: declared change (decision 130) |
| 20 | `row20-author-string.qmd` and `row20-author-list.qmd`: identical in latex and beamer |
| 21 | Dropped at the pin refresh; `row21-pdfstandard.qmd` identical |

## Re-run at the pushed tip (plan 9)

Plan 9 added commits to the shared repo after the run above, so it ran the proof again at
`7815b4dcbab7b22e3b30bd2c63ca456390162304`. The commits are: a reworded commit message (it named a GitHub
handle), which gives the ten commits from there new ids; two lines in `scripts/ci/pandoc-skew.txt`; and
comments and messages in `.github/` and `scripts/`. The six tree ids are unchanged from the run above.
**The split ids of this table replace the ones above.**

| Tree | Split commit |
|---|---|
| `filters` | `331b02d268e7c74d8bb80fb54e35495f586fa7fe` |
| `pandoc/datadir` | `6b917466f235764621680034f633753f71334f5a` |
| `formats/typst/pandoc/quarto` | `0885eb6d8fdb2a38761f6871494046528205fc2e` |
| `formats/pdf/pandoc` | `0f3e3b575ab50070c355c1f9821f4eb9502abd9b` |
| `formats/beamer/pandoc` | `9c982d84546ac757b2d406dbd7fc3da4d986c45e` |
| `tests/unit-lua` | `b9d0b38b065739109eea8d942ba708706c64226d` |

What ran again, with the same tool versions, on branch `qpr-proof-qpr9` of the proof clone:

- From the base adds, `pull-git-subtree` pulled five rows and skipped `datadir`; a second run printed "No new
  commits to merge" six times and left `HEAD` in place.
- `verify-q1-subtrees` passed against a manifest of the new splits, and the step 4 listing check passed.
- `q1-differential --q1-patch format-typst-partials`: exit 0, 50 comparisons, 39 identical, 12 allow-listed,
  0 unlisted. The allow-listed rows are the ones listed above.
- The negative control without the patch: exit 1, 32 identical, 12 allow-listed, 17 unlisted.

Steps 4 (Quarto 1's luaunit runner), 5 (packaging) and 7's packaged render did not run again. They read only
the six trees and Quarto 1's own files, and both are identical to the first run.
