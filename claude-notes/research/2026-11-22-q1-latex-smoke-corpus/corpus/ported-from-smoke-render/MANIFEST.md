# ported-from-smoke-render

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `q2-latex/ported/captionless-margin-image.qmd` (NEW) | latex | latex:FileRx=1 | no |  | RUN-PASS |
| `q2-latex/ported/figure-div.qmd` (NEW) | latex | latex:FileRx=3 | no |  | RUN-PASS |
| `q2-latex/ported/highlight-github-pdf.qmd` (NEW) | latex | latex:FileRx=4 | no |  | RUN-PASS |
| `q2-latex/ported/highlight-vimdark-pdf.qmd` (NEW) | latex | latex:FileRx=1 | no |  | RUN-PASS |
| `q2-latex/ported/svg-with-rsvg-with-pdf/index.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=2, pdf:printsMessage=1 | yes | rsvg-convert | RUN-PASS |
| `q2-latex/ported/svg-with-rsvg/index.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=2 | yes | rsvg-convert | RUN-PASS |
| `q2-latex/ported/svg-without-rsvg-no-pdf/index.qmd` (NEW) | latex | latex:printsMessage=1, latex:FileRx=2 | no |  | RUN-PASS |

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
