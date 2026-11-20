---
title: '05 - Split bundled filters into named members (stub)'
date: 2026-11-19
description: 'Stub: exposes the members of Q1''s combineFilters bundles as individually named registry entries so an assembly can drop one member without dropping its siblings.'
status: draft  # Stub. Worth a research session before a real plan.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repo changed:** `quarto-pandoc-resources` (and q2 through the subtree)
**Depends on:** [03 registry and assembly](03-registry-and-assembly.md)

## Why this needs its own plan

A registry is only as fine as its entries. Several entries in Q1's list are bundles built with
`combineFilters`: for example `normalize-combined-1` and `normalize-combined-2`, the
`pre-combined-*` entries, `post-figureCleanupCombined`, and `finalize-combined*`. The survey
(unverified) found that the 20 members of the two pre bundles range from "obviously excludable"
to "format-specific back-end work that must stay", so an assembly cannot express a useful pruned
list until the members are individually nameable. Example: dropping `parse_floatreftargets` and
`parse_blockreftargets` while keeping `forward_cell_subcaps` and `code_filename` (the survey's
re-parse-risk candidates) requires naming them.

Separately, some entries mix concerns inside one filter (the survey's `SPLIT` rows:
`normalize`, `astpipeline-process-tables`, table-captions, code-annotations, fig-alt,
`line_numbers`). Those cannot be separated by naming; they need a patch to the filter or a
keep-with-reason decision. That is a per-filter question and is left to the review sessions.

## What is known

- `combineFilters` is a single-traversal optimization: members that handle the same node type are
  interleaved in one walk. Splitting a bundle into separate passes changes how handlers on the
  same node type interleave, so the proposal from the 2026-10-05 session was: register members by
  name, keep the bundle definition in the registry, let the assembly name members, and re-bundle
  consecutive members of one original bundle into one traversal. This preserves semantics and
  performance. Not tested.
- The change touches `main.lua` and `normalize/astpipeline.lua`; q2 already modifies
  `astpipeline.lua` (58 changed lines against Q1 v1.11.6), so the patch must coexist with q2's
  existing one. See the [patch inventory](research-q2-patch-inventory.md).
- The `-- [import]` inlining and the 200-local limit (epic, "Constraints discovered") apply to any
  new code added to these files.

## Questions for the research session

- Exactly which entries are bundles, which members each has, and which have order-sensitive
  interleaving (a list, derived from `main.lua` and `normalize/astpipeline.lua`).
- How `combineFilters` handles traversal order and filter flags, so re-bundling is provably
  equivalent when no member is dropped (this becomes the identity test of the plan).
- Whether re-bundling can be done in the assembly loader without patching the bundle definitions
  at all.
- Interaction with the Q1 dist inliner: does anything about bundle definitions matter to
  `buildFilter`?
- Test design: a differential test that the re-bundled full list produces the same AST as Q1's
  bundles on the corpus (plan 04).

## Review findings (2026-11-20)

Evidence is marked: verified means a reviewer read the code; inferred means deduced.

Item-level splitting is feasible only as a Lua refactor of the bundle definitions, not as naming.
What the stub is missing before it can become a real plan:

- **A derived inventory** of which entries are `combineFilters` bundles and their members in order.
  Example: `pre-combined-figures-theorems-etc` has 18 members (`file_metadata`,
  `index_book_file_targets`, `book_numbering`, `include_paths`, `resource_files`, and others), and
  `pre-combined-hidden` has 2 (verified in the spike\'s `main.lua`).
- **A written statement of `combineFilters` semantics:** interleaving per node type, and `filter`
  versus `filters` (plural) entries (`flags`, `post-ipynb`).
- **A decision on shared state inside a bundle.** Members such as `file_metadata()` produce state
  that siblings (`include_paths`, `project_paths`) read within one traversal. Dropping one member
  can change another\'s behavior.
- **Names for the halves of SPLIT rows.** Splitting needs a patch, not a name, and q2 already
  carries a 58-line change to `astpipeline.lua` that a splitting patch must coexist with.
- **An identity test:** the re-bundled full list must equal Q1\'s bundle output on a corpus, which
  needs plan 04\'s corpus and comparison rules.
- **Packaging impact.** The 200-local budget (main 175 at Q1 v1.11.6, and q2\'s patched tree
  already over by one), the `dofile` constraint, and the fact that `buildFilter` concatenates
  without scoping (plan 03 findings). A re-bundler in Lua must not add main-chunk locals.
- **Entry shape:** `filter=` versus `filters=`, `traverser`, `print_ast`.
- **Construction-time effects:** each `filter = x()` runs at load, so splitting a bundle also needs
  its members\' factory calls kept or guarded.
- **Re-parse candidates and subfloats:** `forward_cell_subcaps` is subfloat-adjacent (it forwards
  `fig-subcap` and `tbl-subcap`); the stub names it among the keep-or-drop examples. See the
  [subfloat note](research-subfloat-numbering-gap.md).
- **Verified wrong in the survey:** `code_filename` showed no double-wrap in typst or native
  output, so it is not a confirmed re-parse risk (see the audit).
