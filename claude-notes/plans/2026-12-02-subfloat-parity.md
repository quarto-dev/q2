---
title: 'Subfloat parity with Quarto 1: figure and table panels numbered "Figure 1 (a)", measured against Quarto 1'
date: 2026-12-02
description: 'Plan for sub-figures and sub-tables across the engines q2 runs. The presenter already writes the panel ids and the group caption (OPR-7j). The missing half is the model: the crossref index has no parent link and numbers a group after its panels. The plan measures Quarto 1 first, collapses the presenter''s group predicate into one value, adds the parent link and per-parent numbering to the Rust index (nesting rule, as in Quarto 1), ports Quarto 1''s two table passes as a normalization transform, and then does the writers. Replaces the 2026-11-09 draft.'
status: draft
---

**Status: ready for review (Claude, 2026-12-02); not approved.** It replaces the
2026-11-09 draft (`2026-11-09-subfloat-parity-draft.md`, deleted in the commit that added this file) and the first-round
review note, which was folded in. It was written from a read of the code and of Quarto 1's Lua and TypeScript at
`external-sources/quarto-cli` `07cd4e352`, in a tree at `630fb671b`. Marks: (read) I read the code, (relied) carried from an
earlier document and not re-run, (guess) my inference. **Nothing here was rendered in the session that wrote it**
(no build was available), so every rendered claim is (relied) until Phase 0 re-measures it.

**Tracking surface: the strands, not this file.** Do not open a strand for work in this checklist.

| Strand | What it is |
|---|---|
| `bd-plcqhfcn` | Umbrella: subfloat support (parent and child ids, nested numbering, "Figure 1a"). Deferred by design in [the crossref design plan](2026-04-15-crossref-design.md). |
| `bd-gbaykhth` | The Jupyter family had no panel synthesis for `fig-subcap` and `tbl-subcap`. Figures are done by OPR-7j; tables are not. |
| `bd-au5gts6e` | knitr numbers the panels of a multi-plot `fig-subcap` cell as separate figures. Probably the same root cause as the missing parent link (guess, Phase 2 confirms). |
| `bd-lnb5x22l` | Lightbox galleries for subfigures. Follow-on; blocked by `bd-plcqhfcn`. |

**Related:** [OPR-7j](2026-11-10-opr-7j-group-caption-and-panel-ids.md) (done: group caption and panel ids for every engine),
[the float layout class taxonomy](../designs/float-layout-class-taxonomy.md) (the HTML classes, designed, not implemented),
[the one-presenter epic](2026-11-07-one-presenter-path-epic.md) (complete through OPR-9g).

## Overview

Quarto 1 treats a cell with several figures or tables, a label and a `*-subcap` list as one float with panels: "Figure 2",
then "Figure 2 (a)" and "Figure 2 (b)", and `@fig-x-1` resolves to "Figure 2 (a)". q2 does this unevenly. The presenter writes
the right markup for figures on every engine, but the Rust crossref index never links a panel to its group, so each panel counts
as its own figure and the group is numbered after its panels. Tables get no panel ids on any engine.

**Goal.** Parity with Quarto 1 for sub-figures and sub-tables, across knitr, Jupyter and Julia, in the formats q2 writes,
measured against Quarto 1 itself rather than argued.

**Not in scope.** Lightbox galleries (`bd-lnb5x22l`, a follow-on), the `layout-*` options beyond what the corpus shows
is needed, formats other than the ones Phase 1 puts in the first slice.

## Evidence

### Quarto 1's model (read)

- **A subfloat is found by nesting.** `crossref_mark_subfloats` (`resources/pandoc-filters/filters/crossref/preprocess.lua`)
  sets `parent_id` on every `FloatRefTarget` found inside another one's `content`, without looking at the id. A float nested
  two levels deep gets the outermost float as its parent (the topdown walk stops after the outer node).
- **Numbering.** A float with a parent takes `nextSubrefOrder()`; only a top-level float's `indexNextOrder` resets that
  counter (`crossref/figures.lua`, `crossref/index.lua`). A reference to a panel renders the parent's number, then ` (`, the
  subref label, `)` (`crossref/refs.lua`). The panel caption gets `(a) ` prepended (`prependSubrefNumber`, `crossref/format.lua`).
- **Figures: the engine writes panel ids.** Jupyter and Julia (one TypeScript conversion) write `label-N` from
  `nextOutputSuffix` (`jupyter.ts`), where `N` counts display-data outputs. knitr writes them in the plot hook (`hooks.R`),
  counting plots.
- **Tables: Lua writes them, for every engine.** Quarto 1's Jupyter writer labels no table output (`shouldLabelOutputContainer`,
  `labels.ts`). The cell div keeps `tbl-cap` and `tbl-subcap` as attributes. `forward_cell_subcaps`
  (`quarto-pre/parsefiguredivs.lua`) gives each table in a `cell-output-display` div its subcaption and the id `label-i`;
  `table_captions` (`quarto-pre/table-captions.lua`) decides main caption, per-table captions and labels by the counts of
  tables and captions, and edits Pandoc tables, raw HTML, raw LaTeX and paged HTML tables.

### q2 today

| Fact | Mark |
|---|---|
| The presenter writes, for a figure group on every engine: the label as the cell div's id, panel images `label-N` with the subcaption as alt text, the `fig-cap` as the closing group caption. The group rule is `label_on_cell` / `cell_caption` / `plot_image_id` in `presenter/options.rs`, with the plot count set in `presenter/cell.rs`. knitr reads `figure_count`; the others read `plot_count >= 2`. | read |
| `CrossrefEntry.parent` is always `None` (`crossref_index.rs`, "subfloats deferred") and nothing reads it. | read |
| `CrossrefIndexTransform::visit_custom` indexes a node's children before the node, so panels take numbers 2 and 3 and the group 4. | read |
| `FloatRefTargetSugarTransform` runs before `CrossrefIndexTransform` in both `build_transform_pipeline` and the analysis (LSP) pipeline; both run the index. | read |
| q2 has no port of `forward_cell_subcaps` or `table_captions`. The presenter forwards `tbl-cap` and `tbl-subcap` as cell-div attributes and nothing consumes them. | read |
| A table group (`tbl-cap` plus `tbl-subcap`, two markdown tables) renders the same on Julia, knitr and Jupyter, plain and recorded: `@tbl-x` resolves, the group caption text is lost (`quarto-uncaptioned`), panels have no ids, `@tbl-x-1` and `@tbl-x-2` are unresolved with two warnings. | relied (draft, ran 2026-11-10) |
| A figure group renders as Figure 2 and 3 (panels) and Figure 4 (group); `@fig-x`, `@fig-x-1`, `@fig-x-2` resolve with those numbers. Quarto 1 gives "Figure 2", "Figure 2 (a)", "Figure 2 (b)" with panel captions "(a) First." and "(b) Second.". | relied (7j reviews, ran 2026-11-10) |
| Later figures: a group of n panels makes q2 count n + 1 figures, so every later figure is n too high against Quarto 1. | relied (7j D14, derived) |

### Where the engines differ

In Quarto 1 the engines already differ at the edges; in q2 they share the presenter, which implements the `hooks.R` group rule
and one narrowed Jupyter rule.

| Case | Quarto 1 | q2 presenter |
|---|---|---|
| Labeled multi-output cell, no `fig-subcap` | Jupyter and Julia label the cell and write `label-N` panel ids; knitr labels the cell only when `fig-cap` and `fig-subcap` are both set | No group (the `hooks.R` rule) |
| Panel suffix counter | Jupyter and Julia: counts all display-data outputs. knitr: counts plots. | By position among plots and included graphics |
| `fig-cap` as a list | Jupyter and Julia: each output gets its own caption, no group caption. knitr: not handled the same way. | First entry is the group caption |
| One-plot group (label, `fig-cap`, `fig-subcap`) | knitr: label on the cell and `#label` on the image | knitr as Quarto 1; Jupyter and Julia: not a group |
| knitr chunk with no resolved options | not applicable | no `figure_count`, takes the generic path |
| Non-`fig-` label such as `foo` | Julia wrote `foo-1`, `foo-2` (pre-flip route) | only `foo` on the cell, no panel ids |
| Tables | Lua, same for every engine | gap on every engine |

All rows are (read); the Quarto 1 side of the first three is from `labels.ts` and `jupyter.ts`, the q2 side from 7j's design rules.
None has been compared by rendering both. Phase 0 does.

## Design

**D1. One home for the group decision in the presenter.** A small value, `PanelGroup`, computed once per cell in
`presenter/options.rs` from the label, the caption lists and the plot count. `label_on_cell`, `cell_caption`, `plot_image_id`
and `cell_div_id` ask it instead of repeating the predicate. A pure refactor, guarded by the pinned corpus from Phase 0. It
keeps both gates (`figure_count` for knitr, `plot_count` for the others), because 7j kept them on purpose: filling
`figure_count` for Jupyter would change every single-figure labeled Jupyter cell.

**D2. The presenter's figure markup does not change.** The envelope stays exactly what 7j writes. The parent link comes from
nesting (D4), which the markup already has: `Div#fig-x.cell` holds the panel images in `cell-output-display` divs and the
reader promotes each to a float. No marker is added. Figure cells keep their bytes on every engine; the page changes only in
numbering, deliberately (see "Deliberate differences").

**D3. Tables: the presenter forwards the Quarto 1 envelope; a Rust transform labels the tables.** The presenter keeps writing
`::: {#tbl-x .cell tbl-cap=… tbl-subcap=…}` with one `.cell-output-display` div per output. A new normalization transform ports
`forward_cell_subcaps` and `table_captions` for the direct route: it gives each table `label-i` and its subcaption, writes the group
caption, and removes the two attributes. It runs before `FloatRefTargetSugarTransform`, in both pipelines. The presenter cannot
do this because it would have to edit the markdown text of each output (a pipe table, kable, raw HTML, LaTeX), which is the
Lua's job on the AST. The pattern has a precedent: `transforms/cell_renderings.rs` ports `cell-renderings.lua` and is fed by an
attribute the presenter forwards. Whether Pandoc-written formats need the vendored Lua to keep running, or the Rust transform
applies to them too, is a Phase 1 question (the Lua passes act on the same attributes, so the two must not both run).

**D4. The model, in Rust.** `CrossrefIndexTransform` keeps a stack of enclosing indexed floats. A float found inside another
is a subfloat: `parent` is set at construction (to the outermost enclosing float, as in Quarto 1, unless Phase 1 shows
otherwise), its `order` comes from a per-parent counter with an empty section path, and it does not advance the per-type
counter. Visit order stops mattering. Resolution renders "Figure 2 (a)" from the parent's number and the subref label.
`CrossrefRender` adds the `(a)` caption prefix and, for HTML, the taxonomy classes (`quarto-subfloat-<ref>`,
`data-qf-subfloat`, `quarto-layout-cell-subref`).

### Deliberate differences

- **Later figures renumber.** After a figure group, every later figure's number drops by n, because the group is now one
  figure. This matches Quarto 1 and is a visible change for existing documents that have groups on knitr, Julia or
  Jupyter. It needs a docs note and a line in the PR, not a surprise in review.
- Any difference the corpus shows that is not fixed is signed in the parity allowlist (Phase 8), never left silent.

## Phases

Every phase starts with its tests. Phases 0 to 2 add only tests, fixtures and notes and change no product code. Phase 3 is
Gordon's. Phases 4 onward are written at the level the evidence supports now and are re-checked after Phase 3.

### Phase 0: pin, corpus and oracle (tests first)

- [ ] Pin today's presenter markdown for the group cases on knitr, Jupyter and Julia through `present_units` (`presenter/document.rs`),
      including the table envelope and an explicit nested-div cell. This is the byte-for-byte guard for D1 and D2.
- [ ] Find how existing tests run Quarto 1 as an oracle (the parity harness `crates/quarto-core/tests/integration/opr_parity_harness.rs`,
      the 7j review's Quarto 1 runs, the maintainer's notes on running Q1 against q2's vendored filters). Say which one this
      corpus uses.
- [ ] Write the corpus, each case a small `.qmd` or stored notebook: `fig-subcap` and `tbl-subcap` with a label and a parent
      caption; the same without a parent caption; unlabeled; fewer or more subcaps than outputs; `fig-subcap: true`;
      `layout-ncol` and `layout-nrow`; explicit nested divs (`::: {#fig-x}` containing images with ids); markdown images in a
      div; a table pair; a group beside an ordinary figure and an ordinary table; references `@fig-x`, `@fig-x-1`, `@tbl-x-1`
      and whatever else Quarto 1 accepts; chapter numbering in a book; each on knitr, Jupyter and Julia; HTML and Typst.
- [ ] Add the engine-difference cases, each on knitr, Jupyter and Julia, rendered by Quarto 1 and by q2 and compared: a
      labeled multi-output cell with no `fig-subcap`; a plot beside a markdown or HTML display output; an included graphic
      beside a plot; a one-plot group with a label, `fig-cap` and `fig-subcap`; a knitr chunk with no resolved options; a
      non-`fig-` label (`foo`); `fig-cap` as a list.
- [ ] Add a later-figure case per engine (a figure after a group), since its number changes (see "Deliberate differences").
- [ ] A runner that renders each case with Quarto 1 and q2 and compares structure and numbers (resolved reference text, caption
      prefixes, panel ids), not bytes. It skips cleanly when R, Python or Julia is absent. Re-render the "ran" rows of
      "q2 today" on a current build.

### Phase 1: read Quarto 1 end to end (a note)

- [ ] A research note under `claude-notes/research/` with file marks: `parsefiguredivs.lua`, `crossref/preprocess.lua`,
      `crossref/format.lua` (`prependSubrefNumber`, the `subref` label option), `crossref/tables.lua`, `table-captions.lua`,
      `customnodes/floatreftarget.lua` (render), `jupyter.ts` (`resolveCaptions`, per-output ids), `hooks.R`, and what each writer
      does with a subfloat. Say which pieces are engine-side and which pandoc-side.
- [ ] Settle: nearest versus outermost parent for a float nested two deep; how q2 reads the label-style options
      (`fig-labels`, `subref-labels`) today; whether the Rust table transform applies to Pandoc-written formats or the
      vendored Lua keeps handling them (the two must not both run); the exact slot of the transform; what Typst, LaTeX and
      docx need; why `clear_matching_id` (`float_ref_target.rs`) exists and whether D4 makes it unneeded.

### Phase 2: the baseline report (a note)

- [ ] Run the Phase 0 corpus for every engine, route and format; classify each case as identical to Quarto 1, differing in a
      nameable way, or failing. A table like the OPR-7c report, with a table section that says how many cases are a gap
      against nothing (no earlier correct behavior) and how many differ in a nameable way. Link it from the strands and say
      whether `bd-au5gts6e` is the same gap as the missing parent link.

### Phase 3: decisions \[Gordon\]

- [ ] Accept or change D3 (table labeling as a transform, not in the presenter).
- [ ] Accept or change nesting as the only parent signal (D2, D4).
- [ ] Decide whether the first slice is figures only or figures and tables, and which formats are in it. If tables ship
      later, record that as a named second slice, not an open end.

### Phase 4: D1, the presenter refactor (tests first)

- [ ] Tests: the Phase 0 pin passes before and after; one unit test per group-rule row in "Where the engines differ".
- [ ] Introduce `PanelGroup` in `presenter/options.rs`; route `label_on_cell`, `cell_caption`, `plot_image_id`, `cell_div_id` through it.
      No output change; one commit. `cargo nextest run -p quarto-core presenter` and the 7j integration test pass unchanged.

### Phase 5: D4, the model for figures (tests first)

- [ ] Index unit tests: a parent and two children (numbers "2", "2 (a)", "2 (b)"); two groups and a later figure; a
      group nested two deep; chapter numbering; visit-order independence; a duplicate panel id. All fail before the change.
- [ ] `CrossrefIndexTransform`: the stack, `parent` set at construction, the per-parent counter, no per-type counter advance.
- [ ] `CrossrefResolveTransform` (`build_resolved_ref`): the parent's number, ` (`, the subref label, `)`. Panel references
      `@fig-x-1` and `@fig-x-2` resolve with no warnings.
- [ ] `CrossrefRender` for HTML: the `(a)` caption prefix and the taxonomy classes per
      [the taxonomy design](../designs/float-layout-class-taxonomy.md).
- [ ] Both pipelines (render and analysis) pick up the change; the LSP outline and hover numbers follow.
- [ ] End to end: `cargo run --bin q2 -- render` on a Jupyter, a knitr and a Julia fixture group; inspect the HTML for "Figure 2",
      "(a) First.", `@fig-x-1` as "Figure 2 (a)"; record the invocation and the snippet in the notes below. If `hub-client` is
      touched, rebuild the preview chain (`npm run build:wasm`, `cargo xtask build-q2-preview-spa`, `cargo build --bin q2`) and
      look at a nested `Figure` in a browser.

### Phase 6: D3, tables (tests first)

- [ ] Transform unit tests for each case in `table_captions`: subcaps with and without a main caption, one caption over several
      tables, several captions, one table, an empty subcap, `tbl-subcap: true`; raw HTML tables as far as Phase 1 says the direct
      route needs them.
- [ ] The transform, in both pipelines, before `FloatRefTargetSugarTransform`; it removes `tbl-cap` and `tbl-subcap` from the cell div.
      Order of delivery: group caption first (cheapest, independent of numbering), then panel ids, then "(a)" through D4.
- [ ] End to end through `q2 render` on all three engines: `@tbl-x`, `@tbl-x-1`, `@tbl-x-2` resolve, "Table 1 (a)".

### Phase 7: other writers and consumers

- [ ] Typst, then the other formats in the order the corpus shows demand; each with parity cases.
- [ ] `layout-ncol` and `layout-nrow` as far as the corpus requires.
- [ ] hub-client: the preview renderer's `Figure.tsx` and the outline, if Phase 5 shows they need work.

### Phase 8: gate and close

- [ ] A parity gate with an allowlist in the one-presenter style: a difference is fixed or signed.
- [ ] The docs page (`docs/`, usage not internals) and, if a deliberate difference remains,
      `docs/guides/authoring/migrating-markdown.qmd`; a note on the later-figure renumbering.
- [ ] `q2 render --strict` on every changed note; `cargo clippy -p quarto-core --all-targets -- -D warnings` and
      `cargo nextest run -p quarto-core`; recommend `cargo xtask verify` before the push.
- [ ] Reconcile this checklist against what landed, then follow up the lightbox strand (`bd-lnb5x22l`).

## Risks and open items

- Phase 1 may show Quarto 1 differing across engines in ways the presenter's one rule cannot express (the `fig-cap` list is the
  likeliest). Parity then needs a stated choice per case.
- The index change touches every document with a nested float, including hand-written subfigure layouts that q2 may number
  differently today. The Phase 0 corpus must include them.
- The Pandoc-written formats may run the vendored Lua passes on the same attributes the D3 transform consumes. This is the
  main integration risk for tables.
- The splice stage writes the AST back as qmd; a "same bytes" claim holds for the presenter's markdown, not for the spliced
  AST (7j design rule 5).
- Not verified: Typst, LaTeX and docx output for subfloats; the hub-client preview renderer's handling of a nested `Figure`
  (7j finding 14 says it renders generically; not seen in a browser).
- The size of Phases 5 to 7 cannot be estimated until Phase 1 says how the work divides.

## Notes from the run

(Not started.)
