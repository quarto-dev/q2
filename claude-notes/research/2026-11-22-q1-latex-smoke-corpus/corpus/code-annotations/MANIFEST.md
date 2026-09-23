# code-annotations

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `2023/01/03/code-annote-latex.qmd` | latex | latex:FileRx=4 | no | Julia | RUN-FAIL (env: Julia QuartoNotebookRunner@0.18.6 conflicts with project compat 0.18.2) |
| `2026/02/03/syntax-highlighting-none-code-annotations.qmd` | latex | latex:FileRx=5 | no |  | RUN-PASS |
| `2023/11/14/7568.qmd` | pdf,latex | latex:FileRx=7 | yes |  | RUN-PASS |
| `2024/01/10/8206.qmd` | latex | latex:FileRx=4 | no |  | RUN-PASS |

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
