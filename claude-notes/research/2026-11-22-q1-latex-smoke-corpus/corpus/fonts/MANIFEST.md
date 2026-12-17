# fonts

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `2026/06/01/14553.qmd` | pdf | pdf:LatexFileRx=6 | yes | pdf-engine:lualatex; mainfont/monofont/etc | RUN-PASS |
| `q2-latex/pdf-engines-fonts-latex.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=6, pdf:PdfRx=2 | yes | pdf-engine:lualatex; mainfont/monofont/etc | RUN-PASS |

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
