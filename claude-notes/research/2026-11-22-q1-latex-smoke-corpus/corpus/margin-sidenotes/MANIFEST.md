# margin-sidenotes

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `article-layout/margin-citations/citation-margin-biblatex.qmd` | pdf | pdf:LatexFileRx=3, pdf:PdfRx=6, pdf:noErrors=1 | yes | biber | RUN-FAIL (env: biber in TinyTeX cannot run, bibliography missing from PDF ("Required match /Borges/ is missing")) |
| `article-layout/margin-citations/citation-margin-citeproc.qmd` | pdf | pdf:LatexFileRx=1, pdf:PdfRx=6, pdf:noErrors=1 | yes |  | RUN-PASS |
| `article-layout/margin-citations/citation-margin-natbib.qmd` | pdf | pdf:LatexFileRx=3, pdf:PdfRx=6, pdf:noErrors=1 | yes |  | RUN-PASS |
| `crossrefs/float/latex/latex-margin-figure.qmd` | latex | latex:FileRx=1 | no | Jupyter/python | RUN-FAIL (env: python module matplotlib missing for the jupyter engine) |
| `2023/09/27/7041-e.qmd` | latex | latex:FileRx=4 | no |  | RUN-PASS |
| `2024/05/06/9593.qmd` | latex | latex:FileRx=1 | no |  | RUN-PASS |
| `q2-latex/margin-latex.qmd` (NEW) | latex | latex:FileRx=9 | no |  | RUN-PASS |

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
