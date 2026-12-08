# P1 — `--to latex` (no compile step)

> **Superseded (2026-11-20, plan 10.4).** The [TeX output epic](2026-09-23-pandoc-hybrid-latex.md) and its [73 plans](2026-11-18-tex-output-epic/index.md) replace this plan, and all of them have landed. The epic's "Accounting of the earlier plans" maps every item below to the plan that carried it. This file is kept so that existing links stay valid; do not work from it.

**Date:** 2026-09-23 (split out from the single-doc plan, 2026-09-24)
**Epic:** [`2026-09-23-pandoc-hybrid-latex.md`](2026-09-23-pandoc-hybrid-latex.md) — read
it first for scope, the five cross-cutting Decisions, and the 2026-09-24 review findings
(several of this doc's own bullets exist *because* of that review — marked inline).
**Design (authoritative, epic-side):** [`../designs/pandoc-hybrid-architecture.md`](../designs/pandoc-hybrid-architecture.md)
**Research:** [`../research/2026-09-23-latex-pdf-pandoc-q1-inventory.md`](../research/2026-09-23-latex-pdf-pandoc-q1-inventory.md)
**Depends on:** nothing outstanding. The pandoc-hybrid-writer epic landed on `main`
(Pandoc-write stage, `BinaryDependencies::discover`, vendored filters at Quarto 1 v1.11.6,
shim Route R/N dispatch, pandoc 3.13). **Rev 7 (2026-11-17):** citations below were
re-checked against `main` at `a3cb3e2de`; re-verify any that name a line number before
editing.

## Status

- [x] Confirmed `FormatIdentifier::Pdf`\'s pre-existing semantics are inert (done
      2026-09-24 as part of the epic-level review — see the epic doc's Review findings
      B2). This phase's own CLI-gate bullet below builds on that finding.
- [ ] Everything else: not started.

## Checklist

*Core wiring (re-checked against `main`, Rev 7):*
- [ ] Add `FormatIdentifier::Latex` (`crates/quarto-core/src/format.rs`); it does not
      exist. `Pdf` exists and is inert. Admit **both** `Latex` and `Pdf` through
      `FormatIdentifier::is_pandoc_hybrid()`, the predicate `render.rs` checks
      (`!is_native() && !is_pandoc_hybrid()`, around line 2067). Flip
      `test_is_pandoc_hybrid_predicate`, which asserts `Pdf` is not hybrid, and remove
      the doc comment saying `Pdf` is deliberately absent. Each admitted variant
      **must** get a `pandoc_writer_name_for` arm (`Pdf` maps to `latex`, as `Typst`
      maps its extension `pdf` to the writer `typst`) and, where needed, a
      `pandoc_invocation_args_for` arm, plus `output_extension_for` and
      `canonical_name` coverage. Replace the stub `crates/quarto-core/src/pandoc_formats/latex.rs`,
      which says `--to latex` returns `Unknown format` by design until this epic.
      Recheck how `Format::from_format_string` handles `latex`, `pdf` and `pdf+smart`.
- [ ] `PandocWriteStage`\'s `output_path`/`is_intermediate` branching needs a `Latex`/
      `Pdf` arm. On `main` it is hard-wired to typst (`is_typst` appears about 15 times
      in `stage/stages/pandoc_write.rs`: `output_path` at line 1109, `is_intermediate`
      at 1497, heading-shift at 833, plus typst-only template, root-dir and citation
      handling). Generalize those sites into a per-format notion rather than copying
      each `is_typst` branch; typst's `RequestPost::CompileTypst` is the precedent
      for a post step that the wasm host also needs to know about, though latex stays
      native-only (see the wasm bullet below): for `Latex`, pandoc's `.tex` output *is* the final artifact
      (`is_intermediate: false`); for `Pdf`, pandoc writes an intermediate `.tex` that
      `LatexCompileStage` (P3) then compiles, so `output_path` must redirect to
      `ctx.output_path().with_extension("tex")` and `is_intermediate: true` — without
      this, `PandocWriteStage` writes raw `.tex` text straight to the final `.pdf` path.
      Load-bearing; found by the 2026-09-24 blank-slate review (bucket A, finding 2).
- [ ] Invocation builder: `--to latex`, `standalone: true`,
      `variables: {graphics: true, tables: true}`, `default-image-extension: pdf`,
      `pdf-engine: lualatex` default (note the format-level default vs. the
      engine-resolution-fallback default of `pdflatex` — Q2 needs to replicate which
      one wins, not just pick one), `metadata: {block-headings: true}`, execute
      defaults (`fig-width: 5.5`, `fig-height: 3.5`, `fig-format: pdf`, `fig-dpi: 300`).
- [ ] KOMA-script defaulting in Rust: `documentclass: scrartcl`, `papersize: letter`,
      class options `DIV=11` + `numbers=noendperiod` (unless `lang: de`), each dropped
      if the user's own `classoption` sets the same key; `\KOMAoption{captions}{…}`
      header-include from `tbl-cap-location`/`fig-cap-location`. Gated off entirely by
      a custom `template`/`template-partials` or an out-of-list `documentclass`.
      **Epic Decision 2 (settled): use the correctly-spelled `scrbook` in the opt-out
      list** — do not replicate Q1's `"srcbook"` typo; document the divergence.
- [ ] Heading-shift `-1`: **compute from the fully-resolved AST immediately before the
      wire-format cut, not `DocumentProfile.outline`** (same caveat the typst plan's
      Rev 3 note flagged for itself — a heading from `results: asis` code output must
      count). `number-sections` on, no explicit `top-level-division`/
      `shift-heading-level-by` override.
- [ ] `documentclass: scrbook` → force `number-sections: true` (issue #2369 parity).
- [ ] `pdf-standard` normalization → `variables.pdfstandard` map (`standards`/
      `version`/`tagging`) + `pdf-standard-applied` metadata (consumed later by a
      verapdf follow-on, not by this plan). Source precedence: render → metadata →
      `QUARTO_PDF_STANDARD` env.
- [ ] Pandoc-defaults forwarding allow-list: only 5 of the originally-listed 7 keys are
      actually missing (2 — `template`, `reference-location` — are already registered
      on the epic branch, per the 2026-09-24 review). Add the missing 5 to
      `PANDOC_DEFAULTS_ALLOW_LIST` in
      `crates/quarto-core/src/pandoc_filters/format_defaults.rs`: `pdf-standard`,
      `cite-method`, `citation-location`, `code-annotations`,
      `tbl-cap-location`/`fig-cap-location`/`cap-location`. Register `template` in
      `FORMAT_PATH_KEYS` only if it turns out not to already be (re-verify at execution
      time; the review found it already there).
- [ ] `cite-method`/`pdf-engine` also flow into `QUARTO_FILTER_PARAMS`, read by Lua as
      `quarto.doc.cite_method()`/`quarto.doc.pdf_engine()` — confirm these two keys
      reach P4's params builder (may already be there for other formats; verify, don't
      assume).
- [ ] Math delivery: confirm `Equation` is Route N for the latex leg too (same as
      typst/epub — the epic's design doc freezes this format-agnostically), one-line
      confirmation against the epic's landed code, not open design work.

- [ ] **Transform buckets.** Every new pipeline transform needs a bucket (B1 to B4)
      in `pipeline.rs` and a phase (`Normalization`, `Crossref`, `Navigation`,
      `Finalization`); `test_build_transform_pipeline_phase_ordering` enforces the order.
      Presentation transforms that consume floats, captions or resolved refs run in
      `Finalization`, after `crossref-render`, and join through a named seam, not an
      inline `if is_latex`. `editorial-marks-typst` (B3) is the precedent.
- [ ] **Wasm and hub host.** `latex` and `pdf` are `FormatClass::Neither` in
      `pandoc_request/formats.rs`. Confirm they stay there and that nothing this phase
      adds is reachable on `wasm32` (the vendored-template embed is fine; any subprocess
      use is not).
- [ ] **`ResourceCopyFlushStage` for `Pdf`.** Typst needs queued image copies flushed
      before its compile stage reads them off disk; a `pdflatex` run needs the same. P3
      owns the stage list; P1 only records that `Latex` (no compile) does not need it.

*Engine output for LaTeX targets (inbound from the knitr execution-records epic,
2026-10-30; every item is a verification, not yet a decision):*
The knitr epic (`claude-notes/plans/2026-10-30-knitr-execution-records-epic.md`, branch
`feature/knitr-execution-records-epic`, decision 13) renders chunk output for HTML, Typst
and docx through a shared Rust presenter, and sends `latex`, `beamer` and `pdf` targets
to per-chunk fallback units (knitr's own markdown) until this epic exists. Removing that
fallback means the format-aware behavior Quarto 1 keeps in engine code is reproduced or
confirmed already covered by the vendored Lua. Sources are Quarto 1 paths under
`external-sources/quarto-cli/`, checked on 2026-10-30. **Rev 7 (2026-11-17):** the knitr and
one-presenter-path epics have landed on `main`. `LATEX_TARGETS` in
`crates/quarto-core/src/engine/knitr/target_route.rs` is now `latex`, `beamer`, `pdf`
and `context`; `context` is out of this epic (strand `bd-lo1cs7u5`), and the fallback
diagnostic reads "LaTeX and ConTeXt".
- [ ] **Default figure placement.** For a LaTeX target with no `fig-pos`, no layout and
      code included, Q1 sets `fig-pos='H'`. It does this twice: in the knitr hooks
      (`src/resources/rmd/hooks.R:659-668`) and in the Jupyter path
      (`src/core/jupyter/jupyter.ts:1625-1632`). Decide where q2 does it once, and whether
      `filters/layout/latex.lua` already does.
- [ ] **LaTeX sizes back to percentages.** knitr turns sizes such as `0.5\linewidth` into
      percentages for layout (`latex_sizes_to_percent`, `hooks.R:645`, `:1143`).
- [ ] **Animated figures.** For LaTeX, `fig.show: animate` becomes an `{=latex}` block
      using the `animate` package plus a LaTeX dependency (`hooks.R:708-734`); every other
      format gets a gifski GIF (`hooks.R:115-123`). Needs a decision on whether the
      `animate` package dependency reaches the template.
- [ ] **Table dialect.** `df-print: paged` is downgraded to `kable` outside HTML
      (`src/resources/rmd/execute.R:142-150`), and kable and `df_print` emit LaTeX
      `tabular` for LaTeX targets. A knitr result captured under LaTeX therefore holds
      LaTeX and is only valid for that format (an inference, untested); the knitr epic
      decides in its record plan (KNR-3) whether the target format enters the unit hash.
- [ ] **Jupyter display priority.** For LaTeX, `text/latex` and `application/pdf` outrank
      the other display types (`src/core/jupyter/display-data.ts:45`), and `text/latex`
      math is converted to markdown math for every other target
      (`src/core/jupyter/jupyter.ts:1326-1329`). Confirm the shared presenter's mime
      selection takes the target format as an input.
- [ ] **Target detection.** Q1's R side tests `is_pandoc_latex_output`
      (`execute.R:643`: `latex`, `beamer`, `pdf`); the Jupyter side passes `toLatex`.
      Make sure q2's single notion of "LaTeX target" covers the same three formats
      (beamer is a sibling plan; its follow-on sketch should inherit this).

*Added 2026-11-08, inbound from the one-presenter-path epic review
(`claude-notes/plans/2026-11-07-one-presenter-path-epic.md` on the local branch
`feature/riu-follow-up-review`; verifications and rules, not yet design):*
- [ ] **Plain render and the fallback diagnostic.** That epic (decision 4) puts a plain
      `q2 render` of a knitr document on the recorded route, so a record is wanted on
      every render. `plan_capture` (`crates/quarto-core/src/engine/knitr/target_route.rs`)
      then says its info diagnostic ("knitr output for LaTeX is not presented from the
      execution record") once per document on every LaTeX render. Gordon's rule for these
      cases is to degrade quietly, as the other fallbacks do. That epic keeps plain render
      quiet while LaTeX is on fallback; confirm the diagnostic's fate here when the
      fallback is removed.
- [ ] **Julia on LaTeX targets.** With a record wanted, Julia is presented by the shared
      presenter through the Jupyter-shaped path. Whether that path is format-neutral for
      LaTeX is unverified. The first item above (`fig-pos='H'`, set for Jupyter at
      `jupyter.ts:1625-1632`) must cover Julia as well as knitr and Jupyter. That epic's
      OPR-0 measurements report what Julia does today for the LaTeX family; read them first.
- [ ] **Cached knitr chunks (decided 2026-11-08, Gordon).** On a structured target, a knitr
      chunk that asks for the cache uses knitr\'s finished-markdown fallback and emits no
      record; it degrades quietly. LaTeX targets are already fallback and keep knitr\'s
      cache. When LaTeX moves to the structured route the same rule applies.
- [ ] **Parity bar.** When LaTeX moves to the structured route, use knitr epic decision 26
      (Identical and SyntaxLevel only; anything else needs a signed-off allowlist entry),
      the bar chosen 2026-11-08 for plain render of Julia and knitr.
- [ ] **Other targets are not this epic\'s.** pptx, context and other pandoc targets fall
      back through `UncoveredTarget`. Strands track them outside every plan: bd-4y5scdhp
      (pptx; `main` already presents pptx from the record, so check whether the strand needs
      closing), bd-lo1cs7u5 (context), bd-ka76vcrp (other targets). Only `latex`, `beamer`
      and `pdf` belong here.

*Lua verification (already vendored — confirm reachability, don't re-copy):*
- [ ] Confirm the latex-conditional Lua files are reachable through the shim's
      dispatch for `FormatIdentifier::Latex`: `filters/quarto-post/latex.lua` (642
      lines — margin notes, callout tcolorbox rendering, longtable fixups),
      `filters/layout/latex.lua` (760 lines — float/panel renderer),
      `filters/customnodes/latexenv.lua`, `latexcmd.lua`,
      `filters/quarto-post/latexdiv.lua`, `filters/common/latex.lua`,
      `filters/quarto-post/pdf-images.lua` (SVG→PDF via `rsvg-convert`),
      `filters/quarto-post/landscape.lua`, `filters/quarto-post/cites.lua` +
      `filters/layout/cites.lua`, `filters/quarto-post/bibliography.lua`,
      `filters/layout/meta.lua`\'s `layout_meta_inject_latex_packages`. Re-verify
      byte-identity against the epic's actual landed vendored tree first (live
      caveat).

*Template vendoring:*
- [ ] **Re-verify the inventory first.** The file counts and line counts below were taken
      against Quarto 1 v1.11.3; the vendored tree and pins are now v1.11.6 and pandoc 3.13.
      The local `external-sources/quarto-cli` clone had no v1.11.6 tag on 2026-11-17, so
      fetch it, then diff `src/resources/formats/pdf/` and the latex Lua files between the
      two tags before vendoring.
- [ ] Vendor the 22-file template tree from `src/resources/formats/pdf/pandoc/`:
      `template.tex` + 15 Quarto-division `.tex` partials (`babel-lang`, `before-bib`,
      `biblio`, `biblio-config`, `citations`, `doc-class`, `graphics`, `after-body`,
      `before-body`, `pandoc`, `tables`, `tightlist`, `before-title`, `title`, `toc`) +
      7 Pandoc-division `.latex` partials kept in sync with Pandoc (pinned at 3.13 on `main`; the 22-file count was taken against ≥3.6.3)
      (`after-header-includes`, `common`, `document-metadata`, `font-settings`,
      `fonts`, `hypersetup`, `passoptions`) — **skip** `latex.template`/`latex.common`
      (reference copies of pandoc's own template, not used at render time).
- [ ] **Implement the override-by-name staging mechanism** — new relative to every
      sibling follow-on: Pandoc resolves `$partial()$` calls relative to the
      template's own directory, so the staged files override Pandoc's *built-in*
      partials by name (this is how Q1's `common.latex` tweak takes effect). Extend
      (or add a sibling to) the `vendored-pandoc-filters` lint rule's "Ours vs. pinned"
      bookkeeping to cover this subtree, recording the Pandoc-version coupling on the
      7 Pandoc-division partials explicitly (they track Pandoc's own template, not
      just Q1's).
- [ ] Follow the existing embed-and-materialize pattern
      (`crates/quarto-core/src/pandoc_filters/{mod.rs,bundle.rs,harness.rs}`; `TYPST_TEMPLATE_DIR`
      is the template precedent, and `pandoc_request/typst_pdf.rs` shows how a second tree
      is exported separately from the share tree) rather
      than inventing a new one — same reuse the typst plan's Rev 4 note established.
      Verify no positional coupling to the `<share>/filters/` + `<share>/pandoc/
      datadir/` sibling layout the Lua filters need (different Pandoc mechanism:
      `--template` resolution vs. the Lua filter search path — likely independent, but
      confirm against `harness.rs`\'s actual invocation shape).

*The `.tex` postprocessor (the largest net-new Rust code in this phase):*
- [ ] Implement the 5 **Lua↔TS marker-comment pairs** (epic Decision 3, settled:
      reimplement the TS half in Rust as post-Pandoc text passes; patch vendored Lua
      only per-pair if one proves awkward):
      - `%quarto-define-uuid:` (emitted by `floatreftarget.lua`) → GUID substitution.
      - `%bib-loc-124C8010` (emitted by `bibliography.lua`, cite-method ≠ citeproc) →
        biblatex `\printbibliography[heading=none]` / natbib
        `\renewcommand{\bibsection}{}\bibliography{...}` placement.
      - `{?quarto-cite:key}` (emitted by `cites.lua`/`layout/cites.lua`) → margin
        citation resolution (`\fullcite`/`\bibentry`, or the two-pass
        index-and-suppress-and-replace dance for citeproc margin citations).
      - `5CB6E08D-list-annote-N` (emitted by `code-annotation.lua`) → code-annotation
        marker rewriting in `Verbatim` environments.
      - `% quarto-tables-in-margin-AB1927C9` (emitted by `latex.lua`) → margin-table
        column-width widening.
- [ ] Implement the remaining ~8 standalone line processors (no Lua counterpart):
      side-caption environments; callout `[H]` float-hold; longtable-caption
      relocation for `tbl-cap-location: bottom`; footnote→sidenote conversion for
      `reference-location: margin`; caption-footnote lifting; the two-pass structure
      itself (some processors need a second pass over the already-rewritten text).
- [ ] Per the repo's "no DOM postprocessor, prefer AST transforms" rule: evaluate
      whether float-hold-for-callouts and sidenote-conversion can move earlier
      (pre-cut AST transforms) rather than post-Pandoc text rewrites — but anything
      reacting to *Pandoc's own* latex-writer output (longtable caption syntax,
      `Verbatim` annotation markers) is inherently post-Pandoc and stays a text pass.
- [ ] Golden-test methodology: `.tex` is plain text (like typst's `.typ`) — direct
      text-diff/insta-snapshot on the `.tex` source for this phase; compile-to-PDF
      checks are P3's problem.
