---
title: 'Second review of the LaTeX fix plans'
date: 2026-12-05
description: 'Implementability review of the revised LaTeX fix plans against the q2 code: findings per plan ranked by how much they change the plan, sub-agent disagreements, open facts, and the new decisions the findings force.'
status: applied  # the findings and Gordon's decisions are in the plans as of 2026-12-06
---

Two Sonnet reviewers read the revised [fix plans](../plans/2026-12-05-latex-fix-plans-overview.md) against the q2 code. Reviewer A took the AST and renderer chain (crossref, floats, book, images, pdf-standard). Reviewer B took the pipeline, configuration and text passes (margin, highlighting, format modifiers, metadata, harness). Their raw answers are `A.json` and `B.json` in the session scratch directory, not in the repo. This is the follow-up to the [first review](2026-12-05-latex-fix-plan-review.md). When this note was written no plan had been edited. Gordon then decided each open item, and the plans were rewritten to carry the findings and the decisions; three strands were filed (below).

## How the claims were checked

**Checked** means I opened the cited source myself. **Reviewer-measured** means the reviewer ran `q2` or `pandoc` in the scratch directory and I did not repeat it. **Reviewer-read** means the reviewer read source I did not open. Neither reviewer had a TeX engine, so no claim about what `\ref` prints in a PDF is measured.

Checked myself:

- The shim builds an unresolved reference as `Span(identifier)` with class `quarto-unresolved-ref`, not a bold `?@id` (`resources/pandoc-filters/filters/quarto2-shim.lua:481-496`, whose comment says it takes the "global-off" shape).
- The book gate that sets `top-level-division` tests `Typst | Pdf` only (`crates/quarto-core/src/project/book/single_file_render.rs:479-482`).
- `citeproc_resolved` returns false whenever margin citations are on and the target hands margin to Lua (`pandoc_target/hooks.rs:273-283`), and `config_map.rs:119-123` maps false to `Bib::Infer`.
- `pandoc3_figure.lua:142-151` converts `fig-alt` from the image attributes.
- Quarto 1 rewrites `author` to plain name strings (`pandoc.ts:1251-1262` at v1.11.9).

Two reviewers measured the unresolved-reference output independently (A on `@fig-nope`, B on `latex-float-5`) and agree.

## Findings per plan, ranked by how much they change the plan

### Metadata, includes and brand

1. **The decided `author-meta` fix does not pass `title-block-latex-xfail` (reviewer-measured).** The plan says to produce the list for HTML only and let Pandoc supply the TeX value. That works for a string-list `author`. The test document uses author maps. Standalone Pandoc 3.13 with `author: [{name: …}, {name: …}]` writes no `pdfauthor` line and emits `\author{true \and true}`, because it stringifies each map to nothing. q2 passes `author` as maps (the template's `\author` reads `$authors$`, `title.tex:12`). Quarto 1 avoids this by replacing `author` with plain names. Two ways out, both work in B's measurements:
   - emit `author-meta` for the TeX family as one `; `-joined string, or
   - rewrite `author` to plain names as Quarto 1 does, which touches the `authors` machinery.
2. **"HTML only" changes a Typst golden (reviewer-read).** `pandoc_request_books/pandoc-input.golden.json:1813` holds `author-meta` as a list for a Typst book, and `normalize_authors_meta` has three callers (`authors_normalize.rs:164-212`, `template.rs:1559`, `single_file_render.rs:463`), so it needs a format flag. A gate on the TeX family leaves that golden alone. Pandoc's own `html5`, `revealjs`, `slidy`, `s5` and `dzslides` templates also read `author-meta`; `epub`, `typst`, `docx` and `context` do not.
3. **Includes: read the resolved slots (reviewer-read).** `IncludeResolveStage` already resolves `before-body` and `after-body` paths (`include_resolve.rs:637-650`), so a second `resolve_config_path` call would resolve twice. Fold `rendered.includes` in `tex.rs` beside `fold_header_includes`, and remove the authored `include-before`/`include-after` keys first or they print twice. Engine-contributed includes and the ConTeXt branch need the same slots or an explicit exclusion. The Typst path never reads these slots either, which is a wider gap outside this plan.

### Margin citations

1. **Flipping `margin_citations_handled_elsewhere` is not enough (checked, plus reviewer-read).** It makes `citeproc_resolved` false, so TeX compiles with `Bib::Infer`, not `Skip`. The plan's "check where the boolean is computed" is answered: one new predicate, "Pandoc citeproc will run" (TeX, margin, cite method citeproc, and `citeproc: true` or a bibliography), must drive three things: the added `--citeproc` argument, `citeproc_resolved`/`Bib::Skip`, and removal of the Q-28-9 warning (`user_filters.rs:373-374`). Extract the inline `wanted` predicate from `apply_citeproc_default` (`filter_resolve.rs:~140`).
2. **Phase 0 can close (reviewer-measured).** On Pandoc 3.13, `--citeproc` is positional against `-L`: `-L f.lua -C` runs the filter on unresolved `Cite` nodes, `-C -L f.lua` on resolved ones. The TeX `ExtraArgs.before_invocation` list lands after `-L main.lua` (`tex.rs:327-370`), so appending `--citeproc` there matches Quarto 1's order with no vendored-Lua edit. Pandoc 3.13's bibliography block matches Quarto 1's fixup regexes (`\protect\phantomsection\label{refs}`, `\begin{CSLReferences}`, `\bibitem[\citeproctext]`).
3. **Tests that must flip:** `hooks.rs:413-457`, `tex_goldens/citations.rs:66`, `tex_goldens/fixup_bibliography.rs:198`, and `docs/errors/tex/Q-28-9.qmd` with its sidebar and catalog entries if the code is retired (the error-docs lint).
4. **Fixup slots fit unchanged (reviewer-read).** About 130 production lines and 200 test lines. Store `RenderedCites` lines joined with `\n`. Generalize `rewrite_cites` to take a closure. Quarto 1 replaces a missing key with the bare key text; port that. Add a fixture of Pandoc 3.13's real bibliography block.
5. **Unmeasured:** whether rebased `bibliography`/`csl` paths reach Pandoc end to end, and whether unresolved `@fig-x` keys left in the AST warn from Pandoc's citeproc on margin documents.

### Cross-reference form

1. **The unresolved-reference shape is not "kept" (checked).** The plan says an unindexed section keeps the bold `?@sec-x`. Today the shim returns `Span(identifier)`, and q2 writes plain `{fig-nope}`. The bold `?@id` plus the warning must be built in the shim's `data.resolved == false` branch. This adds a Phase 1 test and a Phase 1 item.
2. **`[@a; @b]` resolves only the first id (reviewer-measured, with a Rust warning).** The shim cannot meet a multi-citation test row; the fix is in `crossref_resolve.rs:396-475`. Drop the row or widen scope.
3. **Every target kind has a `\label` (reviewer-measured).** Section, figure, listing, custom float, subfigure, table, equation, theorem and callout all render a label. The only targets without one are the unindexed shapes the plan already owns (linked image, raw table). `\ref` therefore resolves for all indexed kinds, though what it prints in the PDF is unmeasured.
4. **The shim branch works (reviewer-read).** `custom_ref_command` is set during init before the shim runs, but only when `isFormat('pdf')` and the category name has a space with `space-before-numbering: false`. `isLatexOutput` covers latex, pdf and beamer, and `FORMAT` is the Pandoc writer name. Add a shim test with a custom category whose prefix has a space.
5. **Classifier arms (reviewer-read):** both go in the final `match block` of `transform_block` (`float_ref_target.rs:198-254`), about 150-250 lines plus 10-15 unit tests, no Lua change. Quarto 1 gates the raw-table arm to LaTeX but not the linked-image arm, so an ungated linked-image arm adds a Figure float for HTML where HTML now warns. Gate it to TeX, or accept and snapshot the HTML change. The vendored `floatreftarget.lua` already re-emits `\begin{table}` for raw bodies, so stripping the environment is correct.
6. **Smaller gaps (reviewer-measured):** `-@fig-a` after a comma is not read as suppress-author (it prints `-\hyperref[fig-a]{Figure~1}`); a numbered section reference prints `Section~` with an empty number today.

### Format modifiers

1. **The plan names five `+` readers; there are more (reviewer-read).** Five hand-rolled `split('+').next()` sites: `tex_output_class.rs:27`, `presenter/inline.rs:53`, `presenter/figures.rs:219`, `engine/ts_presentation.rs:51`, `engine/knitr/target_route.rs:34`. For `latex-smart` these would classify as non-LaTeX unless routed through the new parser. A sixth parser, `tex.rs:87` `format_variants`, already strips a base prefix for the output stem.
2. **Tests that flip:** `format.rs:2141-2145` (asserts `pdf+smart` is an error) and `tex_output_class.rs:35-55` (pins `pdf-smart` to `None`). Tests that pin behavior to keep: `format.rs:1548-1557`, `1923`, `2121-2135`, `2316`, `3081-3141` (acm-pdf, acm-latex, acm-html, q2-slides, dashboards) and `early/mod.rs:475-479`. `html-md`, `markdown-strict` and `gfm-raw_html` are rejected today and no test pins them, so they are new behavior to specify.
3. **No TypeScript parser exists (reviewer-read).** `formatDetection.wasm.test.ts` goes through the WASM entry points and asserts only `unknown-garbage` and the q2-slides and html cases. The WASM callers are `wasm-quarto-hub-client/src/lib.rs:892, 2595, 2797`.
4. **The writer string is built at `pandoc_write.rs:1196-1200` (reviewer-read),** where Typst already appends `-citations`. Pandoc 3.13 rejects `latex+without` ("extension without is not supported"), so modifiers must be stripped and only Pandoc extensions passed. `latex-smart` yields curly quotes.

### Code highlighting

1. **Use a TeX-only gate (reviewer-read).** `forwards_highlight_style` is `!Typst`, so docx and the other generic targets share it, and `pandoc_request_prepare.rs:209-224` pins `--highlight-style` for docx. Add a new predicate and leave the old one.
2. **The unset default is undecided.** Quarto 1 applies the `arrow` theme when no style is set (`pandoc.ts:1820-1822`, `1852-1882`, reviewer-read), while q2's TeX path uses Pandoc's pygments. Adopting `arrow` changes the eight Shaded goldens and every PDF with code (new decision 2 below).
3. **Staging has a place (reviewer-read).** `ExtraArgs.files` stages `RequestFile{path, bytes}` under `temp_root` as the template tree is. Pandoc 3.13 accepts `--syntax-highlighting=<theme file>`, `none`, and `idiomatic` (which makes the vendored template load `listings`), and rejects `--highlight-style=github` ("Unknown highlight-style").
4. **The Typst split works (reviewer-read):** extract an `enum HighlightChoice { None, Idiomatic, Theme }` from `typst_highlight_args` (`typst_highlight.rs:89-120`); `declared_style` and `load_theme_json` are already free functions. A third reader of the key lives in `quarto_sass/config.rs:1154-1190` (HTML).
5. **Golden count:** eight `.snap` files contain Shaded output (all `crates/quarto-core/tests/integration/snapshots/`: four `tex_fixup-annotations__*`, `tex_fixup-floats__callout-listing`, `tex_floats__floats-crossrefs`, `tex_annotations__annotations-on`, `tex_latex-slice__smoke`), plus inline asserts in `fixup_annotations.rs` and `src/tex_fixup/annotations.rs`.
6. **Today a `{light, dark}` pair is dropped silently** (`as_plain_text` of a map is `None`). The shared resolver fixes it for TeX.

### Book projects

1. **`top-level-division` lacks `Latex` (checked).** The gate at `single_file_render.rs:479-482` covers `Typst | Pdf`. A latex book without it keeps `\section`. Keep `Beamer` out: Quarto 1's beamer format has no book extension (`format-pdf.ts:74-87`, reviewer-read), so beamer stays `Q-5-33`.
2. **The TeX compile runs beside the merged book's synthetic root input (reviewer-read,** `tex_compile/mod.rs:8-14`), not in `_book/`. The plan must say where the compile and the `.tex` land. Quarto 1 forces `keep-tex` for latex and uses output directory `book-latex` (`format-pdf.ts:97-120`).
3. **Finishing stages are reachable (reviewer-read).** `render_book_single_file_with` calls `build_pandoc_pipeline_finishing_stages` (`single_file_render.rs:767-790`), which keeps TeX fixup and, for `pdf`, compile (`pipeline.rs:909-926`).
4. **The standalone-chapter rule holds today (reviewer-measured):** `q2 render ch1.qmd --to latex` in a three-file book writes `_book/ch1.tex` with a "Rendered 1 of 3" report. Adding `Latex` to `format_consolidates_book` moves that render onto the book-scoped path, so the control test must stay. Call sites: `scope.rs:107, 149, 227`; `orchestrator.rs:1370, 1389, 1573`; `is_supported_format` at `project_type.rs:38` and `orchestrator.rs:1416`.
5. The book-title seed at `orchestrator.rs:~1366-1383` is Typst-only (reviewer-read). Decide whether the TeX path needs it.

### Float and table options

1. **Cell-level `fig-pos` is lost only for multi-image layouts (reviewer-measured).** A single image survives through `convert_figure` (`float_ref_target.rs:747-765`). `convert_div` (`:644-745`) has no subfloat-to-parent copy; Quarto 1 does it in Lua (`parsefiguredivs.lua:155-159`) that q2 does not run for Rust-built floats. Fix defect 2 in `convert_div`, not in the filter-params blob. `fig-pos: false` needs the string `FALSE` (`figures.lua:5-23`).
2. **`tbl-cap` is read only by the presenter and `codeblock_shorthand.rs:187` (reviewer-read).** Making `convert_div` read it changes HTML only for a non-engine `::: {#tbl-x tbl-cap=…}` div around a lone table. Add an HTML control, and strip the key so it is not emitted as a data attribute.
3. **Phase 0 is runnable except the blob print (reviewer-measured):** `--to native` works (with a harmless Q-11-1 placeholder warning). There is no flag to print `QUARTO_FILTER_PARAMS`; use the unit tests in `tex_params.rs`.

### Images and SVG, and pdf-standard

1. **The implicit-figure alt loss is downstream of `image_alt_normalize.rs` (reviewer-measured).** `normalize_image` (`:101-115`) already consumes `fig-alt` for implicit figures (unit test at `:290`), so the plan's premise is wrong. The vendored `pandoc3_figure.lua` then overwrites `image.caption` and looks for the `fig-alt` attribute that is gone (`:142-151`, partly checked). A float without `fig-alt` gets its caption as alt (the `bd-k78yb2wa` shape).
2. **Quarto 1's `_quarto_no_caption_alt` mark is Typst-only (reviewer-read);** its LaTeX path clears `image.caption` when the caption comes from the image (`layout/latex.lua:338-340, 385-388, 668-669`). That q2 supplies the caption through `caption_long` is the reviewer's inference.
3. **The Typst equation alt gap is in the shim:** `route_equation` passes `alt=nil` to `renderEquation`, while Quarto 1's `equations.lua:100-125` passes it. The `Equation` node keeps the attributes (`equation_label.rs:213-222`).
4. **Skip the SVG Quarto 1 measurement.** Quarto 1's own `render-pdf-svg-conversion.test.ts` asserts level INFO for those two messages (reviewer-read). `pdf-images.lua` reads `use-rsvg-convert` from document metadata (`options.lua:19`), not the params blob.
5. **One warning per standard fits both files without a shared helper (reviewer-read).** `tex_pdf_standard.rs:77-80` and `typst_compile.rs:568` already keep the user's spelling in `rejected`; a loop is about six lines each. Put the whole sentence in the diagnostic title so the regex matches.

### Harness and test gaps

1. **`latex-float-5` passes with explicit `noErrors: default` (reviewer-measured),** but also passes on a mangled reference: q2 writes `See {fig-elephant1} for examples.`. Add a positive assertion once the bold marker exists.
2. **False-pass risks after the planned fixes (reviewer-read):**
   - `citation-margin-latex-xfail`: the lazy `\marginpar\{[\s\S]*?Smith…` can span to a surviving bibliography entry. Add must-nots `\{\?quarto-cite:` and `\\bibitem\[`.
   - `footnotes-latex-xfail`: pin `\footnotetext\{TABLE\\_NOTE\\_TEXT\}`.
   - `highlight-github-pdf` passes today because q2 ignores the key. It is the regression canary for the theme route.
   - `compute-table-margin` requires knitr, so it is skipped, not passed, without R.
   - The format specs assert an INFO `to: latex-smart` echo q2 cannot produce (the plan already drops it), and `latex+without` passes if the modifier is ignored. Assert distinct output file names.
   - The includes regex is strong, but only the `text:` form is tested, so file-path resolution stays unproven.
3. **Citations confirmed:** the `printsMessage` arm does not clear `check_warnings` (`spec.rs:286-291`), the level compare is `prints_message.rs:71`, and the Julia gate is `runner.rs:449-473`, where the registry has no Julia engine (`registry.rs:97-105`).

## Wrong citations

- Crossref plan: `custom.lua:136` should be `:137`.
- pdf-standard plan: `parse-error.ts:131` and `pdf.ts:206-210` live under `src/command/render/latexmk/`. The wrap explanation is unproven: the regex also allows a break after a `(tagpdf)` prefix.
- Float plan: `floatreftarget.lua:394` is the `isStarEnv` test, with `figEnv` set a few lines below; `convert_div` `651-709` is `644-745`.
- Book plan: `book-render.ts:399-527` runs to `599` (imprecise).
- Highlighting plan: `typst_highlight.rs` `declared_style` is `127-139` (plan `129-141`); the none/idiomatic arm is `:102`; `load_theme_json` is `146-181`; `flag('pygments')` is `:113`; `highlighting_definitions` is `:184`.
- Harness plan: `prints_message.rs:66` is the `fn verify` line; the comparison is `:71`.
- Format plan: `format.rs:641` is about `646`; `render-contexts.ts:700` is extension loading, not the variant merge (`formats.ts:308-310` is correct).

## Disagreements between the reviewers

None on facts. Their scopes overlap in two places and agree: both measured the unresolved-reference output as `{fig-…}`, and A's finding that `top-level-division` omits `Latex` does not conflict with B's format findings.

## What no one could determine

- What `\ref` prints in a PDF for an unnumbered or `secnumdepth`-suppressed section. No TeX engine was on `PATH`.
- Whether margin documents' rebased `bibliography` and `csl` paths reach Pandoc, and whether Pandoc's citeproc warns on unresolved `@fig-x` keys (no end-to-end PDF render).
- Where `classify_pandoc_stderr` maps Pandoc citeproc warnings.
- Whether q2's `caption_long` path leaves the alt text to the Lua layer the way Quarto 1's does (reviewer inference).

## Decisions (made 2026-12-05 and 2026-12-06)

1. **Author names for TeX: join in the template.** Keep `author-meta` a list for every format and change `pdfauthor` in the vendored `hypersetup.latex` (latex and beamer) to `$for(author-meta)$$author-meta$$sep$; $endfor$`. A local render of `title-block-latex-xfail` produced `pdfauthor={Ada Lovelace; Charles Babbage}`, and a single string author produced `pdfauthor={Solo Person}`. Pandoc's `$for` treats a string as a one-element list, so Quarto 1's string shape still works. This replaced both options listed here originally, and it reverses the first plan's "HTML only, do not edit the template". The finding above that Pandoc writes no `pdfauthor` for author maps did not reproduce: with q2's list the line is present but has no separator. The template edit needs both `.sha256` manifests and the README "Ours vs. pinned" entries updated.
2. **Highlight default: adopt `arrow`**, read `syntax-highlighting` then `highlight-style`, emit only `--syntax-highlighting=`, and gate with a TeX-only predicate.
3. **Multi-id references: out of scope.** The test row is dropped; `bd-fkz10nx8` tracks it.
4. **Linked-image arm: not gated.** It fixes an HTML bug as well; `bd-n2icoc8k` tracks the HTML half.
5. **Book `.tex` location: compile in place, copy the outputs** to `_book/book-latex/<title>.tex` and `_book/<title>.pdf`.
6. **Ownership: unchanged.** `title-block-latex-xfail` stays with the metadata plan, and the fix is the template join.

Further decisions from the same discussion: apply the join to the beamer partial; read `tbl-cap` and `fig-cap` in `convert_div` for every format (`bd-ac7yd9vu`); fix the Typst equation alt in the pdf-standard plan; and adopt the single "Pandoc citeproc will run" predicate for margin citations.
