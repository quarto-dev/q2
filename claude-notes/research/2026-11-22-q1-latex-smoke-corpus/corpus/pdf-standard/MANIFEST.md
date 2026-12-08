# pdf-standard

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

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
