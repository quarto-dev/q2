# listings-highlighting

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `latex/syntax-highlighting/idiomatic.qmd` | pdf | pdf:LatexFileRx=4 | yes |  | RUN-PASS |
| `2026/02/11/issue-14017.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=1 | yes |  | RUN-PASS |
| `crossrefs/float/latex/latex-listings-1.qmd` | latex | latex:FileRx=1 | no |  | RUN-PASS |
| `2026/02/04/issue-13992-listing.qmd` | pdf,html,typst,native | pdf:LatexFileRx=4 | yes |  | RUN-PASS |
| `q2-latex/code-blocks-latex.qmd` (NEW) | latex | latex:FileRx=7 | no |  | RUN-PASS |
| `q2-latex/code-listings-package-latex.qmd` (NEW) | latex | latex:FileRx=7 | no |  | RUN-PASS |

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
