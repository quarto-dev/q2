# metadata-keys

| document | formats tested (test keys) | latex-relevant predicates (regex counts) | needs TeX engine | needs (tools/fonts/network) | Q1 result |
|---|---|---|---|---|---|
| `2025/12/09/13775-latex-variants.qmd` | latex,latex-smart,latex+without | latex:FileRx=3, latex:printsMessage=1, latex-smart:FileRx=3, latex-smart:printsMessage=1, latex+without:FileRx=3, latex+without:printsMessage=1 | no |  | RUN-PASS |
| `conditional-content/when-format.qmd` | latex,pdf,html,revealjs,typst,docx,pptx,docusaurus-md,hugo-md,gfm,commonmark,markdown,confluence-publish,asciidoc,dashboard,email,ipynb,beamer | latex:FileRx=2, pdf:LatexFileRx=3, beamer:LatexFileRx=4 | yes |  | RUN-PASS |
| `2025/11/12/issue-13667.qmd` | pdf | pdf:LatexFileRx=2 | yes |  | RUN-PASS |
| `2026/10/05/issue-14982.qmd` | pdf,typst | pdf:LatexFileRx=3 | yes |  | RUN-PASS |
| `2024/02/08/latex-escape.qmd` | latex | latex:FileRx=1 | no |  | RUN-PASS |
| `q2-latex/includes-latex.qmd` (NEW) | latex | latex:FileRx=2 | no |  | RUN-PASS |

Run a document: `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH ./run-tests.sh docs/smoke-all/<path>` (in a Q1 v1.11.6 worktree with package/dist linked).
