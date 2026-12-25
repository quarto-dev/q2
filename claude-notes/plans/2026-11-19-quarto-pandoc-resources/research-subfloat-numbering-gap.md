---
title: 'Research: keeping the shared Lua filters compatible with subfloats'
date: 2026-11-19
date-modified: 2026-11-20
description: 'Records which Lua filters read subfloat parent information, which of them a future Rust parent model needs, and what the registry, assembly and pruning design must not drop. Subfloat support itself is out of scope here.'
status: draft  # Reframed 2026-11-20 around compatibility; the support work is tracked by bd-plcqhfcn.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Source:** the survey\'s "Risks found" section in
[`../../research/2026-10-05-q1-lua-filter-survey.md`](../../research/2026-10-05-q1-lua-filter-survey.md),
verified and extended by a read-only review on 2026-11-20 (no render was run).

## Framing

Subfloat support in q2 is **not** part of this epic. It is tracked outside it, and this note does
not propose to implement it. The epic\'s only obligation is compatibility: the shared Lua filters,
and the assemblies, registry and pruning loop built around them, must not remove or reshape anything
a future Rust parent model needs, so that adding subfloats later does not require re-vendoring
filters.

## Where subfloat work is tracked

- **`bd-plcqhfcn`** (open, P2 feature, parent `bd-jsbg`, the crossref epic): subfloat parity. Its
  text says it is not part of the pandoc-hybrid epic and is deliberately not on any plan checklist.
  Verified with `braid show`.
  - `bd-gbaykhth`: no subfloat synthesis in the Jupyter family (child of `bd-plcqhfcn`).
  - `bd-au5gts6e`: knitr numbers panels as separate figures (cause unconfirmed).
  - `bd-lnb5x22l`: lightbox galleries, blocked by `bd-plcqhfcn`.
- **Draft plan:** [`../2026-11-09-subfloat-parity-draft.md`](../2026-11-09-subfloat-parity-draft.md). It proposes a Q1
  oracle corpus first, then one design decision about where panel identity is created, then phases.
- **Deferral:** `claude-notes/plans/2026-04-15-crossref-design.md` ("Subfloats deferred", which
  says the work needs its own plan).
- **Related notes:** `2026-11-10-opr-7j-group-caption-and-panel-ids.md`,
  `2026-08-20-pandoc-hybrid-P6-numbering-wiring.md` (Finding 5: dormant, not blocked), and
  `claude-notes/designs/float-layout-class-taxonomy.md` (the HTML surface).

## Verified facts (2026-11-20)

All paths under `resources/pandoc-filters/filters/` unless noted. Q1\'s copy has the same readers and
writers, about 20 lines lower in `main.lua` and `floatreftarget.lua`.

**The only writer** of `float.parent_id` and `float.has_subfloats` is
`crossref/preprocess.lua:6-26` (`crossref_mark_subfloats`), registered as the entry
`crossref-preprocess-floats` (`crossref/crossref.lua:178`, `main.lua:696`). It sits in the crossref
group, which runs only when `assign_crossref_numbers()` is true (`main.lua:752`, `:767`). Rust never
sets `parent_id`: the crossref index transform (`crossref_index.rs`) hardcodes
`parent: None, // subfloats deferred`. The strand cites line 304, which has drifted. The nearest Rust work, the hoisting of a subfloat\'s `fig-pos` and `fig-env` to its parent (`hoist_subfloat_options` in `float_ref_target.rs`), adds no parent model. Two
qualifiers: `ref-parent` is also set in `crossref/tables.lua:13,100` and
`customnodes/panellayout.lua:119-121`, and `layout/typst.lua:325` sets a local `has_subfloats`.

**Readers**, in the crossref group:

- `crossref/figures.lua:28-31` and `crossref/tables.lua:142-147`: with a parent they call
  `nextSubrefOrder()` (`crossref/index.lua:20,52,81-83`), without one `indexNextOrder(kind)`.

**Readers**, in presentation and layout, which run after the crossref group:

- `customnodes/floatreftarget.lua:219` (caption prefix; warns "Subfloat without crossref
  information"), plus `:327`, `:333`, `:372`, `:497`, `:648`, `:760-762`, `:843-844` (the
  `quarto-subfloat-*` classes), `:1053` (margin handling), `:1068` and `:1166` (the `quarto_super`
  and `subrefnumbering` path). Lines 327, 333, 760-762, 843-844, 1053, 1068 and 1166 were read;
  `:372`, `:497` and `:648` were not. Cites at or above `:580` are against the tree before q2's margintable patch to this file (catalog row 16) and sit about ten lines lower now; find them by symbol.
- `layout/typst.lua:320-334`, `layout/html.lua:33-58`, `layout/columns-preprocess.lua:7`,
  `layout/lightbox.lua:269,284-285`, and `customnodes/panellayout.lua:119-121`.

**The shim:** `quarto2-shim.lua` declares subfloat refs a v1 scope-out; the
shim builds `entry = {order = data.order, parent = nil, ...}`, so a subfloat ref never gets "1a".

**Nesting:** `quarto-pre/parsefiguredivs.lua:118-164` builds the nesting (including the `#7045`
attribute pull-up) and reads neither field. `forward_cell_subcaps` (same file, `:813-870`) forwards
`fig-subcap` and `tbl-subcap`.

**`parent` has no readers in Rust.** A re-grep found only constructors and struct literals with
`parent: None` (in `crossref/index.rs`, `crossref_render.rs` and `crossref_resolve.rs`, plus the project index; line numbers drift, so grep for `parent: None`). The strand\'s "zero readers" claim holds.

**Phantom-echo workaround.** `clear_matching_id` and `clear_blocks` in `float_ref_target.rs`
(commit `d7562d86a`) removes a leaked nested FloatRefTarget so that Lua\'s `crossref_mark_subfloats`
does not count it as a subfloat. Lua matches nested floats by custom-node type, not by identifier,
so the workaround relies on id equality because Rust has no parent model.

## What the output is (inferred from code; nothing was rendered)

- Rust numbers every float, nested or not, from the flat per-kind counter
  (the crossref index transform), with `parent: None`.
- **External-numbering formats** (docx, pptx, odt, gfm and the slide family): the crossref group
  does not run, so `parent_id` stays nil and `floatreftarget.lua:219` takes the no-parent branch.
  A subfloat then most likely gets its own "Figure N" prefix from Rust\'s flat order. The earlier
  phrase "unnumbered or mis-numbered" was loose: "numbered as a separate figure" is the likelier
  result. The draft plan observed the same for knitr and Julia in HTML (Figures 2, 3, 4).
- **Typst and epub:** the group runs and overwrites `float.order` with `nextSubrefOrder()`, but
  Rust\'s counters already advanced for the nested floats, so later top-level figures are numbered
  too high, and the shim still reports Rust\'s flat order for references to subfloats
  (`route_crossref_resolved_ref` in `quarto2-shim.lua`). So "Rust\'s order is overwritten" is not the whole story.

## What must stay compatible

Inferred from the reader list. The per-filter decision stays open and is the user\'s.

1. `crossref-preprocess-floats` is the sole writer of the two fields. It is needed unless Rust
   later supplies `parent_id` and `has_subfloats` on the wire nodes.
2. The `crossref-figures` and `crossref-tables` entries use `nextSubrefOrder`.
3. The presentation and layout readers (`floatreftarget.lua`, `layout/{typst,html,columns-preprocess,
   lightbox}.lua`, `customnodes/panellayout.lua`) run regardless of the crossref group, and none
   needs re-vendoring for a Rust parent model.
4. The `quarto-pre` nesting (`parsefiguredivs`, `forward_cell_subcaps`) builds the structure the
   readers expect.
5. If Rust gains a parent model, the shim needs two edits and no more: stop hardcoding
   `parent = nil` in the shim\'s reference entry, and handle subfloat refs (the scope-out comment in the same function). Its `assign_order`
   calls would also set `parent_id`. No Lua reader needs re-vendoring.

## How the profile design accommodates it

The host profile (plan 03) has room for the future Rust parent model without re-vendoring, and it
does **not** need a mode for it (verified): no shared reader reads a `subfloat_parents` value; readers
read `float.parent_id` unconditionally, and `crossref-preprocess-floats` is its only writer and sits in
the crossref group, which does not run for external-numbering formats. So where `parent_id` comes from
is an assembly and shim question. For those formats the profile\'s "filters" choice means including
that one entry outside the group; a future Rust parent model supplies `parent_id` from the shim
instead. Nothing in the profile, modes or bundle design removes a reader of `parent_id`,
`has_subfloats` or `ref-parent`.

## Risks the registry, assembly and pruning design adds

- **Plan 06 (pruning) can wrongly rank `crossref-preprocess-floats` as a no-op.** Plan 06 defaults
  to keep, but its corpus is the weak point. Neither plan 06 nor the epic mentions subfloats in a
  corpus, and the crossref design\'s Phase 1 fixtures explicitly exclude subfloat inputs. For
  external-numbering formats the group does not run at all, so a leave-one-out run would show the
  filter as inert for q2. Plan 04\'s fixture list now includes a subfloat figure and table, captured at
  the baseline, and plan 06 pins the entry in its ledger as "keep, needed by `bd-plcqhfcn`".
- **Plan 05 (bundle splitting):** `forward_cell_subcaps` is a named member of `normalize-combined-1`
  and subfloat-adjacent. Naming every member keeps it visible to the ledger.
- **Plan 03 (ordering invariants):** the shared ordering tests name the pair between
  `crossref-preprocess-floats` and its later readers (explicit tests, not `provides` and `needs`).

## Oracle sharing

`research-q1-parity-testing.md` and the draft plan both need a Q1 oracle, with different
comparison rules:

| | Parity stub | Draft plan, Phase 0 |
|---|---|---|
| Method | Run Q1\'s own tests and a differential render against the shared tree (plan 07a; the recipe is in plan 08, "Evidence") | Render each case with Q1 and q2, compare structure and numbers |
| Direction | Same Lua, same output (Q1 is unchanged) | Q1 is ground truth for q2 |
| Skips | Not surveyed | Skips cleanly without R, Python or Julia |

Recommendation (inferred): share the `.qmd` fixtures and the Q1 differential recipe, keep the
comparison rules separate, give the harness a fixtures directory and a comparison mode, and tag each
fixture with its engine requirement. The draft plan\'s first item, finding how existing tests run Q1
as an oracle, is answered by the recipe in plan 08, "Evidence".

## Open questions

- Is there a q2 test for subfloats in an externally numbered format? (Not searched.)
- Which of the draft plan\'s fixtures can the parity oracle reuse unchanged?

(Settled: plan 04 carries a subfloat fixture now, not only a ledger pin.)
