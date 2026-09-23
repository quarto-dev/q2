# landscape

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `landscape/landscape.qmd` | docx,latex,typst | latex:FileRx=3 | no |  | RUN-PASS |
| `q2-latex/pdf-landscape-latex.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=3, pdf:PdfRx=3 | yes |  | RUN-PASS |

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
