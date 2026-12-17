# svg

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `2026/02/12/mermaid-multi-diagram.qmd` | pdf | pdf:noErrors=1, pdf:LatexFileRx=3 | yes | mermaid(chromium) | RUN-FAIL (env: mermaid via headless chrome hung >350s, killed) |
| `2025/11/10/13661.qmd` | latex | latex:printsMessage=1, latex:FileRx=3 | no | mermaid(chromium) | RUN-PASS |

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
