# beamer

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `2023/09/22/beamer-numsec.qmd` | beamer | beamer:LatexFileRx=2 | yes |  | RUN-PASS |
| `2025/12/09/13775-beamer-variants.qmd` | beamer,beamer-smart,beamer+without | beamer:FileRx=3, beamer:printsMessage=1, beamer-smart:FileRx=3, beamer-smart:printsMessage=1, beamer+without:FileRx=3, beamer+without:printsMessage=1 | yes |  | RUN-PASS |
| `2026/07/22/beamer-logooptions.qmd` | beamer | beamer:FileRx=2 | yes |  | RUN-PASS |
| `q2-latex/beamer-frames-latex.qmd` (NEW) | beamer | beamer:noErrors=1, beamer:LatexFileRx=12, beamer:PdfRx=6 | yes |  | RUN-PASS |

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
