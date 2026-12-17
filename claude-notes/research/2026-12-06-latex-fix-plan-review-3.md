---
title: 'Third review of the LaTeX fix plans'
date: 2026-12-06
description: 'Implementability review of the rewritten LaTeX fix plans against the q2 code: findings per plan ranked by impact, wrong citations, reviewer disagreements, open facts, and the new decisions the findings force.'
status: applied  # all seven decisions were made on 2026-12-06 and the plans carry them
---

Two Sonnet reviewers read the rewritten [fix plans](../plans/2026-12-05-latex-fix-plans-overview.md) against the code at `0456f8a5c`. Reviewer A took the Rust and shim chain (crossref, float, book, pdf-standard). Reviewer B took configuration, templates, tests and bookkeeping (metadata, margin, format, highlighting, images, harness, overview). Their raw answers are in the session, not in the repo. This follows the [second review](2026-12-05-latex-fix-plan-review-2.md). When this note was written no plan had been edited, and no decision listed as closed was reopened. Gordon then decided all seven (see "Resolution"), and every plan and the overview carry the decisions and the findings.

## How the claims were checked

Each claim carries one label. **Read** means someone opened the source. **Measured** means someone ran `target/debug/q2`, `cargo xtask lint`, `nextest`, or Quarto 1 and saw the output. **Inferred** means a conclusion from code that was not run. **Unknown** means no one could settle it.

Environment facts:

- No TeX engine was used. TinyTeX exists under `~/Library/TinyTeX` but is not on `PATH`, and no PDF was compiled. Any claim about what `\ref` or `\includegraphics` does in a compiled PDF is unmeasured.
- Reviewer A found a runnable Quarto 1 dev build (`v1.12.3-43`) in `external-sources/quarto-cli`. It is not v1.11.9. For `parsefiguredivs.lua` and `table-captions.lua`, `git diff v1.11.9 HEAD` is empty, so those two are identical. Other Quarto 1 claims were read at v1.11.9.
- Reviewer A built no Rust prototype, because a rebuild needs edits to tracked files. Every claim about new Rust behavior is inferred.

I opened these myself:

- `is_supported_format` has one caller, `orchestrator.rs:1416`. `format_consolidates_book` also has callers at `quarto-preview/src/render_helper.rs:454` and `quarto/src/commands/preview_static.rs:459`.
- `pandoc3_figure.lua:135-146` overwrites the image caption with the figure caption, then looks for a `fig-alt` attribute.
- The shim's unresolved branch is `quarto2-shim.lua:481-493` and returns a bare `Span`.
- `refCaptionFromDiv` requires `#el.content > 1` (`refs.lua:66-73`). `discoverLinkedFigure` is called without `captionRequired` for the id-bearing case (`figures.lua:67-75`).
- `convert_div`'s general arm pops the last paragraph as the caption with no single-child guard (`float_ref_target.rs:690-697`).
- The Q-28-9 block is `user_filters.rs:372-386`. `error_catalog_has_q_28_tex_codes` hard-codes `Q-28-9` (`quarto-error-catalog/src/lib.rs:191`).
- `classify_pandoc_stderr` turns every Pandoc warning line into a warning with code `Q-11-1` unless `shim_warning_code` matches (`diagnostics.rs:64-86`).
- `printsMessage` alone does not suppress the default `noErrorsOrWarnings` (`quarto-test/src/spec.rs:286-292`). `base_format` splits on `['+','-']` (`spec.rs:162-164`). The runner's `requires:` gate knows engines only (`runner.rs:449-473`).

Where a finding below is labeled read or measured and is not in this list, I relayed it from a reviewer without repeating it. The citation-by-citation matches were not repeated either.

## Findings per plan, ranked by impact

### Margin citations

1. **Q-28-9 is kept, not retired (inferred from a read-built table, high confidence).** The plan says to remove `Q-28-9` for exactly the documents the predicate accepts and to "say which, or retire". B's truth table shows two combinations still run q2's citeproc on the TeX family: `filters: [quarto, citeproc]` and `[citeproc, quarto]` with no `citeproc:` key and no bibliography. The predicate (`TeX && margin && cite-method citeproc && (citeproc: true || bibliography)`) is false for both, so the list is never empty. The plan should say "keep for an explicit `citeproc` in `filters:`". If it is retired anyway, the removal list is short by two places: `quarto-error-catalog/src/lib.rs:182-191` hard-codes the code, and `user_filters.rs:151` is the constructor.
2. **The predicate must come from `wanted` in `apply_citeproc_default` (read).** `filter_resolve.rs:140-150` already honors an explicit `citeproc: false`. The plan's wording "or a bibliography is present" omits that false wins. Extracting the predicate from `wanted` gets it right; a fresh formula would break `citeproc: false` with a bibliography.
3. **`citeproc_resolved` cannot just flip a flag (read).** `hooks.rs:278-282` returns false once the margin rule is set. The plan wants `Bib::Skip`, so the new predicate must be OR-ed in.
4. **More than three pinned tests flip (read).** `user_filters.rs:1292` `margin_citations_still_run_citeproc_on_latex` flips in its shorthand half. The explicit-filters half stays, because of finding 1. The snapshot `tex_fixup-bibliography__margin-citeproc.snap` changes with the named `fixup_bibliography.rs:198` test. In `hooks.rs:413-457`, two of the four tests flip (`:419-427` and `:433-457`). The overview's "Three pinned tests flip" is therefore low.
5. **Any Pandoc warning about an unresolved `@fig-x` key fails the margin documents (read).** `classify_pandoc_stderr` has no info path, so a Pandoc citeproc warning becomes a `Q-11-1` warning and breaks the implicit `noErrorsOrWarnings`. The plan lists this as unmeasured; it should also say where the classifier changes if Pandoc does warn.
6. **The book plan's deferred citeproc is not reconciled with the predicate (read, low impact).** Row 10 of B's table: a TeX book is `Q-5-33` today, so the predicate does not apply until the book plan lands.

### Cross-reference form

1. **The shim's unresolved branch is shared with epub, docx and Typst (read, high).** Everything needed (`identifier`, `cite_mode`, `cite_prefix`) is in `wire.data`, but the bold `?@id` form and the `warn` must be gated on the LaTeX output. The shape `quarto-unresolved-ref` is pinned by `pandoc_shim.rs`, `book_multifile_html.rs`, `book_named_files.rs`, and the epub baselines (A, read).
2. **A shim `warn` would double-report (read + measured).** q2's `crossref_resolve.rs:339-340` already emits one unresolved-reference warning. A Lua `warn` adds a `Q-11-1` Pandoc-side warning for the same reference. See decision 3.
3. **The linked-image arm needs an empty-caption rule that follows Quarto 1 (read, high).** For an image with an id, Quarto 1 does not require a non-empty caption; only the id-less branch does (`parsefiguredivs.lua:647-654`). The plan's unit test "an empty caption is untouched" would diverge from Quarto 1 for an image with an id. See decision 4.
4. **The helper extraction is feasible, with one caveat (read).** The shared tail of `convert_figure` (`merge_image_attrs_into_figure_attr`, `clear_matching_id`, the caption slots, the node build, `float_ref_target.rs:768-806`) is nearly identical to the tail of `convert_div` (`:716-744`). `merge_image_attrs_into_figure_attr` handles only `[Plain[Image]]`, so the Link case needs its own merge (Quarto 1 uses `merge_attrs(img.attr, link.attr)`). `clear_matching_id` already recurses through `Link` then `Image`.
5. **Renderers (measured, partly).** Today, a linked image with an id renders LaTeX as a figure with an empty `\caption{\label{fig-foo}}` and the reference as a bare `{fig-foo}`. Quarto 1 gives `\caption{\label{fig-foo}A caption}` and `Figure~\ref{fig-foo}`. HTML today warns and renders `?fig-foo?`. A float with `Para[Link[Image]]` content (the Div form) renders correctly in both HTML and LaTeX, so the vendored `floatreftarget.lua` and the native renderer accept it. `Plain` content, which the new arm would produce, was not run (inferred fine).
6. **Wrong numbering claim:** none found; the six snapshots and two test files holding `\hyperref[` are all the consumers (A, measured by grep).

### Float and table options

1. **`fig-cap` needs a single-child guard, not only the attribute read (measured, high).** For `::: {#fig-y fig-cap="Fig caption"}` with one image paragraph, q2 pops that paragraph as the caption (`float_ref_target.rs:690-697`). LaTeX warns `FloatRefTarget with no content` and emits no figure; HTML shows the image as the caption and leaks `data-fig-cap`. Quarto 1's `refCaptionFromDiv` requires more than one child. The plan's answer to "does the same `convert_div` change fix `fig-cap`" is no without the guard. Quarto 1 gives the figure with `\caption{\label{fig-y}Fig caption}` (measured, dev build).
2. **`tbl-cap` does not cover `tbl-subcap` for a `.cell` (read).** q2 has no subcell-to-subfloat construction. The planned unit test "`tbl-cap` (and `tbl-subcap` for a `.cell`)" is a separate feature. The owned `14575-xfail` case 6 uses only `tbl-cap`, so `tbl-cap` alone passes it.
3. **The subfloat copy overwrites and removes (read).** Quarto 1 (`parsefiguredivs.lua:152-175`) removes `fig-pos` and `fig-env` from the subfloat and overwrites the parent's value. The plan says "copy". A copy-if-absent version diverges. The copy belongs in `convert_div` after `clear_matching_id` and before `CustomNode::new` (about `:713-716`), or better in the shared helper, because Quarto 1 does it in `construct` for every float shape. The symptom reproduces: a two-image group with `fig-pos=t` on the subfloats writes `\begin{figure}` with no option (measured).
4. **Caption text is markdown (read).** Quarto 1 parses `tbl-cap` and `fig-cap` as markdown. `parse_config_string_as_markdown` exists (`float_ref_target.rs:315-345`, used for `lst-cap`). `convert_div(div, def)` has no `diagnostics` parameter, so reusing it changes the signature.
5. **Order inside `convert_div` (read):** the trailing-paragraph caption first, then the `<ref>-cap` attribute (cleared afterward), then `lst-cap` on a nested code block, then a table's own caption (`parsefiguredivs.lua:252-275`).

### Book projects

1. **The preview callers and two pinned tests are missing (read, high).** `quarto-preview/src/render_helper.rs:454` and `quarto/src/commands/preview_static.rs:459` call `format_consolidates_book`, and both change behavior when Latex and Pdf join it. `book_project_type.rs:148` (`latex_whole_book_errors_q_5_33_like_docx`) and `:441` (`supported_format_matrix`, `("pdf", false)`) pin the old behavior and must flip.
2. **Copying only the `.tex` leaves it unusable (measured, high).** Quarto 1's `--to latex` writes `_book/book-latex/<title>.tex` plus the images beside it (`rootimg.png`, `sub/subimg.png`). The plan's copy test covers the PDF only. Writing the `.tex` and the resource copies straight into a `book-latex` directory needs no copy step for `latex`. See decision 2.
3. **All three gates confirmed (measured + read).** `q2 render --to latex` on the `pdf-book` fixture gives `Q-5-33` today. `top-level-division: chapter` is inserted for `Typst | Pdf` only (`single_file_render.rs:479-482`). The key is already forwarded for every TeX target (`format_defaults.rs:380-393`), so adding `Latex` to that `matches!` is the only change for it. Nothing sets `documentclass: scrreprt` or the `letter` default for a merged book; that is new work.
4. **Compile in place does not break relative paths (inferred).** `TexCompileStage` already compiles in the input's directory, and the merged AST holds project-relative image targets. This was not run, because the format is gated off.
5. **Phase 0 "does TeX need the Typst-only title seed" is answerable (read):** the seed is in the named-files branch only (`orchestrator.rs:1587-1590`).
6. **More places state the old restriction (read):** `docs/guides/projects/book.qmd:140` and `:176`, `docs/errors/project/Q-5-33.qmd:3`, the `message_template` at `error_catalog.json:1755` and the text at `orchestrator.rs:1438` and `:1447`. The book gap in the differences page is `### Book projects` at lines 73-75, not the "not supported" list.

### pdf-standard and accessibility

1. **A unit test pins the current warning shape (read).** `the_warning_names_the_unsupported_standards_and_says_ignored` (`tex_pdf_standard.rs:396-408`) asserts one warning with the title `Unsupported PDF standard`. It must change when the diagnostic becomes one per standard. The plan says no test asserts the wording today; the harness manifests (`q1/manifest.toml:677`, `:684`) also quote it.
2. **Both `rejected` lists are per-standard and keep the user's spelling (read).** `tex_pdf_standard.rs:77`, `typst_compile.rs:568`. A loop is straightforward. The harness regex sees the full rendered text (`runner.rs:773-785`), so the sentence need not be in the title.
3. **Where `fig-alt` is lost (measured + read).** `pandoc3_figure.lua:135-136` overwrites the image's alt inlines with the figure caption. `image_alt_normalize` has already moved `fig-alt` into those inlines, so the later check at `:141-146` finds no attribute. Smallest fix (inferred): before the overwrite, if the image's alt differs from the caption and the image has no `alt` attribute, set `image.attributes["alt"]` from it. That mirrors Quarto 1's rule in the same file's Typst branch (`:178-186`). It is a QUARTO2-PATCH of a vendored file, so it needs an "Ours vs. pinned" entry.
4. **The caption-as-alt symptom has an unknown cause (unknown).** For a labeled float, `caption-not-alt-ua-xfail` emits `alt={This is a caption,\nnot alt` (measured). The plan's cited clearing code is the `latexImageFigure` and subfloat paths, which a single labeled float evidently does not take. Phase 0's item stays open.
5. **`route_equation` has the alt (read):** `node.attr.attributes["alt"]` (the wire node keeps the span attributes, `equation_label.rs:213-222`). The `order == nil` early return at the shim `:609-611` also drops it for a duplicate id. The Typst gap reproduces: no `alt:` for an equation with `alt=` (measured).

### Metadata, includes and brand

1. **The plan's manifest steps are sufficient for the two tests (measured).** With both `hypersetup.latex` files edited, exactly two tests fail: `latex_template_manifest::embedded_tree_equals_manifest` and the beamer counterpart. The two files are byte-identical, so one new hash goes in both manifests.
2. **No lint notices the edit (measured).** `cargo xtask lint` passed (1854 files) with the edited partials and unchanged READMEs. `vendored-pandoc-filters` only checks that each path under "Ours vs. pinned" exists. The README steps are right but nothing enforces them; they still need doing. README lines that become false: `:50-52`, `:69`, `:71-72` ("vendored unmodified" for beamer).
3. **`resources/vendored.toml` needs no edit (measured).** There is no separate `latex-template/` entry; the prose is in the `notes` of the `pandoc-filters` asset (`:119`, `:139-164`).
4. **`pagetitle` and `date-meta` need no join (read + grep).** Neither template reads them. The `*-meta` keys read are `title-meta`, `subtitle-meta` and `author-meta`; q2 sets only `author-meta` as a list.
5. **Phase 0 wording is wrong about include slots (read).** `meta.rendered.includes.*` holds literal content strings (files already read), not resolved paths, so Phase 2's "do not resolve again" is right and `config-path-base` should not fire.

### Format variants and modifiers

1. **The table of readers is incomplete (read, medium).** Missing: `quarto-test/src/spec.rs:162-164` `base_format()` (`split(['+','-'])`, a pattern a `split('+')` grep misses; it drives `needs_tex()` and the runner gate, with unit tests at `runner.rs:1309-1315` and `spec.rs:1165-1185`); `pampa/src/options.rs:117` and `:134`; a second reader at `quarto-config/src/format.rs:125`; and the engine and params consumers of the verbatim `target_format` (`engine/execute_info.rs:251,412`, `ts_protocol.rs:311`, `ts_engine.rs:532`, `pandoc_filters/params.rs:228`). The plan covers only the Lua `format-identifier.target-format` half.
2. **A tolerant test exists and strand `bd-n5hjadpr` owns the grammar (read).** `tex_goldens/beamer.rs:112-126` accepts `Err` for `beamer+smart` today; after the fix its `Ok` arm runs. The plan names neither.
3. **The flip and keep lists are right (read).** Flip: `format.rs:2141-2146` and the `("pdf-smart", None)` row at `tex_output_class.rs:56`. Keep: the `acm-pdf`, `acm-latex`, `acm-html`, `q2-slides` and dashboard rows. No test pins `html-md`, `markdown-strict` or `gfm-raw_html` as rejected (measured by grep).

### Code highlighting

1. **`arrow` exists as the adaptive pair (measured).** `arrow-light.theme` and `arrow-dark.theme`; `resolve_adaptive_highlight("arrow", dark)` resolves them, and `DEFAULT_PALETTE` is already `arrow` for Typst.
2. **The eight named goldens are the whole set (measured).** A grep of `Shaded|KeywordTok` over the `.snap` files finds exactly those eight; `tex_fixup-annotations__plain.snap` has none and should be unchanged. No docx or other non-TeX golden changes if the predicate is TeX-only: docx tests pin `--highlight-style` and must stay (`pandoc_request_prepare.rs:209-224`, `format_defaults.rs:562-575`, `:725`, `pandoc_resource_refs.rs:166`).
3. **`ExtraArgs.files` stages a file before Pandoc runs (read).** `pandoc_write.rs:1207-1210` and `:1468-1482`; `tex.rs:327-369` already uses the same mechanism. The path passed to `--syntax-highlighting` must be the request path.
4. **Three goldens change under two plans (read).** `tex_fixup-floats__callout-listing`, `tex_floats__floats-crossrefs` and `tex_latex-slice__smoke` change under both the crossref plan and this one. The second to land regenerates them. Neither plan says so.

### Images and SVG

1. **The two SVG messages can be INFO, but "WARN" cannot pass as written (read + measured).** Today the message is `Warning [Q-11-1]: WARNING (.../pdf-images.lua:39) Skipping SVG conversion...` (measured). `classify_pandoc_stderr` has no info path. (Decided otherwise on 2026-12-06: see decision 6. The alternative below, an info rule, was not taken.) An info rule keyed on the message text next to `shim_warning_code` would work, and the harness tolerates Info. The alternative in the plans, `level: WARN` on the documents, fails because `printsMessage` does not suppress `noErrorsOrWarnings`; the documents must also set `noErrors: default`. Neither plan says so. See decision 6.
2. **The regex fix works (measured).** `alt={Alt` wraps before `text}` at `.tex:180-181`, so `alt=\{Alt\s+text\}` matches with Pandoc's default `--wrap`.

### Harness and overview

1. **Two false-pass fixes are not assertable as written (read, inferred).** The `requires: [verapdf]` gate does not exist: `required_engine_unavailable` knows engines only. The pdfinfo author check needs an assertion that does not exist. Whether a spec can name the output file for the distinct-names check, and whether `ensurePdfMetadata` exists, no one checked (unknown). The other fixes (`latex-float-5`'s `noErrors`, the citation-margin must-nots, the pinned `\footnotetext`, the `includes` case, the `ua-image-alt-text` regex) are assertable on the `.tex`, and the last needs TeX to run at all.
2. **Nobody owns the 13775 INFO echo (read).** The format plan calls dropping or accepting it "a decision for the harness plan". The harness plan says "the format plan drops it". The specs cannot pass until someone does.
3. **The harness plan depends on the crossref plan for one assertion (read).** `latex-float-5`'s positive bold `?@fig-elephant1` assertion needs the crossref plan, but the overview says the harness plan depends on nothing and the owner table's "Also needs" is empty for it. This does not change the owner.
4. **Counts agree (measured).** `python3 -I scripts/fix_plan_ownership.py` prints `61 tagged documents, 61 ownership entries, ok`. The per-owner counts sum to 61.
5. **Overview gate step 9 cites the differences page wrongly (read).** Book projects are at `differences-from-quarto-1.qmd:73-75`. Margin citations are at `:134` and veraPDF at `:136`. Step 9 also speaks of removing a closed gap for veraPDF, which is deferred.

## Collisions and landing order

- **The shim:** the crossref plan edits `route_crossref_resolved_ref` (`:472-577`); the pdf-standard plan edits `route_equation` (`:607-614`). Different functions about 30 lines apart, with no semantic overlap, but both add lines to `resources/pandoc-filters/README.md`, which conflict by hand (read).
- **`float_ref_target.rs`:** the crossref plan adds the `Paragraph` and `RawBlock` arms to the final `match` (`:198-248`) and extracts a helper from `convert_figure`'s tail. The float plan edits `convert_div` (`:644-745`), and its kable port edits the same `RawBlock` arm. Order: crossref (helper and arms), then float (rebase `convert_div` onto the helper; put the subfloat copy in the helper), then the kable port (inferred).
- **`TexFilterParamsContributor`** (`tex_params.rs:10-105`): the float and highlighting plans both add keys. Not in the four-plan scope, but a same-function collision (read).
- **Snapshots:** the crossref plan and the float plan's `tbl-cap` change both alter HTML snapshots, and the highlighting plan overlaps three goldens (above). Each plan reports its own.
- **Order:** crossref, then float; pdf-standard has no dependency beyond avoiding a textual conflict; book needs crossref only for its chapter-reference fixtures.

## Wrong citations

Corrections at HEAD (all read):

- Book plan: the Typst title seed is `orchestrator.rs:1587-1590`, not `~1366-1383` (those lines are the dispatch). The call to `build_pandoc_pipeline_finishing_stages` is `single_file_render.rs:804-807`, not `767-790`. `is_supported_format` has one caller, not two sites.
- Crossref plan: the unresolved branch is `quarto2-shim.lua:481-493`, not `481-496`.
- pdf-standard plan: Quarto 1's `format-pdf.ts` warning call is `1381-1383`, not `1380-1382`. The differences page line is `:136`, not `:137`.
- Metadata plan: `fold_header_includes` is `tex.rs:257-303`; `param_contributor` starts at `:306`, so `259-330` spills over. `include_resolve.rs:637-660` is the generic reader; the slot keys are at `:83-84`.
- Margin plan: the Q-28-9 block is `user_filters.rs:372-386` (condition `:375-384`, push `:385`), the constructor at `:151`. `filter_resolve.rs`: `margin_citations` `:62-70`, `CiteprocDefaults` `:72-98`, `apply_citeproc_default` `:140`.
- Several plans omit directories: `float_ref_target.rs` is `crates/quarto-core/src/transforms/`, `typst_highlight.rs` is `crates/quarto-core/src/pandoc_filters/`, and `orchestrator.rs` is `crates/quarto-core/src/project/`.
- Images plan: `options.lua:19` is `src/resources/filters/quarto-pre/options.lua:19`; two other `options.lua` files exist.

## Where the reviewers disagree

They did not contradict each other. A and B overlap on one fact: both read `classify_pandoc_stderr` and the shim's unresolved path as warnings only, which together produce the double report in the cross-reference finding 2.

## What no one could determine

- What `\ref` prints in a PDF for an unnumbered or `secnumdepth`-suppressed section.
- Whether Pandoc's citeproc warns on unresolved `@fig-x` keys in margin documents, and so whether the margin documents stay free of warnings.
- Why a single labeled float puts the caption in the image `alt` (pdf-standard finding 4).
- Whether any TeX-dependent document (`compute-table-margin`, `7045`, the knitr documents, the `tex_matrix` margin test) passes after the fixes.
- Whether `Plain[Link[Image]]` renders as expected in both renderers (the `Para` form does).
- Whether the harness can name an output file or check PDF metadata.
- Whether Pandoc 3.13 rejects `latex+without` and runs `-C` on unresolved `Cite` nodes; both are carried over from review 2 and not re-measured.

## Resolution of decisions 1 and 2 (2026-12-06)

**Decision 1 (`Q-28-9`) is decided, and it removed most of the margin findings.** Gordon chose to keep q2's citeproc as the only engine instead of switching margin documents to Pandoc's. The margin plan's option (a′), its predicate, the `--citeproc` argument and the `Bib` policy change are dropped, so margin findings 1 to 3 and 5 above no longer apply, and `Q-28-9` is retired completely rather than kept. Finding 4 changes to this list of tests that flip: `user_filters.rs:1292` (both halves), the `margin-citeproc` snapshot with `fixup_bibliography.rs:198`, and `tex_goldens/citations.rs:66`; the `hooks.rs` tests should not change.

The route is the existing `keeps_resolved_cite_nodes` switch (`citeproc_filter.rs:1413`): in margin mode on the TeX family, q2's citeproc keeps each `Cite` node with the rendered text as its content, and `cites.lua` marks it unchanged. A prototype (measured, no TeX engine, not committed) confirmed the `.tex` side on `citation-margin-citeproc.qmd`: the inline `(Anonymous 1738)` stays, a `{?quarto-cite:key}` placeholder follows every citation (one per key for a multi-key citation), and q2's bibliography has the `\protect\phantomsection\label{refs}`, `CSLReferences`, `\bibitem[\citeproctext]{ref-key}` shape the fixup reads. Still open: the fixup slots (no-ops today) and where the margin text lands in a PDF.

**Decision 2 (book `latex` output) is decided: write into `book-latex/`, as Quarto 1 does (read).** In Quarto 1, `book-latex` is the `latex` format's output directory: `formatOutputDirectory` returns it (`format-pdf.ts:110-112`, `book.ts:129-135`) and `projectFormatOutputDir` joins it onto the project output directory (`project-shared.ts:70-84`). The ordinary project resource handling then puts the images beside the `.tex`, and `onSingleFilePreRender` forces `keep-tex`. There is no copy step. q2 should make `book-latex` the format's output directory and let its existing resource preparation (`single_file_render.rs:811-846`) place the images. The `pdf` book keeps compile-in-place plus a copy of the PDF to `_book/<title>.pdf`. Not checked in Quarto 1's code: where its `pdf` book is compiled.

**Decisions 3 to 7 (2026-12-06).**

3. **Unresolved-reference warning:** the shim builds the bold `?@id` for LaTeX only and does not call `warn`; q2's own warning is the only one.
4. **Linked image with an id and no caption:** still a float, as in Quarto 1. The docx books epic does not touch that arm (its session confirmed), and only edits `crossref_index.rs`.
5. **`fig-cap` single-child guard:** added to `convert_div` for every format, after a search for one-paragraph float divs and a Quarto 1 comparison for a float with no caption.
6. **SVG messages:** q2 keeps the warning, because Quarto 1's INFO is a Quarto 1 bug. The two documents get `level: WARN` and `noErrors: default`.
7. **Harness:** add a `verapdf` tool to the `requires:` gate (it knows engines and `rsvg-convert` today, not only engines as reviewer B said), and the format plan drops the 13775 INFO assertion.

The plans now carry every third-review finding. Corrections to this note's findings, made while editing: `ensurePdfMetadata` and `fileExists` exist in the harness (B listed both as unknown), so the PDF author check and the distinct-output-name check are assertable.

## The decisions

All seven decisions that this review raised were made on 2026-12-06 and are recorded under "Resolution of decisions 1 and 2" and "Decisions 3 to 7" above. None changes an ownership.
