# Agent C report: Quarto 1 LaTeX smoke-test survey and q2 corpus

All paths are absolute under `/private/tmp/claude-502/-Users-gordon-src-q2/bb153b52-d09c-49b8-abad-b24f30c10d1e/scratchpad/c/` (written `$C/` below).

Deliverables:
- `$C/report.md` (this file)
- `$C/manifest.json` (machine-readable, 96 docs) and `$C/manifest.md` (human-readable, grouped by feature)
- `$C/corpus/<feature>/` (96 documents plus their support files, 160 files total; one `MANIFEST.md` per feature)
- `$C/new-docs/q2-latex/` (the 34 new/ported documents, runnable layout)
- `$C/logs/all/*.log`, `$C/logs/all/summary.txt` (one Q1 log per document), `$C/logs/render/*.log` (the smoke/render and unit tests)
- helper scripts: `$C/survey3.rb`, `$C/manifest.rb`, `$C/corpus.rb`, `$C/runone.sh`

## 1. What actually ran under Quarto 1

- Scratch worktree of `external-sources/quarto-cli` at tag v1.11.6 (`version.txt` = 1.11.6, detached), with `package/dist` symlinked to the main checkout's (deno 2.7.14, pandoc 3.10; `configuration` pins `PANDOC=3.10`, so this matches).
- Command per document (no vendored filters overlaid, so pure Q1 behavior):
  `cd <wt>/tests && PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH QUARTO_TESTS_NO_CONFIG=1 ./run-tests.sh docs/smoke-all/<path>.qmd`
- Which binary ran: `quarto` on PATH (99.9.9, /Users/gordon/bin/quarto) was NOT used. `run-tests.sh` runs `deno test smoke/smoke-all.test.ts`, which calls `src/quarto.ts` of the worktree in-process (stack traces show `<wt>/src/command/render/render-files.ts` and `<wt>/tests/quarto-cmd.ts:415 runDevQuarto`), with `QUARTO_SHARE_PATH=<wt>/src/resources`. So the engine under test is Q1 1.11.6 source + pandoc 3.10 + TeX Live 2025 (LuaHBTeX 1.22.0), pdftotext 25.03.0, veraPDF 1.28.2, rsvg-convert present, R 4.3.2 present but without knitr/rmarkdown, no `jupyter`/matplotlib, Julia present but QuartoNotebookRunner version conflict.
- The scratch worktree was removed at the end with `git worktree remove --force` (see section 8).

## 2. Survey counts (computed on tracked files of v1.11.6)

- `tests/docs/smoke-all`: 1491 tracked `.qmd` files.
- Documents that reference a TeX format (`pdf`, `latex`, `beamer`, `latex-smart`, `beamer-smart`, `latex+without`, `beamer+without`) either in `format:` or as a `_quarto: tests:` key: **206** (the brief said ~207).
  - 61 of those carry only `noErrors`/`printsMessage`/`shouldError` or nothing (render-only smoke).
  - 145 carry at least one content predicate.
- Content predicates on TeX-format test keys (docs, not occurrences):
  - `ensureFileRegexMatches` on `latex:`/`beamer:` keys (checks the `.tex`): **83 docs** (this is the most-used LaTeX predicate; the brief did not list it as dominant).
  - `ensureLatexFileRegexMatches` (key `pdf:`/`beamer:`, needs `keep-tex`): **62 docs / 63 lines**.
  - `ensurePdfRegexMatches` on a LaTeX PDF: **3 docs** (all `article-layout/margin-citations/citation-margin-{biblatex,citeproc,natbib}.qmd`). Overall the predicate has 93 docs, but 90 of them are Typst PDFs (`typst/**` plus four issue docs and `tufte-typst-sidenote-orphans`).
  - `ensurePdfTextPositions`: 87 docs, ALL Typst (76 under `typst/margin-layout`). Zero LaTeX docs use it.
  - `ensurePdfMetadata`: 1 doc, Typst (`typst/pandoc-template-features.qmd`).
  - `fileExists`: 1 doc (`2023/01/17/online-image-mediabag.qmd`, pdf, network).
  - `printsMessage`: 12 docs; `noErrors`: 39 docs.
- Consequence: the brief's "ensurePdfRegexMatches ~90 / ensurePdfTextPositions ~89" are overwhelmingly Typst. Real LaTeX regression value is in the `.tex` text predicates; PDF-level checks for LaTeX are close to nonexistent in Q1 (I added some, section 4).
- Other tests: `tests/smoke/render/render-pdf*.test.ts` and `docs/latexmk` are render-only (no content predicates), except `render-pdf-svg-conversion` (3 `.tex` checks), `render-pdf-standard-env` (env var `QUARTO_PDF_STANDARD`, `.tex` check), `render-verapdf` (env var `QUARTO_VERAPDF`, two `printsMessage`), `render-latex-output` (2 `.tex` regex checks), `render-text-highlighting.ts` (not named `*.test.ts`, so Q1's runner never executes it; see below).

## 3. Chosen documents (62) and results

Selection: spread across features, favoring docs with substantial predicates (see manifest.md for each document's test keys, predicate counts, TeX/tool needs and result). Counts of the 62 chosen docs by feature (computed from manifest.json): floats-crossrefs 15, callouts 3, tables 5, citations 3, margin-sidenotes 6 (includes the 3 margin-citations docs), code-annotations 4, listings-highlighting 4, landscape 1, pdf-standard 8, fonts 1, svg 2, beamer 3, metadata-keys 5, other 2.

Needs a TeX engine (pdf/beamer key) vs `format: latex` only: of all 96 corpus docs, 51 need a TeX engine and 45 do not (`latex` key only, ~0.3 s each).

Result: **87 RUN-PASS, 9 RUN-FAIL, 0 NOT-RUN** across the 96 documents (62 chosen + 34 new). All 9 failures are environment problems, not Q1 logic failures:

| document | reason |
|---|---|
| `latex/table-captions-bottom.qmd` | R: knitr/rmarkdown not installed (R-flagged) |
| `article-layout/tables/compute-table-margin.qmd` | R: knitr/rmarkdown not installed |
| `crossrefs/float/latex/latex-longtable-fixup-no-cap-no-crossref.qmd` | R: knitr/rmarkdown not installed |
| `2023/11/02/7262.qmd` | R: knitr/rmarkdown not installed |
| `crossrefs/float/latex/latex-margin-figure.qmd` | Jupyter: `ModuleNotFoundError: matplotlib` |
| `2023/01/03/code-annote-latex.qmd` | Julia: QuartoNotebookRunner@0.18.6 vs project compat 0.18.2 |
| `citations/biblatex-refs-position.qmd` | `--to latex` leg passes (1 passed); `--to pdf` leg fails because TinyTeX's `biber` cannot run ("usage: lipo", "maximum number of runs (9) reached") |
| `article-layout/margin-citations/citation-margin-biblatex.qmd` | same biber failure; reference list missing from the PDF ("Required match /Borges/ is missing") |
| `2026/02/12/mermaid-multi-diagram.qmd` | mermaid via headless chrome hung for 356 s; I killed it |

R/Jupyter/Julia docs are kept in the corpus and flagged, as requested. Note a biber-based doc therefore cannot be a green TeX baseline on this machine; its `.tex` leg is fine.

Other observations from the runs:
- `conditional-content/when-format.qmd` runs 18 formats in one invocation and passes (18 passed).
- `pdf-standard/*` docs run veraPDF validation through Q1 (`printsMessage` WARN "PDF validation failed for ua-2" in several); veraPDF 1.28.2 is installed and the docs pass.
- `xelatex` cannot find "Latin Modern Roman" by system font name on this TinyTeX (fontspec error); `lualatex` can. My fonts doc uses lualatex for that reason.
- `smoke/render/render-pdf.test.ts` and `render-pdf-chunks.ts`: NOT-RUN on purpose. `render-pdf.test.ts` calls `removePackage` (tlmgr) on `fontawesome5`, `makeindex`, `sansmath`, `xindy`, `hyphen-portuguese`, `epstopdf`, which would modify the user's TinyTeX; the chunk test also needs R.

## 4. New documents (34): `$C/new-docs/q2-latex/`

All 34 are RUN-PASS under Q1 1.11.6 (so each predicate was observed to match real Q1 output, not guessed). Weak/absent coverage found in Q1 and the doc that fills it (the 27 authored ones are `*-latex.qmd`; 7 more are ports of `smoke/render` tests under `ported/`):

| gap in Q1 (no or near-no LaTeX predicate) | new document | key | predicate |
|---|---|---|---|
| callouts (tcolorbox output, titles, icons, simple appearance) | `callouts-latex.qmd` | latex | FileRx |
| callouts in a compiled PDF | `pdf-callouts-latex.qmd` | pdf | LatexFileRx, PdfRx |
| TOC, `toc-depth`, `toc-title`, `lof`, `lot`, numbered/unnumbered sections, crossrefs to section/figure/table | `toc-lists-latex.qmd` | latex | FileRx |
| footnotes (inline, reference, in table) | `footnotes-latex.qmd` | latex | FileRx |
| title block (title, subtitle, authors, date, abstract, `pdftitle`/`pdfauthor`) | `title-block-latex.qmd` | latex | FileRx |
| `documentclass`, `classoption`, `papersize`, `geometry`, `fontsize`, `linestretch` | `class-geometry-latex.qmd` | latex | FileRx |
| links and `colorlinks` hypersetup | `hyperlinks-latex.qmd` | latex | FileRx |
| lists, task lists, description lists, quotes, line blocks | `lists-quotes-latex.qmd` | latex | FileRx |
| default skylighting output, `codelisting`, verbatim | `code-blocks-latex.qmd` | latex | FileRx |
| `syntax-highlighting: idiomatic` (listings) with a captioned listing | `code-listings-package-latex.qmd` | latex | FileRx |
| image width/height/alt/align attributes | `images-latex.qmd` | latex | FileRx |
| subfigures (layout-ncol, minipage/subcaption) | `subfigures-latex.qmd` | latex | FileRx |
| `lang: de` (babel, translated figure/contents names) | `lang-babel-latex.qmd` | latex | FileRx |
| `include-in-header/before-body/after-body` | `includes-latex.qmd` | latex | FileRx |
| equations with `{#eq-}` and `@eq-` | `math-latex.qmd` | latex | FileRx |
| pipe tables: alignment, `tbl-colwidths`, captions/labels | `tables-latex.qmd` | latex | FileRx |
| headings, `.unnumbered`, `{{< pagebreak >}}`, raw latex block/inline, `content-visible` | `headings-latex.qmd` | latex | FileRx |
| margin content (`reference-location: margin`, `.column-margin`, margin figure) | `margin-latex.qmd` | latex | FileRx |
| beamer frames, columns, notes, titlepage (also checks the PDF text, and that notes are not in the PDF) | `beamer-frames-latex.qmd` | beamer | LatexFileRx, PdfRx, noErrors |
| LaTeX PDF text: title, TOC, numbered headings, captions, footnote, resolved crossrefs, no `??` | `pdf-text-latex.qmd` | pdf | LatexFileRx, PdfRx |
| LaTeX PDF Info dictionary | `pdf-metadata-latex.qmd` | pdf | `ensurePdfMetadata` (first LaTeX use), LatexFileRx |
| LaTeX PDF text positions (untagged, via `role: Decoration`) | `pdf-positions-latex.qmd` | pdf | `ensurePdfTextPositions` (first LaTeX use) |
| LaTeX PDF text positions on a tagged PDF (`pdf-standard: ua-2`) | `pdf-tagged-positions-latex.qmd` | pdf | `ensurePdfTextPositions`, LatexFileRx |
| fonts via lualatex (`mainfont`, `sansfont`, `monofont`) | `pdf-engines-fonts-latex.qmd` | pdf | LatexFileRx, PdfRx |
| makeidx index end to end (`\index`, `\printindex`) | `pdf-index-latex.qmd` | pdf | LatexFileRx, PdfRx |
| citeproc bibliography in a PDF (reference list text) | `pdf-citations-latex.qmd` + `refs.bib` | pdf | LatexFileRx, PdfRx |
| landscape in a compiled PDF | `pdf-landscape-latex.qmd` | pdf | LatexFileRx, PdfRx |

`ported/` (from the `smoke/render` tests, converted to smoke-all style so q2 can run them the same way): `captionless-margin-image.qmd`, `figure-div.qmd` (render-latex-output.test.ts); `highlight-github-pdf.qmd`, `highlight-vimdark-pdf.qmd` (render-text-highlighting.ts); `svg-with-rsvg/`, `svg-with-rsvg-with-pdf/`, `svg-without-rsvg-no-pdf/` (render-pdf-svg-conversion.test.ts).

Findings while authoring:
- `render-text-highlighting.ts` is stale and never runs in Q1 CI (name lacks `.test.ts`). Its github-pdf expectation `begin{tcolorbox}` is false in 1.11.6 (the github style has no background; `\newenvironment{Shaded}{}{}`), and 5 of its 7 cases (the HTML ones) fail when run by hand. My `highlight-github-pdf.qmd` encodes the observed Q1 behavior with a comment saying so.
- `listings: true` no longer switches to the listings package in 1.11.6; use `syntax-highlighting: idiomatic` (Q1's own `latex/syntax-highlighting/idiomatic.qmd` does).
- `ensurePdfTextPositions` on an untagged LaTeX PDF works only with `role: Decoration` (or `Page`). With `pdf-standard: ua-2` the PDF is tagged, but headings come back as role `P` (an assertion `role: H1` fails: "expected H1, got P"). The Q1 module header says LaTeX is "not yet working"; that comment is out of date for tagged output, but heading roles are not H1.
- A `beamer:` test key renders a PDF, so content checks on beamer need `keep-tex: true` plus `ensureLatexFileRegexMatches` (plus `ensurePdfRegexMatches` for text); plain `ensureFileRegexMatches` would grep PDF bytes. (Some Q1 beamer docs set `output-ext: tex` instead.)
- Still weak or untested in Q1 and not covered by me: `\verapdf` content (only via `printsMessage`), `latexmk` package auto-install/retry logic (only render-only tests, destructive), CJK/xeCJK, `bibliographystyle` natbib options, `block-headings`, `crossref` custom labels in PDF text, `fig-pos`/`tbl-pos` values in PDF layout, page-count/page-size assertions (no predicate exists for page size; landscape cannot be asserted from the PDF).

## 5. Predicate kinds q2 needs, with Q1 implementation locations

Paths are relative to the quarto-cli tree (v1.11.6). q2 already has `file_regex`, `pdf_regex`, `pdf_text_position`, `pdf_metadata`, `typst_file_regex`, `html_elements`, `css_regex`, `file_exists`, `no_errors`, `prints_message`, `should_error`.

Needed beyond the existing set:

1. **`latex_file_regex`** (Q1 `ensureLatexFileRegexMatches`): NEW. Impl `tests/verify.ts:824-832`, delegating to `verifyKeepFileRegexMatches("pdf","tex")` at `tests/verify.ts:791-812`. Semantics: runs on the kept intermediate `.tex` (the output path with `.pdf` replaced by `.tex`, taken from the input file's directory when `inputFile` is passed), reads it with the shared `regexChecker`, then deletes it unless `QUARTO_TEST_KEEP_OUTPUTS` is set. Precondition at `tests/smoke/smoke-all.test.ts:330-333` (error "requires setting 'keep-tex: true'" unless `metadata.format.pdf.keep-tex` or top-level `keep-tex`), and the input-path logic at `smoke-all.test.ts:341-359`. Used with test keys `pdf:` (46 new+chosen docs) and `beamer:`. q2 equivalent: a regex check on the kept `.tex` sibling of the source, with the same keep-tex precondition (or q2 can fold the precondition away if it always keeps `.tex`).
2. **`file_regex` on the `.tex` of a `format: latex` render** (Q1 `ensureFileRegexMatches` under key `latex:`): q2 has `file_regex`; no new kind, but 83 Q1 docs use this form, and the test key `latex` must render `--to latex` without a TeX engine. Impl `tests/verify.ts:651-658` (`verifyFileRegexMatches` 625-649, `regexChecker` 606-623); dispatch `smoke-all.test.ts:324-361`. Regex semantics: strings compile to `new RegExp(s, "m")` (multiline only); value is `[matches[], noMatches[]?]`; ALL required matches and ALL illegal matches are asserted; first failure throws (`regexChecker`), unlike `ensurePdfRegexMatches` which collects every failure.
3. **Format-variant keys** `latex-smart`, `beamer-smart`, `latex+without`, `beamer+without` (extension toggles on the target format; used by `2025/12/09/13775-*-variants.qmd`): the dispatcher uses the test key as the `--to` format string (`smoke-all.test.ts:233-360`). q2 needs the equivalent: format string with `+ext`/`-ext` modifiers as a test key. `beamer` as a test key renders a PDF.
4. **`pdf_regex`** (`ensurePdfRegexMatches`): `tests/verify.ts:835-872`; shells out to `pdftotext <file> -` and applies "m"-flag regexes (so `^`/`$` are per line), collecting all mismatches. Already in q2; LaTeX PDFs need the same text-extraction behavior (TOC dots, `Table of contents` default title under lualatex).
5. **`pdf_text_position`** (`ensurePdfTextPositions`): `tests/verify-pdf-text-position.ts:556` (re-export `tests/verify.ts:1365`); schema at `verify-pdf-text-position.ts:57-120`: relations `leftOf/rightOf/above/below` (with `byMin/byMax`), `leftAligned/rightAligned/topAligned/bottomAligned` (with `tolerance`), tag-only; selectors `{text, role, page, edge, granularity}`; roles `Decoration` and `Page` bypass the structure tree. Needed for LaTeX only via `Decoration`/`Page` (untagged) or tagged ua PDFs; no existing Q1 LaTeX doc uses it.
6. **`pdf_metadata`** (`ensurePdfMetadata`): `tests/verify-pdf-metadata.ts:87` (re-export `verify.ts:1367`); fields title, author, subject, keywords (string/regex/array, case-insensitive contains), creator, producer, creationDate, modDate, read via pdfjs `getMetadata().info`.
7. **`prints_message`** (`printsMessage`): `tests/verify.ts:182-205`; `{level: DEBUG|INFO|WARN|ERROR, regex, negate?}`; dispatch accepts a single object or an array (`smoke-all.test.ts:314-318`). Used with `pdf:`/`latex:`/`beamer:` keys (12 docs) for SVG-conversion INFO, PDF validation WARN, smart-extension messages.
8. **`no_errors`** (`noErrors`): `tests/verify.ts:121-134` (`checkErrors` at 107). **`noErrorsOrWarnings`**: `verify.ts:151-180`, the implicit default when a doc has no `_quarto: tests` (`smoke-all.test.ts:484`), and the default for each format that lists `noErrorsOrWarnings`. **`file_exists`** (`fileExists`): `verify.ts:228`, dispatch `smoke-all.test.ts:273-286` (relative to the output dir or `supportPath`). **`should_error`**: `verify.ts:136`, dispatch `smoke-all.test.ts:259-261`.
9. **Run gating**: `_quarto: tests: run: {skip, ci, not_os, os}` handled by `skipTest` at `tests/smoke/smoke-all.test.ts:107-137` (used by `pdf-standard/pdfa-2b.qmd` with `not_os`). q2 should honor or ignore these keys deliberately.
10. **Environment-driven cases that smoke-all cannot express** (from `smoke/render/*.test.ts`): `QUARTO_PDF_STANDARD=ua-2` (`render-pdf-standard-env.test.ts`) and `QUARTO_VERAPDF=<path>` (`render-verapdf.test.ts`); both passed under Q1. If q2 wants them, the test harness needs a per-document `env:` option (in Q1 it is a `testRender` option, `tests/smoke/render/render.ts`).

Not needed by the chosen set: `ensureHtmlElements`, `ensureCssRegexMatches`, docx/pptx/jats/epub predicates, `ensureSnapshotMatches`, `shouldError` (no latex doc uses it). No document uses verapdf as its own predicate kind; validation is observable only through `printsMessage`.

## 6. Notable semantics q2 must reproduce for the corpus to pass

- Most `latex:` docs assert exact Q1/Pandoc LaTeX text, for example `\caption{\label{fig-1}...}`, `\begin{longtable}` fixups, `\pandocbounded{\includegraphics[keepaspectratio]{...}}`, `\marginnote`/`\sidenote`, `tcolorbox` callouts with `quarto-callout-*-color`, `\DocumentMetadata{pdfstandard=...,tagging=on}`, `\usepackage{pdflscape}`/`\begin{landscape}`, `\newfloat{codelisting}`. They are a de facto spec of Q1's LaTeX template and Lua filter output; whitespace is matched with `\s+`/`\s*` only where the author wrote it, so line wrapping matters.
- Doc dependency notes for corpus runs: `refs.bib`/`ref.bib` next to the doc; `img/elephant.jpg`; per-doc `_extensions/` for `compute-table-margin.qmd`; Lua filters such as `14553`-style docs use inline front matter only.

## 7. How to rerun a document yourself

```
cd /Users/gordon/src/q2/external-sources/quarto-cli
git worktree add --detach <scratch>/q1 v1.11.6
ln -s /Users/gordon/src/q2/external-sources/quarto-cli/package/dist <scratch>/q1/package/dist
cp -R $C/new-docs/q2-latex <scratch>/q1/tests/docs/smoke-all/        # new docs
cd <scratch>/q1/tests
PATH=/Users/gordon/Library/TinyTeX/bin/universal-darwin:$PATH QUARTO_TESTS_NO_CONFIG=1 ./run-tests.sh docs/smoke-all/q2-latex/callouts-latex.qmd
```
`-k` keeps the generated `.tex`/`.pdf`. A harmless `.venv/bin/activate` missing warning appears.

## 8. Cleanup

The scratch worktree `$C/q1` was removed with `git worktree remove --force` (after unlinking the `package/dist` symlink, which points to the main checkout's build artifacts and was not touched). Nothing under `/Users/gordon/src/q2` (the q2 repo or `external-sources/`) was edited. The main quarto-cli checkout shows no changes from this work (the worktree was the only thing added, and it is gone).
