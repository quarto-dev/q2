# callouts

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `2023/03/07/callout-footnote.qmd` | latex | latex:FileRx=3 | no |  | RUN-PASS |
| `2026/02/04/issue-13992-nested-callout.qmd` | pdf,html,typst | pdf:LatexFileRx=3 | yes |  | RUN-PASS |
| `2024/09/26/issue-10894-3.qmd` | latex | latex:FileRx=3 | no |  | RUN-PASS |
| `q2-latex/callouts-latex.qmd` (NEW) | latex | latex:FileRx=10 | no |  | RUN-PASS |
| `q2-latex/pdf-callouts-latex.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=3, pdf:PdfRx=2 | yes |  | RUN-PASS |

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
