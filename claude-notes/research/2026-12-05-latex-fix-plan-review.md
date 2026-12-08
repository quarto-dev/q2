---
title: 'Review of the LaTeX fix plans'
date: 2026-12-05
description: 'Design and implementability review of the nine LaTeX fix plans and the harness plan: findings per plan, the decisions made, sub-agent disagreements, and what nobody could determine.'
status: open  # the plans were revised from this review on 2026-12-05, and every decision is made; nothing is implemented
---

Three Sonnet reviewers read the [fix plans](../plans/2026-12-05-latex-fix-plans-overview.md) in parallel: A checked fidelity to Quarto 1 and the stated causes, B checked implementability against the q2 code, and C checked tests, process and ownership. Their raw answers are JSON files (A, B and C) in the session scratch directory, not in the repo. This note keeps what I could confirm. Gordon then decided most of the open questions, and the plans, the overview, and the ownership data were rewritten from the findings (the commit that adds this paragraph). Every decision is made (below). Strands opened from the review: `bd-2s4876wu`, `bd-jzgzhwn1`; `bd-qnylgu69` was rewritten and `bd-ejvwhtiz` already existed.

## How the claims were checked

I opened the source for every claim that would change a plan. Claims I confirmed myself are marked **checked**. Claims I took from a reviewer's reading of a source I did not open (Quarto 1 at v1.11.9, Pandoc's changelog) are marked **reviewer-read**. Claims marked **inferred** are a reviewer's inference, and I did not test them.

## Findings per plan, ranked by how much they change the plan

The findings describe the plans as first written. The revised plans carry each one; the "plan" in a finding means the first draft.

### 1. Cross-reference form (bd-7sv0izmz): the plan names the wrong producer

- **Checked.** The plan's cause and its first checklist item place the change in `render_resolved_ref` (`crossref_render.rs`). For the TeX family that transform never runs. `crossref-render` is in `PANDOC_TRANSFORM_EXCLUDED` (`pipeline.rs:3315-3317`), and the `Pandoc(_)` profile drops it (`pipeline.rs:3160`). The `\hyperref` comes from the Lua shim, `route_crossref_resolved_ref` (`resources/pandoc-filters/filters/quarto2-shim.lua:472`), which builds prefix plus static number and wraps it in a `Link`.
- **Consequence.** Add an `isLatexOutput()` branch beside the existing `isTypstOutput()` branch (`quarto2-shim.lua:547`). It must return before the number half and the link wrap, as the Typst branch does. Alternative (b) in the plan, running Quarto 1's `refs.lua`, is not available: reviewer B reports that `main.lua:752-761` rejects external numbering for LaTeX (**reviewer-read**). The phase-rule check and the HTML, Typst and EPUB controls mostly fall away, because the shim is the only code that changes. The edit is a patch to a vendored directory, so `resources/pandoc-filters/README.md` ("Ours vs. pinned") and `cargo xtask lint` apply.
- **Add to the plan** (**reviewer-read**, `refs.lua` at v1.11.9):
  - Honor `custom_ref_command` first (`refs.lua:51-53`). Otherwise `custom.lua:136`'s `\quarto<type>ref` gets a double prefix.
  - Quarto 1 writes `Section~\ref{}` for any indexed `sec-` heading, even without `number-sections`. Only an `.unnumbered` heading is unindexed, and it gets a bold `?@sec-x` plus a warning. So the plan's "Section~ with nothing" is not a shape Quarto 1 produces.
  - With `chapters: true` the prefix is Chapter or Appendix (`refs.lua:60-70`). The book plan should test this.
  - Beamer gets `\ref` too (`_format.lua:34-36`).
  - Add a control test that an authored `[t](#sec-x)` link still writes `\hyperref[sec-x]{t}` (`hyperlinks-latex.qmd:20` pins it today). The branch must change only `CrossrefResolvedRef` nodes.
- **Six snapshots.** The list is complete (reviewer B searched `crates/`, `hub-client/`, `ts-packages/`, `docs/`, `resources/` and `scripts/`).
- **Targets q2 does not index** (**reviewer-read**). Port `parsefiguredivs.lua:643-673` for an image with an id inside a link (`latex-float-4`). Port `parsefiguredivs.lua:727-806` for a raw `\begin{table}` with a label (`latex-raw-table-env-1` and `-2`). Quarto 1 does strip the `\begin{table}[..]` wrapper (including `[htbp]`) and re-emits its own. It requires a `tbl-` label and warns otherwise. q2's classifier has no `RawBlock` arm (`float_ref_target.rs:211-250` handles `Div`, `Figure` and `CodeBlock`). The kable caption case in the float plan needs the same classifier, so one plan should own both (see the float plan below).
- **Ownership.** See the ownership section: `latex-float-5` does not belong here.

### 2. Margin citations: option (a) cannot work as worded

- **Reviewer-read, ordering checked in part.** q2's Rust citeproc runs in `user-filters-post`, before the Pandoc leg, and replaces every `Cite` with text. By the time the vendored `layout/cites.lua` runs, there is nothing to find. That is the real reason for D42.
- Reviewer A recommends (a′), the Typst precedent: in margin mode skip q2's citeproc, let `cites.lua` see the `Cite` nodes, run Pandoc's citeproc after the Lua filters as Quarto 1 does, and fill the two registered no-op slots in `tex_fixup/bibliography.rs` as a port of `format-pdf.ts:1102-1203`. This reverses D42 and the "stay no-ops for good" note, so it needs a recorded decision.
- The margin text is the full bibliography entry, not a short cite. Quarto 1 keeps the inline citation.
- Whether the Pandoc leg can add `--citeproc` after the vendored filters is **unverified**.

### 3. Author metadata: cause found, `author-meta` leaves Phase 0

- **Checked.** `authors_normalize.rs:199-212` inserts `author-meta` as a list of names for every format. The vendored template prints it without `$for$` (`hypersetup.latex:9-10`). Reviewers A and C each reproduced the symptom with Pandoc 3.13: a plain `author` list gives `Ada Lovelace; Charles Babbage`, and adding a list-valued `author-meta` gives `Ada LovelaceCharles Babbage`.
- **Fix.** Send no list `author-meta` to the LaTeX and beamer writers, or send a `; `-joined string. Do not edit `hypersetup.latex`: `resources/pandoc-filters/README.md:64` pins the template as unmodified (**reviewer-read** for that README line).
- Drop `author-meta` from the plan's Phase 0. Test that Pandoc's input has no list `author-meta` for the TeX target. Reviewer A suggests grepping the other HTML-derived list keys (`pagetitle`, `date-meta`) for the same hazard.
- **Brand shortcode.** See decision 6.

### 4. Float and table options

- **Defect 1 covers three documents, not four** (**reviewer-read** for Quarto 1; **checked** for the document). `knitr-figure-latex-xfail` sets `fig-pos: t` on a cell, not in the front matter. The filter-params fix will not pass it. It belongs with the cell-option defect (7045). Quarto 1 puts `fig-pos` and `fig-env` into the params only when truthy (`filters.ts:577-584`), and `figures.lua:8-22` reads them.
- **Stale comment** (**reviewer-read**): `options.rs:393` says the writer applies a document-level `fig-pos` itself. Nothing does, so today the key removes the `H` default and is then dropped.
- **Lost caption** (**reviewer-read**): in cases 4 and 5 of `14575`, `convert_div` never reads `<ref>-cap` (`float_ref_target.rs:651-709`). The Quarto 1 reference is `parsefiguredivs.lua:232,255-257`. `table-captions.lua` matters only for the `.cell` case 6. The kable case is `kable_raw_latex_fixups` (`parsefiguredivs.lua:81-127`) and shares the missing `RawBlock` classifier with the cross-reference plan. The cause of `table-captions-bottom-xfail` is **unproven** until an AST dump.
- Reviewer A notes the TeX filter-params blob also lacks `use-rsvg-convert`, `tbl-colwidths` and `fig-align`. Check each against the Lua that reads it.

### 5. Book projects

- **Checked.** There is a second gate. The merged-book dispatch keys off `format_consolidates_book` (`scope.rs:107-112`), which lists only Typst and EPUB. Changing only `is_supported_format` would let a LaTeX book pass the `Q-5-33` gate and silently write per-chapter `.tex` files. The `Q-5-33` text hard-codes "html, typst, and epub" (**reviewer-read**, `orchestrator.rs:1437-1450`). The error-docs lint rules apply to a changed message.
- **Reviewer-read.** Most of `single_file_render.rs` transfers. The Typst-specific parts are the bibliography rebasing, `toc=false` for orange-book and the template hooks. TeX needs scrreprt defaults, part and appendix emission, and a compile of the merged `.tex`. q2 would write `_book/<title>.tex`, where Quarto 1 writes `_book/book-latex/<title>.tex`.
- **Inferred.** Chapters merge before crossref, so `\label` and `\ref` for crossref targets are book-global. Auto heading ids are assigned per chapter, so two chapters with an unnumbered `## Summary` give two `\label{summary}`. LaTeX warns "multiply defined" and resolves to the last. Add a Phase 1 test.

### 6. Format modifiers

- **Reviewer-read.** Quarto 1 tries the whole name first and treats an extension prefix as the fallback (`pandoc-formats.ts:140-165`). q2 tries the reverse order. Tokens that are Pandoc extensions are variants and go to Pandoc. Every other token is a name-keying modifier that is not passed on.
- **Hazard (reviewer-read, matches the `FORMAT` global `isLatexOutput` tests).** `target_format` is read in five places (`format.rs:521`, `:631`, `:683`, `metadata_layers.rs:312`, `quarto-config/format.rs:93`). If `latex-smart` stays unparsed, `lua_format_for` yields `FORMAT = latex-smart` and `isLatexOutput()` goes false in every vendored Lua filter. Use one parser for all of them, and pass the bare base to `lua_format_for` and `PipelineProfile`.
- **`to: latex-smart` at INFO.** Quarto 1 echoes Pandoc's defaults file there. Do not print it from q2. Drop that assertion from the two documents or mark it a harness-side accept.

### 7. Images and SVG

- **Reviewer-read.** Pandoc 3.12.1 (#11924) lets the `\includegraphics` alt text wrap. Quarto 1 ships Pandoc 3.10 and passes no `--wrap` for LaTeX. That explains `images-latex-xfail`, so the plan's Phase 0 run on Quarto 1 is not needed to find the cause.
- See decision 2 for the `--wrap` choice.

### 8. Code highlighting

- **Reviewer-read.** The selection half of `typst_highlight.rs` (`declared_style`, the `none` and `idiomatic` handling, `{light,dark}` pairs) is reusable. The definitions half is Typst-specific. For TeX, Quarto 1 passes `--syntax-highlighting=<path to a theme file>`, so the palette JSON must be written to a file.
- `text-highlighting` at `tex_params.rs:44` is half the cause of the annotation failure: it reads `highlight-style` only. The flag fix is the other half. Both are needed.
- **Inferred.** `highlight-vimdark-pdf` most likely fails because `syntax-highlighting:` is never read. The asserted `\definecolor{shadecolor}{RGB}{0,0,0}` is Pandoc's own spelling, so the "define `shadecolor`" step is probably unnecessary.
- Share one resolver for "highlighting is off" between the argument builder and the contributor.

### 9. pdf-standard and accessibility

- **Checked.** The Typst twin of the warning is `crates/quarto-core/src/stage/stages/typst_compile.rs:202`, not under `pandoc_target/`. Quarto 1 has the same per-standard message for Typst (`output-typst.ts:405`, **reviewer-read**).
- **Reviewer-read.** `ua-image-alt-text-xfail` asserts only `includegraphics\[.*alt=`. It can pass when the caption is written as `alt=`, which is the bug `caption-not-alt-ua` targets. Add a must-match for the real alt text and a must-not for the caption text.
- **Reviewer-read.** Quarto 1's veraPDF lookup and missing-veraPDF warning are not as the plan describes them (see decision 4).
- **Inferred.** The file-name-length quirk is not in `verify.ts`. It likely comes from `parse-error.ts:131`: TeX hard-wraps log lines at 79 columns, and the accessibility-warning regex allows a break only before `instead.`. Add a unit test of q2's warning parser with `instead.` split across the wrap.

### 10. Harness and test gaps

- **Reviewer-read.** The `printsMessage` level claim is right: both harnesses compare the level exactly.
- Items 1 to 4 of the six divergences need no code. For the printsMessage level (divergence 5), measure Quarto 1 first, then change the q2 document, not the harness. For the implicit no-warnings check (divergence 6), give `latex-float-5` an explicit `noErrors` setting or assert the warning. Do not loosen the default.

## Ownership changes (applied 2026-12-05)

`fix-plan-ownership.json` and the overview table carry these; `python3 -I scripts/fix_plan_ownership.py` reports 61 tagged, 61 owned.

- **`q1/crossrefs/float/latex/latex-float-5.qmd`** (**checked**) moved from the cross-reference plan to the harness plan. Its two assertions are must-nots, and the unresolved `@fig-elephant1` warns whatever the cross-reference form, so no cross-reference fix changes it. It needs an explicit `noErrors` (divergence 6).
- **`q1/2025/03/31/383-xfail.qmd`** (**reviewer-read**) stays in the cross-reference plan as the LaTeX twin; the plan splits it, and the HTML twin needs its own owner.
- **`new/knitr-figure-latex-xfail.qmd`** stays in the float plan, under the cell-option defect.
- **`new/brand/brand-latex-xfail.qmd`** moved to strand `bd-qnylgu69`.
- **Documents that need a second fix** are in the overview's new "Also needs" column.
- **`q1/pdf-standard/ua-missing-title-xfail.qmd`** moved to strand `bd-ejvwhtiz` (veraPDF, deferred), retagged as deferred.

Counts after the change: cross-reference 23, float 8, code 7, pdf-standard 5, margin 4, book 3, metadata 3, images 3, format modifiers 2, harness 1, `bd-qnylgu69` 1, `bd-ejvwhtiz` 1.

## Omissions across all plans (reviewer C, partly checked; addressed by the overview's shared gate)

- **Windows.** No plan mentions the Windows rule or `cargo clippy -p <crate> --all-targets --target x86_64-pc-windows-msvc -- -D warnings`. Add it to every Phase 3 gate.
- **Snapshots.** Only the cross-reference plan promises to report snapshot changes by count. The code, margin, float and modifier plans can move goldens too.
- **Rendering the notes.** No plan lists `q2 render --strict <file>` for the plan files it touches.
- **Docs.** No plan removes a closed gap from `docs/guides/formats/pdf/differences-from-quarto-1.qmd` (margin citations, book PDFs, veraPDF).
- **Lint rules.** The metadata plan should name `metadata-as-str`. Plans that change error text need the error-docs page and sidebar entry. The vendored-filters lint applies to the cross-reference fix.
- **Gate commands** (reviewer B). One shared gate block in the overview would remove the repetition. `npm run build:wasm` is a no-op compile check for plans whose change lands only in `resources/pandoc-filters` or the native TeX path, because the Pandoc hybrid path is native-only (`pipeline.rs:580`).
- The margin plan listed "post-process to the old form" for the table-cell footnote as a checklist branch. It now presents that option only as decision 1.

## Gordon's decisions

All six were decided on 2026-12-05, and the plans carry them. Gordon decided 5 (a′), 6 (brand), and 4 (veraPDF deferred to `bd-ejvwhtiz`, "definitely") explicitly. Decisions 1 to 3 (footnote form, `--wrap`, warning wording) were applied as the recommendations below when Gordon asked to settle all open decisions; they are easy to flip, and the plans name them. Gordon also decided these related points, each now in the plans: the cross-reference fix goes in the Lua shim and the `RawBlock` classifier belongs to the cross-reference plan; LaTeX and Typst own their numbering; the book output path follows Quarto 1 (`_book/book-latex/<title>.tex`); format names parse in Quarto 1's order with one parser; and `author-meta` is a list for HTML only (a fix in `authors_normalize.rs`).

### Decided, in the order the review posed them

1. **Table-cell footnote form: accept Pandoc's.** The question was: accept Pandoc's `\footnotemark{}` plus `\footnotetext`, or post-process back to Quarto 1's `\footnote{}`?
   - **Recommendation: accept.** Reviewer B (**reviewer-read**) traces the change to Pandoc 3.12, commit `57272eab3`, "don't use footnotehyper for notes in longtable", closing #11857. The overview's "3.13 against 3.10" framing should say 3.12. The form is valid with `\makesavenoteenv{longtable}`: `\footnotemark` only bumps the counter, and the `\footnotetext` lines sit outside the savenotes box. Pandoc's own test pins it, and the form already appears in the `tex_fixup-margin__table-footnote-float` snapshot. A post-processor would be a multi-line regex with counter arithmetic. Change `footnotes-latex-xfail` to assert the new form, keep a PDF text check, and add a plan note. A "Differences from Quarto 1" entry in `migrating-markdown.qmd` is not needed, because that page covers qmd syntax and the `.tex` form is not visible to authors.
2. **LaTeX `--wrap` default: keep Pandoc's.** The question was: pass `--wrap none`, or keep Pandoc's 72 columns and fix the regex?
   - **Recommendation: keep the default and make the regex whitespace-tolerant** (`alt={Alt\s+text}`). Quarto 1 sets `kWrap = none` only for HTML and Typst (`formats-shared.ts:122`, `format-typst.ts:65`) and nothing for LaTeX (**reviewer-read**). The TeX fixup processors were ported from line-oriented Quarto 1 code written against wrapped output. A heuristic count finds at least 14 of 53 goldens with a wrapped body paragraph (the exact count needs a run), and the fixups' behavior on long lines is untested.
3. **Unsupported-standard wording: adopt Quarto 1's.** The question was: adopt Quarto 1's per-standard text, or keep q2's?
   - **Recommendation: adopt Quarto 1's** (`one PDF standard 'a-1a' is not supported by LaTeX and will be ignored`), one diagnostic per standard, printed with the user's original spelling, for LaTeX and Typst together. The two ported documents assert Quarto 1's regex, so they pass with no test edits. No doc quotes either wording, and no test asserts q2's. Producers: `tex_pdf_standard.rs:176` and `typst_compile.rs:202`. This is Gordon's call: nothing in the repo argues for q2's wording, but q2's single aggregated line is a defensible style choice.
4. **veraPDF (D2): deferred to `bd-ejvwhtiz`.** The question was: implement the opt-in validation now, or defer again?
   - **Recommendation: defer, and say so in the tag** ("D2 deferred, not planned") rather than leaving an xfail that implies a fix is coming. Reviewer C (**reviewer-read**) reports that Quarto 1 does not run veraPDF "only when it is on PATH". It checks `QUARTO_VERAPDF`, then a JAR installed by `quarto install verapdf`, then `PATH`, and it warns when none is found. A faithful port would add a warning to every `pdf-standard` render on a machine without veraPDF and fail the implicit no-warnings check. It also costs a JVM subprocess per standard, must be native-only (WASM has no subprocess), and Quarto 1's own documents are `not_os: windows`. One document gains from it. If Gordon wants it, make it its own plan with a native-only hook shared by `tex_compile` and `typst_compile`, a stated missing-tool policy, and a harness `requires` gate. The negated `printsMessage` checks in `ua2-unlabeled-figure-caption` and `ua-compliant` pass vacuously without veraPDF.
5. **Margin citations under citeproc (D42): option (a′).** Skip q2's citeproc in margin mode on the TeX family, let `cites.lua` mark the `Cite` nodes, let Pandoc's citeproc run after the Lua filters, and port the fixup slots (`format-pdf.ts:1102-1203`). This reverses D42 and the "no-ops for good" note, and the [margin plan](../plans/2026-12-05-latex-fix-plans-epic/03.1-margin-citeproc.md) records it. Option (a) as worded cannot work, because q2's citeproc has already replaced every `Cite` before `cites.lua` runs; (b) would rewrite every context of `cites.lua` in Rust. Q2's own citeproc could in principle replace Pandoc's, since the engine is separate from the ordering problem, but it would need a point between the Lua stage and the writer, or Rust marking of the `Cite` nodes. Gordon judged that a side track, and `bd-jzgzhwn1` records `pampa -F citeproc` as a fallback if Pandoc's citeproc causes trouble. Still unverified: whether the Pandoc leg can run `--citeproc` after the vendored filters, and the shape of Pandoc 3.13's `\bibitem[\citeproctext]` output (both are the plan's Phase 0).
6. **Brand shortcode: out of the LaTeX plans.** No plan or strand implemented it, and it fails in HTML too (verified: a rendered `{{{< brand color primary >}}}` writes `?brand` and warns `Q-16-3`). `bd-qnylgu69` was rewritten as "Implement the brand shortcode (color first, then logo)", a P1 `feature` out of scope for the LaTeX audit, and it owns `brand-latex-xfail`. `docs/guides/authoring/brand.qmd:859-870` still documents the shortcode as working.

## Disagreements between the reviewers

None on a fact. Four differences of emphasis:

- **Cross-reference producer.** Reviewer A reviewed the plan's account of Quarto 1 and kept the plan. Reviewer B showed the plan names a transform that does not run for TeX. I confirmed B's finding, so it prevails over A's "keep the plan" recommendation, though A's Quarto 1 facts all stand.
- **Pandoc version of the footnote change.** The overview says 3.13 against 3.10. Reviewer B says the change landed in 3.12. Reviewer A did not compare. I did not open Pandoc's changelog myself.
- **`author-meta`.** Reviewers A and C reached the same cause independently. The plan's Phase 0 guess ("the reader hands Pandoc a different shape") is partly right but the producer is q2's own transform.
- **`table-captions.lua` as the Quarto 1 reference for lost captions.** Reviewer A says `parsefiguredivs.lua:232,255` for cases 4 and 5. The plan and the initial question say `table-captions.lua`. A's reading is more specific, and the two files serve different cases (see finding 4).

## What nobody could determine

- Whether the Pandoc leg can run `--citeproc` after the vendored Lua filters for TeX (decision 5).
- Where the text `T7` goes in the `table-captions-bottom` AST (an AST dump settles it).
- What LaTeX prints for `\ref` to an unnumbered `\section` (check once in a PDF).
- Whether Quarto 1 maps a Lua `warn()` to INFO in its own test log. The source shows only a stderr write.
- The exact count of goldens that a `--wrap none` change would alter (14 is a lower-bound heuristic).
- The mechanism behind the 18-character file-name quirk (inferred from the 79-column wrap).
- Pandoc 3.12 and 3.12.1 changelog entries were read by reviewer B, not by me.
- Whether `knitr` and the TeX toolchain differ between this machine and Quarto 1's reference run.

## Cheapest experiments for the Phase 0 unknowns (reviewer C, inferred)

Each is one command pair. Run them before scheduling a plan.

- **7655 column widths.** Save the kable pipe table as a plain `.md`. Run `pandoc -f markdown -t latex` on it and `q2 render` of the same table (in a scratch directory), then diff the `\begin{longtable}` line. If Pandoc alone writes the `p{}` spec, pampa's pipe-table width rule is the producer. If not, the knitr cell output path is.
- **7045 propagation.** Copy the document, drop the Jupyter dependency (three images with `{fig-pos=t}`, `layout-ncol: 2`), and render to LaTeX. If the outer figure gets `[t]`, the drop is specific to cell options reaching the div attributes.
- **Implicit-figure `fig-alt`.** Run `grep -n fig-alt crates/quarto-core/src/transforms/image_alt_normalize.rs`, then dump the AST (`--to native`) for the unlabeled case and see whether `fig-alt` survives on the `Image`.
- **Lost caption.** `q2 render --to native` for case 4: an empty `Caption` with the text left in the `Div` means `tbl-cap` is never moved.
- **Images wrap.** Not needed to find the cause (Pandoc 3.12.1). One Quarto 1 render with a 3.13 Pandoc would confirm it.
- **`author-meta`.** Settled. Remove it from Phase 0.
