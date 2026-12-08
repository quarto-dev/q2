# Manifest (all 96 documents)

Q1 = Quarto 1 v1.11.6 source tree, run in-process with `QUARTO_TESTS_NO_CONFIG=1 ./run-tests.sh docs/smoke-all/<path>`, TinyTeX 2025 on PATH. Predicate abbreviations: Rx = RegexMatches; `file:ensureFileRegexMatches` etc are `<test key>:<predicate>`.

## beamer (4)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `2023/09/22/beamer-numsec.qmd` | beamer | beamer:LatexFileRx=2 | yes |  | RUN-PASS |
| `2025/12/09/13775-beamer-variants.qmd` | beamer,beamer-smart,beamer+without | beamer:FileRx=3, beamer:printsMessage=1, beamer-smart:FileRx=3, beamer-smart:printsMessage=1, beamer+without:FileRx=3, beamer+without:printsMessage=1 | yes |  | RUN-PASS |
| `2026/07/22/beamer-logooptions.qmd` | beamer | beamer:FileRx=2 | yes |  | RUN-PASS |
| `q2-latex/beamer-frames-latex.qmd` (NEW) | beamer | beamer:noErrors=1, beamer:LatexFileRx=12, beamer:PdfRx=6 | yes |  | RUN-PASS |

## callouts (5)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `2023/03/07/callout-footnote.qmd` | latex | latex:FileRx=3 | no |  | RUN-PASS |
| `2026/02/04/issue-13992-nested-callout.qmd` | pdf,html,typst | pdf:LatexFileRx=3 | yes |  | RUN-PASS |
| `2024/09/26/issue-10894-3.qmd` | latex | latex:FileRx=3 | no |  | RUN-PASS |
| `q2-latex/callouts-latex.qmd` (NEW) | latex | latex:FileRx=10 | no |  | RUN-PASS |
| `q2-latex/pdf-callouts-latex.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=3, pdf:PdfRx=2 | yes |  | RUN-PASS |

## citations (4)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `citations/biblatex-refs-position.qmd` | latex,pdf | latex:FileRx=1 | yes | biber | RUN-FAIL (env: --to latex leg passes (1 passed); --to pdf leg fails: biber in TinyTeX cannot run ("usage: lipo", maximum number of runs (9) reached)) |
| `citations/natbib-refs-position.qmd` | latex,pdf | latex:FileRx=1 | yes |  | RUN-PASS |
| `citations/citeproc-refs-position.qmd` | html,latex | latex:FileRx=1 | no |  | RUN-PASS |
| `q2-latex/pdf-citations-latex.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=2, pdf:PdfRx=4 | yes |  | RUN-PASS |

## code-annotations (4)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `2023/01/03/code-annote-latex.qmd` | latex | latex:FileRx=4 | no | Julia | RUN-FAIL (env: Julia QuartoNotebookRunner@0.18.6 conflicts with project compat 0.18.2) |
| `2026/02/03/syntax-highlighting-none-code-annotations.qmd` | latex | latex:FileRx=5 | no |  | RUN-PASS |
| `2023/11/14/7568.qmd` | pdf,latex | latex:FileRx=7 | yes |  | RUN-PASS |
| `2024/01/10/8206.qmd` | latex | latex:FileRx=4 | no |  | RUN-PASS |

## document-class-geometry (1)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/class-geometry-latex.qmd` (NEW) | latex | latex:FileRx=8 | no |  | RUN-PASS |

## floats-crossrefs (16)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `crossrefs/float/latex/latex-float-1.qmd` | latex | latex:FileRx=6 | no |  | RUN-PASS |
| `crossrefs/float/latex/latex-float-2.qmd` | latex | latex:FileRx=4 | no |  | RUN-PASS |
| `crossrefs/float/latex/latex-float-3.qmd` | latex | latex:FileRx=4 | no |  | RUN-PASS |
| `crossrefs/float/latex/latex-float-4.qmd` | latex | latex:FileRx=4 | no |  | RUN-PASS |
| `crossrefs/float/latex/latex-float-5.qmd` | latex | latex:FileRx=2 | no |  | RUN-PASS |
| `crossrefs/float/latex/latex-fig-title.qmd` | latex | latex:FileRx=1 | no |  | RUN-PASS |
| `crossrefs/float/latex/latex-raw-table-env-2.qmd` | pdf | pdf:LatexFileRx=3 | yes |  | RUN-PASS |
| `crossrefs/float/latex/latex-raw-table-env-no-tbl-label.qmd` | pdf | pdf:LatexFileRx=2, pdf:printsMessage=1 | yes |  | RUN-PASS |
| `crossrefs/float/latex/latex-longtable-fixup-no-cap-no-crossref.qmd` | pdf | pdf:LatexFileRx=2 | yes | R/knitr | RUN-FAIL (env: R knitr/rmarkdown not installed ("there is no package called rmarkdown")) |
| `crossrefs/float/empty-figure-content.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=1 | yes |  | RUN-PASS |
| `crossrefs/equations/equations-alt.qmd` | html,pdf,typst | pdf:LatexFileRx=7 | yes |  | RUN-PASS |
| `crossrefs/theorem/proof-rendering.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=5 | yes |  | RUN-PASS |
| `2023/09/19/issue-2492-b.qmd` | latex | latex:FileRx=4 | no |  | RUN-PASS |
| `2024/06/10/9243-b.qmd` | latex | latex:FileRx=4 | no |  | RUN-PASS |
| `2026/02/04/issue-13992-figure.qmd` | pdf,html,typst,native | pdf:LatexFileRx=4 | yes |  | RUN-PASS |
| `q2-latex/subfigures-latex.qmd` (NEW) | latex | latex:FileRx=6 | no |  | RUN-PASS |

## fonts (2)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `2026/06/01/14553.qmd` | pdf | pdf:LatexFileRx=6 | yes | pdf-engine:lualatex; mainfont/monofont/etc | RUN-PASS |
| `q2-latex/pdf-engines-fonts-latex.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=6, pdf:PdfRx=2 | yes | pdf-engine:lualatex; mainfont/monofont/etc | RUN-PASS |

## footnotes (1)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/footnotes-latex.qmd` (NEW) | latex | latex:FileRx=6 | no |  | RUN-PASS |

## headings-raw-content-visibility (1)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/headings-latex.qmd` (NEW) | latex | latex:FileRx=11 | no |  | RUN-PASS |

## images (1)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/images-latex.qmd` (NEW) | latex | latex:FileRx=7 | no |  | RUN-PASS |

## index (1)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/pdf-index-latex.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=3, pdf:PdfRx=3 | yes | makeindex | RUN-PASS |

## landscape (2)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `landscape/landscape.qmd` | docx,latex,typst | latex:FileRx=3 | no |  | RUN-PASS |
| `q2-latex/pdf-landscape-latex.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=3, pdf:PdfRx=3 | yes |  | RUN-PASS |

## language (1)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/lang-babel-latex.qmd` (NEW) | latex | latex:FileRx=7 | no |  | RUN-PASS |

## links (1)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/hyperlinks-latex.qmd` (NEW) | latex | latex:FileRx=10 | no |  | RUN-PASS |

## listings-highlighting (6)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `latex/syntax-highlighting/idiomatic.qmd` | pdf | pdf:LatexFileRx=4 | yes |  | RUN-PASS |
| `2026/02/11/issue-14017.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=1 | yes |  | RUN-PASS |
| `crossrefs/float/latex/latex-listings-1.qmd` | latex | latex:FileRx=1 | no |  | RUN-PASS |
| `2026/02/04/issue-13992-listing.qmd` | pdf,html,typst,native | pdf:LatexFileRx=4 | yes |  | RUN-PASS |
| `q2-latex/code-blocks-latex.qmd` (NEW) | latex | latex:FileRx=7 | no |  | RUN-PASS |
| `q2-latex/code-listings-package-latex.qmd` (NEW) | latex | latex:FileRx=7 | no |  | RUN-PASS |

## lists-quotes (1)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/lists-quotes-latex.qmd` (NEW) | latex | latex:FileRx=8 | no |  | RUN-PASS |

## margin-sidenotes (7)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `article-layout/margin-citations/citation-margin-biblatex.qmd` | pdf | pdf:LatexFileRx=3, pdf:PdfRx=6, pdf:noErrors=1 | yes | biber | RUN-FAIL (env: biber in TinyTeX cannot run, bibliography missing from PDF ("Required match /Borges/ is missing")) |
| `article-layout/margin-citations/citation-margin-citeproc.qmd` | pdf | pdf:LatexFileRx=1, pdf:PdfRx=6, pdf:noErrors=1 | yes |  | RUN-PASS |
| `article-layout/margin-citations/citation-margin-natbib.qmd` | pdf | pdf:LatexFileRx=3, pdf:PdfRx=6, pdf:noErrors=1 | yes |  | RUN-PASS |
| `crossrefs/float/latex/latex-margin-figure.qmd` | latex | latex:FileRx=1 | no | Jupyter/python | RUN-FAIL (env: python module matplotlib missing for the jupyter engine) |
| `2023/09/27/7041-e.qmd` | latex | latex:FileRx=4 | no |  | RUN-PASS |
| `2024/05/06/9593.qmd` | latex | latex:FileRx=1 | no |  | RUN-PASS |
| `q2-latex/margin-latex.qmd` (NEW) | latex | latex:FileRx=9 | no |  | RUN-PASS |

## math (1)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/math-latex.qmd` (NEW) | latex | latex:FileRx=6 | no |  | RUN-PASS |

## metadata-keys (6)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `2025/12/09/13775-latex-variants.qmd` | latex,latex-smart,latex+without | latex:FileRx=3, latex:printsMessage=1, latex-smart:FileRx=3, latex-smart:printsMessage=1, latex+without:FileRx=3, latex+without:printsMessage=1 | no |  | RUN-PASS |
| `conditional-content/when-format.qmd` | latex,pdf,html,revealjs,typst,docx,pptx,docusaurus-md,hugo-md,gfm,commonmark,markdown,confluence-publish,asciidoc,dashboard,email,ipynb,beamer | latex:FileRx=2, pdf:LatexFileRx=3, beamer:LatexFileRx=4 | yes |  | RUN-PASS |
| `2025/11/12/issue-13667.qmd` | pdf | pdf:LatexFileRx=2 | yes |  | RUN-PASS |
| `2026/10/05/issue-14982.qmd` | pdf,typst | pdf:LatexFileRx=3 | yes |  | RUN-PASS |
| `2024/02/08/latex-escape.qmd` | latex | latex:FileRx=1 | no |  | RUN-PASS |
| `q2-latex/includes-latex.qmd` (NEW) | latex | latex:FileRx=2 | no |  | RUN-PASS |

## other (2)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `latex/empty-latex-div.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=4 | yes |  | RUN-PASS |
| `2023/11/02/7262.qmd` | pdf | pdf:LatexFileRx=9 | yes | R/knitr | RUN-FAIL (env: R knitr/rmarkdown not installed) |

## pdf-metadata (1)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/pdf-metadata-latex.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:PdfMeta=1, pdf:LatexFileRx=4 | yes |  | RUN-PASS |

## pdf-standard (8)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `pdf-standard/latex-pdfa1b.qmd` | pdf,typst | pdf:noErrors=1, pdf:LatexFileRx=3 | yes | verapdf | RUN-PASS |
| `pdf-standard/latex-pdfversion.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=3 | yes | verapdf | RUN-PASS |
| `pdf-standard/latex-multi-standard.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=3 | yes | verapdf | RUN-PASS |
| `pdf-standard/latex-combined.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=3 | yes | verapdf | RUN-PASS |
| `pdf-standard/ua-compliant.qmd` | pdf,typst | pdf:noErrors=1, pdf:LatexFileRx=3, pdf:printsMessage=1 | yes | verapdf | RUN-PASS |
| `pdf-standard/ua-missing-title.qmd` | pdf,typst | pdf:noErrors=1, pdf:LatexFileRx=3, pdf:printsMessage=1 | yes | verapdf | RUN-PASS |
| `pdf-standard/pdfa-2b.qmd` | pdf,typst | pdf:noErrors=1, pdf:LatexFileRx=4 | yes | verapdf | RUN-PASS |
| `pdf-standard/caption-not-alt-ua.qmd` | pdf,typst | pdf:noErrors=1, pdf:LatexFileRx=4, pdf:printsMessage=1 | yes | rsvg-convert; verapdf | RUN-PASS |

## pdf-text (1)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/pdf-text-latex.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=2, pdf:PdfRx=12 | yes |  | RUN-PASS |

## pdf-text-position (2)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/pdf-positions-latex.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:PdfPos=3 | yes |  | RUN-PASS |
| `q2-latex/pdf-tagged-positions-latex.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=2, pdf:PdfPos=1 | yes |  | RUN-PASS |

## ported-from-smoke-render (7)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/ported/captionless-margin-image.qmd` (NEW) | latex | latex:FileRx=1 | no |  | RUN-PASS |
| `q2-latex/ported/figure-div.qmd` (NEW) | latex | latex:FileRx=3 | no |  | RUN-PASS |
| `q2-latex/ported/highlight-github-pdf.qmd` (NEW) | latex | latex:FileRx=4 | no |  | RUN-PASS |
| `q2-latex/ported/highlight-vimdark-pdf.qmd` (NEW) | latex | latex:FileRx=1 | no |  | RUN-PASS |
| `q2-latex/ported/svg-with-rsvg-with-pdf/index.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=2, pdf:printsMessage=1 | yes | rsvg-convert | RUN-PASS |
| `q2-latex/ported/svg-with-rsvg/index.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=2 | yes | rsvg-convert | RUN-PASS |
| `q2-latex/ported/svg-without-rsvg-no-pdf/index.qmd` (NEW) | latex | latex:printsMessage=1, latex:FileRx=2 | no |  | RUN-PASS |

## svg (2)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `2026/02/12/mermaid-multi-diagram.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=3 | yes | mermaid(chromium) | RUN-FAIL (env: mermaid via headless chrome hung >350s, killed) |
| `2025/11/10/13661.qmd` | latex | latex:printsMessage=1, latex:FileRx=3 | no | mermaid(chromium) | RUN-PASS |

## tables (6)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `2026/02/04/issue-13992-table.qmd` | pdf,html,typst,native | pdf:LatexFileRx=5 | yes |  | RUN-PASS |
| `latex/table-captions-bottom.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=11 | yes | R/knitr | RUN-FAIL (env: R knitr/rmarkdown not installed) |
| `2026/07/30/14741-raw-latex.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=5 | yes |  | RUN-PASS |
| `2026/07/30/14741.qmd` | latex | latex:FileRx=6 | no | R/knitr | RUN-PASS |
| `article-layout/tables/compute-table-margin.qmd` | pdf | pdf:LatexFileRx=4 | yes | R/knitr | RUN-FAIL (env: R knitr/rmarkdown not installed) |
| `q2-latex/tables-latex.qmd` (NEW) | latex | latex:FileRx=9 | no |  | RUN-PASS |

## title-block (1)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/title-block-latex.qmd` (NEW) | latex | latex:FileRx=8 | no |  | RUN-PASS |

## toc-and-lists-of-floats (1)

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/toc-lists-latex.qmd` (NEW) | latex | latex:FileRx=11 | no |  | RUN-PASS |
