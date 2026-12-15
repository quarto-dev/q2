# tables

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `2026/02/04/issue-13992-table.qmd` | pdf,html,typst,native | pdf:LatexFileRx=5 | yes |  | RUN-PASS |
| `latex/table-captions-bottom.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=11 | yes | R/knitr | RUN-FAIL (env: R knitr/rmarkdown not installed) |
| `2026/07/30/14741-raw-latex.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=5 | yes |  | RUN-PASS |
| `2026/07/30/14741.qmd` | latex | latex:FileRx=6 | no | R/knitr | RUN-PASS |
| `article-layout/tables/compute-table-margin.qmd` | pdf | pdf:LatexFileRx=4 | yes | R/knitr | RUN-FAIL (env: R knitr/rmarkdown not installed) |
| `q2-latex/tables-latex.qmd` (NEW) | latex | latex:FileRx=9 | no |  | RUN-PASS |

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
