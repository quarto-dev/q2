# citations

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `citations/biblatex-refs-position.qmd` | latex,pdf | latex:FileRx=1 | yes | biber | RUN-FAIL (env: --to latex leg passes (1 passed); --to pdf leg fails: biber in TinyTeX cannot run ("usage: lipo", maximum number of runs (9) reached)) |
| `citations/natbib-refs-position.qmd` | latex,pdf | latex:FileRx=1 | yes |  | RUN-PASS |
| `citations/citeproc-refs-position.qmd` | html,latex | latex:FileRx=1 | no |  | RUN-PASS |
| `q2-latex/pdf-citations-latex.qmd` (NEW) | pdf | pdf:noErrors=1, pdf:LatexFileRx=2, pdf:PdfRx=4 | yes |  | RUN-PASS |

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
