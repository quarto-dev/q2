---
title: 'LaTeX fix plan: author metadata, before/after-body includes and the brand shortcode'
date: 2026-12-05
description: 'pdfauthor for an author list, include-before-body and include-after-body for the TeX family, and the brand shortcode; owns four expected-failure documents.'
status: open  # a fix plan written by plan 3.6 of the LaTeX test audit; nothing is fixed yet
---

Written by plan [3.6](2026-12-04-latex-test-audit-epic/03.6-fix-plans.md) of the [LaTeX test audit epic](2026-12-04-latex-test-audit-epic.md). All fix plans: [overview](2026-12-05-latex-fix-plans-overview.md). **Reopens** TeX epic plan [3.3](2026-11-18-tex-output-epic/03.3-tex-format-defaults-and-params.md) (format defaults; the tag text says "plan 3.3") and the include handling of audit plan [3.2](2026-12-04-latex-test-audit-epic/03.2-split-bundled-expect-fail-documents.md) (recorded in its Details; no plan owned it). Related strand: `bd-xq04dzru` (author list and `pdfauthor`).

## Overview

Three independent defects.

1. **`pdfauthor` has no separator.** With `author: [Ada Lovelace, Charles Babbage]` the `.tex` has `pdfauthor={Ada LovelaceCharles Babbage}`; Quarto 1 writes `Ada Lovelace; Charles Babbage`. The template line is `pdfauthor={$author-meta$}` (`src/resources/formats/pdf/pandoc/hypersetup.latex:10` in Quarto 1). The visible `\author{Ada Lovelace \and Charles Babbage}` is right. **The strand text and two of the tags are partly stale**: `\author{}` is no longer empty (checked 2026-12-05 for a string author, a list of strings and a list of maps), so only the `pdfauthor` separator remains. `pdf-text-latex-xfail`'s author part is stale for the same reason; that document moved to the [cross-reference plan](2026-12-05-latex-fix-crossref-form.md). Cause not determined: `author-meta` is not built anywhere in Quarto 1's TypeScript or filters (searched `src/resources/filters`, `src/format`, `src/command`, `src/core`), so it comes from Pandoc's writer, and q2 hands Pandoc the authors in a different shape from Quarto 1's. Phase 0 compares the two Pandoc inputs.
2. **`include-before-body` and `include-after-body` are not forwarded** for the TeX family. The `.tex` has `\usepackage{INHEADER_PKG}` (the `include-in-header` path works) but neither `\INBEFORE_MARK` nor `\INAFTER_MARK`. The TeX target folds `include-in-header` and `header-includes` into metadata because Pandoc drops `--include-in-header` for LaTeX (`crates/quarto-core/src/pandoc_target/tex.rs:259-330`, `fold_header_includes`); nothing does the equivalent for the body slots. Quarto 1 collects the three kinds of file in `src/command/render/filters.ts:268-284` and passes them to Pandoc.
3. **The `brand` shortcode is unknown** (`Q-16-3`, "Shortcode `brand` is not recognized"). It is **not LaTeX-specific**: the same document rendered to HTML warns identically. Quarto 1's handler is `src/resources/filters/quarto-pre/shortcodes-handlers.lua:106` (`handle_brand`). Quarto 1 has no LaTeX-specific Brand YAML code (the audit searched `format-pdf.ts` and the filters; the DeepWiki outline's claim of a LaTeX brand color injection was not found), so the only brand behavior the LaTeX tier can test is this shortcode. Expected values were measured on Quarto 1 v1.11.9: `\#aa3322`, with `_` escaped in markers.

## Failing documents (the first-phase tests)

Paths are relative to `crates/quarto/tests/smoke-all/tex/`. All pass on Quarto 1 v1.11.9 (audit plan 3.5).

- `new/pdf-metadata-latex-xfail.qmd` (`pdf`): the Info dictionary author reads `Ada Lovelace; Charles Babbage`.
- `new/title-block-latex-xfail.qmd`: `pdfauthor={Ada Lovelace; Charles Babbage}` from author maps.
- `new/includes-latex-xfail.qmd`: the before-body and after-body marks appear in the `.tex`, in order.
- `new/brand/brand-latex-xfail.qmd`: the shortcode resolves to `\#aa3322` for `primary` and for a named color.

## Checklist

### Phase 0: diagnose

- [ ] For the author list, run Pandoc by hand on the JSON q2 sends and on what Quarto 1 sends (the JSON is retained on failure; or print it with the stage debug options) and find the difference in the `author` metadata that changes `author-meta`.
- [ ] For the includes, find where `include-before-body` and `include-after-body` are read for other Pandoc targets (HTML, Typst) in `pandoc_target/` and say why the TeX target does not take the same path.
- [ ] For the shortcode, find the shortcode registry (the `Q-16-3` site) and check whether a brand epic or plan already owns the shortcode. If so, move this part of the plan there and leave the document owned here only until that plan lands.

### Phase 1: tests first

- [ ] Run the four documents; confirm each fails for the reason above.
- [ ] Unit-test the author-list case at the point phase 0 names, and the include case in `pandoc_target/tex.rs`'s tests (a before-body file and an after-body file land in the body, in order, and a file with an unescaped `%` is passed through verbatim).
- [ ] Recommended new tests (the document-level reviewer's list): an `include-in-header` file whose path is relative to the document (the path-resolution contract in `claude-notes/designs/path-resolution-model.md`), `abstract`, `subtitle`, `date` in the title block, and `pdf-engine` and `mainfont` for `xelatex` (fonts and engines are rated weak).

### Phase 2: fix

- [ ] Fix the `author-meta` separator at the producer phase 0 names.
- [ ] Forward before-body and after-body includes for the TeX family, resolving paths relative to the declaring file (`crate::config_paths::resolve_config_path`; the `config-path-base` lint applies).
- [ ] Implement the `brand` shortcode (or hand this item to the brand plan), for every format.
- [ ] Remove the tags that pass; correct the stale reasons that say `\author{}` is empty.

### Phase 3: gate

- [ ] `cargo clippy -p quarto-core --all-targets -- -D warnings`, `cargo nextest run -p quarto-core`, the tex tier, `cargo xtask verify --skip-hub-build`, `npm run build:wasm`, and `cargo xtask lint`.
- [ ] End to end: `q2 render new/pdf-metadata-latex-xfail.qmd --to pdf`, then `pdfinfo` for the author and `pdftotext` for the title block; render the includes document and read the `.tex`. Record the commands and output.

## Acceptance

The four documents pass without tags (the brand document may move to another plan; if it does, record the new owner in the [overview](2026-12-05-latex-fix-plans-overview.md)); `bd-xq04dzru`'s text is corrected to the `pdfauthor` separator.

## Notes

- Do not open a strand for the stale `\author{}` text; correct `bd-xq04dzru` when the fix lands (Gordon decides).
