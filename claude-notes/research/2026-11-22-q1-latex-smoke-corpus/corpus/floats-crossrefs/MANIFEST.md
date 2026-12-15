# floats-crossrefs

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

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
