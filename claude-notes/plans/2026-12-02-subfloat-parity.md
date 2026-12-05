---
title: 'Subfloat parity with Quarto 1: figure and table panels numbered "Figure 1 (a)", measured against Quarto 1'
date: 2026-12-02
description: 'Plan for sub-figures and sub-tables across the engines q2 runs. The presenter already writes figure panel ids and the group caption (OPR-7j). The missing half is the model: the crossref index has no parent link and numbers a group after its panels. Quarto 1 took six years and four separate structure-creating mechanisms to get this right, so the plan is built to avoid that: two creators with shared rules and a conformance test (the presenter for figures, a normalization transform for tables), one consumer (the index, using Quarto 1''s nesting rule, numbering as a pure function), writers that never derive parentage, and an oracle corpus seeded from Quarto 1''s own regression documents before any product code changes. Replaces the 2026-11-09 draft.'
status: draft
---

**Status: revised after review 2 (2026-12-04); not approved.** Reviews:
[review 1](../research/2026-12-03-subfloat-plan-review-1.md) and
[review 2](../research/2026-12-04-subfloat-plan-review-2.md) (recommendations for every open question, hand-written
panels, Typst, LaTeX and docx). **Decided by Gordon (2026-12-03): the parity target is q2's pin, `v1.11.6`**
(`QUARTO_CLI_PIN`, `crates/quarto-core/src/pandoc_filters/mod.rs`). Read pin source through `git show v1.11.6:<file>`; render with the
closest binary (1.11.9 in Positron, or the dev build) and record any behavior that differs from the pin. Review 2 checked that every
Quarto 1 commit this plan cites is an ancestor of the pin and that nothing relevant changed between the pin and `07cd4e352`, which
the "Evidence" reads below used: only line numbers moved. No design question is decided; Phase 3 stays open. **GitHub #1309 (a user report of hand-written subfigures numbered as separate figures, with no HTML layout) is solved by this plan** (Gordon, 2026-12-04); it is the real-user evidence for Phase 3 R1. It replaces the 2026-11-09 draft
(`2026-11-09-subfloat-parity-draft.md`, deleted in the commit that added the first version of this file). It was written
from a read of the code and of Quarto 1's Lua, TypeScript, R and git history at `external-sources/quarto-cli` `07cd4e352`
(v1.12.3-30; q2 pins v1.11.6, see Phase 0), in a tree at `630fb671b`. Marks: (read) I read the code or the history,
(read, sub-agent) a review sub-agent read it and I did not re-check it, (relied) carried from an earlier document and not
re-run, (guess) my inference. **Nothing here was rendered in the sessions that wrote or reviewed it** (no build was
available), so every rendered claim is (relied) until Phase 0 re-measures it.

**Measured 2026-12-03 (Q1 run).** Seventeen small documents (eleven stored notebooks, six knitr documents) were rendered by
Quarto 1.11.9 and q2 0.47.0 and compared:
[the measurements note](../research/2026-12-03-subfloat-q1-measurements.md). Rows it measured are marked (ran, 2026-12-03).
It found that "engine differences" is four separate things, that q2 loses a figure label in three cases, and that panel
images without alt text are never promoted to floats.

**What review 1 changed.** P4 was false for Typst and LaTeX and is restated; the table caption policy was wrong for labeled
cells and is corrected; a third creator (markdown images in output divs) is named; D4 gains a second pass, a float-kind rule
and a duplicate-id rule; `clear_matching_id` stays; five decisions were added to Phase 3.

**Tracking surface: the strands, not this file.** Do not open a strand for work in this checklist.

| Strand | What it is |
|---|---|
| `bd-plcqhfcn` | Umbrella: subfloat support (parent and child ids, nested numbering, "Figure 1a"). Deferred by design in [the crossref design plan](2026-04-15-crossref-design.md). |
| `bd-gbaykhth` | The Jupyter family had no panel synthesis for `fig-subcap` and `tbl-subcap`. Figures are done by OPR-7j; tables are not. |
| `bd-au5gts6e` | knitr numbers the panels of a multi-plot `fig-subcap` cell as separate figures. Probably the same root cause as the missing parent link (guess; Phase 2 confirms). |
| `bd-lnb5x22l` | Lightbox galleries for subfigures. Follow-on; blocked by `bd-plcqhfcn`. |
| GitHub [#1309](https://github.com/quarto-dev/q2/issues/1309) | "Subfigures are numbered as separate figures, and `layout-ncol` has no effect in HTML" (open, filed 2026-11-24 by a user on Windows with q2 0.47.0). Three parts: numbering ("(a)" and "(b)" under the parent, in references), no HTML layout panel, docx subfigure widths. **This plan solves it** (Gordon, 2026-12-04): numbering by D4 and promotion, layout and docx widths by Phase 7 (Phase 3 N-5). Cite it in every PR and close it when all three parts land. |

**Related:** [OPR-7j](2026-11-10-opr-7j-group-caption-and-panel-ids.md) (done: group caption and panel ids for every engine),
[the float layout class taxonomy](../designs/float-layout-class-taxonomy.md) (the HTML classes, designed, not implemented),
[the one-presenter epic](2026-11-07-one-presenter-path-epic.md) (complete through OPR-9g).

## Overview

Quarto 1 treats a cell with several figures or tables, a label and a `*-subcap` list as one float with panels: "Figure 2",
then "Figure 2 (a)" and "Figure 2 (b)", and `@fig-x-1` resolves to "Figure 2 (a)". q2 does this unevenly. The presenter writes
the right markup for figures on every engine, but the Rust crossref index never links a panel to its group, so each panel counts
as its own figure and the group is numbered after its panels. Tables get no panel ids on any engine.

**Goal.** Parity with Quarto 1 for sub-figures and sub-tables, across knitr, Jupyter and Julia, in the formats q2 writes,
measured against Quarto 1 itself rather than argued, **without reproducing the structure that made Quarto 1's version slow
to get right** (see "Why Quarto 1 was hard").

**Not in scope.** Lightbox galleries (`bd-lnb5x22l`, a follow-on). Raw HTML, raw LaTeX and paged-HTML tables in the first
table slice (a named later slice, Phase 7). The `layout-*` options beyond what the corpus shows is needed. Formats other
than the ones Phase 1 puts in the first slice.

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
  `labels.ts`). The cell div keeps `tbl-cap` and `tbl-subcap` as attributes. Two passes run in sequence:
  - `forward_cell_subcaps` (normalize stage, `quarto-pre/parsefiguredivs.lua:813-870`) acts only on a **labeled** `.cell`
    div. It gives each table (and each markdown-image figure) in a `cell-output-display` div its subcaption and the id
    `label-i`, **stops once `index > nsubcaps`** (extra tables get no id and no caption), treats a non-list subcap value
    (`true`) as an empty subcaption for *every* table, and clears the `*-subcap` attribute.
  - `table_captions` (pre stage, `quarto-pre/table-captions.lua`) decides main caption, per-table captions and labels by
    the counts of tables and captions for what is left (in practice an unlabeled cell, which gets an anonymous id), and edits
    Pandoc tables, raw HTML, raw LaTeX and paged HTML tables.

  Quarto 1's own flag code carries "FIXME: are we actually triggering this with FloatRefTargets?"
  (`normalize/flags.lua:97`), so even the authors were unsure which pass acts on a labeled cell. (read; B's
  line numbers re-read in review 1)

### Why Quarto 1 was hard (read; counts are from commit messages, so rough)

Carlos's concern is that the Quarto 1 implementation was complicated and took a long time to get right. The history supports it.

- **Time and churn.** About 87 commits mention subfigures, subcaptions, subfloats or subrefs, from 2020-11 to 2026-10. By
  year: 36 (2020, about 35 of them in December), 9, 8, 13, 15, 4, 2. The second wave (2023 and 2024) follows the 1.4 rewrite
  to custom nodes and is mostly regressions and reversals: "restore 1.3 behavior with fig-subcaps: true", "slightly revert
  overzealous conversion to subfigure", "reimplement subfloat counters" (Typst), "count any remaining subfigures as
  subfloats", "do not decrement counter in nested subfloat tables", "forward subcaps to cell output result before parsing
  floats" (an ordering bug, #7197). In December 2020 the LaTeX package went from `subfig` to `subcaption` to `subfigure`
  and back to `subfig` within three weeks.
- **Spread.** About 160 lines that mention `parent_id`, `subref`, `subfloat` or `subcap` sit in about 20 Lua files, most of
  them in `parsefiguredivs.lua` (41) and `floatreftarget.lua` (37), plus engine code in `labels.ts`, `jupyter.ts` and `hooks.R`.
- **Four mechanisms create the same structure, at different stages.** (1) The engine writes panel ids and nesting is
  detected later. (2) `forward_cell_subcaps`, in the normalize stage (`normalize/astpipeline.lua:335`), before
  `parse_floatreftargets` (:357). It handles tables *and* markdown-image figures, applies only to a labeled cell, and clears
  the `*-subcap` attribute once it has acted. (3) A count-matching heuristic in `parsefiguredivs.lua` for #10328 (2024): the
  `cell-output-display` divs become subfloats if their number equals the number of subcaptions; its own comment calls it
  "the following heuristic". (4) `table_captions.lua`, in the pre stage (`main.lua:348`), which sees only what (2) left:
  in practice the unlabeled-cell path, and the raw HTML and LaTeX rewriting done as strings. (read; the stage lines re-read
  in review 1)
- **Numbering depends on visit order.** One global counter, `nextSubrefOrder`, is reset by whichever top-level float the
  walk reaches next. Format checks on `parent_id` are scattered through the render code.
- **A usable oracle exists.** About 49 documents under `tests/docs` use `fig-subcap` or `tbl-subcap`, several named by the date
  of the fix (for example `smoke-all/2024/07/18`, which matches the date of the #10328 fix). I have not mapped each issue
  number to its document.

The history was searched by commit message, so it undercounts, and some mentions are incidental. I did not read the issues
and did not measure how long any single bug took to fix.

### How this design answers it, and where it is still exposed

Each cause above has an answer in the design below (P1 to P5, D1 to D5). The right-hand column says what this plan does; the
exposures follow the table. Both were revised after review 1 and the Q1 run, because some of the first draft's claims did not
survive them.

| Cause in Quarto 1 | What this plan does about it |
|---|---|
| Four mechanisms create the same structure, at different stages | Two creators in Rust, three if Phase 3 admits markdown-image panels, sharing one id rule, one panel enumerator and classifier, and one caption-policy table (D5). Exactly one place in Rust interprets the structure: the index (D4). |
| A count-matching heuristic infers structure (#10328) | Structure comes from nesting only (P2). There is no count-matching in the index. |
| Numbering depends on visit order | Numbering is a pure function of a recorded float tree, each parent with its own counter (P3, D4), with a test that hands the function the same records in any order. |
| Writers re-derive parentage in many places | Parent and subfloat number are set once, in the Crossref phase, and Rust readers take them from the node (P4). This follows the repository's rule that format-specific presentation runs late. |
| No oracle, so each regression was found by a user | Quarto 1 is the oracle from the start: Phase 0's corpus (seeded from Quarto 1's own regression documents), Phase 8's allowlist, and a runner whose first version already ran 17 cases. A regression like the 2023 and 2024 ones should show up as a failing case. |

**Where the plan is still exposed.**

- **More than one creator remains.** The presenter makes figure panels and a transform makes table panels, and a third case
  (markdown images in output divs) has no owner yet. That is the same split that hurt Quarto 1, though far smaller. The
  conformance test guards the model after panels are enumerated, not the enumeration; the shared enumerator and classifier
  (D5) and the corpus guard that.
- **Parentage is derived twice on some formats and not at all on others.** Typst and LaTeX run the vendored Lua, which
  re-derives parents by nesting after the shim. The external-numbering formats (docx, pptx, odt, gfm, the slides) skip that
  Lua and get no parent link today. P4 holds for HTML only until the Pandoc routes are decided (Q4). Review 2 measured Typst:
  Rust numbers never reach it (its counters number everything), so for Typst the second derivation is the only one.
- **The Pandoc-written formats can double-process.** If the vendored Lua table passes and the Rust table transform both act on
  `tbl-cap` and `tbl-subcap`, Quarto 1's ordering bugs come back. The rule that the transform removes both attributes in
  every case it sees is the control; Phase 1 traces whether it is enough.
- **Raw tables.** Porting `table_captions` faithfully brings back its string edits on raw HTML, raw LaTeX and paged HTML. They
  are out of the first slice (Pandoc tables only) and named as a later slice (Phase 7).
- **q2's own gaps, found by measuring, not by the design:** a labeled cell can lose its label, and a panel image with an id and
  no alt text is never promoted to a float (see "q2 today"). They are fixed in Phase 4 and Phase 5; nothing in the model
  design would have caught them.
- **Typst and LaTeX may be in the first slice** (Gordon, 2026-12-03; LaTeX work is under way on `workspace-2`). That enlarges
  the second and third exposures above and puts Phase 7's format work earlier. Phase 3 records the decision.

### q2 today

| Fact | Mark |
|---|---|
| The presenter writes, for a figure group on every engine: the label as the cell div's id, panel images `label-N` with the subcaption as alt text, the `fig-cap` as the closing group caption. The group rule is `label_on_cell` / `cell_caption` / `plot_image_id` in `presenter/options.rs`, with the plot count set in `presenter/cell.rs`. knitr reads `figure_count`; the others read `plot_count >= 2`. | read |
| `CrossrefEntry.parent` is always `None` (`crossref_index.rs`, "subfloats deferred") and nothing reads it. | read |
| `CrossrefIndexTransform::visit_custom` indexes a node's children before the node, so panels take numbers 2 and 3 and the group 4. | read |
| `FloatRefTargetSugarTransform` runs before `CrossrefIndexTransform` in both `build_transform_pipeline` and the analysis (LSP) pipeline; both run the index. | read |
| q2 has no port of `forward_cell_subcaps` or `table_captions`. The presenter forwards `tbl-cap` and `tbl-subcap` as cell-div attributes and nothing consumes them. | read |
| A table group (`tbl-cap` plus `tbl-subcap`, two markdown tables) renders the same on Julia, knitr and Jupyter, plain and recorded: `@tbl-x` resolves, the group caption text is lost (`quarto-uncaptioned`), panels have no ids, `@tbl-x-1` and `@tbl-x-2` are unresolved with two warnings. | relied (draft, ran 2026-11-10) |
| A figure group renders as Figure 1 and 2 (panels) and Figure 3 (group) when it is the first figure; `@fig-g`, `@fig-g-1`, `@fig-g-2` resolve with those numbers. Quarto 1 gives "Figure 1", "Figure 1 (a)", "Figure 1 (b)" with panel captions "(a) A" and "(b) B". Same on Jupyter and knitr. | ran, 2026-12-03 (j01, k01) |
| Later figures: a group of n panels makes q2 count n + 1 figures, so every later figure is n too high against Quarto 1 (a figure after a two-panel group is 4, Quarto 1 gives 2). | ran, 2026-12-03 |
| **A labeled cell that the presenter decides is not a group loses its label.** Jupyter cells with `fig-subcap` and one plot and one HTML output (j05), `fig-subcap` without `fig-cap` (j06), or one plot with `fig-cap` and `fig-subcap` (j09): no `fig-g` is defined anywhere, every reference to it is unresolved. Quarto 1 numbers all three. | ran, 2026-12-03 |
| **A panel image with a `fig-` id and no alt text is never promoted to a float.** `fig-subcap: true` on Jupyter (j08): the presenter writes `fig-g-1` and `fig-g-2` on the images, they stay bare images, panel references are unresolved. The same happens for knitr panels without a caption (k02). | ran, 2026-12-03 (effect and AST); promotion rule (read, sub-agent) |
| An unlabeled `fig-subcap` cell is identical in q2 and Quarto 1 (panels as unnumbered captions, the group caption dropped). | ran, 2026-12-03 (j10, k05) |
| **Hand-written subfigures and subtables, the form Quarto 1 documents and `docs/guides/authoring/figures.qmd` shows** (`::: {#fig-x}` holding captioned images with ids, with or without `layout-ncol`): q2 numbers the panels as separate figures and the group last (panels 1 and 2, group 3, later figure 4; Quarto 1: "Figure 1", "1 (a)", "1 (b)", later 2). `tbl-` divs the same. The panels are not laid out (no `quarto-layout-row`). Same defect as cell groups, so Q2's reach is every document that uses the panel syntax. | ran, 2026-12-04 (h1 to h5) |
| An image with a `fig-` id and no alt text is not promoted anywhere, in or out of a cell (`![](a.png){#fig-bare}` is unresolved; Quarto 1: "Figure 1"). A linked figure `[![c](a.png){#fig-l}](url)` is not promoted either. The rule is `implicit_figure` (`pampa/src/pandoc/desugar.rs:131`, empty alt returns `None`), Pandoc's rule; Quarto 1 promotes in a Lua `Para` handler (`parsefiguredivs.lua:617`). | ran and read, 2026-12-04 (p1, p2) |
| **Typst already matches Quarto 1 for figure groups** (knitr, stored notebook, hand-written) and for hand-written table groups: the vendored Lua re-derives parents and Typst's counters number everything; the Rust `order` is never read. Typst's gap is a knitr `tbl-subcap` group (empty caption, no panels). docx has the cell-group and hand-written defect of HTML. q2 0.47.0 emits no LaTeX. | ran (h1) and ran, sub-agent, 2026-12-04 |
| Unlabeled `tbl-subcap` cell: Quarto 1 keeps a `tbl-anonymous-N` id on the cell, prints the captions as the literal text `A {#tbl-anonymous-N-1}`, and does **not** advance the table counter; q2 prints no subcaptions. (Corrects Q3's premise: the group does not count in Quarto 1.) | ran, 2026-12-04 (u2) |
| The label-losing Jupyter cases (j05, j06, j09) predate OPR-7j: before 7j `label_on_cell` required `figure_count`, set only by knitr. The knitr difference (k02, k03) comes from `crossref/codeblock_shorthand.rs`, which removes `label` and `fig-cap` from the cell and wraps it in `Div#fig-g`. | read (label gate); read, sub-agent (rest), 2026-12-04 |

### Where the engines differ

In Quarto 1 the engines already differ at the edges; in q2 they share the presenter, which implements the `hooks.R` group rule
and one narrowed Jupyter rule.

| Case | Quarto 1 | q2 presenter |
|---|---|---|
| Labeled multi-output cell, no `fig-subcap` | Jupyter and Julia label the cell when there is more than one display output and `fig-cap` is not a list (`labels.ts:84-88`) and write `label-N` panel ids. knitr labels the cell only when `fig-cap` and `fig-subcap` are both set, **but still writes `label-N` ids on the images** (`hooks.R:237-243`, before `label <- NULL` at :255-259), so each image is a separate figure | No group (the `hooks.R` group rule); image ids: not stated, Phase 0 measures |
| `fig-subcap` without `fig-cap` | Jupyter and Julia: ignored (`labels.ts:136-177`) | Phase 0 measures |
| Panel suffix counter | Jupyter and Julia: `nextOutputSuffix++` counts display-data outputs **including hidden ones** (it runs before the `quarto_output_display === false` skip, `jupyter.ts:1564, 1580-1582`) and follows the `quarto_output_order` sort. knitr: counts placeholder occurrences; one plot gives no suffix | By position among plots and included graphics |
| `fig-cap` as a list | Jupyter and Julia: each output gets its own caption, no group caption; with more than one display output the cell is not labeled (`labels.ts:84-88`), so **every output gets the same bare `label` (duplicate ids**, `jupyter.ts:1580-1582`). knitr: `figure_cap` returns the `fig.subcap` vector if present, else the `fig.cap` vector (`hooks.R:1092-1103`) | First entry is the group caption |
| One-plot group (label, `fig-cap`, `fig-subcap`) | knitr: label on the cell **and** `#label` on the image, so the id is duplicated (`hooks.R:255-259` with 237-243). Jupyter: the label goes to the image (`labels.ts:80-90`) | knitr as Quarto 1 (q2 keeps the nested same-id echo out with `clear_matching_id`); Jupyter and Julia: not a group |
| knitr chunk with no resolved options | not applicable | no `figure_count`, takes the generic path |
| Non-`fig-` label such as `foo` | Julia wrote `foo-1`, `foo-2` (pre-flip route) | only `foo` on the cell, no panel ids |
| Unlabeled `fig-subcap` cell | No float: `forward_cell_subcaps` returns when `refType(div.identifier)` is nil (`parsefiguredivs.lua:818-821`); knitr appends the group caption as a plain paragraph (`hooks.R:255-257, 485`) | No group, no ids: the test `fig_subcap_without_a_label_has_no_group_and_no_ids` (read, sub-agent) |
| Tables | Lua, same for every engine | gap on every engine |

All rows are (read) or (read, sub-agent); the Quarto 1 side is from `labels.ts`, `jupyter.ts` and `hooks.R`, the q2 side from
7j's design rules. **Measured on 2026-12-03** by rendering both (HTML only, stored notebooks and knitr; see the
[measurements note](../research/2026-12-03-subfloat-q1-measurements.md)): the first two rows, the `fig-cap` list, the
one-plot group, fewer subcaptions and the unlabeled cell. Confirmed: Jupyter does not recycle subcaptions (j07) and knitr
does (k06); a Jupyter `fig-cap` list gives duplicate ids (j04); a knitr one-plot group nests a float in itself (k04); an
unlabeled `fig-subcap` cell is the same in both (j10, k05). Not measured: the suffix counter with hidden outputs, a
non-`fig-` label, non-HTML formats, Julia.

**The four things "engine difference" means.** The measurements show that the single question splits:

1. **Numbering** (parent link, group counted once): no choice involved, it is D4.
2. **Caption policy** (recycled or not): a choice, one table (D5).
3. **The group gate** (what makes a cell a group): a choice for the Tier 2 cases, and a *floor* for the rest: a labeled cell
   must never lose its label (j05, j06, j09).
4. **Promotion** (an image with a `fig-` id and no alt text becomes a float): no choice, it is D2's premise and is currently
   false.

### Why figures and tables have different creators

The plan keeps two creators on purpose, because the two kinds of panel differ in what an engine output carries. A **third
case** exists and is not owned by either: **markdown images inside a `cell-output-display` div** (a Jupyter `Markdown`
output, a notebook embed, a hand-written div). Quarto 1's `forward_cell_subcaps` labels them through its figure branch
(`Para` and `discoverFigure`, with the same `label-i` counter as tables). The presenter handles plots only and D3 handles
tables only. Phase 3 decides whether this case is in the first slice; until then it renders as ungrouped figures.

- **A figure output is one image.** The presenter can count plots, writes the image file itself, and has a natural place for the
  subcaption (the image's alt text). Panel N is output N.
- **A table output is arbitrary text** (a `text/markdown` output, a kable table, raw HTML, raw LaTeX). One output can hold zero,
  one or several tables, so the table count exists only after parsing. Quarto 1's `table_captions` counts tables in the parsed
  cell and chooses among its cases by that count. A table's caption has no carrier in the output: it needs the table's own
  syntax (`: caption {#id}` under a pipe table, `<caption>`, `\caption`), which the presenter would have to edit into text it
  did not write.
- **The caption rules differ** (read; corrected in review 1). Tables split by whether the cell is labeled, because two
  Quarto 1 passes handle them:

  | Rule | Figures, q2 presenter | Figures, Quarto 1 Jupyter and Julia | Figures, Quarto 1 knitr | Tables, labeled cell (`forward_cell_subcaps`) | Tables, unlabeled cell (`table_captions`) |
  |---|---|---|---|---|---|
  | Fewer subcaptions than panels | recycled (the knitr rule) | not recycled: `outputCaptions.shift() \|\| null` leaves the rest uncaptioned (`jupyter.ts:1702`) | recycled (relied) | **the extra tables get no id and no caption**: they are not panels (`parsefiguredivs.lua`, `index > nsubcaps`) | the rest get an empty caption and keep the id `label-i` (`table-captions.lua:109-114`) |
  | More subcaptions than panels | extras ignored | extras ignored | extras ignored (relied) | extras ignored | extras ignored |
  | `fig-subcap: true` or `tbl-subcap: true` | empty subcaptions | `[""]` (`labels.ts:157-158`); the first caption `"" \|\| null` is null | `fig.subcap: true` becomes `""` (`hooks.R:837-840`) | **every table** gets `label-i` and an empty subcaption (unbounded) | `[""]` (`table-captions.lua:158`) |
  | Subcap list but no main caption | not stated | not stated | not stated | not stated | `noCaption()` main caption (`table-captions.lua`) |

  The "Tables, labeled cell" column is the one q2's transform ports for a labeled cell; the unlabeled column applies only if
  Phase 3 numbers unlabeled table cells (Q3). A single shared caption-assignment routine would need a per-kind, per-engine
  and per-labeledness policy. The plan states the policies in one table (Phase 1) rather than hiding them in code.
- Making figures in an AST transform instead would unify the creators but loses what only the presenter knows (plot versus
  included graphic versus widget; an `Image` in the AST is just an `Image`) and discards 7j's pinned markdown. Not now.

## Design

Principles, each answering a cause in "Why Quarto 1 was hard":

- **P1. Few creators, one consumer in Rust.** Two creators (the presenter for figures, a normalization transform for tables;
  a third for markdown-image panels if Phase 3 admits it) with shared rules (D5), against Quarto 1's four. Exactly one place
  in Rust interprets the structure: the index (D4). The vendored Lua is a second consumer on some routes (P4).
- **P2. Structure comes from nesting only.** The index uses no count-matching or other inference.
- **P3. Numbering is a pure function of the float tree,** not a side effect of a walk, so visit order cannot matter.
- **P4. Within Rust, writers and the renderer never derive parentage.** Parent and subfloat number are set once, in the
  Crossref phase, and Rust readers take them from the node and nowhere else. **This holds for HTML and, once the shim passes
  `parent_id` (Phase 5), for the external-numbering formats (docx, pptx, odt, gfm, the slide family).** It does *not* hold
  for Typst and LaTeX today: the vendored Lua runs `crossref_mark_subfloats` and `crossref_figures` after the shim, re-derives
  parents by nesting from the same markup, and overwrites `order` (params.rs:355-366 lists the external formats; Typst is
  excluded by a test). That is a second derivation of the same rule, from the same nesting, not an independent one. Whether
  it stays is a Phase 3 decision (Q4); until then the corpus compares Rust and Lua numbers on those routes. (read, sub-agent;
  external list, shim scope-out and `clear_matching_id` re-read in review 1)
- **P5. The oracle comes first.** The Quarto 1 corpus and the pinned presenter output exist before any product code changes.

**D1. One home for the group decision in the presenter, as a policy table.** A small value, `PanelGroup`, computed once per
cell in `presenter/options.rs`. The group decision is **data, not branching**: a `GroupPolicy` per engine family (knitr;
Jupyter and Julia) holds the answers to four questions, and `PanelGroup` applies the policy to the cell's label, caption
lists and outputs:

| Question | knitr (`hooks.R`) | Jupyter and Julia (`labels.ts`) | q2 today, Jupyter and Julia |
|---|---|---|---|
| What must be set for a group? | label, `fig-cap` and `fig-subcap` | label, 2 or more display-data outputs, `fig-cap` not a list | label, `fig-cap`, `fig-subcap`, 2 or more plots |
| What counts toward "2 or more"? | plots (placeholders) | any display-data output, hidden ones included | plots only |
| How are panels named? | `label-i` over plots, none for one plot | `label-N` over display-data outputs | `label-i` by position among plots |
| Which caption goes where? | `fig.subcap` vector else `fig.cap` vector, recycled | `fig-cap` string and `fig-subcap`: group plus subcaptions, not recycled; `fig-cap` string alone: first output only; list: per output, no group | first `fig-cap` entry is the group caption, subcaptions recycled |

`label_on_cell`, `cell_caption`, `plot_image_id` and `cell_div_id` ask `PanelGroup` instead of repeating the predicate. Phase 4
introduces it as a pure refactor with **today's policy values**, guarded by the pinned corpus from Phase 0; **Q1's answer is then
an edit to the table, not to the architecture** (Phase 3 decides the values, a later phase changes them). One rule is fixed
whatever the values: **a labeled cell never loses its label** (j05, j06, j09). It keeps both gates (`figure_count` for knitr,
`plot_count` for the others) until the policy values say otherwise, because 7j kept them on purpose: filling `figure_count` for
Jupyter would change every single-figure labeled Jupyter cell.

**D2. The presenter's figure markup does not change for a group.** The envelope stays exactly what 7j writes. The parent link
comes from nesting (D4), which the markup already has: `Div#fig-x.cell` holds the panel images in `cell-output-display` divs
and the reader promotes each to a float. No marker is added. **Correction after the 2026-12-03 run:** that last step holds
only for a panel *with alt text*. A panel with an id and empty alt text (`fig-subcap: true`, an uncaptioned panel) stays a
bare `Image`, so its references are unresolved (j08, k02). Quarto 1 promotes any image with a `fig-` id. The promotion rule
(`pampa/src/pandoc/desugar.rs`, `implicit_figure`, read by a sub-agent and not re-read) must therefore change or be
supplemented in Phase 5; it is a model change, not a presenter change. Figure cells keep their bytes on every engine; the page changes only in
numbering, deliberately (see "Deliberate differences").

**D3. Tables: the presenter forwards the Quarto 1 envelope; a Rust transform labels the tables.** The presenter keeps writing
`::: {#tbl-x .cell tbl-cap=… tbl-subcap=…}` with one `.cell-output-display` div per output. A new normalization transform ports
the two Quarto 1 passes for the direct route, in their order: first the `forward_cell_subcaps` behavior for a labeled cell
(each table gets `label-i` through `panel_id` and its subcaption, per the labeled-cell column of the policy table; extra tables
stay unlabeled; the group caption is written; `tbl-subcap` is removed once it has acted), then, only if Phase 3 numbers
unlabeled table cells, the `table_captions` unlabeled path. **Input:** the presenter writes the two attributes as strings,
`tbl-subcap='["a","b"]'` and a markdown `tbl-cap` (`presenter/options.rs:1261`), so the transform parses a JSON list from a
string and parses the caption as markdown, as Quarto 1's `extractTblCapAttrib` does. It runs before
`FloatRefTargetSugarTransform`, in both pipelines. The pattern has a precedent: `transforms/cell_renderings.rs` ports
`cell-renderings.lua` and is fed by an attribute the presenter forwards. A cheaper construction may exist (Phase 1 checks
it): give each table its id and caption and let `maybe_wrap_bare_table_into_div` (`float_ref_target.rs:392`) and `convert_div`
build the floats, so there is no second float-construction path.
**First slice: Pandoc tables only.** Raw HTML, raw LaTeX and paged-HTML tables, which Quarto 1 handles by rewriting strings,
are a later slice (Phase 7), so the port does not inherit that machinery.
**Pandoc-written formats.** The Rust pipeline runs before Pandoc, so a transform that removes `tbl-cap` and `tbl-subcap` from
the cell div leaves the Lua passes nothing to act on, and the transform owns the behavior on every format. The hazard is a
case the transform skips (for example an unlabeled cell, if Phase 3 does not number it) that still carries the attributes into
Lua, which then acts (anonymous id, `?(caption)`): HTML and Pandoc formats would diverge. The rule is therefore that the
transform removes the attributes in *every* case it sees, whether or not it acts. Phase 1 traces whether a labeled cell
reaches Lua as a custom node (so the Lua passes no-op) as a check (guess).

**D4. The model, in Rust: one consumer.** The index computes subfloat structure and numbers in two steps, **and two passes
over the AST**, because the walker today writes `plain_data.order` onto each node at visit time
(`transforms/crossref_index.rs:476-486`), before any later number could exist.
1. **Walk 1 records the float tree.** For each indexed target, a record: identifier, kind, its enclosing *float-kind*
   `FloatRefTarget`, its document position, and a snapshot of the section path and `in_appendix`. Only a `FloatRefTarget` of a
   float kind (figure, table, listing, and the like) can be a parent; a figure inside a theorem, a callout or an `sec`-type
   target is **not** a subfloat (Quarto 1's `mark_subfloats` keys on `FloatRefTarget` only; it checks neither kind nor id, so a
   table or listing inside a figure is a subfloat too, ran 2026-12-04; Phase 3 R4). `parent` is the outermost enclosing
   float, as in Quarto 1 (`preprocess.lua:6-27`; ran: three deep gives every descendant the outermost id). The record's document
   position is the node's start, so a three-deep chain numbers in document order, which is Typst's rule; Quarto 1's HTML numbers the
   deepest first (Phase 3 N-4).
2. **A pure function assigns numbers** from the records, which it accepts in any order and sorts by document position: a
   top-level float advances its per-type counter (shared with theorems, callouts, equations and the `sections` stack
   exactly as today, so the function takes all indexed kinds, not only floats); each parent has its own counter for its
   children, with an empty section path; a subfloat never advances the per-type counter. It is separate from the walker and
   tested without the pipeline.
3. **Walk 2 writes the results back**, keyed by identifier: `plain_data.order` (for a subfloat, `order.order` holds the
   sub-index and `section` is empty, as the vendored Lua's `prependSubrefNumber` expects), `plain_data.parent_id` (the parent's
   identifier; the key name the Lua reads, so the wire needs no rename), and `CrossrefEntry.parent`.
4. **Duplicate ids.** `index_target` returns `None` for a duplicate before advancing the counter (:503-512). A duplicate
   parent is dropped with its existing diagnostic and its children become top-level floats with their own diagnostic; the
   rule is pinned by a test.
5. **`clear_matching_id` stays** (`float_ref_target.rs:466-520`). It removes a same-id nested `FloatRefTarget` before indexing
   (the one-plot knitr group writes `#label` on cell and image). Under nesting-only parentage the echo would be a subfloat of
   itself; D4 does not make `clear_matching_id` unneeded, it depends on it. A regression test pins that a one-plot knitr
   group stays one float.

Resolution renders "Figure 2 (a)" from the parent's number and the subref label (`subref-labels`, falling back to the global
`labels`, default alpha; Phase 1 settles the fallback quirk). `CrossrefRender` adds the `(a)` caption prefix (not for LaTeX
or AsciiDoc, as in `format.lua:57-58`) and, for HTML, the taxonomy classes (`quarto-subfloat-<ref>`, `data-qf-subfloat`,
`quarto-layout-cell-subref`). The doc comment of `CrossrefEntry.parent` and the design note state P4, so a later writer
change does not re-derive parentage. **Every reader of `order.order` must check `parent_id` first** (Phase 5 lists them).

**D5. Shared rules between the two creators.**
- **One id rule.** A single helper, `panel_id(label, index)`, returns `label-N`. The presenter and the table transform both call
  it; no third copy of the rule exists. It lives in a new small module in `crates/quarto-core/src/crossref/` (next to
  `target.rs` and `registry.rs`), so the presenter and the transforms do not import each other.
- **One panel enumerator and classifier.** Quarto 1's drift came less from the id rule than from *which outputs count as
  panels*: plots under a `tbl-` label (#10328), a plotly loader output counted as a phantom subfigure (#12842), hidden outputs
  consuming a suffix. A shared id helper and a model-level conformance test do not catch that. The plan therefore names one
  function that, given a cell's outputs, says which are panels of which kind and in what order; the presenter and the table
  transform both call it. Phase 1 designs its signature from the corpus.
- **One caption-policy table.** The rules in "Why figures and tables have different creators" become a documented table in
  the Phase 1 note and a named constant or enum in code (`recycle`, `leave empty`, `no panel`), keyed by kind, engine and
  labeledness, so the differences are data, not scattered conditionals.
- **A conformance test.** A figure group and a table group with the same label, group caption, subcaptions and panel count
  produce isomorphic index entries (ids, parents, orders, captions). It guards the model after enumeration, not the
  enumeration itself (the corpus guards that). It runs in Phase 6 and in CI afterward.

### Deliberate differences

- **Later figures renumber.** After a figure group, every later figure's number drops by n, because the group is now one
  figure. This matches Quarto 1. It follows through on OPR-7j's D14, which accepted "n too high" as a temporary state, "no
  worse than before", and named the parent link of this plan as the real fix; it does not reverse D14. It is still a visible
  change for existing documents that have groups on knitr, Julia or Jupyter, and it moves their numbers a second time, in
  the other direction. **Whether a docs note is enough is a Phase 3 decision (Q2), not settled here.**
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
- [ ] **Seed the corpus from Quarto 1's own regression documents.** List the roughly 49 documents under
      `external-sources/quarto-cli/tests/docs` that use `fig-subcap` or `tbl-subcap`, map each fix in the history (for example
      issues 10328, 9550, 9414, 7197, 7045, 6993, 8656, 9671, 12842 and 2492) to its document where one exists, and copy the
      relevant ones into the q2 corpus (not referenced from `external-sources/`, per the repository policy).
- [ ] Write the rest of the corpus, each case a small `.qmd` or stored notebook: `fig-subcap` and `tbl-subcap` with a label and a
      parent caption; the same without a parent caption; unlabeled; fewer or more subcaps than outputs; `fig-subcap: true`;
      `layout-ncol` and `layout-nrow`; explicit nested divs (`::: {#fig-x}` containing images with ids); markdown images in a
      div; a table pair; a group beside an ordinary figure and an ordinary table; references `@fig-x`, `@fig-x-1`, `@tbl-x-1`
      and whatever else Quarto 1 accepts; chapter numbering in a book; each on knitr, Jupyter and Julia; HTML and Typst.
- [ ] Add the engine-difference cases, each on knitr, Jupyter and Julia, rendered by Quarto 1 and by q2 and compared: a
      labeled multi-output cell with no `fig-subcap`; a plot beside a markdown or HTML display output; an included graphic
      beside a plot; a one-plot group with a label, `fig-cap` and `fig-subcap`; a knitr chunk with no resolved options; a
      non-`fig-` label (`foo`); `fig-cap` as a list.
- [x] **Name the oracle build.** Decided by Gordon, 2026-12-03: the target is the pin, `v1.11.6` (`QUARTO_CLI_PIN`,
      `pandoc_filters/mod.rs:31`); only the crossref Lua is vendored (identical except a patch in `format.lua`). Render
      with the closest available binary: the dev build on `PATH` (99.9.9, `356c17c1b`; its Deno cache was populated on
      2026-12-03 and it runs) or the 1.11.9 in Positron; the two agreed on every case compared in review 2. Read the pin's
      source with `git -C external-sources/quarto-cli show v1.11.6:<file>`. Record any behavior that differs from the pin
      in the corpus. Review 2 found no subfloat-relevant change between the pin and `07cd4e352`.
- [ ] **Add the review 2 case classes**, each in both tools: hand-written subfigure and subtable divs (with and without
      `layout-ncol`, captions with and without alt text, `layout="[[1,1]]"`; the five `h*` documents in
      `2026-12-04-subfloat-review-2-spike/hand-written/`); promotion outside a cell (`![](a.png){#fig-x}`, a linked figure, an
      id-less captioned image that must stay unnumbered); an unlabeled `tbl-subcap` cell; the eight mixed-kind cases
      (`mixed-kind/c1` to `c8`: pinned behavior, not a standard); Typst, docx and (once workspace-2 lands) LaTeX `.tex` for a
      figure group, a table group, a hand-written group and a later figure (`typst-latex-docx/`); a three-deep nesting
      (order rule, N-4); a book chapter with a panel reference (the project index).
- [ ] **Turn the spike scripts into the runner.** `claude-notes/research/2026-12-03-subfloat-q1-spike/` holds a fixture
      generator (11 notebooks, 6 knitr documents), a render loop and a structural comparer, which already did this job once.
      Grow it into the Phase 0 runner (more cases, tables, Typst) rather than starting over; the comparer reads ids, captions
      and resolved reference text, not bytes.
- [ ] Add the corpus classes the review found in Quarto 1's own documents and history (each a small case): two `tbl-` groups in
      one document (#7197); an unlabeled `layout-ncol` of captioned images that must stay ungrouped (#8785, #9414); `eval: false`
      with subcaps (#7118); `tbl-` label on a cell with plots (#10328); a widget library with a loader output beside a plot
      (#12842); hand-written `tbl-subcap='["Cars","Pressure"]'` with raw tables (#10324, second slice); id-less and bad-id panels
      in a labeled group (`7cab45053`); a knitr 2x2 of `fig-cap` and `fig-subcap` presence with `layout` (6993); `subref-labels`
      with a non-ASCII style (`unicode-subref-labels`); `layout-valign`; margin subfigures and subtables; markdown images in an
      output div (the third creator); a notebook embed; an unlabeled `fig-subcap` and an unlabeled `tbl-subcap` cell; a figure
      inside a theorem or callout (must not become a subfloat); a one-plot knitr group (the `clear_matching_id` case); a
      trailing stderr or warning div after a group (the group caption is captured only from a trailing paragraph); formats
      beyond HTML and Typst from `tests/docs/crossrefs/float` (docx, jats, asciidoc, revealjs).
- [ ] Add the caption-policy cases (fewer subcaps than panels, more, `true`), for figures on each engine and for tables, **tables
      split into labeled and unlabeled cells** (the policies differ), and Jupyter `fig-subcap` without `fig-cap`.
- [ ] Add a later-figure case per engine (a figure after a group), since its number changes (see "Deliberate differences").
- [ ] A runner that renders each case with Quarto 1 and q2 and compares structure and numbers (resolved reference text, caption
      prefixes, panel ids), not bytes. It skips cleanly when R, Python or Julia is absent. Re-render the "ran" rows of
      "q2 today" on a current build.

### Phase 1: read Quarto 1 end to end (a note)

- [ ] A research note under `claude-notes/research/` with file marks: `parsefiguredivs.lua`, `crossref/preprocess.lua`,
      `crossref/format.lua` (`prependSubrefNumber`, the `subref` label option), `crossref/tables.lua`, `table-captions.lua`,
      `customnodes/floatreftarget.lua` (render), `jupyter.ts` (`resolveCaptions`, per-output ids), `hooks.R`, and what each writer
      does with a subfloat. Say which pieces are engine-side and which pandoc-side.
- [ ] **Read the 2023 and 2024 regression fixes** (the commits named in "Why Quarto 1 was hard", and the others from the same
      period that touch these files) and list, for each, what it taught: the case, why the original design missed it, and which
      corpus case or design rule in this plan covers it. A lesson with no covering case or rule becomes a Phase 0 case.
- [ ] State the caption-policy table (D5) with a source line for every cell, starting from the corrected table in "Why
      figures and tables have different creators".
- [ ] Settle:
  - nearest versus outermost parent for a float nested two deep (Quarto 1: outermost);
  - how q2 reads the subref label option today (`subref-labels`, falling back to the global `labels`, default alpha: Quarto 1
    uses *not* `fig-labels`) and whether to copy the `labels` fallback quirk (Q9);
  - whether a labeled cell reaches the vendored Lua as a custom node, so the Lua table passes no-op (the (guess) in D3), and
    that the transform removes the attributes in every case it sees;
  - the slot of the transform: immediately before `FloatRefTargetSugarTransform` (`pipeline.rs:2701`, analysis pipeline
    :1199-1207), Normalization phase. Review 1 read what runs before it (conditional content, reference-link and brace-diagram
    diagnostics, callout, panel-tabset, sectionize, HTML columns, footnotes, example-embed, theorem and proof sugar) and found
    none that touches `Div.cell` with `tbl-cap`; callout and panel-tabset can wrap a cell, so the transform recurses;
  - the signature of the shared panel enumerator and classifier (D5) and the shape of the third creator;
  - (answered in review 2: **yes, they predate 7j**; all three carry `fig-subcap`, so a fix confined to `fig-subcap` cells stays
    inside D14's stated exception; Gordon decides whether D14 is meant to cover it) whether the label-losing Jupyter cases (j05, j06, j09) predate OPR-7j: render them at the pre-epic baseline commit
    `7016d595a` or read the presenter history; the answer decides whether the fix falls under D14's byte-identical rule;
  - (answered in review 2, read by a sub-agent: `crossref/codeblock_shorthand.rs` strips `label` and `fig-cap`, knitr gets only the
    label back; no statement says it is deliberate; Phase 3 N-3) why q2's plain knitr route differs from `hooks.R` for a labeled multi-plot cell without `fig-subcap` (k02, k03): q2 wraps
    the images in a `#fig-g` output div and gives them empty alt text; `hooks.R` drops the cell label and gives each image
    its own `label-i` id with the caption as alt text. Trace the presenter path (`figure_id()` and `plot_image_attrs`) and say
    whether the difference is deliberate;
  - whether the `maybe_wrap_bare_table_into_div` construction (D3) replaces a second float path;
  - what Typst, LaTeX and docx need: external routes need `parent_id` and the subfloat number through the shim; Typst and
    LaTeX re-derive in Lua; Typst counts id-less `Figure`s as subfloats (`7cab45053`);
  - deterministic anonymous ids for unlabeled table cells, if Phase 3 numbers them (Quarto 1 uses
    `math.random`, `common/tables.lua:5`);
  - `clear_matching_id` is **kept** (D4 item 5); Phase 1 only lists every shape of same-id echo it must cover.

### Phase 2: the baseline report (a note)

A thin slice is done: figures, HTML, 17 cases, Jupyter (stored) and knitr, in
[the measurements note](../research/2026-12-03-subfloat-q1-measurements.md). It was run early on purpose, because the Q1
decision needs it; the rest of this phase (tables, Typst and the other formats, Julia, the full corpus) still waits for
Phase 0's runner.

- [ ] Run the Phase 0 corpus for every engine, route and format; classify each case as identical to Quarto 1, differing in a
      nameable way, or failing. A table like the OPR-7c report, with a table section that says how many cases are a gap
      against nothing (no earlier correct behavior) and how many differ in a nameable way. Link it from the strands and say
      whether `bd-au5gts6e` is the same gap as the missing parent link.

### Phase 3: decisions \[Gordon\]

Earlier decisions (still open):

- [ ] Accept or change D3 (table labeling as a transform, not in the presenter), including Pandoc tables only in the first
      slice.
- [ ] Accept or change nesting as the only parent signal (D2, D4, P2).
- [ ] Accept or change the arrangement of creators with the shared id rule, enumerator, policy table and conformance test (D5).
- [ ] Decide whether the first slice is figures only or figures and tables, and which formats are in it. **Typst and LaTeX are
      candidates for the first slice** (Gordon, 2026-12-03; LaTeX work is under way on `workspace-2`, so coordinate with it).
      If tables ship later, record that as a named second slice, not an open end.

Decisions raised by review 1 (options and consequences; none is chosen here; the 2026-12-03 run supplies the Q1 measurements,
Phase 2 the rest):

- [ ] **Q1: the group gate and the caption policy** (numbering and promotion need no decision; see "The four things
      'engine difference' means"). The measurements (j02 to j09, k02 to k04) sort the open cases into three groups; Gordon
      decides the standard for the second and third:
      1. **A defect whatever the standard.** A labeled cell must not lose its label (j05, j06, j09). No decision, a Phase 4
         floor test.
      2. **Cases where Quarto 1's engines legitimately differ and its output is coherent**: knitr's labeled multi-plot cell
         with no `fig-subcap` (k02, k03: separate numbered figures) and Jupyter's (j02, j03: a group with no group caption, the
         caption on panel (a) only). Options: (a) copy each engine's Quarto 1 output exactly (closest to the oracle; Jupyter's
         j02 result is odd, caption on the first panel only; q2 would number differently by engine); (b) one q2 rule for both
         engines, signed in the allowlist (q2's current single float with two images for j02, j03 is the simplest and reads
         well, but `@fig-g-1` stays unresolved and knitr differs from Quarto 1); (c) per case, knitr as Quarto 1 and Jupyter as
         q2 does now (parity where users most likely compare, two rules to document).
      3. **Cases where Quarto 1 is itself incoherent**: a Jupyter `fig-cap` list (duplicate ids, j04), a one-plot group on
         knitr (a float nested in itself, k04), `fig-subcap` without `fig-cap` (ignored, j06), subcaption recycling on Jupyter
         but not on knitr (j07, k06). Options: copy (copies the defect), or define one sensible rule and sign it. The
         recycling row is the one with a real user-facing difference: Jupyter leaves panel (c) uncaptioned, knitr repeats the
         last caption.
      **The standard.** Either "match each engine's Quarto 1" or "keep q2's current Jupyter output, plus the floor". OPR-7j's
      D14 chose the second for Jupyter (every other Jupyter output byte-identical); this plan's goal reads as the first.
      D14 limited its exception to the `fig-subcap` group case, so choosing the first **extends that exception** to the Tier 2
      Jupyter cases (j02, j03, j05, j06, j09); it does not undo D14. **Open check:** whether the label-losing cases (j05, j06,
      j09) predate OPR-7j. If they do, fixing them is a bug fix and the byte-identical rule probably does not apply; if 7j
      introduced them, it repairs a regression. The pre-epic baseline commit the 7j plan cites is `7016d595a`.
- [ ] **Q2: the later-figure renumbering.** Options: (a) docs note and a PR line, one numbering function (the plan's current
      text); (b) a one-time diagnostic when a document has a group, costing a catalog code and docs page but no second mode;
      (c) a default-off switch for the old numbering until the corpus passes, then flip: safe, but two modes in the pure
      function and a split oracle; (d) an opt-in legacy flag, with the same cost and a permanent second mode.
- [ ] **Q3: unlabeled groups.** Quarto 1 gives an unlabeled `fig-subcap` cell no float; an unlabeled `tbl-subcap` cell gets a
      random anonymous id and counts in table numbering. Options: (a) match both (figures ungrouped, tables numbered, needing a
      deterministic anonymous id scheme); (b) treat both as ungrouped (tables lose numbers Quarto 1 gives); (c) number both
      anonymously (differs from Quarto 1 for figures); (d) any of these plus a warning.
- [ ] **Q4: the Pandoc routes and P4.** Today the external-numbering formats render every panel top-level (the shim passes no
      parent), and Typst and LaTeX derive parentage again in Lua. Options: (a) pass `parent_id` and the subfloat number through
      the shim for the external formats, leave Typst and LaTeX to Lua, and test Rust against Lua on the corpus (smallest change;
      two derivations of one rule); (b) additionally feed the Rust parent and number into Typst and LaTeX and stop Lua from
      deriving them (single source, a vendored-filter patch to keep across upgrades); (c) leave the Pandoc routes for a later
      slice and sign the difference (smallest now; docx and slides keep top-level panels).
- [ ] **Markdown-image panels (the third creator).** Options: (a) first slice includes them, through the shared enumerator
      (parity for Jupyter `Markdown` outputs and embeds; a third creator to keep in line); (b) named later slice, with such
      cells rendering as ungrouped figures meanwhile; (c) leave to the presenter by emitting them as plots (not possible for
      hand-written divs).

Questions raised after review 1 (options and consequences in [review 2](../research/2026-12-04-subfloat-plan-review-2.md);
**no option is chosen here**, and a recommendation there is input, not a decision). **Q3's premise needs a correction:** Quarto 1
does *not* count an unlabeled `tbl-subcap` cell in table numbering (ran, 2026-12-04); it keeps an anonymous id on the cell and prints
the captions as literal `A {#tbl-anonymous-N-1}` text. Options (a) and (c) of Q3 therefore number something Quarto 1 does not.

- [ ] **R1: hand-written subfigures and subtables** (`::: {#fig-x layout-ncol=2}` holding images with ids; GitHub #1309 is a user report of exactly this, using the q2 Figures guide example). q2 numbers their
      panels as separate figures today, so D4 renumbers them like cell groups and Q2's reach is every document that uses the
      documented panel syntax, not only groups on three engines (about 52 of Quarto 1's own test documents and 15 of q2's contain the
      shape; a heuristic). Options: (a) in the first slice, in the same change as cell groups (the model is the same); (b) a named
      second slice (cell groups first, hand-written panels keep today's numbers meanwhile, which is wrong against the docs).
- [ ] **R2: where promotion lives** (an image with a crossref id and no alt text becomes a float; also linked figures). Options:
      (a) `FloatRefTargetSugarTransform`, an arm for a `Paragraph` holding one `Image` or one linked `Image` with a registered id
      prefix (matches Quarto 1's layer; no other consumer changes; no new documented qmd difference); (b) the reader's
      `implicit_figure` (one place, but it changes what pampa emits for every consumer, the qmd writer and its round trips, user
      Lua filters, and adds a qmd versus Pandoc difference for `migrating-markdown.qmd`); (c) a new normalization step before the sugar
      transform (the same as (a) with more plumbing). Either way it runs before `CrossrefIndexTransform`, makes silent duplicate ids
      visible (Q-15-1) and must keep `clear_matching_id` working.
- [ ] **R3: the user-filter API surface** (review 2, after discussion: React reads `plain_data` too, so the keys are written regardless; the open part is only the shape and whether to promise Lua exposure). Quarto 1 exposes float fields only incidentally (none documented); q2 HTML user filters
      never see a float node. Options: (a) promise nothing and write only what the model needs (`parent_id`, subfloat `order` in
      `plain_data`); (b) promise Quarto 1's observable shape (`parent_id` a string, absent on top-level floats; `order` as
      `{section = nil, order = n}` for a subfloat; no earlier than the Crossref phase) for when custom nodes reach user Lua.
- [ ] **R4: mixed-kind nesting** (a table, listing or custom float inside a figure, and so on). Quarto 1 marks any nested float as a
      subfloat of the outermost, whatever the kinds, and prints "Table 1 (a)" inside Figure 1, which can collide with a real Table 1;
      Typst keeps the inner table's own counter. Options: (a) match Quarto 1's HTML rule (any float kind; theorems, callouts and `sec` are
      not floats) and sign the Typst difference; (b) same-kind nesting only (the Typst behavior; an inference, which P2 rules out).
- [ ] **R5: the shape of the floor fix.** When the presenter decides "not a group", what a labeled cell's label attaches to.
      Options: (a) a group anyway with one panel when label, `fig-cap` and `fig-subcap` are present, and a group when `fig-subcap`
      has two or more plots (so the gate changes only cells with `fig-subcap`); (b) the label on the single image, caption the
      subcaption, group caption dropped (Quarto 1's j09); (c) a warning and no float (contradicts the floor).
- [ ] **R6: cross-chapter and project entries.** `ProjectCrossrefEntry` has no parent and composes a chapter-seeded number from
      `order.order`, so a panel would print as a chapter-level number. Detail, not a decision unless Gordon disagrees: add `parent`
      and the subref label with `#[serde(default)]`, compose from the parent's seeded number (Phase 5). The document profile carries
      no crossref data and needs no version bump.
- [ ] **N-1** hand-written panels in the first slice (same as R1). **N-2** promotion as a standalone fix (Gordon, 2026-12-04: it is fixed as part of this plan; no strand), with a release note line for
      the duplicate ids it exposes. **N-3** the knitr `fig-cap` wrapper (`crossref/codeblock_shorthand.rs`, a pre-engine pass that turns a cell with a crossref `label` and `fig-cap` into `Div#fig-x` with the caption as its trailing paragraph and removes both options from the cell, before plot counts exist): pass `fig-cap` to knitr
      for multi-plot cells as `hooks.R` expects (fixes k03's empty float), or reproduce its result in the presenter. **Gordon prefers a presenter change (2026-12-04); open snag, see review 2: the presenter runs after the engine but cannot remove the wrapper Div or recover the consumed `fig-cap`, so a presenter-only fix needs one of the options listed there.** **N-4** the
      order of subfloats in three-deep nesting: Quarto 1's HTML numbers the deepest first, Typst numbers in document order; D4's
      "sort by document position" gives the Typst order. **N-5** layout of hand-written panels (GitHub #1309's second and third parts, with docx subfigure widths): q2 lays out cells, not a float div
      with `layout-ncol`, so numbering and layout are separate slices; this plan owns both, in that order. **N-6** the Rust numbering function and Typst's counters can
      drift silently, so test the function against Typst's printed numbers and that a new `parent_id` wire key leaves Typst output
      unchanged. **N-7** a LaTeX table group must never nest a `longtable` in a subtable (fatal in Quarto 1); a Phase 6 case when
      workspace-2's output can run.

### Phase 4: D1 and the shared id rule, the presenter refactor (tests first)

Phase 4 does not depend on Phase 3's decisions about D3 and D4; it can run in parallel with Phase 3 if that is wanted.
Q1 (a, b or c) may change which rows the group-rule tests pin.

- [ ] Tests. **These are characterization tests and pass before the change** (the TDD "fails first" rule does not apply to a
      pure refactor; this is deliberate): the Phase 0 pin passes before and after; one unit test per group-rule row in "Where
      the engines differ". The one test that fails first is that `panel_id` produces `label-N` and that the presenter calls it
      (it does not compile before the helper exists); the table transform's call is tested in Phase 6.
- [ ] Introduce `PanelGroup` in `presenter/options.rs` and route `label_on_cell`, `cell_caption`, `plot_image_id`, `cell_div_id`
      through it, **with a `GroupPolicy` holding today's values** (D1). Add `panel_id` in a new module under
      `crates/quarto-core/src/crossref/` and make the presenter's panel ids go through it. No output change; one commit.
      `cargo nextest run -p quarto-core presenter` and the 7j integration test pass unchanged.
- [ ] **The floor (a separate commit after the refactor; not a pure refactor, tests first).** A labeled cell never loses its
      label. Fixtures from the 2026-12-03 run: Jupyter one PNG plus one HTML output with `fig-subcap` (j05), `fig-subcap`
      without `fig-cap` (j06), one plot with `fig-cap` and `fig-subcap` (j09). Each fails before: `@fig-g` is unresolved and
      no `fig-g` exists in the output. After: `@fig-g` resolves. The *shape* that results (a group, or the label on the one
      image) follows the Phase 3 Q1 decision; the floor test asserts only that the label is defined and the reference
      resolves, so it holds for every option.

### Phase 5: D4, the model for figures (tests first)

- [ ] Tests for the pure numbering function, with no pipeline: a parent and two children ("2", "2 (a)", "2 (b)"); two groups
      and a later figure; a group nested two deep; chapter numbering and `in_appendix`; a figure inside a theorem or callout
      (not a subfloat); a duplicate parent id (children become top-level, with a diagnostic); a one-plot knitr group (stays one
      float, through `clear_matching_id`); and **order independence**: the same records handed to the function in
      children-first, parent-first and shuffled order yield identical entries (the function sorts by the recorded document
      position). All fail before the change.
- [ ] **Promotion (D2 correction).** Tests first: a `fig-` id on an `Image` with empty alt text inside a labeled cell becomes a
      float and its reference resolves (j08, and the knitr panels of k02 once the group gate puts the group there); an
      image with a `fig-` id outside a cell does the same (Quarto 1's rule). Check that an image with *no* id and no alt text
      stays an image. Decide the home for the rule with the index work (the reader's `implicit_figure`, or
      `FloatRefTargetSugarTransform`); either way it runs before `CrossrefIndexTransform`.
- [ ] Index tests through `CrossrefIndexTransform` for the same cases.
- [ ] `CrossrefIndexTransform` (`transforms/crossref_index.rs`): walk 1 records the float tree, the pure function numbers it,
      walk 2 writes `plain_data.order`, `plain_data.parent_id` and `CrossrefEntry.parent` (D4); no per-type counter advance for
      subfloats. Update the FloatRefTarget schema (`quarto-pandoc-types/src/custom_node_schema.rs`, whose test wants each `order`
      field non-required with a producer) and its TypeScript mirror (`schemaConformance.test.ts`); check the Lua wire keys in
      `crates/quarto-core/src/pandoc_filters`.
- [ ] **Every reader of `order.order` checks `parent_id` first**, each with a test: `render_float_ref_target`
      (`crossref_render.rs:746-751`), `render_resolved_ref` (:1327-1370), `build_resolved_ref` (`crossref_resolve.rs:380-460`; it
      takes only the entry today, so it needs the parent's entry, and `resolved_number` is composed only when a chapter seed
      exists), `ProjectCrossrefIndex` (`crossref/project_index.rs:152-170`; `ProjectCrossrefEntry` has no parent) and
      `cross_chapter_crossref_resolve.rs:190` (patches `order` only; `crossref_resolve.rs:455` composes the seeded number too). The project
      index composes `format_crossref_number(entry.order.order, seed)` (`project_index.rs:159`), so it also needs `parent` and the subref
      label (`#[serde(default)]`, Phase 3 R6). Review 2 re-found these readers; the other `order` readers (equations, theorems, callouts,
      the LSP outline detail) are not floats. Without these a book's `@fig-x-1` resolves to "Figure 1"
      or to the wrong chapter. (read, sub-agent)
- [ ] `CrossrefResolveTransform` (`build_resolved_ref`): the parent's number, ` (`, the subref label, `)`. Panel references
      `@fig-x-1` and `@fig-x-2` resolve with no warnings.
- [ ] `CrossrefRender` for HTML: the `(a)` caption prefix and the taxonomy classes per
      [the taxonomy design](../designs/float-layout-class-taxonomy.md). It reads parent and subfloat number from the node only (P4).
- [ ] The preview renderer is **required**, not conditional: `data-qf-subfloat` needs the pampa HTML writer's figcaption classes
      (`pampa/src/writers/html.rs`, `QfCaptionKvs::caption_classes`) *and* the duplicate in
      `ts-packages/preview-renderer/src/q2-preview/blocks/Figure.tsx` (not under `hub-client/`), or `domParity.test.ts` fails.
      **Correction (review 2):** the preview does *not* run `crossref-render` (it is in `Q2_PREVIEW_TRANSFORM_EXCLUDED`,
      `pipeline.rs`), and React draws `FloatRefTarget` itself: `ts-packages/preview-renderer/src/q2-preview/custom/FloatRefTarget.tsx`
      reads `plain_data.order.order` and composes "Figure N" from it. So that component needs real changes: read `parent_id` and the
      sub-index, print "(a)" in place of "Figure N", and show the label without re-implementing the letter style in TypeScript,
      which is why Rust writes the finished label into `plain_data` (the Phase 5 pre-resolution Gordon agreed to on 2026-12-04). Rebuild the preview chain for the
      `ts-packages` bundle (see AGENTS.md) and look at a nested `Figure` in a browser.
- [ ] The shim for the external-numbering formats (Q4, option a or b): `quarto2-shim.lua` passes `parent_id` and `has_subfloats`
      and the subfloat number, and handles subfloat refs (it scopes them out today at :465-467 and :546-561).
- [ ] Both pipelines (render and analysis) pick up the change. The LSP is **unaffected**: outline and hover do not recurse
      into nested floats (`quarto-lsp-core/src/analysis.rs:290-300`) and show the group's number; add one test that a nested
      subfloat does not break them. (read, sub-agent)
- [ ] End to end: `cargo run --bin q2 -- render` on a Jupyter, a knitr and a Julia fixture group; inspect the HTML for "Figure 2",
      "(a) First.", `@fig-x-1` as "Figure 2 (a)"; record the invocation and the snippet in the notes below. If `hub-client` is
      touched, rebuild the preview chain (`npm run build:wasm`, `cargo xtask build-q2-preview-spa`, `cargo build --bin q2`) and
      look at a nested `Figure` in a browser.

### Phase 6: D3, tables, Pandoc tables first (tests first)

- [ ] Transform unit tests for each case in `table_captions` that applies to Pandoc tables: subcaps with and without a main
      caption, one caption over several tables, several captions, one table, an empty subcap, `tbl-subcap: true`. Each also
      checks the caption-policy table.
- [ ] The **conformance test** (D5): a figure group and a table group with the same label, captions and count give isomorphic
      index entries. Run it after Phase 5: before that it is red for its figure half too, so it cannot show the table gap
      alone. It fails before the transform exists.
- [ ] Parse tests for the input: `tbl-subcap='["a","b"]'` as a JSON list in a string, an unparsable value, and `tbl-cap` as
      markdown. Add a test that a labeled cell with fewer subcaps leaves the extra tables unlabeled, and one that
      `tbl-subcap: true` labels every table with an empty subcaption (the labeled-cell column of the policy table).
- [ ] The transform (new `crates/quarto-core/src/transforms/` file, registered in `transforms/mod.rs`), in both pipelines,
      immediately before `FloatRefTargetSugarTransform`; it uses `panel_id` and the shared enumerator (D5), recurses into
      wrapped cells, and removes `tbl-cap` and `tbl-subcap` in every case it sees (D3). It is a no-op in the analysis pipeline,
      which has no engine output, and is registered there for parity. Order of delivery: group caption first (cheapest,
      independent of numbering), then panel ids, then "(a)" through D4.
- [ ] End to end through `q2 render` on all three engines: `@tbl-x`, `@tbl-x-1`, `@tbl-x-2` resolve, "Table 1 (a)".

### Phase 7: other writers, raw tables and consumers

- [ ] Typst, then the other formats in the order the corpus shows demand; each with parity cases. Per Q4: Typst numbers
      through native counters plus `has_subfloats` (`4b185d0c9`), LaTeX has its own nested-table counter history
      (`d0d9774bd`) and forwards `fig-pos` and `fig-env` from subfloat to parent (`44c36a21b`); each needs a case.
- [ ] Raw HTML, raw LaTeX and paged-HTML tables (the second table slice), only as far as the corpus shows demand, each with a
      parity case; if a case is not ported, sign it in the allowlist.
- [ ] `layout-ncol`, `layout-nrow` and `layout` on a float div, and docx subfigure widths: GitHub #1309's second and third parts, so required, not "as far as the corpus requires" (Q7, N-5). `transforms/layout_panel.rs` (Finalization, after
      `crossref-render`, HTML and revealjs) already computes widths and wraps cells; its module doc (lines 58-63) says it does
      not do subfloat identity. It can read the rendered Figure's `data-qf-subfloat` to add `quarto-layout-cell-subref` and
      `data-ref-parent` (small); forwarding the computed width into the subfloat, as Quarto 1's `forward_widths_to_subfloats`
      does (`customnodes/panellayout.lua:12-39`), is not implemented (medium). Update that doc line when either lands.
- [ ] Margin columns (Q8): Quarto 1 skips margin handling when `float.parent_id` is set (`floatreftarget.lua:1066-1067`) and
      leaves it to the parent. q2 has no guard, and the parent forwards `column-*` classes from its first panel image
      (`crossref_render.rs:612-640`). Add a corpus case before deciding.
- [ ] The preview renderer is in Phase 5, not here; this phase only revisits the outline if the corpus shows demand.

### Phase 8: gate and close

- [ ] A parity gate with an allowlist in the one-presenter style: a difference is fixed or signed.
- [ ] The docs page (`docs/`, usage not internals) and, if a deliberate difference remains,
      `docs/guides/authoring/migrating-markdown.qmd`; a note on the later-figure renumbering.
- [ ] `q2 render --strict` on every changed note; `cargo clippy -p quarto-core --all-targets -- -D warnings` and
      `cargo nextest run -p quarto-core`; recommend `cargo xtask verify` before the push.
- [ ] Reconcile this checklist against what landed, then follow up the lightbox strand (`bd-lnb5x22l`).
- [ ] Cite GitHub #1309 in each PR of this epic; close it (or split what remains) once numbering, HTML layout and docx widths are all verified against its repro (the q2 Figures guide example).

## Risks and open items

- Phase 1 may show Quarto 1 differing across engines in ways the presenter's one rule cannot express (the `fig-cap` list is the
  likeliest). Parity then needs a stated choice per case.
- The index change touches every document with a nested float, including hand-written subfigure layouts that q2 may number
  differently today. The Phase 0 corpus must include them.
- **Pandoc-written formats are the main integration risk.** The vendored Lua passes act on the attributes D3 consumes unless D3
  removes them in every case; the external-numbering formats have no parent link at all until the shim passes one; Typst and
  LaTeX re-derive parentage in Lua, so P4 does not hold there (Q4).
- The index change must reach every reader of `order.order` (Phase 5 lists five); a missed reader prints a panel as its
  parent's number, and book projects resolve `@fig-x-1` wrongly.
- Quarto 1's own flag code is unsure which table pass acts on a labeled cell (`normalize/flags.lua:97`); Phase 1 traces it.
- Two creators can still drift. The conformance test, the shared `panel_id` and the policy table are the controls; if Phase 6
  shows they are not enough, revisit the arrangement at the Phase 3 gate before the second table slice.
- The splice stage writes the AST back as qmd; a "same bytes" claim holds for the presenter's markdown, not for the spliced
  AST (7j design rule 5).
- Measured in review 2 (ran, mostly sub-agent): Typst matches Quarto 1 for figure groups and hand-written groups and lacks table groups;
  docx has the HTML defect; q2 0.47.0 cannot emit LaTeX, and no TeX is installed to compile Quarto 1's `.tex`. Still not verified:
  LaTeX output in q2 (waits for workspace-2), Julia, a live Jupyter route; the hub-client preview renderer's handling of a nested `Figure`
  (7j finding 14 says it renders generically; not seen in a browser).
- The history counts in "Why Quarto 1 was hard" come from commit-message searches and undercount.
- The size of Phases 5 to 7 cannot be estimated until Phase 1 says how the work divides.

## Notes from the run

Review 2 (2026-12-04) only: measurements, recommendations and the plan edits above; no product code. See
[the review note](../research/2026-12-04-subfloat-plan-review-2.md).
