# The four review prompts (the LaTeX test-quality audit)

Each prompt goes to one subagent (Sonnet is enough: the task is reading and rubric-following).
All four read `BRIEF.md` in this directory first. Replace `<SCRATCH>` with the directory that holds
`BRIEF.md`, `docs.json` and the DeepWiki outline, and write the output JSON next to them.

## floats

Read `<SCRATCH>/BRIEF.md` and follow it. Your group is "floats": DeepWiki features 1 (cross-refs
floats/figures/tables/listings), 2 (equation cross-refs), 3 (theorems), 4 (proofs/remarks/solutions),
9 (caption location), 10 (panel layouts / subfigures), 20 (fig-align), 21 (caption footnote extraction),
22 (longtable counter fix), 23 (table sidenote handling). Also assess features Quarto 1 has that DeepWiki
missed within this area (for example fig-pos, tbl-colwidths, custom float types, cross-ref prefixes like
Figure~\ref) as extra entries with deepwiki_no null. Write output to `<SCRATCH>/group-floats.json`.

## code-callouts

Read `<SCRATCH>/BRIEF.md` and follow it. Your group is "code-callouts": DeepWiki features 5 (callouts,
including appearance variants and crossref-able callouts), 12 (landscape pages), 13 (code annotations),
14 (code filename), 18 (code-block-border-left / code-block-bg), 19 (ANSI colors in code output). Also
assess syntax highlighting (highlight-style, listings package, syntax-highlighting: idiomatic/none) and
executable code cell output (echo/eval/output options, cell output rendering in LaTeX), which DeepWiki did
not list, as extra entries with deepwiki_no null. Write output to `<SCRATCH>/group-code-callouts.json`.

## margin-citations-layout

Read `<SCRATCH>/BRIEF.md` and follow it. Your group is "margin-citations-layout": DeepWiki features 6
(margin content .column-margin/.aside), 6b (reference-location: margin), 7 (full-width/wide columns:
column-screen, column-page, *-inset, body-outset), 8 (margin figures and tables), 11 (margin citations,
citation-location: margin), 15 (panel tabsets). Also assess bibliography/citation handling for LaTeX
generally (citeproc, natbib, biblatex, cite-method, bibliography placement, refs-location) and Beamer,
which DeepWiki did not list, as extra entries with deepwiki_no null. Write output to
`<SCRATCH>/group-margin-citations.json`.

## document-level

Read `<SCRATCH>/BRIEF.md` and follow it. Your group is "document-level": DeepWiki features 16
(number-sections / number-depth), 17 (heading level auto-shift), 24 (pdf-standard: PDF/A, PDF/UA,
pdf-version), 25 (KOMA-Script class defaults), 26 (Brand YAML integration for LaTeX). Also assess, as
extra entries with deepwiki_no null: list of figures / list of tables (lof, lot; the DeepWiki follow-up on
these returned nothing), table of contents and toc options, title block / author / date / abstract
metadata, PDF metadata, fonts and engines (pdf-engine, mainfont, tectonic, xelatex), document
class/geometry, includes (include-in-header etc.), hyperlinks, language/babel, images and SVG,
lists/quotes, tables (colspan, rowspan, column widths), math, conditional content (when-format) and raw
LaTeX blocks, index. Group the extras sensibly rather than one entry per document. Write output to
`<SCRATCH>/group-document.json`.
