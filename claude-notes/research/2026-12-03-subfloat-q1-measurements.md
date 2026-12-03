---
title: 'Q1 measurements: figure groups on Jupyter and knitr, Quarto 1.11.9 against q2 0.47.0'
date: 2026-12-03
description: 'A thin differential run for the subfloat plan. Seventeen small documents (eleven stored notebooks, six knitr documents) rendered by Quarto 1.11.9 and by q2 0.47.0, compared by structure and numbers. What the engine-difference question turns out to be, and three gaps the plan had not seen.'
---

**Date:** 2026-12-03. **Plan:** [the subfloat parity plan](../plans/2026-12-02-subfloat-parity.md), decision Q1 in
[review 1](2026-12-03-subfloat-plan-review-1.md). **Marks:** (ran) means I rendered it; (read) means I read source.
**Scripts:** `2026-12-03-subfloat-q1-spike/` (see its `README.txt`); they are scratch tooling, not tests.

## Setup, and what did not work

- **Oracle: Quarto 1.11.9, the copy bundled in Positron** (`Positron.app/Contents/Resources/app/quarto/bin/quarto`). q2 pins
  v1.11.6 (`pandoc_filters/mod.rs:31`), so this is the closest release on the machine. The `quarto` on `PATH` is a dev build
  (`~/src/quarto-cli`, `99.9.9`, commit `356c17c1b`) and **does not run**: it runs Deno with `--cached-only` from
  `package/dist/bin/deno_cache`, which has no `jsr.io` packages, so every command fails with "JSR package manifest for
  '@std/path' failed to load". Running `./configure.sh` there probably fixes it; I did not, because it writes into that
  checkout and needs the network.
- **q2:** `q2 0.47.0` on `PATH`, which includes OPR-7j (the group markup appears). No build was needed.
- **Fixtures:** each notebook has one cell under test with stored outputs (a one-pixel PNG, and for one case an HTML output),
  then a labeled single figure `fig-after`, then a line referencing `@fig-g`, `@fig-g-1`, `@fig-g-2` and `@fig-after`. Stored
  outputs mean no kernel runs on either side. The knitr documents run R. Every document is HTML.
- **Method:** compare structure and numbers (element ids, caption text, resolved reference text), not bytes. For each q2
  difference I read the post-engine AST (`-M trace:true`, then `q2 trace show --doc <name> --stage engine-execution`) to
  decide whether the presenter or a later stage caused it.
- **The "Unable to resolve" warnings** Quarto 1 prints for several documents come from my references to ids the document does
  not define (for example `@fig-g-1` in a document with no panels). They are not signals.

## Results

Q means Quarto 1.11.9. "Later" is the number of the `fig-after` figure. Cells show only what differs.

| Case | Quarto 1 | q2 | Cause (see below) |
|---|---|---|---|
| **j01** Jupyter, label, `fig-cap`, `fig-subcap: ["A", "B"]`, 2 plots | Figure 1: Group; panels "(a) A", "(b) B"; `@fig-g-1` is "Figure 1 (a)"; later is 2 | same ids; panels "Figure 1: A" and "Figure 2: B", group "Figure 3: Group"; `@fig-g-1` is "Figure 1"; later is 4 | numbering |
| **k01** knitr, same | as j01 | as j01 | numbering |
| **j11** 3 subcaps, 2 plots | extras ignored; as j01 | as j01 | numbering |
| **j07** Jupyter, 2 subcaps, 3 plots | "(a) A", "(b) B", "(c)" with no caption: **not recycled** | third panel "Figure 3: A": **recycled** | numbering and caption policy |
| **k06** knitr, same | third panel "(c) A": **recycled** | recycled | numbering only |
| **j02** Jupyter, label and `fig-cap` "Cap", 2 plots, no `fig-subcap` | a group: `fig-g` captioned only "Figure 1", panel "(a) Cap", panel "(b)" with no caption; `@fig-g-1` resolves | one float `fig-g`, "Figure 1: Cap", holding both images; `@fig-g-1` unresolved | group gate |
| **j03** same without `fig-cap` | group "Figure 1" with panels "(a)" and "(b)" | one float "Figure 1"; panel refs unresolved | group gate |
| **j04** Jupyter, `fig-cap` list of 2, 2 plots | **duplicate id**: `fig-g` twice ("Figure 1: C1", "Figure 2: C2"); `@fig-g` resolves to the second | one float `fig-g` "Figure 1" plus unnumbered captions "C1" and "C2" | Quarto 1 incoherent |
| **j05** Jupyter, subcaps, one PNG and one HTML output | a group; the HTML output becomes panel "(b) B"; all refs resolve | **the label is lost**: no `fig-g` anywhere; `@fig-g`, `@fig-g-1`, `@fig-g-2` all unresolved; later is 1 | group gate |
| **j06** Jupyter, `fig-subcap` but no `fig-cap` | subcaps **ignored**; group "Figure 1" with panels "(a)" and "(b)" | **the label is lost**; "A" and "B" become unnumbered captions; refs unresolved | group gate |
| **j08** Jupyter, `fig-subcap: true` | group "Figure 1: Group", panels "(a)", "(b)", refs resolve | group caption right; the presenter writes `fig-g-1` and `fig-g-2` on the images, but they stay bare images; panel refs unresolved | promotion |
| **j09** Jupyter, one plot, label, `fig-cap`, `fig-subcap: ["A"]` | `fig-g` "Figure 1: A" (the subcaption is the caption, the group caption is dropped) | **the label is lost**; "A" unnumbered; refs unresolved | group gate |
| **k02** knitr, label and `fig-cap` "Cap", 2 plots, no `fig-subcap` | **two separate figures** `fig-g-1` "Figure 1: Cap" and `fig-g-2` "Figure 2: Cap"; `@fig-g` unresolved; later is 3 | one float `fig-g` "Figure 1: Cap" holding both images; `@fig-g-1` unresolved; later is 2 | promotion and group gate |
| **k03** knitr, `fig-cap` list of 2, 2 plots | two separate figures "Figure 1: C1", "Figure 2: C2"; later is 3 | the same two figures **plus an extra empty group float** `fig-g` "Figure 3"; later is 4 | group gate |
| **k04** knitr, one plot, `fig-subcap: ["A"]` | `fig-g` "Figure 1: Group" holding one panel "(a) A" (the id is duplicated on cell and image) | "Figure 1: Group" with no panel caption | Quarto 1 incoherent |
| **j10**, **k05** unlabeled `fig-subcap` cell | no float; panels "A", "B" as plain captions; group caption dropped | **identical** | agree |

## What the run shows

1. **Quarto 1's behavior across engines is real but it is not where q2 hurts most.** Of the 17 cases, 2 agree (j10,
   k05), 4 differ only in numbering (j01, k01, j11, k06; the plan's D4 fixes those), 1 differs in numbering and caption
   policy (j07), and the other 10 differ in the group gate, in promotion, or in a place where Quarto 1 is itself incoherent.
2. **Three label-losing cases (j05, j06, j09) are the worst outcome in the table.** The presenter's group gate decides "not
   a group" and then drops the figure label altogether, so the document has no `fig-g` and every reference to it is
   unresolved. Quarto 1 gives a number in all three. The gate fires when a cell has fewer than two *plots*, or has
   `fig-subcap` but no `fig-cap`. The post-engine AST for j05 shows a `Div.cell` with no id and a `Figure` with no id:
   the loss happens in the presenter, before crossref. (ran)
3. **A gap the plan did not see: a panel image with an id but no alt text is never promoted to a float.** In j08 the
   presenter writes `fig-g-1` and `fig-g-2` correctly, but the images have empty alt text (empty subcaptions), the reader
   promotes only an image with alt text, and the panels stay bare `Image` nodes. The same shows in k02. Quarto 1 promotes any
   image with a `fig-` id. The plan's D2 says "the reader promotes each to a float"; that holds only for a captioned panel.
   (ran for the effect and for the AST; the promotion rule itself is (read, sub-agent): `pampa/src/pandoc/desugar.rs`,
   `implicit_figure`.)
4. **For the cases where the engines legitimately differ (j02, j03, k02, k03), strict parity is not obviously desirable.**
   Quarto 1's Jupyter output for j02 attaches the caption to the first panel only and leaves the group with no caption text
   ("Figure 1", "(a) Cap", "(b)"). q2's single "Figure 1: Cap" holding both images reads better. On knitr, Quarto 1 makes two
   separately numbered figures, which is what the author of a bare `fig-cap` probably meant.
5. **Quarto 1 is incoherent in j04 (duplicate id) and k04 (a float nested in itself),** as the code read predicted.
6. **q2's plain knitr route is not the same markdown as `hooks.R`** for the no-subcap cases (k02, k03): q2 wraps the images in
   a `#fig-g` output div and leaves them with empty alt text, where `hooks.R` gives each image its own id and the caption as
   alt text. I did not find why; it is an open item (Phase 1).

## What this changes in the plan

- **Q1 splits.** What the plan called "engine differences" is four separate things: numbering (D4, no decision needed), a
  caption policy (recycling), the group gate, and promotion. Only the gate and the caption policy are choices.
- **The gate has a floor that is not a choice:** a labeled cell must never lose its label (j05, j06, j09). That is a defect,
  whichever standard Gordon picks.
- **Promotion is new Phase 5 work** and a new corpus case class (uncaptioned panels).
- **D1 is recast** as a policy table keyed by engine family, so the choice becomes data (see the plan).

## Not done

- Typst, LaTeX, docx and the other Pandoc routes. Everything here is HTML.
- Tables. This run covers figures only.
- The dev build of Quarto 1, and the exact pin v1.11.6. The vendored crossref Lua is the same family; I did not diff the
  engine-side TypeScript between 1.11.9 and the checkout the plan cites.
- Julia, and a live (not stored) Jupyter route.
- Why q2's knitr route differs from `hooks.R` in k02 and k03 (finding 6).
