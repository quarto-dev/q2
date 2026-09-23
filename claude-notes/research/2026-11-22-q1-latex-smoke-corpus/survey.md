---
title: 'Quarto 1 LaTeX smoke-test corpus'
date: 2026-11-22
description: 'The Quarto 1 smoke-all documents chosen for LaTeX and PDF output, 34 new documents for weak areas, the predicate kinds q2 needs, and the Quarto 1 results that make them a baseline.'
status: survey complete; documents are landed by plans 6.12, 4.6 and 7.5
---

The input to three plans of the [TeX output epic](../../plans/2026-09-23-pandoc-hybrid-latex.md): [plan 6.12](../../plans/2026-11-18-tex-output-epic/06.12-smoke-all-latex-predicates-and-tex-gate.md) (the predicate and the TeX gate, and the new documents), [plan 4.6](../../plans/2026-11-18-tex-output-epic/04.6-port-latex-source-smoke-tier.md) (the LaTeX-source tier) and [plan 7.5](../../plans/2026-11-18-tex-output-epic/07.5-port-pdf-text-smoke-tier.md) (the PDF-text tier). The documents are data, not notes: they sit under `corpus/` (62 Quarto 1 documents, copied at `v1.11.6`, with their support files) and `new/q2-latex/` (34 new or ported documents), and `claude-notes/_quarto.yml` keeps them out of the notes render. The plans copy them into `crates/quarto/tests/smoke-all/tex/`.

## Method

An agent surveyed `tests/docs/smoke-all/` at Quarto 1 `v1.11.6` (1,491 tracked `.qmd` files) and `tests/smoke/render/`, classified the documents that set a TeX format by feature, chose 62 with substantial predicates, wrote 34 documents for features with weak or no LaTeX predicates, and ran all 96 under Quarto 1. Every document was run as `cd tests && QUARTO_TESTS_NO_CONFIG=1 PATH=<TinyTeX>:$PATH ./run-tests.sh docs/smoke-all/<path>.qmd` in a scratch worktree of `quarto-cli` at `v1.11.6` (pandoc 3.10, deno 2.7.14, TeX Live 2025 from TinyTeX with LuaHBTeX 1.22.0, pdftotext 25.03, veraPDF 1.28.2), with no q2 filters overlaid. `run-tests.sh` runs the worktree's `src/quarto.ts` in process, so the `quarto` 99.9.9 on `PATH` (a dev-checkout symlink) was not used. The scratch worktree was removed afterward.

The raw survey report is `survey-report.md` in this directory, the machine-readable manifest is `manifest.json` (96 entries) and the human-readable one is `manifest.md`. Each feature directory under `corpus/` has its own `MANIFEST.md`. These files list the new documents as `q2-latex/...`; those live under `new/q2-latex/`, not repeated under `corpus/`.

## Counts, and a correction to the brief

Computed on the tracked files of `v1.11.6`. A second count, made while folding this in with a different YAML parser, agrees on the figures below to within two documents (205 documents that set a TeX format, 81 `ensureFileRegexMatches` documents on `latex:` or `beamer:` keys); the other figures matched exactly.

| Measure | Count |
|---|---:|
| `.qmd` files under `tests/docs/smoke-all/` | 1,491 |
| Documents that set a TeX format (`pdf`, `latex`, `beamer`, `latex-smart`, `beamer-smart`, `latex+without`, `beamer+without`) in `format:` or as a test key | 206 |
| of those, with only `noErrors`, `printsMessage`, `shouldError` or nothing | 61 |
| of those, with a content predicate | 145 |
| `ensureFileRegexMatches` on a `latex:` or `beamer:` key (reads the `.tex`) | 83 |
| `ensureLatexFileRegexMatches` (a `pdf:` or `beamer:` key with `keep-tex`) | 62 |
| `ensurePdfRegexMatches`, all formats | 93 |
| `ensurePdfRegexMatches` on a LaTeX PDF | 3 (the `article-layout/margin-citations/` documents) |
| `ensurePdfTextPositions`, all formats | 87 |
| `ensurePdfTextPositions` on a LaTeX PDF | 0 |
| `ensurePdfMetadata` on a LaTeX PDF | 0 |

**The correction.** The epic handoff said `ensurePdfRegexMatches` has about 90 uses and `ensurePdfTextPositions` about 89. Those figures are almost entirely Typst documents (76 of the position tests are under `typst/margin-layout`). Quarto 1's real regression coverage for LaTeX is the text of the `.tex`, not the PDF, and it has almost no checks on a compiled LaTeX PDF. So the PDF-text tier of plan 7.5 is small, and most of its documents are the new ones.

## Quarto 1 results

Of the 96 documents, **87 pass and 9 fail under Quarto 1**. All nine failures are environment problems on the machine that ran them, not Quarto 1 behavior, and the documents stay in the corpus flagged:

| Document | Reason |
|---|---|
| `latex/table-captions-bottom.qmd`, `article-layout/tables/compute-table-margin.qmd`, `crossrefs/float/latex/latex-longtable-fixup-no-cap-no-crossref.qmd`, `2023/11/02/7262.qmd` | R: `knitr` and `rmarkdown` are not installed |
| `crossrefs/float/latex/latex-margin-figure.qmd` | Jupyter: no `matplotlib` |
| `2023/01/03/code-annote-latex.qmd` | Julia: a `QuartoNotebookRunner` version conflict |
| `citations/biblatex-refs-position.qmd`, `article-layout/margin-citations/citation-margin-biblatex.qmd` | the `biber` in this TinyTeX does not run ("usage: lipo"); the `--to latex` leg of the first passes |
| `2026/02/12/mermaid-multi-diagram.qmd` | Mermaid through headless Chrome hung for 356 seconds and was killed |

Not run, on purpose: `smoke/render/render-pdf.test.ts` (it removes TinyTeX packages with `tlmgr` and would change the machine's installation) and `render-pdf-chunks.ts` (it needs R). `render-text-highlighting.ts` is stale: its name does not end in `.test.ts`, Quarto 1 never runs it, and most of its cases fail by hand.

## The 96 documents by feature

51 of the 96 need a TeX engine (a `pdf` or `beamer` test key) and 45 are `latex`-key only and need none. "Q1 existing" are the 62 chosen documents; "New" are the 34 written for this corpus.

| Feature | Documents | Q1 existing | New | Need a TeX engine | Q1 result |
|---|---:|---:|---:|---:|---|
| `beamer` | 4 | 3 | 1 | 4 | 4 pass |
| `callouts` | 5 | 3 | 2 | 2 | 5 pass |
| `citations` | 4 | 3 | 1 | 3 | 3 pass, 1 fail (env) |
| `code-annotations` | 4 | 4 | 0 | 1 | 3 pass, 1 fail (env) |
| `document-class-geometry` | 1 | 0 | 1 | 0 | 1 pass |
| `floats-crossrefs` | 16 | 15 | 1 | 7 | 15 pass, 1 fail (env) |
| `fonts` | 2 | 1 | 1 | 2 | 2 pass |
| `footnotes` | 1 | 0 | 1 | 0 | 1 pass |
| `headings-raw-content-visibility` | 1 | 0 | 1 | 0 | 1 pass |
| `images` | 1 | 0 | 1 | 0 | 1 pass |
| `index` | 1 | 0 | 1 | 1 | 1 pass |
| `landscape` | 2 | 1 | 1 | 1 | 2 pass |
| `language` | 1 | 0 | 1 | 0 | 1 pass |
| `links` | 1 | 0 | 1 | 0 | 1 pass |
| `listings-highlighting` | 6 | 4 | 2 | 3 | 6 pass |
| `lists-quotes` | 1 | 0 | 1 | 0 | 1 pass |
| `margin-sidenotes` | 7 | 6 | 1 | 3 | 5 pass, 2 fail (env) |
| `math` | 1 | 0 | 1 | 0 | 1 pass |
| `metadata-keys` | 6 | 5 | 1 | 3 | 6 pass |
| `other` | 2 | 2 | 0 | 2 | 1 pass, 1 fail (env) |
| `pdf-metadata` | 1 | 0 | 1 | 1 | 1 pass |
| `pdf-standard` | 8 | 8 | 0 | 8 | 8 pass |
| `pdf-text` | 1 | 0 | 1 | 1 | 1 pass |
| `pdf-text-position` | 2 | 0 | 2 | 2 | 2 pass |
| `ported-from-smoke-render` | 7 | 0 | 7 | 2 | 7 pass |
| `svg` | 2 | 2 | 0 | 1 | 1 pass, 1 fail (env) |
| `tables` | 6 | 5 | 1 | 4 | 4 pass, 2 fail (env) |
| `title-block` | 1 | 0 | 1 | 0 | 1 pass |
| `toc-and-lists-of-floats` | 1 | 0 | 1 | 0 | 1 pass |

## Predicate kinds q2 needs

q2 has `file_regex`, `pdf_regex`, `pdf_text_position`, `pdf_metadata`, `typst_file_regex`, `html_elements`, `css_regex`, `file_exists`, `no_errors`, `prints_message` and `should_error`. Quarto 1 locations are at `v1.11.6`.

| Kind | Quarto 1 | State in q2 |
|---|---|---|
| `.tex` of a `format: latex` render (`ensureFileRegexMatches` under `latex:`) | `verify.ts:651-658`; `regexChecker` `606-623`; dispatch `smoke-all.test.ts:324-361` | exists as `file_regex`; 83 documents use it |
| Kept `.tex` of a compiled render (`ensureLatexFileRegexMatches`) | `verify.ts:824-832` calling `verifyKeepFileRegexMatches` `791-812`; `keep-tex` precondition `smoke-all.test.ts:330-333`; input paths `341-359` | **missing: `latex_file_regex`, plan 6.12**; 62 documents use it |
| Format-variant test keys `latex-smart`, `beamer-smart`, `latex+without`, `beamer+without` | the test key is the `--to` string, `smoke-all.test.ts:233-360` | **missing in the harness, plan 6.12** |
| `pdf_regex` | `verify.ts:835-872` | exists |
| `pdf_text_position` | `verify-pdf-text-position.ts:556`; roles `Decoration` and `Page` bypass the structure tree | exists; LaTeX needs those roles or a tagged `ua` PDF |
| `pdf_metadata` | `verify-pdf-metadata.ts:87` | exists |
| `prints_message` | `verify.ts:182-205`; single object or array, `smoke-all.test.ts:314-318` | exists |
| `no_errors` and the implicit `noErrorsOrWarnings` | `verify.ts:121-180` | exist |
| Run gating (`_quarto: tests: run: {skip, ci, os, not_os}`) | `smoke-all.test.ts:107-137` | exists in `quarto-test`\'s `RunConfig`, which also has `requires` for engines |
| Per-document environment variables (`QUARTO_PDF_STANDARD`, `QUARTO_VERAPDF`) | `testRender` options in `smoke/render/`, not smoke-all | not expressible in smoke-all; plan 7.4 covers the `pdf-standard` variable |

**A regex dialect difference.** Quarto 1 compiles each string as a JavaScript `RegExp` with the `m` flag; q2 uses the Rust `regex` crate (`(?m)`), which has no lookaround and no backreferences. Exactly one corpus document uses lookahead: `conditional-content/when-format.qmd` (`(?!LATEX|PDF)` and eight siblings). Its port moves each negative lookahead into the "must not match" list of the same predicate and records the rewrite as a deliberate difference.

## New findings about Quarto 1 while writing the documents

- `listings: true` no longer selects the listings package; `syntax-highlighting: idiomatic` does.
- `ensurePdfTextPositions` works on an untagged LaTeX PDF only with `role: Decoration` or `Page`. On a tagged `pdf-standard: ua-2` PDF headings come back with role `P`, not `H1`.
- A `beamer:` test key renders a PDF, so content checks need `keep-tex: true` and `ensureLatexFileRegexMatches`.
- `xelatex` cannot find "Latin Modern Roman" by system font name on this TinyTeX; `lualatex` can, so the fonts document uses `lualatex`.
- Quarto 1 has no page-size assertion, so `landscape` cannot be proved from the PDF.

## Rerunning a document under Quarto 1

Never edit or switch the `external-sources/quarto-cli` checkout. Add a scratch worktree, link the gitignored build artifacts, copy the document into the worktree and run it from `tests/`:

```bash
git -C external-sources/quarto-cli worktree add --detach <scratch>/q1 v1.11.6
ln -s "$PWD/external-sources/quarto-cli/package/dist" <scratch>/q1/package/dist
cp -R new/q2-latex <scratch>/q1/tests/docs/smoke-all/        # the new documents
cd <scratch>/q1/tests
PATH=<TinyTeX bin>:$PATH QUARTO_TESTS_NO_CONFIG=1 \
  ./run-tests.sh docs/smoke-all/q2-latex/callouts-latex.qmd
git -C external-sources/quarto-cli worktree remove --force <scratch>/q1
```

The harmless warning about a missing `.venv/bin/activate` can be ignored. A document that needs `biber` fails on a TinyTeX whose `biber` does not run, whatever the Quarto 1 version.
