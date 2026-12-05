---
title: 'Review 2 of the subfloat parity plan: recommendations, hand-written panels, Typst and LaTeX, and what was measured'
date: 2026-12-04
description: 'Second review of 2026-12-02-subfloat-parity.md. A recommendation (with consequences and what would change it) for every open question, six questions raised at the end of review 1, new questions found by measuring, and the first research on Typst, LaTeX and docx. Gordon decides; nothing here is a decision.'
---

**Date:** 2026-12-04. **Reviewed:** `claude-notes/plans/2026-12-02-subfloat-parity.md` at `8f6ef1eaa` (`feature/subfloats`).
**Earlier notes:** [review 1](2026-12-03-subfloat-plan-review-1.md), [Q1 measurements](2026-12-03-subfloat-q1-measurements.md).
**Scratch material:** `2026-12-04-subfloat-review-2-spike/` (fixtures, scripts, the raw findings of five sub-agents; see its `README.txt`).

**Marks.** (ran) I rendered it. (read) I read the code or the Quarto 1 source. (ran, sub-agent) and (read, sub-agent) a sub-agent
did it and I did not repeat it. (guess) my inference. Quarto 1 source is read at the pin, `v1.11.6`, through `git show`. Renders
used the dev build on `PATH` (99.9.9, `356c17c1b`) or Positron's 1.11.9; the sub-agents found them identical on every case they compared.
q2 is 0.47.0.

**Nothing here is a decision.** Gordon decided on 2026-12-03 that the parity target is the pin and chose to leave every design
question open. Every "recommend" below is input to Phase 3, and the plan keeps those items unchecked.

## What the new evidence changes

Seven findings. The first four change what the plan thinks the problem is.

1. **Hand-written subfigures and subtables are broken the same way as cell groups, and they are the documented form.** (ran)
   `::: {#fig-x layout-ncol=2}` holding two captioned images with ids gives, in Quarto 1, "Figure 1: Group caption", panels
   "(a) Cap A" and "(b) Cap B", references "Figure 1", "Figure 1 (a)", "Figure 1 (b)", and a later figure numbered 2. q2 gives panels
   "Figure 1" and "Figure 2", the group "Figure 3", the later figure 4. A `tbl-` div does the same (group "Table 3"). The same
   div without `layout-ncol` fails identically, so layout is not the cause. q2's own `docs/guides/authoring/figures.qmd` documents this exact
   form and its "(a) Surus" result. So Q2's blast radius is not "groups on knitr, Jupyter and Julia"; it is every document that uses
   the documented Quarto 1 panel syntax. A user has already reported it: GitHub
   [#1309](https://github.com/quarto-dev/q2/issues/1309) (open since 2026-11-24, using the Figures guide example), which this epic solves. A rough scan found nested id'd divs in 52 of Quarto 1's own `tests/docs` files (61 divs: 46
   figure, 15 table; `scan.py`, a heuristic) against 45 files that use `fig-subcap` or `tbl-subcap`, and in 15 files of q2's own
   repository (docs, the Typst smoke tests `orange-book` and `margin-layout`, Pandoc goldens).
2. **q2 does not lay out `layout-ncol` on a float div either.** (ran) In the same document q2's HTML has the panels stacked inside
   the float with `data-layout-ncol="2"` and no layout rows; Quarto 1 emits `quarto-layout-panel`, `quarto-layout-row`, flex cells
   and `quarto-layout-cell-subref`. `layout_panel.rs` handles cells only. This is a layout gap, separate from numbering; see N-5.
3. **Typst already has parity for figure groups and hand-written groups.** (ran) Quarto 1 and q2 produce the same PDF text for
   `h1` ("Figure 1: Group caption", "(a) Cap A", "(b) Cap B", "Figure 2: Later", "Figure 1, Figure 1a, Figure 1b, Figure 2"), and
   the sub-agent found the same for a knitr group and a stored notebook (ran, sub-agent). The reason (read): q2's Rust index
   numbers never reach Typst. Typst numbers through its own counters (`quarto_super` plus the template), and the vendored Lua
   re-derives `parent_id` from nesting. The gap on Typst is **tables**: a knitr `tbl-subcap` group renders "Table 1" with no caption,
   no panels and unresolved panel references (ran, sub-agent). That is D3.
4. **The label-losing Jupyter cases predate OPR-7j, and so does the knitr difference.** (read; the pre-7j binary run by a
   sub-agent) See "Open checks".
5. **Promotion is wider than panels.** (ran) `![](a.png){#fig-bare}` anywhere in a document stays a bare image in q2 (reference
   unresolved) and is "Figure 1" in Quarto 1; a linked figure `[![cap](a.png){#fig-lk}](url)` is also not promoted. The cause is
   one rule (see B.2).
6. **Quarto 1's unlabeled `tbl-subcap` cell is not what the plan says.** (ran) The plan says it "gets a random anonymous id and
   counts in table numbering". With 1.11.9 and the dev build, the cell keeps `tbl-anonymous-N` on its div, the captions render as the
   literal text `A {#tbl-anonymous-6233362-1}`, and the group does **not** advance the table counter (a later table is "Table 1").
   q2 shows no subcaptions at all. This changes Q3.
7. **The pin and the plan's Quarto 1 reads agree.** (read) Every commit the plan and review 1 cite is an ancestor of `v1.11.6`.
   Between the pin and `07cd4e352` nothing in `crossref/`, `parsefiguredivs.lua`, `table-captions.lua`, `layout/` or `labels.ts`
   changed; `floatreftarget.lua`, `hooks.R` and `jupyter.ts` changed only for unrelated features (a Beamer margin-caption warning,
   `code-line-fragment-indices`, Deno API calls). Only line numbers moved (the margin guard is at `:1044-1045` at the pin, the plan says
   `:1066-1067`).

## Recommendations for the open questions

Each item says what I recommend, what each alternative costs, and what would change my mind. Gordon decides.

### Q1: the standard and the three groups

**Recommend a composite, not either pure option.** (a) The floor and the numbering fix for everything. (b) knitr follows Quarto 1
where Quarto 1 is coherent. (c) Jupyter and Julia keep q2's current output for the cases where Quarto 1's Jupyter output is odd
(j02, j03), signed in the allowlist. (d) Each case where Quarto 1 is incoherent gets one stated q2 rule.

- **Why the floor and the gate fit inside D14.** (read, from the measurements) All three label-losing cells (j05, j06, j09) carry
  `fig-subcap`. D14 allows the figure-group change for the `fig-subcap` case and keeps every other Jupyter output byte-identical.
  A gate that changes only cells with `fig-subcap` therefore stays inside the stated exception, even though the loss predates 7j.
  The gate I recommend is one expression in the D1 policy table: **label, and (`fig-cap` and `fig-subcap`, with one or more plots) or
  (`fig-subcap` and two or more plots)**. j02 and j03 (no `fig-subcap`) are untouched. See B.6 for the shape it produces.
- **knitr follows Quarto 1 (k02, k03).** The difference is not a design decision: `crossref/codeblock_shorthand.rs` takes `label` and
  `fig-cap` off a labeled multi-plot cell and wraps it in `Div#fig-g`, and knitr gets only the label back (read, sub-agent). Quarto 1
  passes both to `hooks.R`, which gives each image its own id and the caption as alt text. k03 is also a plain bug: q2 emits an extra
  empty `fig-g` float, so every later figure is one too high (ran, from the measurements).
  Consequence: a presenter or shorthand change on knitr, which D14's byte-identical rule does not cover (it names Jupyter).
- **Jupyter and Julia keep q2's j02 and j03 output.** Quarto 1's result is a group with the caption on panel (a) only. Nobody writes
  `@fig-g-1` for a cell without `fig-subcap`, so parity buys little and costs an odd page. Consequence: two rules to document, signed.
- **Incoherent cases (j04, k04, j07 against k06).** Define one rule each and sign it; do not copy the defect. For the recycling row,
  the real user-facing one, I recommend not recycling on any engine (a repeated caption is wrong text; an uncaptioned panel "(c)"
  is merely incomplete). That differs from knitr's Quarto 1 behavior (k06); sign it. This is the weakest recommendation here:
  knitr users may expect recycling, and the difference is visible.

*Alternatives.* Pure "match each engine" copies the odd j02 page and the duplicate ids of j04; pure "keep Jupyter plus the floor" leaves
`@fig-g-1` unresolved on every Jupyter group that has no `fig-cap`.
*What would change my mind.* Evidence that many Jupyter documents rely on j02's shape; or Gordon preferring one story across
engines (then option (b) of the plan: one q2 rule, signed).

### Q2: announcing the later-figure renumbering

**Recommend (a): a docs note and a changelog line, one numbering function, no diagnostic.** Finding 1 makes this a bug fix toward
documented Quarto 1 behavior for a large class of documents, not a surprise to a small one. A diagnostic would fire on every
document with a group, forever, and cost a catalog code and docs page. Options (c) and (d) put two numbering modes in the pure
function and split the oracle; (d) is permanent.
*What would change my mind.* A consumer that pins figure numbers (not ids). Books reference by id, so I found none.

### Q3: unlabeled groups

**Recommend (b) with a floor of text, not (a).** Quarto 1's own output for the unlabeled table group is incoherent (finding 6):
there is nothing coherent to match. Treat both unlabeled figure and unlabeled table cells as ungrouped (no float, no number), and
render the subcaptions as plain captions as the figure cases already do (j10, k05 are identical in both tools). No anonymous-id
scheme is then needed, which removes the `math.random` question. The group caption of an unlabeled table cell: keep it as text.
*Alternative (a)* needs a deterministic anonymous id for a counter Quarto 1 does not even advance. *Alternative (c)* contradicts
Quarto 1 for figures. *What would change my mind.* A case where Quarto 1 numbers an unlabeled table cell (a cell with `tbl-cap` and no
`tbl-subcap` does get an anonymous id in `table_captions`; that is a different path and this plan does not touch it).

### Q4: the Pandoc routes and P4

**Recommend (a), with P4 restated and Typst split out.** Facts (read, sub-agent; Typst ran): docx, pptx, odt, gfm and the slide
formats run with `crossref-numbering: external`, so q2's Rust numbers are the only numbers and every panel is top-level. Typst and
LaTeX run the full vendored crossref group after the shim, and Typst's compiler numbers everything (the Rust `order` has no
consumer there). So:

- Option (a) fixes docx and the other external formats (the shim passes `parent_id` and the subfloat number and handles subfloat
  references; the panel caption gets the `(a)` prefix) and leaves Typst and LaTeX on the Lua they already use.
- Option (b) would patch the vendored filter to take Rust parentage on Typst and LaTeX. It gains nothing on Typst (its counters
  ignore Rust numbers) and adds a patch to carry across upgrades.
- Option (c) leaves docx and the slides with top-level panels, which is the measured wrong output (`Figure 3: Group` in docx).

Restate P4 as: **Rust is the single source of subfloat parentage and numbers for HTML and for the external-numbering formats; Typst
and LaTeX take numbers from Lua, Typst and LaTeX themselves, and the corpus checks the Rust function against them.** The Typst
renders are then a free oracle for the pure numbering function (a test can compare its output with the numbers Typst prints).
*What would change my mind.* A reason to have one derivation everywhere (then (b), accepting the patch).
*New risk (guess).* Adding `parent_id` to a float's `plain_data` could reach Lua through the wire on Typst and change its output;
a Phase 5 test must pin that Typst output is byte-identical before and after.

### The third creator (markdown-image panels)

**Recommend (b): a named later slice.** The promotion fix (B.2) already makes hand-written panels with ids work, which is the
common authoring form. What remains is generating `label-N` ids for images inside a `text/markdown` output, which is rare, and
j05's HTML output as panel (b) belongs to the same family. Until then such cells render as ungrouped figures, and the floor keeps the
label. *Alternative (a)* adds a third creator and its enumerator before the model works at all. *What would change my mind.* A
measurement of notebooks with markdown image outputs and `fig-subcap`.

### The four earlier items

- **D3 as a transform: accept.** The Typst and docx table gap (t1) shows the table groups are wrong on every format, and only a
  transform on the AST sees parsed tables. Keep the cheaper construction check (`maybe_wrap_bare_table_into_div`) as a Phase 1 item.
- **Nesting as the only signal: accept.** It is now backed by Quarto 1's code (read: `preprocess.lua` sets `parent_id` with no id
  or kind check) and by every hand-written case I ran. One condition: promotion (B.2) must run before the index.
- **The arrangement of creators: accept, and defer the shared enumerator's signature.** Build the plot side with the presenter
  refactor and add the table side when D3 lands; a signature designed before the second caller exists will be wrong.
- **The first slice: figures and hand-written panels on HTML and the external formats, then tables on every format.** Reasons
  (ran): the figure and promotion work fixes the most documents (cell groups and hand-written divs) and has no creator ambiguity;
  Typst needs nothing for figures, so Typst and LaTeX in the first slice means *corpus cases that must stay identical*, not code;
  D3 then fixes the one Typst gap (tables), the docx table gap and the LaTeX table groups in one change. If Gordon wants Typst in the
  first slice for its tables, that moves D3 first, and D3 does not depend on D4 (the group caption and panel ids work without
  numbers; the "(a)" needs D4 on HTML only).

## Questions raised at the end of review 1

### B.1 Hand-written subfigures

Measured; see finding 1 and the table below. GitHub #1309 is a user report of exactly this case, so it is not hypothetical. **Recommend** adding them to Phase 3 as part of Q2's scope statement (they are why Q2's
answer is "a note", not "a switch") and to Phase 0 as the primary case class. Quarto 1 and q2 compared (HTML unless noted):

| Case | Quarto 1 | q2 0.47.0 |
|---|---|---|
| h1 `#fig-x layout-ncol=2`, two captioned images with ids, group caption | Figure 1; panels (a), (b); refs "Figure 1", "1 (a)", "1 (b)"; later 2 | panels Figure 1 and 2, group 3, later 4; no layout rows |
| h2 same without `layout-ncol` | same as h1 | same defect as h1 |
| h3 same with empty alt text on both images | panels "(a)" and "(b)" with no text; refs resolve | images stay bare `img`; `@fig-x-a` and `@fig-x-b` unresolved |
| h4 `#tbl-x` with two captioned tables | Table 1; "(a) Tab A", "(b) Tab B"; refs resolve | panels Table 1 and 2, group Table 3 |
| h5 id-less `layout-ncol` plus a `layout="[[1,1]]"` group | the id-less one stays two figures; the other is a group | the group renumbers: panels 3 and 4, group 5 |
| Typst, h1 (PDF text) | "Figure 1, 1a, 1b, 2" | identical (ran) |
| docx, h1 (sub-agent) | Figure 1 with (a), (b) | "Figure 1", "2", group "3", later "4" |

Blast radius, honestly stated: the scan counts documents with a nested id'd div, not documents whose output would change; it cannot
tell a hand-written group from other nesting, and it prints at most the first three children of each div. Treat 15 files (q2) and
52 files (Quarto 1's tests) as upper bounds on documents with the shape, and a lower bound on the share of Quarto 1 users who
write panels by hand. Mixed-kind nesting does not occur in any of the 61 Quarto 1 divs.

### B.2 Where promotion lives

**Recommend `FloatRefTargetSugarTransform`** (the Quarto-semantic layer), not the reader.

- **The rule today** (read): `implicit_figure` in `crates/pampa/src/pandoc/desugar.rs:131` returns `None` when the alt text is empty.
  It is Pandoc's `implicit_figures` rule, and it is shared by the reader (`postprocess.rs:1303`) and by `desugar_blocks`, which is owed to
  lmd cell results, `pandoc.read(…, "json")`, `--from json` and document import (the module doc says so).
- **Quarto 1's rule** (read): not in the reader. A Lua `Para` handler in `parsefiguredivs.lua:617` promotes a paragraph holding one
  image when the image has an id or a caption, if the id's prefix is a known reference type; `discoverLinkedFigure` does the same for a
  linked image. An id-less captioned image gets no number (ran: `![Cap only](a.png)` is unnumbered in both tools).
- **Reader change (`implicit_figure`).** Pro: one place. Con: it changes what pampa emits for every consumer: `![](x){#id}` would
  become a `Figure` with an empty caption where Pandoc keeps a `Para`; `-t json`, `-t native`, the qmd writer's
  `match_implicit_figure_shape` and the round-trip tests all see it; user Lua filters see a `Figure` they do not see in Quarto 1; and it
  becomes a new qmd-versus-Pandoc difference to add to `docs/guides/authoring/migrating-markdown.qmd` (which today says nothing about alt
  text, ran: grep found none). It also runs for ids that are not crossref ids.
- **Sugar transform (recommended).** Add an arm for a `Paragraph` holding one `Image` (or one `Link` holding one `Image`) whose id has
  a registered float reference type; build the same `Figure` the reader builds for a captioned image, with an empty caption, and let
  `convert_figure` take it. No other consumer changes, the documented differences stay as they are, and it mirrors Quarto 1's layer
  and its prefix test. It runs before `CrossrefIndexTransform`.
- **Two hazards to test** (guess, to check in Phase 5). Duplicate ids that are silent today become visible: j04's `fig-g` twice and
  any `label-N` clash will now produce Q-15-1 where nothing was reported. And `clear_matching_id` must still remove a same-id echo
  (the knitr one-plot group), because the transform recurses bottom-up and would promote the inner image first.
- **Elsewhere.** A new normalization step before the sugar transform is the same as the sugar transform with more plumbing. Not
  recommended.
- This also fixes the standalone case (finding 5), which the plan did not list as a separate benefit.

### B.3 The user-filter API surface

**Recommend promising nothing new, documenting no float field, and writing only what the model needs.** (ran, sub-agent; the
source reads are sub-agent reads) Quarto 1 exposes float fields to user filters only incidentally. No document in the Quarto 1 clone
describes `parent_id`, `order` or `has_subfloats`; the smoke tests I could find never read them. A user filter sees a
`FloatRefTarget` from `post-ast` on, and sees `parent_id` and `order` populated only at `post-quarto` and `pre-render`; `is_subfloat`
and `subfloat` do not exist; `attr` is nil. q2's HTML user filters never see a float node (the handler never fires and the run warns
Q-11-7), so adding `parent_id` and a subfloat `order` to `plain_data` changes nothing they can observe. On the Pandoc-hybrid routes
Quarto 1's crossref recomputes both after the shim.

If custom nodes are ever exposed to user Lua, mirror Quarto 1's observable shape: `parent_id` a string, absent on top-level floats;
`order` as `{section = nil, order = n}` for a subfloat (Rust writes an empty `section` list, so convert at the shim boundary);
populated no earlier than the Crossref phase. Do not write `has_subfloats` from Rust: nothing in Rust or the external-format shim
needs it, and Lua computes it where it matters.
*What would change my mind.* A request to expose custom nodes to user Lua; then this becomes a compatibility table.

### B.4 The pin

Recorded in the plan. Nothing in the plan assumes a newer Quarto 1 except line numbers (finding 7). Corrections to carry: the margin
guard is at `floatreftarget.lua:1044-1045` and `layout/typst.lua:320-333` for the id-less-figure rule (read, sub-agent); the plan's
Phase 0 "name the oracle build" item is now decided and says how to record a difference from the pin.

### B.5 Mixed-kind nesting

Surveyed at the pin (read) and rendered (ran, sub-agent; I re-ran case 1 in both tools).

- **Quarto 1's rule is purely structural.** `crossref_mark_subfloats` (`crossref/preprocess.lua:5-28`) marks every `FloatRefTarget`
  nested in another as a subfloat of the outermost, with no check of kind or id, and returns `float, false` so a three-deep chain is
  flattened. Theorems and callouts are not `FloatRefTarget`s (`parsefiguredivs.lua:206-207`), so a figure inside one is not a subfloat.
- **Numbering and text (HTML and docx, ran).** A table and an image inside `#fig-outer`: outer "Figure 1", table "(a)", image "(b)";
  `@tbl-inner` is "Table 1 (a)", `@fig-img` is "Figure 1 (b)". q2 today: table "Table 1", image "Figure 1", outer "Figure 2" (ran, me).
  A listing inside a figure and a custom float (`cht-`) holding figures behave the same; the custom case prints "Figure 1 (a)" for the
  inner figure, which collides with the next real "Figure 1".
- **Typst differs from HTML on mixed kinds (ran, sub-agent).** `@tbl-inner` is "Table 1" (Typst's own counter), `@fig-img` is "Figure 1b":
  only same-kind nesting makes a lettered subfloat there. Quarto 1 is inconsistent across its own formats.
- **Three-deep nesting differs too (ran, sub-agent).** HTML numbers inner-first ("(a)" is the deepest, then its parent "(b)", then the
  sibling "(c)"); Typst numbers in document order ("1a" is the parent, "1b" the deepest). D4 as written ("sorts by recorded document position")
  would give the Typst order. See N-4.
- **Frequency.** None of the 61 nested divs in Quarto 1's own test documents mixes kinds (scan, a heuristic).

**Recommend the simplest rule, P2 unchanged: any float-kind `FloatRefTarget` inside any other (including listings and custom
floats) is a subfloat of the outermost; theorems, callouts and `sec` targets are not.** A kind restriction is an inference, which P2
rules out, and it would differ from Quarto 1's HTML and docx. Copy Quarto 1's reference text (inner kind's prefix, outer number)
and sign two differences, Typst's own counter and the "Table 1 (a)" collision, rather than inventing a fix. Add the eight cases
(`c1` to `c8`) to Phase 0 as pinned behavior, not as a standard to meet. *What would change my mind.* A real document that mixes kinds; then
the collision would deserve a warning.

### B.6 The shape of the floor fix

Options when the presenter decides "not a group" for a labeled cell:

| Option | Numbering and references | Cost |
|---|---|---|
| (a) A group anyway, with one panel (label, `fig-cap` and `fig-subcap` all present) | one float "Figure 1: Group", panel "(a) A", `@fig-g` and `@fig-g-1` both resolve | differs from Quarto 1 j09 ("Figure 1: A", group caption dropped); matches k04's intent; one more row in the policy table |
| (b) The label on the single image (Quarto 1 j09) | "Figure 1: A"; `@fig-g-1` unresolved | discards the author's `fig-cap` |
| (c) A warning and no float | the reference stays unresolved | contradicts the floor |

**Recommend (a)** with the gate in Q1 above. Under it, j09 and j05 become one-panel groups (j05's HTML output stays an ordinary output,
not panel (b); that is the third creator), and j06 (two plots, no `fig-cap`) becomes a group with an empty group caption and the
subcaptions kept (Quarto 1 discards them; keeping them loses no author text). Each difference is one signed line. The floor test
the plan already specifies (the label is defined and the reference resolves) holds for every option, so the choice can wait for Gordon.
*What would change my mind.* A reason to treat a one-panel group as an error in the document model (then (b) with `fig-cap` as the caption).

## Details with a design flavor (C)

- **Cross-chapter and project crossref entries (read).** `ProjectCrossrefIndex` is built by `aggregate_impl`
  (`crossref/project_index.rs:130-170`) from each chapter's `CrossrefEntry`, copying `order` and composing `resolved_number` as
  `format_crossref_number(entry.order.order, seed)`. For a panel that would print the sub-index as a chapter-level number ("2.1"
  for panel 1 of figure 2.1 is wrong; it should be "2.1 (a)"). **Recommend not a Phase 3 decision:** a Phase 5 item that adds
  `parent` (and the subref label) to `ProjectCrossrefEntry` with `#[serde(default)]`, and composes the panel's number from its parent's
  seeded number. The parent is always in the same chapter, so one pass suffices. The document profile carries no crossref data
  (read: no `crossref` in `document_profile.rs`), so no `DOCUMENT_PROFILE_VERSION` bump is needed. Add a book-chapter case to Phase 0.
- **The "(a)" prefix with an empty caption.** (ran) Quarto 1 prints "(a)" for an empty panel caption in HTML (h3). **Recommend
  printing it**, not a decision; skip it for LaTeX and AsciiDoc as Quarto 1 does.
- **LSP outline and hover.** The outline skips recursion into crossref targets on purpose (`analysis.rs:290-300`, the Q4 rule), so panels
  do not appear and the group shows its (new) number. **Recommend no subfloat symbols;** add two tests: the group's number is
  correct, and `@fig-x-a` does not raise an unresolved-reference diagnostic (the LSP pipeline runs the index and the resolve).
- **Readers of `order.order`.** The plan lists five. I found them again (read): `render_float_ref_target` (`crossref_render.rs:746`),
  `render_resolved_ref` (about :1327), `build_resolved_ref` (`crossref_resolve.rs:440` and :455), `project_index.rs:152,159,168` and
  `cross_chapter_crossref_resolve.rs:190`. The others I found read `order` for equations and theorems (`crossref_render.rs:1004,1291`,
  `callout_resolve.rs:656`) and the LSP outline detail (`analysis.rs:429`), none of which is a float subfloat.
- **Phase 1 settle items.** Outermost parent: yes, as Quarto 1 does (ran, sub-agent: three-deep gives every descendant the outermost
  id). Subref label: copy Quarto 1's `subref-labels`, falling back to the global `labels` quirk, with a test; (relied: I did not re-read
  `format.lua:51-52`). Q5 (keys `parent_id` and `order`): as D4 says. Q6 (preview renderer): required, as the plan says. Q7 (layout):
  see N-5. Q8 (margin): corpus case first.
- **Open checks at the end of review 1.** Answered below.

## New questions (for Phase 3 unless said otherwise)

How I looked for them: I ran inputs the plan's corpus does not have (hand-written panels, unlabeled table groups, bare id images,
linked figures, mixed kinds), on formats beyond HTML (Typst, docx), compared q2 with Quarto 1 by structure, and followed every
consumer of `order` through the code instead of trusting the list. A different method (reading the issues, or running the real
documents of a user) would find more.

- **N-1. Is hand-written panel numbering in the first slice?** It is the same model change as cell groups (D4 plus promotion), so it
  comes free with the model; the question is whether the docs and Phase 8 claim it. **Recommend yes** (finding 1).
- **N-2. Promotion as a standalone fix.** `![](x){#fig-x}` and linked figures are unresolved in q2 today, independent of subfloats.
  Fixing it makes silent duplicate ids visible (Q-15-1). **Recommend** one change, with a release note line for the duplicates.
- **N-3. The knitr `fig-cap` wrapper (k02, k03).** Choose whether `codeblock_shorthand.rs` passes `fig-cap` to knitr for multi-plot
  cells (Quarto 1's behavior) or the presenter reproduces the result. Fixes k03's empty float. **Recommend** the shorthand change,
  because the presenter then sees what `hooks.R` expects; the alternative leaves q2's wrapper in place and recreates `hooks.R` rules in
  the presenter.
- **N-4. Order of subfloats in deeper nesting.** Quarto 1's HTML and Typst disagree for three-deep nesting. **Recommend** document
  order (the Typst rule; the one the pure function gets for free), signed as an HTML difference. Rare: none of the 61 divs nests three
  deep (scan, heuristic: it did not count depth).
- **N-5. Layout of hand-written panels.** q2 lays out cells but not a float div with `layout-ncol`, `layout-nrow` or `layout`
  (finding 2). The plan's Phase 7 treats `layout-*` as "as far as the corpus requires". **Recommend** naming it as its own later
  slice in Phase 7, with the numbering fix independent of it, because a document in the first slice would have right numbers and
  stacked panels, and the plan should say so.
- **N-6. P4's Typst corollary.** Because Rust numbers never reach Typst, D4 cannot change Typst output, which is good, but it also
  means the Rust function and the Typst numbers can drift silently. **Recommend** a test that compares them on the corpus (Typst
  is the oracle for the function), and a test that adding `parent_id` to the wire leaves Typst bytes unchanged.
- **N-7. Table output on LaTeX and docx.** Quarto 1's LaTeX writes panel tables as `tabular` inside the parent `table`, with
  `\subcaption`; a single table stays `longtable`. A longtable inside a subtable is a fatal error in Quarto 1. **Recommend** a Phase 6
  case that a q2 table group with a pipe table never produces a nested longtable, once workspace-2's LaTeX output can be run.

## Typst and LaTeX

### What Quarto 1 does and why

(read, v1.11.6, from the sub-agent; I re-ran the Typst PDF for h1)

- **Common step.** `crossref/preprocess.lua:6-27` sets `parent_id` and `has_subfloats` by nesting; `crossref/figures.lua` gives panels a
  sub-index; `crossref/refs.lua:99-110` renders a panel reference as "N (a)" for writers without native counters.
- **Typst.** `floatreftarget.lua:1158-1170` emits `quarto_super` when `has_subfloats` is set, and the counters live in the template
  (`definitions.typ:66-110`): each panel decrements the figure counter after it renders (commit `4b185d0c9`, PR #9690, which replaced a
  `#show ref` hack that parsed the parent id out of the supplement). `layout/typst.lua:320-333` treats a leftover `Figure` as a subfloat
  (`7cab45053`), so id-less and bad-id panels are counted.
- **LaTeX.** `floatreftarget.lua:323-328` forces `\subcaption` for any float with `parent_id` (side captions fail there); `:368-381`
  converts panel tables to `tabular`; `:493-500` is fatal for a longtable in a subtable; `:644-648` returns bare content so the parent
  supplies the environment. `d0d9774bd` only adds a guard so the longtable fix-up skips nested subfloats. `44c36a21b` moves `fig-pos`
  from a subfloat to its parent; I saw no `fig-env` handling in its diff, which contradicts the plan's Phase 7 wording (sub-agent, not
  re-read). The package is `subcaption`.
- **docx.** The panel caption gets "(a)" through `prependSubrefNumber` (`format.lua:55-64`; skipped for LaTeX); references use the "N (a)"
  form from `refs.lua`.

### What q2 renders today

(ran, sub-agent, except the Typst h1 row) For figures and hand-built or Pandoc table groups:

| Case | Quarto 1 | q2 0.47.0 |
|---|---|---|
| Typst, figure group (knitr, notebook, hand-written) | "(a) A", "(b) B", Figure 1; later 2; refs 1, 1a, 1b, 2 | identical |
| Typst, hand-written table group | Table 1, (a), (b), later 2 | identical |
| Typst, knitr `tbl-subcap` group | Table 1: Group, "(a) A", "(b) B" | "Table 1" with an empty caption, no panels, panel refs plain text |
| docx, figure group | "(a) A", "(b) B", Figure 1; later 2; refs "1", "1 (a)", "1 (b)" | panels Figure 1 and 2, group 3, later 4; refs 3, 1, 2, 4 |
| docx, table group (hand-written and knitr) | Table 1 with (a), (b) | hand-written: Table 3 group, panels 1 and 2; knitr: "Table 1" with no caption text |
| LaTeX | `\subcaption{\label{fig-g-1}A}` inside `figure`; refs by `\ref` | **q2 0.47.0 cannot emit LaTeX** (`Unknown format: latex`, and `pdf` and `beamer` fail) |

LaTeX numbers from Quarto 1 are from the `.tex` only; no TeX is installed on this machine, so nothing was compiled.

### What workspace-2 changes

(read, sub-agent; the pipeline fact re-read by me) The `feature/tex-output` branch (HEAD `b12b87e1b`, 55 commits and 1068 files ahead of
main, merge-base `d8995f7ee`) writes LaTeX with Pandoc plus the vendored Lua; there is no Rust float writer. It does not change
`crossref_index.rs`, `crossref_render.rs`, `crossref_resolve.rs`, `float_ref_target.rs`, the vendored Lua, `quarto2-shim.lua` or `desugar.rs`,
and its `params.rs` change adds no numbering mode, so LaTeX takes Lua's internal numbering. I read `pipeline.rs`: for Pandoc profiles
the exclude list drops `crossref-render` and `layout-panel` but not `crossref-index`, `crossref-resolve` or the float sugar, so the
Rust index still runs for LaTeX and Lua overwrites its numbers.
- **Overlap with our plan** is mechanical: `pipeline.rs` (stage-count assertions, both sides touch them), the presenter (`cell.rs` +459,
  `options.rs` +80; our D1 refactor edits `options.rs`), `params.rs`, and a rename (`Format::from_format_string` became
  `Format::resolve`, so new tests that call the old name will not compile after a merge).
- **A relevant fixture with no owner:** `crates/quarto/tests/smoke-all/tex/new/subfigures-latex.qmd`, tagged
  `expect-fail: "plan 4.2: Figure~\\ref for subfigure groups"`. It expects `\subcaption{\label{fig-first}First}` and
  `Figure~\ref{fig-pair}, Figure~\ref{fig-first}`. Plan 4.2 says none of its nine `expect-fail` tags turned green and that a plan that
  owns crossref rendering should retag them (`bd-7sv0izmz`, outside every plan). Whether it fails today I did not determine.
- **Coordination:** no tex plan says whether subfloats are in or out of scope. **Recommend** telling workspace-2's owner that our plan
  does not touch the LaTeX writer, that the table creator (D3) is what a LaTeX table group needs, and asking whether they want
  the `expect-fail` retagged by us (do not edit their branch).

### How it changes Q4, D3, P4, D4 and the corpus

- **Q4:** option (a) suffices for Typst and LaTeX (see Q4 above). No vendored patch.
- **D3:** it grows in value: it fixes Typst, docx and LaTeX table groups together, all of them wrong or missing today. Its output
  is Pandoc markup for the three Lua routes (Typst `quarto_super` with `subcapnumbering`, LaTeX `table` plus `\subcaption`).
- **P4:** restated (Q4 above).
- **D4:** no effect on Typst or LaTeX output; its numbers are an input to HTML and the external formats only.
- **Corpus:** add to Phase 0 the Typst, docx and LaTeX cases of `typst-latex-docx/` (figure group, table group, hand-written, later
  figure), and a LaTeX `.tex` case once workspace-2 lands. The in-repo Typst smoke tests (`orange-book`, `orange-book-margin`,
  `margin-layout`) already pin subfigure PDFs and are a free regression guard.

## Open checks from the last session

1. **Do j05, j06, j09 predate OPR-7j? Yes.** (read, by me, for the code; run by a sub-agent for the binaries.) At `3d50f2443`, the commit
   before 7j's code, `label_on_cell` required `figure_count`, which only the knitr resolved-options path sets, so Jupyter never kept the
   label; at HEAD it requires `fig-cap`, `fig-subcap` and two or more plots (`options.rs:674-679`), and 7j changed only the
   `plot_count >= 2` branch (`959fed073`). At the pre-epic baseline `7016d595a` the Jupyter route wrote `::: {.cell}` with no id, so
   the label was lost there too; a pre-presenter binary (`q2.prev-0.39.0`) gives no `fig-g` and three unresolved-reference warnings on all
   three cells (ran, sub-agent). Fixing them changes baseline output (a `fig-g` appears), but all three cells carry `fig-subcap`, so
   a fix confined to `fig-subcap` cells stays inside D14's stated exception. Whether D14's wording is meant to cover it is Gordon's.
2. **Why does q2's plain knitr route differ from `hooks.R` in k02 and k03?** (read, sub-agent) `crossref/codeblock_shorthand.rs`
   (about 160-190) takes `label` and `fig-cap` off a labeled cell without `fig-subcap` and wraps it in `Div#fig-g`; `engine/knitr/mod.rs`
   and `label_reinsert.rs` hand knitr only the label back. The presenter then sees `figure_count = Some(2)`, so it writes `#fig-g-1`
   and `#fig-g-2` with empty alt text, and `label_on_cell` is false. The wrapper div is the crossref shorthand's, not a presenter output
   div (the measurements note's wording was imprecise). `hooks.R` in q2 is v1.11.6 plus record additions, not a reimplementation. I found no
   statement that the difference is deliberate; the shorthand's module doc does not mention it. Not traced: why the wrapper was
   chosen, and whether it handles a list-valued `fig-cap` (k03).
3. **Where does promotion live, and what is the smallest correct fix?** See B.2: `implicit_figure` (`desugar.rs:131`); smallest fix is an
   arm in `FloatRefTargetSugarTransform`.

## What I verified, and what I did not

Re-verified by me, because the recommendation rests on it: the promotion rule (`desugar.rs:131`, the `is_empty()` test); Quarto 1's
nesting rule (`preprocess.lua` at the pin, no kind or id check) and case 1 of the mixed-kind survey, in both tools; `label_on_cell` before
and after 7j; the pipeline exclude list; the project index's use of `order`; the LSP's refusal to recurse; the Typst result for
`h1`; the hand-written HTML results h1 to h5, p1, p2 and the unlabeled table case (all in both tools); the ancestry of the cited commits
and the pin-to-`07cd4e352` diff of the relevant files.

Relied on a sub-agent and not repeated: the user-filter probe results; the docx and Typst table results (`t1`, `h2`); the
Quarto 1 LaTeX markup; cases 2 to 8 of the mixed-kind survey (including the HTML inner-first order for three-deep nesting); the
knitr shorthand trace; the workspace-2 file overlap; the pre-presenter binary run for j05, j06 and j09; Quarto 1's `labels.ts`
and `jupyter.ts` rows of the plan's engine table (unchanged from review 1).

Not done: LaTeX compiled or run in q2 (no TeX, and 0.47.0 emits no LaTeX); Julia; a live Jupyter route; tables in Jupyter; the exact
pin binary (1.11.9 and the dev build stand in); the three-deep and id-less-image cases on docx; whether the `subfigures-latex` smoke test
fails today; a count of how many real user documents are affected (the scan is a heuristic over test documents).

## After discussion (2026-12-04, later the same day)

Recorded here so the note does not contradict what Gordon said. None of it is a design decision except where it says "Gordon".

- **GitHub #1309 is solved by this epic** (Gordon). It reports hand-written subfigures numbered as separate figures, no HTML layout
  panel for `layout-ncol`, and docx subfigure image widths (5.56 in against Quarto 1's 3.25 in). I missed it in the first pass;
  the plan now cites it in its tracking table, R1, N-5, the Phase 7 layout item and Phase 8 (cite it in every PR; close it when the
  three parts land). Its second and third parts are Phase 7 items that the plan had labeled "as far as the corpus requires"; they are
  required. A triage comment on the issue (2026-11-25) already notes it holds three problems.
- **Promotion is fixed as part of the plan** (Gordon); no strand. Where it lives is still R2.
- **Correction to the preview item.** I wrote that numbers need no `Figure.tsx` change because the preview runs `crossref-render`. That
  is false (read): `crossref-render` is in `Q2_PREVIEW_TRANSFORM_EXCLUDED`, and React draws `FloatRefTarget` from `plain_data`
  (`custom/FloatRefTarget.tsx` composes "Figure N" from `plain_data.order.order`). The preview therefore needs real changes, and
  the keys `parent_id` and the sub-index go in `plain_data` whatever happens to Lua exposure. That changes R3's recommendation: write
  the keys (forced), fix their shape now so a later Lua exposure inherits it, and treat Lua exposure itself as a separate plan (pampa's
  Lua engine tags custom nodes just `Custom`, so a `FloatRefTarget` handler warns Q-11-7; exposing them needs dispatch, accessors,
  write-back and a position story). Rust writing the finished label ("(a)", "Figure 2") into `plain_data` keeps the letter style out of
  TypeScript. Gordon agreed on 2026-12-04 to pre-resolve in Phase 5.
- **"External format" defined.** The formats where q2 sets `crossref-numbering: external`: docx, pptx, odt, gfm and the four Pandoc
  HTML slide formats (S5, DZSlides, Slidy, Slideous) (read, `pandoc_filters/params.rs`). Typst and LaTeX are excluded on purpose.
- **N-3: Gordon prefers a presenter change.** I explained the "shorthand" and found that a presenter-only fix has a snag.
  - *What it is* (read, `crossref/codeblock_shorthand.rs`): a pass that runs **before the engine**. A code cell whose `label` is a
    crossref and has no `<reftype>-subcap` is rewritten into `Div#fig-x` holding the cell, with the `fig-cap` as the div's trailing
    paragraph. The pass removes `label` and `fig-cap` from the cell. A cell with `fig-subcap` is left alone, so the presenter sees its
    options and writes the group itself (the OPR-7j pattern). For knitr, `label_reinject.rs` puts the `label:` line back; nothing
    puts `fig-cap` back.
  - *The snag.* The shorthand runs before any plot exists, so it cannot know a cell has two plots; `fig-subcap` is its only proxy
    for "multi-panel". k02 and k03 have no `fig-subcap`, so they are wrapped and the presenter never sees `fig-cap`. And the
    presenter writes the cell's markdown only; it cannot remove the wrapper Div or its caption paragraph, which sit outside the cell.
  - *Options.* **(P1)** the presenter owns every labeled figure cell: the shorthand stops wrapping executable `fig-` cells (as it
    already does for unlabeled executable cells and for `fig-subcap` cells), and the presenter writes the float: one plot as an image
    with the label and the caption as alt text (the reader then makes the figure, which is `hooks.R`'s single-plot behavior), several as
    `hooks.R` does. It fixes k02 and k03 and matches Quarto 1's architecture, but it changes the dominant path (every labeled figure
    cell, every engine, Jupyter included, against D14's byte-identical rule) and the presenter must also take over what the wrapper
    carries (`wrapper_column_classes`, `wrapper_cap_location_attribute`). **(P2)** keep the wrapper and also leave `fig-cap` in the body:
    the presenter could write per-image ids and alt text, but the wrapper would still wrap them, so no change in structure; not a real fix.
    **(P3)** keep the wrapper and accept the result: with promotion and D4, k02 becomes a group "Figure 1: Cap" with two panels, which
    is the shape Quarto 1's Jupyter gives for j02, so knitr and Jupyter would agree with each other and differ from Quarto 1's knitr
    (two separate figures); k03's empty extra float is a separate bug to trace (I did not trace it).
  - *My recommendation, revised.* My earlier "change the shorthand" understated the difficulty; neither route is small. With a
    presenter preference, P1 is the presenter-owned route, but I would size it as its own slice, with the dominant-path byte-identical
    risk stated, and do P3 plus the k03 fix first. Gordon decides whether P1 is in this plan's first slice, a later slice, or not at all.

## Plan edits made with this note

- Status, pin and oracle: the plan reads `v1.11.6`; Phase 0's oracle item records the decision and the pin-to-`07cd4e352` check.
- "q2 today": hand-written panels, promotion outside cells, Typst parity, the unlabeled table case.
- P4 and Q4: restated for Typst and LaTeX (Rust numbers have no consumer there).
- D4: the order rule for deeper nesting and the kind rule's statement (any float kind).
- Phase 0: hand-written, promotion, mixed-kind, unlabeled table, Typst, docx and LaTeX cases.
- Phase 3: six new open questions (B.1 to B.6) and seven new ones (N-1 to N-7), recommendations in this note and none chosen
  there; Q3's premise corrected.
- Phase 5: the project-index item and the readers list.
- Risks and "Notes from the run".
- After the discussion section: GitHub #1309 cited (tracking table, status, R1, N-5, Phase 7, Phase 8), the preview-renderer correction, R3 and N-3 notes.
