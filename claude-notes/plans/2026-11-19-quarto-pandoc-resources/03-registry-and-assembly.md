---
title: '03 - Filter registry and pluggable assembly'
date: 2026-11-19
description: 'Turns the throwaway registry spike into a behavior-neutral refactor of main.lua: every filter entry is published by name, an assembly is an ordered list of names, and an unclassified name fails a test.'
status: draft  # A spike exists and passed; the durable design has open questions listed below.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** `quarto-pandoc-resources` first, then q2 (through the subtree, plan 02)

## Overview

Q1's `main.lua` has three layers: imports define factory functions (`shortcodes_filter()`,
`code_annotations()`, ...); local group tables (`quarto_init_filters`, `quarto_pandoc_shim_filters`
(q2's patch), `quarto_normalize_filters`, `quarto_pre_filters`, `quarto_crossref_filters`,
`quarto_layout_filters`, `quarto_post_filters`, `quarto_finalize_filters`) bind those factories to
entries of the form `{name, filter, flags, traverser}`; and about 15 lines at the bottom
(`main.lua` lines 719-772 of the pinned copy) concatenate the groups into `quarto_filter_list`
and call `run_as_extended_ast`. Only the third layer needs to differ between Q1 and q2. Today q2
changes behavior through gate parameters (the decision hides inside each filter) and through
patches spliced into that third layer (the shim, the crossref gate).

The refactor publishes every named entry in a registry and lets an assembly, an ordered list of
names, replace the concatenation. Q1's assembly is the current list; q2's assembly is a second
list. Because an assembly names what runs, a filter that Q1 adds in a future release does not
silently run in q2.

## What the spike proved (branch `spike/filter-registry`, commit `58f53899e`)

The spike is throwaway and local. It added about 50 lines to `main.lua` after Q1's own assembly:

- Publishes every entry of the eight group tables, plus the entries that live only in the assembly
  code, in `_quarto.filter_registry[name]`, failing on a duplicate name.
- When a spike environment variable is set, replaces `quarto_filter_list` with the list resolved
  from `q2-assembly.lua`, a generated ordered list of 92 names (36 before the crossref group, 6 in
  it, 50 after). The crossref group stays conditional on `assign_crossref_numbers`, exactly as in
  `main.lua`. An optional assertion checks each resolved entry is the same table as Q1's entry at
  the same position.
- Q1's own assembly stays the default.

Result: with the identity assertion on, 241 of 243 tests passed across docx, pptx, typst, book,
orange-book, crossref numbering, and the long-tail formats (both crossref modes covered). Not
covered: revealjs, HTML, and websites, which do not use the vendored Lua chain. The two failures
were consequences of the design, not bugs: `test_shim_group_shape_and_patch_markers` hard-codes
exactly two `QUARTO2-PATCH` markers (the spike retagged its own edits `QUARTO2-SPIKE` so the test
passes untouched), and `test_route_n_requires_post_init_position` edits `main.lua`\'s Q1 list to
move the shim, which the identity assertion catches because the q2 list did not move; tests like
it must edit the assembly instead. The 241/243 figure was observed on 2026-10-05 and not rerun.

Findings carried into the real design:

1. Q1 overrides the global `error` (`common/log.lua`) with a logger that does not throw; new code
   must use `assert(false, ...)`.
2. Q1 has two entries both named `"manuscript filtering"`; names must be unique.
3. Items inside a single filter cannot be dropped by naming alone (see plan 05).
4. The loading mechanism (`dofile` of a sibling file) will not work in Q1's inlined distribution;
   see the epic's "Constraints discovered".

## Test specification (first)

- [ ] **Identity.** For every format q2 renders through pandoc, the list resolved from the default
  assembly equals Q1's list element for element, with the same table identities (port of the
  spike's identity assertion).
- [ ] **Classification.** Every registry name appears in an assembly or in an `excluded` table with
  a reason; an unclassified name fails. Mutation-check by adding a dummy entry.
- [ ] **Unknown and duplicate names fail**, with a clear message, using a non-throwing-safe error
  path (`assert(false, ...)`).
- [ ] **Ordering invariants.** The shim precedes `normalize`; `flags` precedes the flag-gated
  entries; the crossref initialization precedes its users. Either declared as provides and needs on
  entries and checked at load time, or asserted as explicit tests. Decide which (open question).
- [ ] **Entry-point markers.** Q1's user-filter entry points (`pre-quarto`, `post-render`, and the
  rest) remain present and in position in Q1's assembly; q2's assembly handles them the way
  today's q2 does (empty entry points).
- [ ] **Packaging compiles.** The inlined bundle, built with Q1's own `buildFilter`, still compiles
  under the 200-local limit and runs a smoke render. This needs Q1 tooling, so it is exercised in
  plan 07 and by hand here until then.
- [ ] Update the marker-count and shim-position tests to the new structure, in the same commit.

## Checklist

- [ ] Decide the open questions below that block the first commit (selection mechanism, file
  layout, `local` budget).
- [ ] Write the tests above against the current `main.lua` so they fail first.
- [ ] Implement the registry publish and the assembly selection with Q1's list as default.
- [ ] Generate and check in `assembly-q1` and `assembly-q2` (q2's equal to Q1's at this stage).
- [ ] Land in the shared repo; pull the subtree into q2 (plan 02 mechanism); run the q2 gates.
- [ ] Record the local-variable count before and after (the 200-limit margin).

## Open design questions

- **Resolved 2026-11-20 (see "Decided design" below). How is an assembly selected and loaded?** A param (for example `quarto-assembly`), an
  environment variable, or a different `main.lua`-style entry file? It must work from a source tree
  and from the inlined single file. Options: put assemblies in modules loaded by `require` (the
  doc says `require`d modules under `modules/` are not inlined into the main chunk and resolve at
  runtime in both modes), or add them to the `-- [import]` list and pay local budget. Needs a test
  against the actual inliner.
- **Does the registry block cost local-variable budget?** The spike wrapped its code in a `do`
  block; whether that leaves the main chunk's count unchanged is not measured.
- **Resolved 2026-11-20 (see "Decided design" below). Where is the list owned?** In Lua (ordering and combining are Lua concerns; recommended in the
  2026-10-05 discussion, with a Rust test that parses the names against the registry) or sent from
  Rust in `QUARTO_FILTER_PARAMS` (puts the pipeline definition next to the B1-B4 buckets, but moves
  combine and traverser details across the language boundary). Not decided.
- **Provides and needs metadata** on entries, versus plain ordering tests.
- **Per-format lists.** The tail of the list is clean back-end work and entries gate themselves on
  format, so one union list is format-correct and per-format lists would add little (survey
  finding, unverified). Revisit only if the union list proves wrong.
- **Infrastructure entries.** Some "filters" are setup (`quarto_ast_pipeline()`, the meta-init
  entries, `flags`). They need a classification (`always included`) so no assembly can drop them by
  mistake. Which entries those are is a survey question, partly answered by the survey note.
- **Upstreamability.** The refactor is behavior-neutral and could go to Q1 as is; q1 adopting it is
  plan 07. Decide whether to propose it upstream before or after q2 depends on it.

## Review findings (2026-11-20)

Evidence is marked: verified means a reviewer read or ran it; inferred means deduced.

**Corrections to what the spike proved.**

- **"241 of 243 tests" is a 2026-10-05 observation and the spike branch holds no test or comparison
  output** (verified: two files, `main.lua` +62/-1 and `q2-assembly.lua` +109, plus research
  commits). Its commit message says "intended to be behaviour-identical".
- **What the code proves is list identity.** `QUARTO2_SPIKE_ASSERT_IDENTICAL=1` compares the length
  and per-entry table identity against Q1\'s own `quarto_filter_list`. A reviewer reran pandoc 3.13
  with and without `QUARTO2_SPIKE_ASSEMBLY=1` on one param set: both dumped the same 92 names and
  the assertion passed. Both then failed identically at `main.lua:832`
  (`ast/emulatedfilter.lua:45`) because the hand-made params were too sparse, so output identity
  was not shown.
- The one output-level data point is a single docx crossref smoke test on 2026-10-05, run against
  tag v1.11.3 (q2 now pins v1.11.6) and not rerun.
- The duplicate `"manuscript filtering"` was renamed to `"manuscript filtering (unroll)"`
  (`main.lua:646` in the spike), so the spike\'s name list is not byte-identical to Q1\'s.
- The survey\'s 92-entry list predates `post-render-docx-fixups` (`main.lua:559`, added 2026-10-21,
  `08a1d37da`), so the current registry has at least 93. Recount before writing the classification
  test.

**Why naming alone cannot drop an entry** (verified from the spike and `main.lua`):

- Every `filter = x()` in the group tables runs at load time, assembled or not
  (for example `manuscript()` at `main.lua:643-646`, `combineFilters{...}` at 347 and 399). Pruning
  the list prunes execution only, not construction side effects, load cost or local-variable use.
- **Marker entries can carry behavior.** `post-quarto` is both the user-entry-point marker and a
  real filter (`file_metadata()`). The other markers (`pre-ast`, `post-ast`, `pre-quarto`,
  `pre-render`, `post-render`, `pre-finalize`, `post-finalize`) are empty, but
  `inject_user_filters_at_entry_points` (`ast/emulatedfilter.lua:39-79`) looks them up by name,
  falls back to `pre-quarto`, and calls `internal_error()` if that is missing. It also iterates
  `param("quarto-filters").entryPoints` unguarded.
- **The assembly is not purely declarative.** `main.lua:780-800` has a `fail(...)` check and the
  `assign_crossref_numbers()` conditional between the pre and crossref groups. The spike
  re-implemented the conditional through `ctx`.
- **Entry shape varies:** `filter=` versus `filters=` (plural, for example `flags`, `post-ipynb`), a
  `traverser` field, and `print_ast`. A loader must keep all of them.
- Ordering and state: `flags` precedes gated entries; the init entries precede normalize; the
  shared `quarto_global_state` and file-metadata markers are read by sibling entries.

**Packaging facts that bind this plan** (verified; see the epic\'s corrected constraints):

- **q2\'s patched `main.lua` already overflows the 200-local limit by one when inlined** with a copy
  of `buildFilter`; Q1 v1.11.6 inlines at 175. The cause is `quarto2-shim.lua` (27 top-level locals,
  imported at `main.lua:212`). A shim in the shared repo\'s `-- [import]` list breaks Q1\'s
  packaging; loaded by `require` from `modules/` it costs zero main-chunk locals (the loader works
  the same way for `modules/import_all.lua`; whether the shim works as a required chunk is
  inferred, not tested).
- `dofile` of a sibling assembly file does not survive packaging (the `import` function lives
  inside the stripped block, and the packaged tree holds only the inlined files plus `modules/`).
  This answers the open "how is an assembly loaded" question to the extent of ruling `dofile` out;
  `require` under `modules/` resolves in both modes, because `init.lua:256-257` adds
  `<data-dir>/../../filters/?.lua` to `package.path` and Q1 passes `--data-dir`
  (`src/core/resources.ts:88`).
- **Q1 builds three separate chunks** (`main` 175, `crossref` 107, `quarto-init` at most 50 locals),
  each with its own 200 budget. The registry block and the assembly loader spend `main`\'s.
  Q1\'s documented fixes are the `_quarto.modules` registry, moving code into `modules/`, and
  wrapping each inlined segment in `do ... end` in `buildFilter` (the last is not implemented).
- **`normalize/normalize.lua` is not shipped** by Q1\'s packager (it is not in `filtersToInline`),
  although `src/command/render/normalize.ts:14` still names it. No live caller was found; not
  confirmed dead.

**Additions to the open questions.**

- **Name the `provides` and `needs` pairs** the ordering tests must cover: at least
  `crossref-preprocess-floats` to its subfloat readers (see the
  [subfloat note](research-subfloat-numbering-gap.md)), and the TeX epic\'s marker pairs, where a
  Lua filter emits a marker that `crates/quarto-core/src/tex_fixup/` resolves
  (`resources/tex-fixup-source/README.md`).
- **Where does the shim live?** `require` from `modules/` is the only form that coexists with
  Q1\'s packaging. Settle that with plan 01\'s question about q2-only files.
- **Baseline.** Rebase this plan onto `feature/tex-output` before writing the identity test, since
  that branch changes `params.rs`, `format_defaults.rs` and the registry entry.

## Decided design: q2-owned assembly and shim overlay (2026-11-20)

Settled with the user in the 2026-11-20 review. The shim stays in q2 (option B). The design below
answers the three problems that option raised. Items marked inferred are not yet tested; plan the
spike for them first.

**Decided 2026-11-20: the parameter is `quarto-profile`, and the module carries the assembly and the services** (plan 08), replacing the separate `quarto-assembly` parameter named below. Read `quarto-assembly` in this section as the `assembly` field of the profile.

**The shared repo gets one generic seam and no q2 names.**

- `main.lua` publishes every entry in the registry (as in the spike) and adds
  `register(name, entry)` for entries an assembly module supplies itself. A duplicate name fails
  with `assert(false, ...)`, never `error`.
- The assembly is chosen by `param("quarto-assembly")`. With no parameter, Q1\'s existing
  concatenation runs unchanged, so Q1\'s default path has no new file, no behavior change, and the
  seam is upstreamable as behavior-neutral. With the parameter, `main.lua` calls
  `require(<name>)`. The module returns a function that takes a context (the registry, the group
  tables, `assign_crossref_numbers()`) and returns the ordered list.
- The loader asserts that the user-filter entry-point markers are present and in order (the
  injector falls back to `pre-quarto` and then calls `internal_error()`; plan 03 findings), and
  injects user filters after resolution.
- The loader checks an `assembly-api-version` the module declares, and fails on a mismatch, so a
  subtree pull cannot silently skew the seam against q2\'s module.
- The seam costs main-chunk locals only inside a `do` block; measure before and after (the margin
  at Q1 v1.11.6 is 25 of 200).

**q2 owns the assembly and everything q2-only.** `assembly.lua`, `quarto2-shim.lua`,
`quarto2-shim-probe.lua` and `modules/crossref_numbering.lua` sit in a q2-only overlay directory
outside `resources/pandoc-filters` (for example under `crates/quarto-core/resources/`), so the
`vendored-registry` lint does not claim it. Rust sets `quarto-assembly` in `params.rs`. The shim
registers itself through `register`, so the repo\'s registry never names it.

**Why the shim can load by `require`** (inferred): Q1\'s `import()` is a `dofile` in dev mode
(`main.lua:8-11`), so imported files can see only globals, and the shim, which is imported today,
must already work under that rule. It defines `quarto_pandoc_shim_filters` for `main.lua`, so it
sets a global. The `require` path resolves in both modes through `init.lua:256-257` (verified).
Because the module loads at assembly time, after all imports, it also drops the current
requirement that the import line come after the custom-node imports.

**The overlay and the share-tree hash.** `share_tree_entries()` already collects `filters/`,
`pandoc/datadir` and `formats/docx` from three `include_dir!` sources and hashes logical paths and
bytes (`share.rs:37-67`). The overlay is a fourth source collected under `filters/`, so it is
hashed with no special case, which is right because the shim\'s bytes change output. If the shim
keeps its logical path and bytes, `share_tree_version` is unchanged by the move. Add a test that
fails when an overlay path collides with a repo path: `dedup_by` would otherwise keep one of the
two silently. `extract_share_tree` extracts the overlay into the same `filters/` destination. WASM
needs nothing extra, since the source is another `include_dir!`.

**Tests, and where each runs.**

- *Shared repo CI:* the identity and classification tests against Q1\'s default assembly, which
  needs no shim, so no stub or skip is needed. The registry-classification lint runs here.
- *q2 CI:* every registry name from the repo appears in q2\'s assembly or in its excluded table
  (this also catches a new Q1 filter silently running in q2 after a subtree pull); q2\'s assembly
  equals today\'s chain element for element; the existing `pandoc_shim` tests (the marker-count test
  is rewritten for the new structure); the overlay-collision test; the golden and recordings tests
  from plan 02.

**What this does not solve.** The shim\'s two patches in `main.lua` (the import at line 211 and the
splice at line 743) are replaced by the seam. The other 14 patched files (about 375 changed lines)
remain plan 01\'s separate patch commits, decided per patch: upstream as a generic hook, move into
q2\'s assembly (the shortcode gate and the crossref-external fail-fast look movable), or keep as a
patch commit. The patches that call q2-only code (`crossref_numbering.lua` from `crossref/` and
`book-numbering`) are the hard cases.

**Spike first (before the first commit):**

1. Load the shim as a required module and run the existing shim tests against it.
2. Measure the seam\'s main-chunk locals with Q1\'s `buildFilter`.
3. Check which of the 14 patched files reference `crossref_numbering.lua` or the probe.
4. Run the identity test (q2\'s assembly equals the chain element for element).

### TeX pass (2026-11-20, against the rebased branch)

The TeX epic changed no Lua and added no filter entry. It adds requirements that the registry and
assembly must satisfy (verified by a reviewer unless marked inferred).

**Marker pairs.** `crates/quarto-core/src/tex_fixup/` resolves text markers that Lua emits. The
Rust pass does not depend on filter order (it reads Pandoc\'s written `.tex`, and nothing in
`tex_fixup/` names a filter), but it depends on the set of entries that emit the markers:

| Marker | Lua emitter | Registry entry | Rust slot |
|---|---|---|---|
| `%quarto-define-uuid:` | `customnodes/floatreftarget.lua:428,430` | `post-render_extended_nodes` | `Guids` (`floats.rs:36-37`) |
| `%quartopost-sidecaption-206BE349` | `layout/latex.lua:180-189` via `layout/columns.lua:342` | `layout-columns` | `Sidecaption` (`margin.rs:19-20`) |
| `% quarto-tables-in-margin-AB1927C9` | `quarto-post/latex.lua:187,191` | `post-render-latex` | `TableColumnMargin` (`margin.rs:60-61`) |
| `5CB6E08D-list-annote-N` | `quarto-pre/code-annotation.lua:81` | `pre-code-annotations` | `CodeListAnnotation` (`annotations.rs:37`) |
| `%bib-loc-124C8010` | `quarto-post/bibliography.lua:9` | `post-combined-cites-bibliography` | `BiblatexRefsDiv`, `NatbibRefsDiv` (`bibliography.rs:14`) |
| `{?quarto-cite:ID}` | `layout/cites.lua:160-172` | `layout-cites-preprocess`, `layout-cites` | `BiblatexCite`, `NatbibCite` (`bibliography.rs:139`) |

Also depended on, without a marker: tcolorbox from callouts (`quarto-post/latex.lua:88,150`),
`\footnote` and `\sidenote` conversion from `render_latex_fixups`
(`post-render-latex-fixups`, `quarto-post/latex.lua:477-483`), and the `sidenotes` package from
`layout/meta.lua:107-110` (entry `layout-meta-inject-latex-packages`). Any TeX-family assembly
must keep those entries plus the crossref group. There is no machine-checkable link between
`tex_fixup` slots and registry names today; `resources/tex-fixup-source/README.md` names no Lua
files. The provides-and-needs table, or a ledger pin class (plan 06), should carry this.

**TeX needs the crossref group.** The TeX family never receives `crossref-numbering: external`
(`params.rs:339-353`; `test_latex_profile_omits_crossref_numbering`), so the whole group runs for
latex, pdf and beamer, while docx, pptx, odt and gfm skip it. A single union list is wrong unless the
assembly function branches on format, as the crossref gate does today. See plan 08, question 7.

**Params the filters read for TeX** (`tex_params.rs`, `params.rs`): `pdf-engine`
(`init.lua:973`), `reference-location` and `citation-location` (`layout/meta.lua:238,242`),
`text-highlighting` (`quarto-pre/code-annotation.lua:232`), `cite-method` (`layout/meta.lua:118`,
`quarto-post/bibliography.lua:7`, `init.lua:969`), and `number-sections` and `number-depth` for
beamer (`crossref/sections.lua:107,111`). Pruning a filter that reads one of these changes TeX
output. `TinyTexBinDir` is read only by `init.lua:1016-1017`, and no vendored filter calls it.
