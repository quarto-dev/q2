# other

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `latex/empty-latex-div.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=4 | yes |  | RUN-PASS |
| `2023/11/02/7262.qmd` | pdf | pdf:LatexFileRx=9 | yes | R/knitr | RUN-FAIL (env: R knitr/rmarkdown not installed) |

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
