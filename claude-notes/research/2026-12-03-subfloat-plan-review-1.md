---
title: 'Review 1 of the subfloat parity plan: code read, Quarto 1 read, and triage'
date: 2026-12-03
description: 'Design and implementation review of 2026-12-02-subfloat-parity.md. Verdict, a triage of the nine open questions and the new ones the review raised, merged findings, what was re-verified, and the plan edits.'
---

**Date:** 2026-12-03. **Reviewed:** `claude-notes/plans/2026-12-02-subfloat-parity.md` at `e6f664ac0`
(`feature/subfloats`, based on `630fb671b`). **Method:** read only. Two sonnet sub-agents read in parallel, one for the code
(A) and one for Quarto 1 and its history (B). Nothing was built or rendered, so every finding is (read); none is (ran).
Quarto 1 paths are under `external-sources/quarto-cli/src/resources/filters/` unless noted.

## Verdict

**The plan's direction survives; four of its statements do not.** Nesting as the one structure signal (P2), the pure numbering
function (P3), the oracle-first phase order (P5) and the choice to port Quarto 1's table passes as a transform are
consistent with both code and Quarto 1. What changes:

1. **P4 ("writers never derive parentage") is false as stated.** Typst and LaTeX run the vendored Lua
   `crossref_mark_subfloats` after the shim and re-derive parents by nesting. The external-numbering formats (docx, pptx,
   odt, gfm, slides) skip it and today render every panel as a top-level float. P4 holds only for HTML and has to be
   restated, with a decision for Gordon on the Pandoc routes (new Phase 3 item).
2. **The table caption-policy column is wrong for labeled cells.** Quarto 1 does not recycle, and `tbl-subcap: true` is not
   `[""]` there. It is the unlabeled-cell path (`table_captions`) that behaves as the plan described.
3. **"Two creators" undercounts.** Quarto 1's `forward_cell_subcaps` also labels markdown images in `cell-output-display`
   divs; neither the presenter (plots only) nor D3 (tables only) owns that case. And the drift Quarto 1 suffered was in
   *enumerating and classifying* outputs, which a `panel_id` helper and a model-level conformance test do not catch.
4. **D4 as written is not implementable without two additions** the plan does not state: a second pass that writes numbers
   back onto nodes, and a rule that only float-kind `FloatRefTarget` nesting makes a subfloat. And `clear_matching_id` is
   not made unneeded by D4; it becomes load-bearing.

Gordon's earlier decisions this review interacts with: OPR-7j's D14 (Q1 and Q2; D14 is not overturned: it deferred the
later-figure fix to this plan, and its byte-identical exception covers only the `fig-subcap` group case), and the
arrangement of creators (Q1, Q4, third creator).

## Triage

SDC means serious design concern. ID means implementation detail. "Phase 3" means a decision for Gordon, framed with options
in the plan. "Phase 1" means a settle item.

| # | Question | Class | Reason | Goes to |
|---|---|---|---|---|
| Q1 | Who decides the engine-difference cases | SDC | Each case changes public output per engine, and Quarto 1 itself is inconsistent across engines | Phase 3 decision. **Measured afterward** ([note](2026-12-03-subfloat-q1-measurements.md)): it splits into numbering (no choice), caption policy and the group gate (choices), and promotion (no choice); a labeled cell must never lose its label |
| Q2 | Accept the later-figure renumbering | SDC | It follows through on D14, which named this plan as the fix; existing documents change numbers a second time | Phase 3 decision (docs note, warning, switch) |
| Q3 | Unlabeled groups | SDC (small) | Quarto 1 numbers unlabeled `tbl-subcap` cells with random ids and gives unlabeled figure cells no float; a choice changes table numbering | Phase 3 decision; deterministic-id scheme is a Phase 1 item |
| Q4 | Pandoc-written formats | SDC | It falsifies P4 and decides whether the shim, Lua or Rust owns parentage on each route | Phase 3 decision; the shim change is a Phase 5 item |
| Q5 | Where the parent lives | ID | Key names are fixed by what the Lua reads (`parent_id`, `order`) | Phase 1 settle item, Phase 5 item |
| Q6 | Preview renderer | ID | Numbers need no `Figure.tsx` change, but the DOM-parity test fails without it | Phase 5 item (not "if Phase 5 shows") |
| Q7 | Layout panels | ID | `layout_panel.rs` already computes widths; subfloat identity and width forwarding are absent | Phase 7 item naming the module |
| Q8 | Margin columns | ID | q2 has no guard; corpus case decides | Phase 0 case, Phase 7 item |
| Q9 | Subref label style | ID | One option, small; the `labels` fallback quirk is a one-line choice | Phase 1 settle item |
| N1 | Table caption policy wrong for labeled cells | ID | Source reading corrects a table | Policy table in the plan (done) |
| N2 | `forward_cell_subcaps` and `table_captions` run at different stages and cover different cases | ID | Changes what D3 must port and in what order | D3 rewritten (done) |
| N3 | Third creator: markdown images in output divs | SDC | Adds a creator the plan said it avoided | Phase 3 decision (first slice or named later slice) |
| N4 | Shared panel enumerator and classifier | ID | Strengthens D5; no public change | D5 rewritten; Phase 4 and 6 items |
| N5 | Oracle version: `07cd4e352` (v1.12.3-30) versus the pin v1.11.6 | ID | Decides which Quarto 1 the corpus compares against | Phase 0 item |
| N6 | `clear_matching_id` is load-bearing | ID | Keeps one-plot knitr groups single | Phase 1 item rewritten; Phase 5 regression test |
| N7 | Numbering needs a second pass and a float-kind rule; duplicate-id path | ID | Implementation shape of D4 | D4 rewritten |
| N8 | Cross-chapter and project consumers of `order.order` | ID | Book `@fig-x-1` would resolve wrong | Phase 5 item with four files |
| N9 | `Figure.tsx` lives in `ts-packages/preview-renderer` | ID | Wrong tree in Phase 7 | Phase 5 and 7 fixed |
| N10 | Table transform input is JSON in a string | ID | Parse step and markdown caption | Phase 6 item |
| N11 | Regression lessons not covered | ID | Each becomes a corpus case | Phase 0 items |
| N12 | Typst counts id-less panels as subfloats | ID | Writer-side, tied to Q4 | Folded into Q4 and Phase 7 |
| N13 | Schema updates for new `plain_data` keys | ID | Schema test requires a producer | Phase 5 item |

## Findings, merged

### Wrong (the plan states something false)

- **Table policy, fewer subcaps (B, read).** For a labeled cell, `forward_cell_subcaps`
  (`quarto-pre/parsefiguredivs.lua:813-870`) stops assigning ids and captions once `index > nsubcaps`: the extra tables are
  not subfloats at all. "The rest get an empty caption" is `table_captions.lua:109-114`, reached for unlabeled cells.
- **Table policy, `tbl-subcap: true` (B, read).** A non-table value gives every table `label-i` with an empty subcaption
  (`get_subcap`, same function). `[""]` is the figure rule in `labels.ts:157-158`.
- **The two Quarto 1 passes are conflated (B, read).** `forward_cell_subcaps` runs in the normalize stage
  (`normalize/astpipeline.lua:335`, before `parse_floatreftargets` at :357), handles figures and tables, and clears the
  subcap attribute after acting. `table_captions` runs in the pre stage (`main.lua:348`) and sees only what is left.
- **P4 (A and B, read).** See the verdict. Evidence: `quarto2-shim.lua:465-467` and `:546-561` scope subfloat refs out
  (`parent = nil`); the shim passes no `parent_id`; `crossref-numbering: external` applies to docx, pptx, odt, gfm and the slide
  family (`pandoc_filters/params.rs:355-366`); Typst and LaTeX are not in that list.
- **`clear_matching_id` (A, read).** Its doc comment (`float_ref_target.rs:466-486`) says a leaked same-id echo would become a
  subfloat under Lua's type-based nesting. Under P2, which also nests without looking at ids, it matters for the same
  reason: a one-plot knitr group writes `#label` on both the cell and the image.
- **`Figure.tsx` location (A, read).** `ts-packages/preview-renderer/src/q2-preview/blocks/Figure.tsx`, with
  `domParity.test.ts` and `schemaConformance.test.ts` beside it. Not under `hub-client/`.
- **Label style option (B, read).** Quarto 1 reads `subref-labels`, falling back to the global `labels` (not `fig-labels`),
  default alpha (`crossref/format.lua:51-52, 137-175`).

### Gaps (an implementer would get stuck or ship a bug)

- **D4 needs a second pass (A).** The walker writes `plain_data.order` at visit time (`crossref_index.rs:476-486`).
- **Numbering must cover every indexed kind (A).** `index_target` is shared by theorems, callouts, sections and equations,
  which share `next_order` counters and the `sections` stack; `Order.section`, `in_appendix` and insertion order are
  snapshotted at visit time. Quarto 1's `mark_subfloats` keys on `FloatRefTarget` only, so a figure inside a theorem or
  callout is not a subfloat.
- **Duplicate-id path (A).** `index_target` returns `None` on a duplicate before advancing the counter (:503-512); what
  happens to the children is unspecified.
- **Consumers of `order.order` (A).** `render_float_ref_target` (`crossref_render.rs:746-751`), `render_resolved_ref`
  (:1327-1370), `build_resolved_ref` (`crossref_resolve.rs:380-460`), `ProjectCrossrefIndex`
  (`crossref/project_index.rs:152-170`) and `cross_chapter_crossref_resolve.rs:190`.
- **LSP (A).** Outline and hover do not recurse into nested floats (`quarto-lsp-core/src/analysis.rs:290-300`), so subfloat
  numbers do not appear there; nothing breaks.
- **Group caption capture (A).** Only a trailing `Paragraph` becomes the group caption (`convert_div`); a trailing stderr
  `Div` leaves the group uncaptioned.
- **Table input (A).** `tbl-subcap='["a","b"]'` and `tbl-cap` are single-quoted kvs (`presenter/options.rs:1261`).
- **Schema (A).** New `plain_data` keys need `custom_node_schema.rs` and `schemaConformance.test.ts` updates, and the Lua wire.
- **Engine rows missing (B).** knitr multi-plot without `fig-subcap` still writes `label-N` image ids; Jupyter ignores
  `fig-subcap` unless `fig-cap` is set; Jupyter `fig-cap` as a list with several outputs gives duplicate bare ids
  (`labels.ts:84-88`, `jupyter.ts:1580-1582`); hidden outputs consume a suffix (`jupyter.ts:1564`); the knitr one-plot group
  duplicates the id (`hooks.R:237-259`).
- **`prependSubrefNumber` is skipped for LaTeX and AsciiDoc** (`format.lua:57-58`).
- **Anonymous table ids** are `"tbl-anonymous-" .. math.random(10000000)` (`common/tables.lua:5`), nondeterministic.
- **Oracle version skew (B).** Plan cites `07cd4e352` (v1.12.3-30); q2 pins v1.11.6 (`pandoc_filters/mod.rs:31`). The vendored
  crossref Lua is identical except a patch in `format.lua`; the TypeScript and R files are not vendored.
- **TDD claims (A).** Phase 4 pin and group-rule tests are characterization tests and cannot fail first; the order-independence
  test needs a specified input contract (records in any order, sorted by a recorded document position); the Phase 6
  conformance test is red for its figure half until Phase 5.

### Nits

- Name `transforms/crossref_index.rs`, `crossref/` for `panel_id`, and a new `transforms/table_subcaps.rs` registered in
  `transforms/mod.rs` and both pipelines.
- Phase 4 does not depend on Phase 3; say so if parallel work is intended.
- A cheaper table design may exist (A, read, not checked): give each table an id with `panel_id` and a caption, and let
  `maybe_wrap_bare_table_into_div` (`float_ref_target.rs:392`) build the float. Phase 1 evaluates it.

### Where the sub-agents agree, and where they overlap

They agree on Q4: A found the external routes and the shim from the code, B found the same from Quarto 1's side and the
Typst and LaTeX re-derivation. They do not disagree anywhere I could find. B's "labeled cell probably reaches Lua as a custom
node, so the Lua passes no-op" is (guess) and is left as a Phase 1 trace.

### Regression lessons not covered by the plan (B, read)

| Commit | Case | Now covered by |
|---|---|---|
| `00adb1bc8` (#7197) | Forwarding ran after float parsing; two `tbl-` groups in one document | D3 slot; new corpus case |
| `d0d9774bd` | LaTeX counter decremented in nested subfloat tables | Phase 7 LaTeX item |
| `44c36a21b` (#7045) | `fig-pos`, `fig-env` hoisted from subfloat to parent | Phase 7 item (attribute forwarding) |
| `3f821dd95`, `c821c6804` (#8785, #9414) | Unlabeled `layout-ncol` images over-converted to subfigures | New corpus case and P2 note |
| `e26ab48b7` (#9550) | `fig-subcap: true` | Policy table, corrected |
| `4b185d0c9`, `5ddabfd34` (#9671) | Typst: native counters plus `has_subfloats` | Q4 decision |
| `7cab45053` | Id-less or bad-id panels in a labeled group | Corpus case; Typst writer note |
| `71af3368d`, `5a02762f5` (#10328) | `tbl-` label on a cell with plots or raw outputs | Corpus case; shared classifier (D5) |
| `a61273119` (#8656) | LaTeX crash on captionless subtables | Phase 6 empty-subcap tests |
| `6ca904ab5` (#12842) | Plotly loader output counted as a phantom subfigure | Corpus case; shared classifier (D5) |
| `df147d0e8` (#7118) | Empty layout panel with `eval: false` and subcaps | Corpus case |

## What I re-verified

I did not relay either report unchecked. For each I re-read the evidence for its most consequential claim.

- **From A: `clear_matching_id` and the Pandoc routes.** I read `float_ref_target.rs:462-520`: the doc comment and the
  splice of a same-id nested `FloatRefTarget` are as A described, and the comment names Lua's type-based
  `crossref_mark_subfloats` as the reason. I read `params.rs:350-366`: the `crossref-numbering: external` list is exactly
  docx, pptx, odt, gfm and four slide formats. I grepped the shim: `quarto2-shim.lua` has `parent = nil` at :561 and the
  subfloat scope-out comments at :465 and :554, and it never sets `parent_id`. A's claims hold.
- **From B: the table passes.** I read `forward_cell_subcaps` (`parsefiguredivs.lua:813-870`) and `table_captions`
  (`table-captions.lua:101-122`) in full. Confirmed: extra tables get nothing once `index > nsubcaps`; a non-table subcap
  value gives every table an empty caption and `label-i`; the passes sit at `astpipeline.lua:335` and `main.lua:348`. This
  corrects the plan's table column. I also confirmed `Figure.tsx`'s path and the v1.11.6 pin.
- **Not re-verified:** the Phase 5 LSP detail, the `maybe_wrap_bare_table_into_div` shortcut, the history table's case
  descriptions beyond what each commit message states, and every row of the engine table I did not name above. These carry
  the sub-agent's (read) mark and the plan marks them as such.

## Plan edits

- Status line and marks: review 1 recorded; sub-agent-only claims marked (read, sub-agent).
- "Why Quarto 1 was hard": mechanisms 2 and 4 now say they run at different stages and cover different cases.
- "Where the engines differ" and the caption-policy table: rewritten from source, with the missing rows and a knitr and
  oracle-version note.
- "Why figures and tables have different creators": a third case (markdown images in output divs) named.
- P4, D3, D4, D5, "Deliberate differences": rewritten (P4 restated; D3 two passes and JSON input; D4 second pass, kind
  rule, duplicate path, key names, consumers; D5 shared enumerator and classifier).
- Phase 0: oracle version, corpus classes, and regression cases added. Phase 1: settle list rewritten. Phase 3: five
  new decisions with options (Q1, Q2, Q3, Q4, the third creator), after the four earlier ones. Phases 4 to 7: files, consumers,
  characterization labels, the `Figure.tsx` path, and `layout_panel.rs`.
- Risks: P4 and the shim promoted to a main risk.

## Open decisions for Gordon

They are in Phase 3 of the plan, each with options and consequences: engine-difference cases (Q1), later-figure renumbering
(Q2), unlabeled groups (Q3), the Pandoc routes and P4 (Q4), the third creator, and the first slice.

## Where this stands (end of the 2026-12-03 session)

**Written and committed:** the revised plan, this review, the [Q1 measurements](2026-12-03-subfloat-q1-measurements.md) and the
spike scripts. The plan now carries a "how this design answers it, and where it is still exposed" section, D1 as a
per-engine policy table, the corrected caption-policy table, the promotion gap, and the Phase 3 decisions with their options.

**Decided:** no design question. Gordon approved the bookkeeping (correcting how D14 is described, adding the exposure
section, recording the open check on the label-losing cases) and chose to leave every design question open.

**Established by evidence (no choice involved):** the numbering model (D4) is needed; a labeled cell must not lose its label;
a panel image with an id and no alt text must be promoted to a float; `clear_matching_id` stays; five readers of
`order.order` must check `parent_id`.

**Discussed, not decided:** the Q1 standard and tiers, Q2 (how to announce the renumbering), Q3, Q4, the third creator, the
first slice.

**New scope fact (Gordon, 2026-12-03):** Typst and LaTeX are on the table for the first slice. LaTeX work is under way on
`workspace-2`. Nobody has researched either format for this plan yet; the review's Typst and LaTeX statements come from
reading the vendored Lua and the Quarto 1 history only.

**Open checks:** whether the label-losing cases (j05, j06, j09) predate OPR-7j; why q2's plain knitr route differs from
`hooks.R` in k02 and k03; the promotion rule's exact location; every claim marked "(read, sub-agent)" in the plan.
