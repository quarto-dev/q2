---
title: 'LaTeX fix plans: overview and ownership'
date: 2026-12-05
description: 'The nine fix plans and one follow-up plan written by plan 3.6 of the LaTeX test audit and revised after the first, second and third plan reviews, with the owner of every expected-failure document, the shared gate, the order to run them in, and the decisions made.'
status: open  # plans only; nothing is fixed
---

Written by plan [3.6](2026-12-04-latex-test-audit-epic/03.6-fix-plans.md) of the [LaTeX test audit epic](2026-12-04-latex-test-audit-epic.md), and revised on 2026-12-05 after the [first review](../research/2026-12-05-latex-fix-plan-review.md) again after the [second review](../research/2026-12-05-latex-fix-plan-review-2.md), and on 2026-12-06 after the [third review](../research/2026-12-06-latex-fix-plan-review-3.md), whose findings and decisions every plan now carries. On 2026-12-05 the tex tier had 221 documents: 149 pass, 61 expected failures, 11 skipped, 0 failed. Every one of the 61 tagged documents has exactly one owner. The audit made no fix, opened no strand for the plans, and pushed nothing.

## Plan files after the 2026-12-06 cut

The ten fix plans below were cut finer on 2026-12-06 so that every dependency runs from the end of one plan to the beginning of another, and the plan files now live in [2026-12-05-latex-fix-plans-epic/](2026-12-05-latex-fix-plans-epic/index.md) (17 plans in five blocks, with front matter for `/epic-lanes`). The table below keeps the original grouping, with each row linking to the plan that now holds most of it: the cross-reference row is plans 1.1 (classifier arms), 1.2 (shim form), and 1.3 (join and close); the float row is 2.1 to 2.4; the margin row is 3.1 (citations) and 3.2 (margin table), with the table-cell footnote expectation in 5.1; the book row is 4.1 and 4.2; the harness and images rows are 5.1, and the harness's later work is the closeout 5.2. The ownership table's owner column still uses the original plan names.

## The plans

| Plan | Documents | Reopens | Depends on |
|---|---:|---|---|
| [Cross-reference form (bd-7sv0izmz)](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | 23 | TeX 4.2 | nothing |
| [Book projects (bd-lpqbea8c)](2026-12-05-latex-fix-plans-epic/04.1-book-latex-pdf-render.md) | 3 | TeX D2, D3; audit 3.8 | cross-reference form (chapter references) |
| [Float and table options](2026-12-05-latex-fix-plans-epic/02.2-float-caption-and-subfloat.md) | 8 | TeX 3.3, 4.2 | cross-reference form (the `RawBlock` classifier, for the kable caption) |
| [Margin citations, margin tables, table footnotes](2026-12-05-latex-fix-plans-epic/03.1-margin-citeproc.md) | 4 | TeX 4.4, 3.7 (reverses D42; `Q-28-9` retired) | cross-reference form, for one assertion of `compute-table-margin` |
| [Syntax highlighting and code listings](2026-12-05-latex-fix-plans-epic/03.3-code-highlighting.md) | 7 | TeX 4.5, 3.3, 4.2 | cross-reference form, for one assertion of `code-listings-package` |
| [Author metadata and body includes](2026-12-05-latex-fix-plans-epic/03.4-metadata-includes.md) (the file name keeps "brand"; the brand part left) | 3 | TeX 3.3; audit 3.2 | nothing |
| [Format variants and modifiers](2026-12-05-latex-fix-plans-epic/03.5-format-modifiers.md) | 2 | TeX 2.2 | nothing (touches many readers; land it early) |
| [pdf-standard messages, image alt text, PDF/UA](2026-12-05-latex-fix-plans-epic/03.6-pdf-standard-accessibility.md) | 5 | TeX 3.6 | nothing (its Typst equation alt edit is in the shim, which the cross-reference plan also edits; land after it or rebase) |
| [Image options and SVG messages](2026-12-05-latex-fix-plans-epic/05.1-harness-and-test-only-fixes.md) | 3 | TeX 4.2, 3.8 | nothing (test-file edits only; the SVG messages stay warnings) |
| [Harness divergences and test gaps](2026-12-05-latex-fix-plans-epic/05.1-harness-and-test-only-fixes.md) | 1 | audit 3.5, 3.7 | cross-reference form, for one assertion of `latex-float-5` (the bold `?@fig-elephant1`); the `noErrors` edit and the tag do not wait |
| Brand shortcode: strand `bd-qnylgu69`, no plan file | 1 | audit 3.2 | nothing; out of scope for the LaTeX audit |
| veraPDF validation: strand `bd-ejvwhtiz`, no plan file | 1 | TeX D2 | nothing; deferred, out of scope for the LaTeX audit |

Order: the cross-reference plan first (it changes six golden snapshots, builds the `RawBlock` and linked-image classifier arms, extracts the shared float helper, changes some HTML output, and touches the most documents). Then the float plan (it rebases `convert_div` onto the helper, puts the subfloat copy in it, and ports the kable fixups into the `RawBlock` arm last). The pdf-standard plan has no dependency beyond avoiding a textual conflict in the shim and the shim README; it can run in parallel and rebase. The book plan needs the cross-reference plan only for its chapter-reference fixtures. The margin and code plans finish their dependent assertions after the cross-reference plan, and the code plan regenerates three goldens that the cross-reference plan also changes, so land them in that order. The float and code plans both add keys to `TexFilterParamsContributor`: land one and rebase the other. The harness plan owns two code items (the `Verapdf` tool and `latex-float-5`'s `noErrors`) and one assertion that waits for the cross-reference plan. The docx books epic merges to main first and edits `crossref_index.rs`; rebase on it before touching that file.

## Owner of every expected-failure document

Paths are relative to `crates/quarto/tests/smoke-all/tex/`. The current tag names a TeX-epic plan or this audit's plan 3.6; retag in the commit that fixes the document. The machine-readable form is `claude-notes/research/2026-12-04-latex-test-audit/data/fix-plan-ownership.json`, checked by `python3 -I scripts/fix_plan_ownership.py` in that directory (it fails when a tagged document has no owner or two). The "Also needs" column names a second fix that must land before the document passes, so a green run of its owner does not mean it passes.

| Document | Owner | Also needs | Tag now |
|---|---|---|---|
| `new/callout-crossref-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 4.2 |
| `new/hyperlinks-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 4.2 |
| `new/lang-babel-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | the language prefix (inside the plan) | plan 4.2 |
| `new/math-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 4.2 |
| `new/pdf-crossref-section-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 3.6 |
| `new/pdf-theorem-ref-number-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 3.6 |
| `new/ported/figure-div-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 4.2 |
| `new/subfigures-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 4.2 |
| `new/tables-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 4.2 |
| `new/theorems-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 3.6 |
| `new/toc-lists-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 4.2 |
| `q1/2023/11/02/7262-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 4.2 |
| `q1/2024/09/26/issue-10894-3-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | the callout title and `crossref-tip-prefix` (inside the plan) | plan 4.2 |
| `q1/2025/03/31/383-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) (LaTeX twin) | split first; the HTML twin needs its own owner | plan 3.6 |
| `q1/2026/02/04/issue-13992-figure-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 4.2 |
| `q1/2026/02/04/issue-13992-listing-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 4.2 |
| `q1/crossrefs/float/latex/latex-float-1-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 4.2 |
| `q1/crossrefs/float/latex/latex-float-2-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 4.2 |
| `q1/crossrefs/float/latex/latex-float-3-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 4.2 |
| `q1/crossrefs/float/latex/latex-float-4.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | the classifier (inside the plan) | plan 4.2 |
| `q1/crossrefs/float/latex/latex-raw-table-env-1.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | the classifier (inside the plan) | plan 4.2 |
| `q1/crossrefs/float/latex/latex-raw-table-env-2.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | the classifier (inside the plan) | plan 4.2 |
| `new/pdf-text-latex-xfail.qmd` | [crossref-form](2026-12-05-latex-fix-plans-epic/01.2-xref-latex-ref-form.md) | | plan 3.3 |
| `q1/crossrefs/float/latex/latex-float-5.qmd` | [audit-harness](2026-12-05-latex-fix-plans-epic/05.1-harness-and-test-only-fixes.md) | the cross-reference plan, for the positive bold-marker assertion only | plan 4.2 |
| `book/chapters-parts/index.qmd` | [book-projects](2026-12-05-latex-fix-plans-epic/04.1-book-latex-pdf-render.md) | the cross-reference plan | plan 3.6 |
| `book/crossref-bib/index.qmd` | [book-projects](2026-12-05-latex-fix-plans-epic/04.1-book-latex-pdf-render.md) | the cross-reference plan | plan 3.6 |
| `book/pdf-book/index.qmd` | [book-projects](2026-12-05-latex-fix-plans-epic/04.1-book-latex-pdf-render.md) | the cross-reference plan | plan 3.6 |
| `new/fig-env-front-matter-latex-xfail.qmd` | [float-table-options](2026-12-05-latex-fix-plans-epic/02.2-float-caption-and-subfloat.md) | | plan 3.6 |
| `new/fig-pos-front-matter-latex-xfail.qmd` | [float-table-options](2026-12-05-latex-fix-plans-epic/02.2-float-caption-and-subfloat.md) | | plan 3.6 |
| `new/knitr-figure-latex-xfail.qmd` | [float-table-options](2026-12-05-latex-fix-plans-epic/02.2-float-caption-and-subfloat.md) (cell-level `fig-pos`) | | plan 3.6 |
| `q1/2023/03/01/issue-4568-xfail.qmd` | [float-table-options](2026-12-05-latex-fix-plans-epic/02.2-float-caption-and-subfloat.md) | | plan 3.6 |
| `q1/2023/11/21/7655-xfail.qmd` | [float-table-options](2026-12-05-latex-fix-plans-epic/02.2-float-caption-and-subfloat.md) | | plan 3.6 |
| `q1/2023/12/19/7045.qmd` | [float-table-options](2026-12-05-latex-fix-plans-epic/02.2-float-caption-and-subfloat.md) | split first | plan 3.6 |
| `q1/2026/06/30/14575-xfail.qmd` | [float-table-options](2026-12-05-latex-fix-plans-epic/02.2-float-caption-and-subfloat.md) | | plan 3.6 |
| `q1/latex/table-captions-bottom-xfail.qmd` | [float-table-options](2026-12-05-latex-fix-plans-epic/02.2-float-caption-and-subfloat.md) | the cross-reference plan (the `RawBlock` classifier and `@tbl-` references) | plan 4.2 |
| `new/citation-margin-latex-xfail.qmd` | [margin-citations](2026-12-05-latex-fix-plans-epic/03.1-margin-citeproc.md) | | plan 3.6 |
| `new/footnotes-latex-xfail.qmd` | [margin-citations](2026-12-05-latex-fix-plans-epic/03.1-margin-citeproc.md) | the expectation changes to Pandoc's form | plan 4.4 |
| `new/pdf-citation-margin-latex-xfail.qmd` | [margin-citations](2026-12-05-latex-fix-plans-epic/03.1-margin-citeproc.md) | | plan 3.6 |
| `q1/article-layout/tables/compute-table-margin.qmd` | [margin-citations](2026-12-05-latex-fix-plans-epic/03.1-margin-citeproc.md) | the cross-reference plan | plan 4.4 |
| `new/code-blocks-latex.qmd` | [code-highlighting](2026-12-05-latex-fix-plans-epic/03.3-code-highlighting.md) | split first | plan 4.5 |
| `new/code-listings-package-latex-xfail.qmd` | [code-highlighting](2026-12-05-latex-fix-plans-epic/03.3-code-highlighting.md) | the cross-reference plan (`Listing~\ref`); split first | plan 4.2 |
| `new/ported/highlight-vimdark-pdf.qmd` | [code-highlighting](2026-12-05-latex-fix-plans-epic/03.3-code-highlighting.md) | | plan 3.3 |
| `new/syntax-highlighting-none-key-latex-xfail.qmd` | [code-highlighting](2026-12-05-latex-fix-plans-epic/03.3-code-highlighting.md) | | plan 3.6 |
| `new/syntax-highlighting-none-latex-xfail.qmd` | [code-highlighting](2026-12-05-latex-fix-plans-epic/03.3-code-highlighting.md) | | plan 3.6 |
| `q1/2026/02/03/syntax-highlighting-none-code-annotations-xfail.qmd` | [code-highlighting](2026-12-05-latex-fix-plans-epic/03.3-code-highlighting.md) | | plan 4.5 |
| `q1/latex/syntax-highlighting/idiomatic.qmd` | [code-highlighting](2026-12-05-latex-fix-plans-epic/03.3-code-highlighting.md) | | plan 3.3 |
| `new/brand/brand-latex-xfail.qmd` | strand `bd-qnylgu69` | | plan 3.6 |
| `new/includes-latex-xfail.qmd` | [metadata-includes](2026-12-05-latex-fix-plans-epic/03.4-metadata-includes.md) | | plan 3.2 |
| `new/pdf-metadata-latex-xfail.qmd` | [metadata-includes](2026-12-05-latex-fix-plans-epic/03.4-metadata-includes.md) | | plan 3.3 |
| `new/title-block-latex-xfail.qmd` | [metadata-includes](2026-12-05-latex-fix-plans-epic/03.4-metadata-includes.md) | | plan 3.3 |
| `q1/2025/12/09/13775-beamer-variants.qmd` | [format-modifiers](2026-12-05-latex-fix-plans-epic/03.5-format-modifiers.md) | | plan 2.2 |
| `q1/2025/12/09/13775-latex-variants.qmd` | [format-modifiers](2026-12-05-latex-fix-plans-epic/03.5-format-modifiers.md) | | plan 2.2 |
| `q1/pdf-standard/caption-not-alt-ua-xfail.qmd` | [pdf-standard](2026-12-05-latex-fix-plans-epic/03.6-pdf-standard-accessibility.md) | | plan 3.6 |
| `q1/pdf-standard/latex-ua1-filtered-xfail.qmd` | [pdf-standard](2026-12-05-latex-fix-plans-epic/03.6-pdf-standard-accessibility.md) | | plan 3.6 |
| `q1/pdf-standard/latex-unsupported-warning-xfail.qmd` | [pdf-standard](2026-12-05-latex-fix-plans-epic/03.6-pdf-standard-accessibility.md) | | plan 3.6 |
| `q1/pdf-standard/ua-image-alt-text-xfail.qmd` | [pdf-standard](2026-12-05-latex-fix-plans-epic/03.6-pdf-standard-accessibility.md) | a stronger assertion first | plan 3.6 |
| `q1/pdf-standard/ua-math-with-alt-xfail.qmd` | [pdf-standard](2026-12-05-latex-fix-plans-epic/03.6-pdf-standard-accessibility.md) | | plan 3.6 |
| `q1/pdf-standard/ua-missing-title-xfail.qmd` | strand `bd-ejvwhtiz` (veraPDF, deferred) | veraPDF; retag as deferred | D2 |
| `new/images-latex-xfail.qmd` | [images-svg](2026-12-05-latex-fix-plans-epic/05.1-harness-and-test-only-fixes.md) | a whitespace-tolerant regex | plan 4.2 |
| `new/ported/svg-with-rsvg-with-pdf-xfail/index.qmd` | [images-svg](2026-12-05-latex-fix-plans-epic/05.1-harness-and-test-only-fixes.md) | `level: WARN` and `noErrors: default` in the document | plan 3.8 |
| `new/ported/svg-without-rsvg-no-pdf-xfail/index.qmd` | [images-svg](2026-12-05-latex-fix-plans-epic/05.1-harness-and-test-only-fixes.md) | `level: WARN` and `noErrors: default` in the document | plan 3.8 |

Counts by owner: crossref-form 23, float-table-options 8, code-highlighting 7, pdf-standard 5, margin-citations 4, book-projects 3, metadata-includes 3, images-svg 3, format-modifiers 2, audit-harness 1, `bd-qnylgu69` 1, `bd-ejvwhtiz` 1. Total 61.

Documents that need a second fix before they pass have an entry in the "Also needs" column. Three groups:

- **A second fix in another plan:** `compute-table-margin`, `code-listings-package-latex-xfail`, `table-captions-bottom-xfail`, and the three book fixtures all wait for the cross-reference plan.
- **A second fix inside the owning plan:** `lang-babel-latex-xfail`, `issue-10894-3-xfail`, `latex-float-4`, and `latex-raw-table-env-1` and `-2` (the cross-reference plan's own classifier and language prefix).
- **A split first:** `383-xfail`, `7045`, and `code-blocks-latex` mix live and failing assertions, or a LaTeX and an HTML spec, in one document.

## Shared gate

Every plan with a code change runs this block, and lists only its deviations. The gate commands for a crate other than `quarto-core` replace `-p quarto-core` with that crate.

1. `cargo clippy -p quarto-core --all-targets -- -D warnings`.
2. The Windows cross-check (Windows is not in CI): `cargo clippy -p quarto-core --all-targets --target x86_64-pc-windows-msvc -- -D warnings`. Run it for every crate the plan touches. A crate whose build script compiles C for the target may not cross-check; say so in the PR. Cross-checking proves compilation only: flag any test that exercises file locking, line endings, or process signals for a manual Windows run (`.claude/rules/cross-platform.md`).
3. `cargo nextest run -p quarto-core`, and the plan's own filters. Do not pipe `nextest` through `tail`.
4. The tex tier: `SMOKE_FILTER=tex/ cargo nextest run -p quarto -E 'binary(integration) & test(smoke_all::)' --no-capture`, with TinyTeX on `PATH` and the Pandoc version the repo pins (3.13). Engine documents need the environment in `claude-notes/instructions/engine-test-env.md`.
5. `cargo xtask lint`. It is required when a plan edits a vendored directory (`vendored-pandoc-filters`), changes an error message or code (`error-docs-page-missing`, `error-docs-sidebar-unlisted`), reads metadata (`metadata-as-str`, `config-path-base`), or adds a script.
6. WASM: the Pandoc-hybrid path is native-only (`pipeline.rs`, "shells out to a real pandoc"), so a plan whose change lands only in `resources/pandoc-filters`, in the TeX fixup, or in the native TeX route does not alter what the WASM build compiles. Run `cd hub-client && npm run build:wasm` only when a Rust file in the WASM closure changed (`quarto-core`, `pampa`, and `quarto-pandoc-types` are in it). The margin plan changes `pampa` (`citeproc_filter.rs`), which has many dependents: it needs `build:wasm` and the recommended wider `nextest` run. AGENTS.md states the full check as `cargo xtask verify` (or `npm run build:all` from `hub-client/`); `cargo xtask verify --skip-hub-build --skip-hub-tests` plus `build:wasm` is a cheaper local substitute, and the format-modifiers plan needs the full command because the hub client reaches the format parser through the WASM entry points (`npm run test:wasm`).
7. Snapshot changes: report each plan's changed `.snap` files by count, with a summary and any surprise, in the commit message and in the conversation (AGENTS.md). List the files so they can be reviewed before a push.
8. Check every touched file under `claude-notes/` with `q2 render --strict <file>`, and check a plan against the ownership script: `python3 -I scripts/fix_plan_ownership.py` in the audit directory.
9. Remove a closed gap from `docs/guides/formats/pdf/differences-from-quarto-1.qmd` (margin citations at about line 134; book projects are the `### Book projects` section at lines 73-75; veraPDF at about line 136 stays, because it is deferred), and from `docs/guides/authoring/migrating-markdown.qmd` only when the difference is in qmd syntax.
10. End to end through the real binary: `q2 render <doc> --to pdf` (or `--to latex`), read the output, and record the invocation, a snippet, and a note that it was inspected.

A workspace-wide `cargo nextest run --workspace` (about three minutes) is recommended in the pre-push summary when a plan changes a crate with downstream dependents; Gordon decides.

## Decided on 2026-12-05 and on 2026-12-06

- **Cross-reference producer:** the Lua shim (`route_crossref_resolved_ref`), not `render_resolved_ref`.
- **The `RawBlock` classifier:** the cross-reference plan builds it, and the float plan depends on it.
- **Numbering:** LaTeX and Typst own their numbering; q2's computed numbers no longer appear in a TeX reference.
- **Format-name parsing:** Quarto 1's order (whole name first, then the extension fallback), with one parser for every caller.
- **`author-meta` (reversed after the second review):** keep `authors_normalize.rs` and the list unchanged for every format, and join it in the vendored `hypersetup.latex` (`$for(author-meta)$$author-meta$$sep$; $endfor$`), for both the latex and the beamer template. A local render passed `title-block-latex-xfail`'s assertion, and Pandoc's `$for` treats a string as a one-element list, so Quarto 1's string shape still works. The earlier "HTML only, do not edit the template" decision is dropped: it could not pass author maps and changed a Typst golden. The edit needs both `.sha256` manifests and the README "Ours vs. pinned" entries updated (see the [metadata plan](2026-12-05-latex-fix-plans-epic/03.4-metadata-includes.md)).
- **Brand shortcode:** out of the LaTeX plans. `bd-qnylgu69` is now a P1 `feature` that owns `brand-latex-xfail`.
- **Table-cell footnote form:** accept Pandoc's `\footnotemark` and `\footnotetext` (a Pandoc 3.12 change); do not post-process. The `footnotes-latex-xfail` expectation changes. (This and the next two follow the review's recommendations; Gordon asked to settle all open decisions on 2026-12-05, and the plans carry them. Say if one should flip.)
- **LaTeX `--wrap`:** keep Pandoc's default (Quarto 1 passes none for LaTeX); make the `images-latex-xfail` regex whitespace-tolerant.
- **Unsupported-standard warning:** adopt Quarto 1's per-standard wording, with the user's original spelling, for LaTeX and Typst.
- **veraPDF (D2): deferred** to `bd-ejvwhtiz` (Gordon, definitely). `ua-missing-title-xfail` is owned by that strand and retagged as deferred; the vacuous negated checks get `requires: [verapdf]` (the gate is added by the harness plan, 2026-12-06).
- **Highlighting default and key:** adopt Quarto 1's `arrow` as the TeX default (changes eight goldens and every PDF with code). Read `syntax-highlighting`, then `highlight-style`; emit only `--syntax-highlighting=`; gate with a new TeX-only predicate, not `forwards_highlight_style` (see the [code plan](2026-12-05-latex-fix-plans-epic/03.3-code-highlighting.md)).
- **Multi-id references (`[@a; @b]`):** out of scope. The shim test row is dropped, and `bd-fkz10nx8` tracks the resolver change.
- **Linked-image arm:** not format-gated, as in Quarto 1. It also fixes an HTML bug (`@fig-foo` for an image with an id inside a link warns today) and changes HTML snapshots; `bd-n2icoc8k` tracks the HTML half.
- **`tbl-cap` and `fig-cap` on a float div:** `convert_div` reads `<ref>-cap` and strips the attribute, for every format, as Quarto 1 does. `bd-ac7yd9vu` tracks the HTML half. The `fig-cap` comparison was run in the third review; see the 2026-12-06 decisions for the single-child guard.
- **Typst equation alt:** fixed in the pdf-standard plan, in the shim's `route_equation`.

### Decided on 2026-12-06 (after the [third review](../research/2026-12-06-latex-fix-plan-review-3.md))

- **Margin citations under citeproc:** keep q2's citeproc as the only engine (this replaces option (a′) of 2026-12-05). In margin mode on the TeX family it keeps the resolved `Cite` nodes (the existing `keeps_resolved_cite_nodes` switch), `cites.lua` marks them, and the fixup slots are ported. There is no `--citeproc`, no new predicate, and no change to `citeproc_resolved` or the `Bib` policy. **`Q-28-9` is retired completely.** This reverses D42 (see the [margin plan](2026-12-05-latex-fix-plans-epic/03.1-margin-citeproc.md)). The pinned tests that flip are `user_filters.rs:1292` (both halves), the `margin-citeproc` snapshot with `fixup_bibliography.rs:198`, and `tex_goldens/citations.rs:66`. A prototype confirmed the `.tex` side. `bd-jzgzhwn1` is no longer needed.
- **Book `latex` output:** follow Quarto 1: `book-latex` is the `latex` format's output directory, so the `.tex` and its images land in `_book/book-latex/` through the normal resource handling, not through a copy. A `pdf` book compiles in place beside the merged book's synthetic input and the PDF is copied to `_book/<title>.pdf`. Add `Latex` to the `top-level-division` gate; beamer stays `Q-5-33`. (The earlier trouble with moving TeX output out of the document directory was about running the compile elsewhere, D44; a `latex` book is never compiled.)
- **Unresolved reference warning:** the shim builds the bold `?@id` for LaTeX output only and does not call `warn`; q2's own warning is the only one.
- **Linked image with an id and no caption:** still a float, as in Quarto 1 (`Para[Link[Image]]`); only an id-less image needs a caption. The docx books epic does not touch this arm.
- **Single-child guard:** `convert_div`'s general arm takes the last paragraph as the caption only when the div has more than one block, for every format, as Quarto 1 does. A search for one-paragraph float divs and a Quarto 1 comparison come first (float plan, Phase 0).
- **SVG messages:** q2 keeps the warning (Quarto 1's INFO is a Quarto 1 bug). The two SVG documents set `level: WARN` and `noErrors: default`; no info rule is added.
- **`verapdf` harness gate:** add a `Verapdf` tool to `tex_gate.rs` and a case in `required_engine_unavailable`, beside `rsvg-convert`.
- **13775 INFO echo:** the format plan drops the assertion from both documents.

## Open decisions

None. The four that the first review left open (footnote form, `--wrap`, warning wording, veraPDF), the five that the second review raised (author names, highlight default, multi-id references, linked-image gating, book output location) and the seven that the third review raised (`Q-28-9`, book `latex` output, the unresolved-reference warning, the empty-caption linked image, the single-child guard, the SVG level, the `verapdf` gate with the 13775 echo) are decided above.

## Still unmeasured

No reviewer in the second or third review had a TeX engine on the default path, so these facts are open, and each is a Phase 0 item in the plan that needs it:

- What `\ref` prints in a PDF for an unnumbered or `secnumdepth`-suppressed section (cross-reference plan).
- Where a margin citation lands in a PDF, and what the fixup slots produce (margin plan; the `.tex` side was measured by a prototype on 2026-12-06).
- Why a single labeled float writes its caption as `alt=` (pdf-standard plan; the cause is not found). The `fig-alt` fix for an implicit figure is read and inferred, not run.
- Whether the renderers accept a float whose content is `Plain[Link[Image]]` (cross-reference plan; the `Para` form was measured and works).
- What Quarto 1 prints for a float div with no caption at all, and which existing documents hold a one-paragraph float div (float plan, before the single-child guard lands).
- Where Quarto 1 compiles its `pdf` book (book plan; the `latex` output layout was measured).
- Whether a TeX-dependent document (`compute-table-margin`, `7045`, the knitr documents) passes after its fix.

## Strands outside the plans

- `bd-qnylgu69`: the brand shortcode (a requirement, out of scope for the LaTeX audit).
- `bd-2s4876wu`: heading ids repeat across the chapters of a merged book (a bug for every merged format).
- `bd-jzgzhwn1`: a fallback for margin citations, `pampa -F citeproc`. No longer needed after the 2026-12-06 decision; close with the epic.
- `bd-fkz10nx8`: resolve every id in a multi-id crossref citation, not only the first (out of scope for the epic; stays open).
- `bd-n2icoc8k`: resolve crossref ids on images inside links in HTML output (the cross-reference plan's arm fixes it; close with the epic).
- `bd-ac7yd9vu`: read `tbl-cap` and `fig-cap` as the caption of a float div (the float plan's fix covers the table half; close with the epic).
- `bd-ejvwhtiz`: veraPDF validation (deferred; owns `ua-missing-title-xfail`).

## Corrections found while reading the generated `.tex` and in the review

- `pdf-text-latex-xfail` is owned by the cross-reference plan, not the metadata plan: its author part of the tag is stale (the author line is present).
- `latex-float-4`, `latex-raw-table-env-1` and `-2` fail for a different cause from the reference form as well: q2 does not index the target (an image with an id inside a link; a raw `\begin{table}` with a label). The fix is a new classifier arm.
- `images-latex-xfail` has every option the tag names; the regex fails on a line that Pandoc 3.12.1 and later wrap. It is a test bug: the fix is a whitespace-tolerant regex, with Pandoc's `--wrap` default kept.
- `new/code-blocks-latex.qmd`'s "codelisting float missing" part is stale.
- The cross-reference fix goes in the Lua shim. `render_resolved_ref` never runs for the TeX family, because `crossref-render` is excluded from the Pandoc pipeline.
- The book plan has a second gate, `format_consolidates_book` (`scope.rs:107`), beside `is_supported_format`, and a third place, the `top-level-division` gate (`single_file_render.rs:479-482`), which lacks `Latex`.
- `pdfauthor` has a found cause: q2's own `authors_normalize.rs` sets `author-meta` as a list, and the vendored `hypersetup.latex` prints a list with no separator. The fix is a join in the template, not a change to `authors_normalize.rs`.
- An unresolved reference is not "bold `?@id`" today: the shim returns a bare `Span`, and q2 writes plain `{id}`. The cross-reference plan builds the bold form.
- The implicit-figure alt loss is in the vendored `pandoc3_figure.lua`, not in `image_alt_normalize.rs`.
- The Typst equation alt gap is in the shim's `route_equation`.
- `knitr-figure-latex-xfail` sets `fig-pos` on a cell, so the filter-params fix does not pass it.
- The table-cell footnote form changed in Pandoc 3.12, not 3.13.
- The vendored templates are pinned at Quarto 1 v1.11.6, while the audit reads v1.11.9: spot-check any template-derived expected value against v1.11.9 before it is promoted.
