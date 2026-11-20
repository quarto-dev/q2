---
title: '03 - Filter registry and host profile seam'
date: 2026-11-19
date-modified: 2026-11-20
description: 'Publishes every filter entry in a registry and adds one generic seam, a host profile found at a fixed path next to main.lua, through which a host composes the filter list, selects modes and supplies services. Q1 runs unchanged without a profile; q2 owns its profile in filter-host. Includes the contract.'
status: draft  # Rewritten 2026-11-20 with the settled design: explicit-path loader, quarto-host-profile, contract in the repo with guards in both CIs, hard-fail classification, WASM probe gate.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** `quarto-pandoc-resources` first, then q2 (through the subtree and `filter-host`)
**Runs:** after plan 05 (declarative bundles) and plan 04 (the identity proof)

## Overview

Q1\'s `main.lua` has three layers: imports define factory functions (`shortcodes_filter()`,
`code_annotations()`, ...); local group tables (`quarto_init_filters`, `quarto_pandoc_shim_filters`
(q2\'s patch), `quarto_normalize_filters`, `quarto_pre_filters`, `quarto_crossref_filters`,
`quarto_layout_filters`, `quarto_post_filters`, `quarto_finalize_filters`) bind those factories to
entries of the form `{name, filter, flags, traverser}`; and about 15 lines at the bottom
(`main.lua` lines 731-784 of the carried tree, which includes q2\'s shim patch; re-check after plan 00)
concatenate the groups into `quarto_filter_list` and call `run_as_extended_ast`. Only the third layer
needs to differ between hosts. Today q2 changes behavior through gate parameters (the decision hides
inside each filter) and through patches spliced into that third layer.

The design publishes every named entry, and with plan 05 every bundle member, in a registry, and
lets a **host profile** compose the list. Q1 has no profile and its list is today\'s list. Because a
profile names what runs, a filter that Q1 adds in a future release does not run in q2 until someone
classifies it: q2\'s test requires every registry name to appear in the profile\'s list or its
excluded table, and an unclassified name fails hard (decision 14).

## What the spike proved (branch `spike/filter-registry`, commit `58f53899e`)

Throwaway and local. Two files: `main.lua` (+62, -1) and `q2-assembly.lua` (+109), no tests, no
comparison output. It published every entry of the eight group tables in
`_quarto.filter_registry[name]` (failing on a duplicate), and, under an environment variable,
replaced `quarto_filter_list` with the list resolved from `q2-assembly.lua` (92 names: 36 before the
crossref group, 6 in it, 50 after; the crossref group stays conditional on `assign_crossref_numbers`).
`QUARTO2_SPIKE_ASSERT_IDENTICAL=1` checks the length and the per-entry table identity against Q1\'s
own list. The commit message says "intended to be behaviour-identical".

What is actually established: **list identity**, shown by rerunning pandoc 3.13 with and without the
spike variables on one param set (both dumped the same 92 names and the assertion passed; both then
failed identically at `main.lua:832` because the hand-made params were too sparse). Output identity
is not shown. The 241-of-243 test result in the earlier plan was an observation on 2026-10-05 against
tag v1.11.3 and was not rerun. The duplicate `"manuscript filtering"` was renamed to
`"... (unroll)"` (`main.lua:646` in the spike), so its name list is not byte-identical to Q1\'s. The
survey\'s 92-name list predates `post-render-docx-fixups` (added 2026-10-21, `08a1d37da`) and
the three entries Q1 added since (plan 00), so the registry has at least 96 entries at Q1\'s head
(inferred).

## Design

Items marked inferred are not yet tested; the spike (epic) tests them first.

**Discovery by presence at a fixed path, no parameter.** `main.lua` looks for
`modules/quarto-host-profile.lua` in the directory of `PANDOC_SCRIPT_FILE`: `io.open` the file, then
`loadfile` and `pcall` it. An absent file means no profile and Q1 runs its current concatenation
unchanged (no new file, no behavior change, and the seam is upstreamable as behavior-neutral). A file
that exists but cannot be read, loaded or run is an error, raised with `assert(false, ...)`. The loader
logs which profile it used. No parameter is added, so `QUARTO_FILTER_PARAMS` is unchanged, the
standalone consumers are unaffected, and the four recorded-request tests need no scrub.

Why not `pcall(require, ...)` (verified 2026-11-20): `init.lua:257` **appends** `filters/?.lua` to
`package.path`, after `./?.lua` and `./?/init.lua`, so a stray `./modules/quarto-profile.lua` in
pandoc\'s working directory wins (a scratch run with pandoc 3.13 printed "true cwd"). q2\'s native
runs use the q2 process working directory (`pandoc_write.rs:1383,1454`) and Q1\'s is the document
directory, so a stray file would make Q1 load a "profile" and break "Q1 unchanged". The missing-module
error text can be matched but hides the shadowing, and the `init.lua:286-307` require wrapper restores
`package.path` only on success, so a failed `pcall(require, ...)`, which is Q1\'s normal path, leaves it
extended (verified, native and pandoc.wasm: 438 to 568 and 260 to 301 characters). The explicit-path loader needs
no `package.path`, matches no error text, and works in dev and packaged mode because `modules/` is copied
verbatim. The loader primitives were probed under the pinned pandoc.wasm 3.13 and natively with
identical results: `PANDOC_SCRIPT_FILE` gives the share-tree `filters/` path, `io.open` reads a file
there and returns `nil` plus "No such file or directory" for an absent one, and `loadfile` plus running
the chunk work. The shim loads through the same helper. The loader runs before the group tables are
built, because every `filter = x()` constructor runs at load and some read modes (spike item 4). The
registry code sits in a `do ... end` block, which costs no main-chunk locals (verified with the replica
of `buildFilter`, 25 spare); the count is recorded before and after (checklist).

**The module is named `quarto-host-profile`.** Q1 already has `param("quarto_profile")` for project
profiles (`customnodes/content-hidden.lua:12,134`; verified), so the name differs on purpose.

**The profile returns five things.**

```lua
-- modules/quarto-host-profile.lua (illustrative, q2's filter-host)
return {
  api_version = 1,
  register = function(registry) end,   -- add entries, members, alternative implementations
  assembly = function(ctx) return {} end, -- ordered segments naming entries and bundle members
  modes = { crossref_numbering = "external" },   -- validated enums
  services = { inline_css = function(html) return html end },
}
```

- **`assembly(ctx)`** returns the ordered list as named segments. **`ctx`** is
  `{ registry, groups, mode = <validated modes>, format = _quarto.format, FORMAT = FORMAT, param = param }`.
  No new predicate shape is needed: `_quarto.format` (`pandoc/datadir/_format.lua`, loaded before
  `main.lua`) already has `isLatexOutput` and the rest (verified). It runs per render.
  **One branching function built from named segments, not per-format lists** (about eight copies of
  a roughly 90-name list would drift). The only format-dependent decisions in `main.lua` are the
  crossref group gate and the external/LaTeX/Typst fail-fast (`main.lua:752-769` in the carried
  tree; verified); everything else self-gates inside filters (about 202 `_quarto.format.is*` call
  sites; the 16 `post-render-*` constructors return `{}` on a mismatch). Leave those entries in the
  list and let them self-gate until plan 06 proves them inert per format. The crossref group is out
  for the formats that Rust marks `crossref-numbering = external` (docx, pptx, odt, gfm, **and** s5,
  dzslides, slidy, slideous: `params.rs:352-366`) and in for typst, epub and the TeX family.
  Document-level inputs also feed it: row 9 needs `param("single-file-book")`.
  **The loader owns the user-filter entry-point markers** (`pre-ast`, `post-ast`, `pre-quarto`,
  `post-quarto`, `pre-render`, `post-render`, `pre-finalize`, `post-finalize`): the profile returns
  segments, and the loader inserts the markers at fixed segment boundaries. Otherwise a profile that
  omits a marker silently re-routes user filters, because the injector inserts before the named
  marker and falls back to `pre-quarto` with a warning (`ast/emulatedfilter.lua:39-79`; verified).
  Q1\'s `post-quarto` marker is also a real filter (`file_metadata()`); it must stay. q2\'s default
  entry points are empty, but q2 forwards entry points for post-bucket Lua and JSON user filters
  (`pandoc_write.rs:1030-1049`, `params.rs:100-130`; verified), so the loader handles both.
- **`register(registry)`** lets the profile add entries, such as the shim, under names the shared
  repo never mentions. A duplicate name fails.
- **`modes`** are static, validated enums that the shared code reads when it needs to behave
  differently inside a filter that still runs. A mode is an enum of two or three values chosen by
  the host, and its meaning lives in shared code. The loader rejects unknown mode names and values.
  Defined today: `crossref_numbering` (`internal`, `external`, `off`). There is no citation mode:
  the per-occurrence citeproc patch (plan 08, row 11) lands unguarded, because its only Q1 effect is a
  cosmetic `.typ` difference. **Subfloat parentage is not a mode** (verified): no shared reader reads a
  `subfloat_parents` value; readers read `float.parent_id` unconditionally, and
  `crossref-preprocess-floats` is its only writer and sits in the crossref group, which does not run
  for external-numbering formats. It is an assembly and shim question: the "filters" choice for those
  formats means the profile includes that one entry outside the group, and a future Rust parent model
  supplies `parent_id` from the shim. The modes list is otherwise complete for what the patches need
  (verified: a diff of q2\'s tree against v1.11.6 and a grep of `param(` in Q1, which has 117 lines in
  59 files; this tree has 127 in 64).
- **`services`** are functions for operations the shared code cannot do or does differently:
  `inline_css` (Q1\'s default shells out to `juice`). Each service has a default in the shared repo, so
  no profile is needed to run Q1.
- **`api_version`**: the loader checks it and fails on a mismatch, so a subtree pull cannot skew the
  seam against q2\'s module silently.

The profile\'s identity (its `api_version`, its modes and the repo commit) goes into the request manifest
of plan 04\'s trace commit, so a replay or a leave-one-out run can say which profile produced a result.

**The shared repo has one seam and no q2 names.** The shim, its probe, q2\'s services and q2\'s list live in
`crates/quarto-core/filter-host/filters/...` (plan 02). The repo\'s own CI runs only Q1\'s default list,
which needs no shim, so no stub or skip is needed.

**The crossref numbering mode, in full.** One tri-state replaces a user-facing parameter, two
predicates and a fail-fast guard. `assign_crossref_numbers()` is `internal`; `crossref_present()` is
anything but `off`. With no profile the mode derives from Q1\'s `enable-crossref`, exactly as today.
q2\'s profile derives it from the q2-private `crossref-numbering` parameter that Rust already emits
per format (`params.rs:339-353`), and its assembly includes or excludes the crossref group. The
fail-fast guard for `external` with LaTeX or Typst leaves the shared `main.lua`: only q2\'s profile
can choose `external`, and it never does for TeX, so the guard becomes an assertion in the profile.
The `crossref_numbering.lua` module **stays in the shared repo** (settled; its predicates equal Q1\'s old
check when `crossref-numbering` is unset, which Q1 never sets).

**Why the shim can load as a module** (inferred): Q1\'s `import()` is a `dofile` in dev mode
(`main.lua:8-11`), so imported files can see only globals, and the shim, which is imported today,
must already work under that rule; it defines `quarto_pandoc_shim_filters` as a global for
`main.lua`. Loading at assembly time, after all imports, also drops today\'s requirement that the
import line come after the custom-node imports. Loaded as a module it costs no main-chunk locals (the
shim has 27; q2\'s patched `main.lua` overflows 200 by one when inlined).

**The filter-host directory and the hash** (plan 02): a fourth `include_dir!` collected under `filters/`,
hashed by `share_tree_entries()` with no special case, with a collision test.

## Ordering invariants and provides-and-needs

**Decided: explicit tests, not `provides` and `needs` fields on entries.** One shared, host-neutral table
of `{before, after, why}` (flags before the gated entries; crossref options before their users) is
checked by a shared luaunit test against Q1\'s default list and by a q2 test against each resolved list.
The shim-after-init and shim-before-normalize rules stay in `filter-host`. Metadata on a registry **entry**
table is Q1-safe (verified: entries are consumed by `run_emulated_filter_chain`, `coalesce_filters` and
`inject_user_filters_at_entry_points`, which ignore unknown fields), with one quirk a rebuilding loader
must reproduce: `coalesce_filters` (`runemulation.lua:168-173`) copies only `filter`, `name` and `flags` for
plural `filters=` entries, so metadata and `traverser` are dropped there. Metadata on a bundle **member\'s
handler table** is **not** Q1-safe: `combineFilters` iterates every key with `pairs` and treats each value
as a function (`common/pandoc.lua:25-35`; verified), so member metadata must live in the registry. The
pairs known:

- The shim precedes `normalize` and follows the init group (`crossrefOption()` indexes
  `crossref.options`, nil until `init_crossref_options(meta)` runs in that group; the wire Div keeps
  its semantic classes, and Q1\'s class-keyed dispatcher in normalize would otherwise fire
  `Callout.parse()` on it).
- `flags` precedes the flag-gated entries (18 `flags =` lines in `main.lua`; an entry is skipped
  unless a named flag is literally true, `ast/runemulation.lua:62`).
- `crossref-preprocess-floats` provides `parent_id` and `has_subfloats` to later readers (the
  [subfloat note](research-subfloat-numbering-gap.md)).
- **The TeX marker pairs.** `crates/quarto-core/src/tex_fixup/` resolves text markers that Lua
  emits. The Rust pass does not depend on filter order (it reads Pandoc\'s written `.tex`; nothing
  in `tex_fixup/` names a filter) but on the set of entries that emit them. Six pairs have a marker:

| Marker | Lua emitter | Registry entry | Rust slot |
|---|---|---|---|
| `%quarto-define-uuid:` | `customnodes/floatreftarget.lua:428,430` | `post-render_extended_nodes` | `Guids` (`floats.rs:36-37`) |
| `%quartopost-sidecaption-206BE349` | `layout/latex.lua:180-189` via `layout/columns.lua:342` | `layout-columns` | `Sidecaption` (`margin.rs:19-20`) |
| `% quarto-tables-in-margin-AB1927C9` | `quarto-post/latex.lua:187,191` | `post-render-latex` | `TableColumnMargin` (`margin.rs:60-61`) |
| `5CB6E08D-list-annote-N` | `quarto-pre/code-annotation.lua:81` | `pre-code-annotations` | `CodeListAnnotation` (`annotations.rs:37`) |
| `%bib-loc-124C8010` | `quarto-post/bibliography.lua:9` | `post-combined-cites-bibliography` | `BiblatexRefsDiv`, `NatbibRefsDiv` (`bibliography.rs:14`) |
| `{?quarto-cite:ID}` | `layout/cites.lua:160-172` | `layout-cites-preprocess`, `layout-cites` | `BiblatexCite`, `NatbibCite` (`bibliography.rs:139`) |

  The Rust `Slot` enum has **20** slots in all (`tex_fixup/mod.rs:84-107`; verified): `Sidecaption`,
  `CalloutFloatHold`, `TableColumnMargin`, `Guids`, `BiblatexRefsDiv`, `NatbibRefsDiv`,
  `SuppressBiblatexBibliography`, `BiblatexCite`, `SuppressNatbibBibliography`, `NatbibCite`,
  `IndexAndSuppressCiteprocBibliography`, `CleanReferencesChapter`, `LongtableBottomCaption`, `SideNote`,
  `CaptionFootnote`, `CodeAnnotation`, `CodeListAnnotation`, `TableSidenote`, `LongtableSidenote`,
  `PlaceCiteprocBibliography`. The other 14 act on writer output that depends on Lua behavior without a
  marker (inferred). Also depended on without a marker: tcolorbox from callouts
  (`quarto-post/latex.lua:88,150`), `\footnote` and `\sidenote` conversion from `render_latex_fixups`
  (`post-render-latex-fixups`, `quarto-post/latex.lua:477-483`), and the `sidenotes` package from
  `layout/meta.lua:107-110` (`layout-meta-inject-latex-packages`). Any TeX-family list must keep those
  entries plus the crossref group.

  A literal grep is fragile: `%quartopost-sidecaption-206BE349` is built by concatenation
  (`layout/latex.lua:179-190`, `'%quartopost-' .. token`), so grepping for the whole marker in
  `filters/` finds nothing; the tokens `206BE349`, `AB1927C9`, `5CB6E08D` and `124C8010` do grep.
  **Decided: a q2-owned mapping file**, slot to `{token, lua_entries[]}`, with a Rust test that asserts
  each token occurs in the vendored Lua (grep the unique token), each listed entry exists in the
  registry, and each entry is in the resolved list for every TeX-family format (use the
  `run_probe_filter` pattern in `harness.rs`). Mutation check: drop an entry and the `tex_goldens`
  snapshot must diff. It stays q2-side because the shared repo carries no q2 names and `tex_fixup` is a q2
  module. Q1\'s TypeScript postprocessor (`format-pdf.ts`) consumes the same markers, so shared token data
  is an optional later, Q1-safe step (nothing reads it by default).

**Params the filters read for TeX** (`tex_params.rs`, `params.rs`): `pdf-engine` (`init.lua:973`),
`reference-location` and `citation-location` (`layout/meta.lua:238,242`), `text-highlighting`
(`quarto-pre/code-annotation.lua:232`), `cite-method` (`layout/meta.lua:118`,
`quarto-post/bibliography.lua:7`, `init.lua:969`), and `number-sections` and `number-depth` for
beamer (`crossref/sections.lua:107,111`). Pruning a filter that reads one of these changes TeX
output. `TinyTexBinDir` is read only by `init.lua:1016-1017`.

## Why naming alone cannot drop an entry (facts that bind the design)

- Every `filter = x()` runs at load, assembled or not, so pruning the list prunes execution only
  (plan 05).
- Marker entries can carry behavior: `post-quarto` is a marker and `file_metadata()`.
- The assembly is not purely declarative: `main.lua:752-769` (carried tree) has a `fail(...)` check and the
  `assign_crossref_numbers()` conditional between the pre and crossref groups.
- Entry shape varies (`filter=`, `filters=`, `traverser`, `print_ast`).
- Q1 overrides the global `error` (`common/log.lua`); new code uses `assert(false, ...)`.

## The contract

The contract has **two directions**.

1. **Repo to host:** `api_version`, `register`, `assembly`, `modes` and `services`.
2. **Host to Q1 internals:** `filter-host` calls into Q1 code. Seven globals have guarded arities
   (`ROUTE_N_GLOBAL_ARITY`, `pandoc_shim.rs:2348-2356`: `refPrefix`, `refNumberOption`,
   `subrefNumber`, `refHyperlink`, `refDelim`, `crossrefOption`, `nbspString`). The closed PR\'s
   "eight sanctioned globals" has an eighth, `renderEquation` (arity 4, called at
   `quarto2-shim.lua:613`), which is **not** in the guarded table (verified), so the guard has a gap that
   the work closes. Also depended on: `_quarto.ast.add_handler`, `_quarto.format.isTypstOutput`, the
   `by_ast_name` and `custom_node_schema` shapes (`Q1_SLOT_MAPPING`) and the Route-R and Route-N node
   names. The only guard today is `test_arity_table_is_pinned` (`pandoc_shim.rs:2541`), which fires on a q2
   pin bump, not on a repo change.

**Decided:** a repo-root `CONTRACT.md` plus a machine-readable schema,
`filters/modules/profile_contract.lua` (`api_version`, modes with allowed values and defaults,
services with signatures and defaults, the entry-point markers). The author of a seam change bumps
`api_version` in the same commit; only a breaking change bumps (an additive change with a default
does not). A lock file holds the schema hash, so a schema edit without a lock edit fails CI.
`CONTRACT.md` also has a section "Q1 internals a host may rely on" (direction 2), the Q1 parameters the
host supplies (68 distinct `param("...")` keys are read by the filters, verified by grep, including
prefix families; q2 supplies a subset through `params.rs`), the docx icons (`formats/docx/*.png`, via
`params.rs:41-53`, a q2 asset outside the repo), the three-source share-tree split (repo trees,
`formats/docx`, `filter-host`) and the `@preview` Typst versions (`fontawesome:0.5.0`,
`marginalia:0.3.1`, `theorion:0.4.1`, unchanged across v1.11.6, v1.11.7 and v1.12.3).

**The direction-2 guards run in the repo\'s CI as well as in q2.** The repo\'s CI checks that every global
and arity the contract lists exists in the shared code (the check is host-neutral: it tests that public
globals exist), so a Q1-side rename fails in the repo, not at a later q2 pull. q2 keeps its own test (the
arity table, widened to cover `renderEquation`, and `PROFILE_API_RECORDED_AGAINST`, mirroring the arity
pin pattern) as a second check. Q1 precedent: `dev-docs/cross-project-dependencies.md` and
`.claude/rules/filters/{cross-project-consumers,filter-params}.md` (prose and a checklist; nothing
enforces them).

## Excluded entries (representation)

```lua
excluded = {
  ["pre-llms-conditional-content"] = {
    status = "inert",            -- "inert" | "pending" | "dropped"
    reason = "...",
    gate = { param = "llms-txt" },   -- or { flag = "..." }
    owner = "tier2",
    revisit = "<plan or strand>",
  },
}
```

Which pending entries stay pending is a Tier 2 decision, the user\'s. The representation and its tests
(below) are settled.

## Test specification (first)

- [ ] **Identity (repo CI).** With no profile, the resolved list equals Q1\'s list element for
  element, with the same table identities (port of the spike\'s assertion). The output side of the claim
  (Q1\'s output on a corpus is unchanged) needs a Q1 binary, so plan 07a proves it.
- [ ] **Identity (q2 CI).** q2\'s profile resolves to today\'s chain element for element (the
  shim between init and normalize), and the replay oracle (plan 04) shows identical output.
- [ ] **Classification.** Every registry name appears in a list or in an `excluded` table with a
  reason; an unclassified name fails hard (decision 14); mutation-check with a dummy entry. In q2 the
  check runs on the profile\'s list and excluded table.
- [ ] **Unknown, duplicate and empty names fail** with a clear message through `assert(false, ...)`.
- [ ] **Shadowing.** A `modules/quarto-host-profile.lua` file in the working directory is ignored by the
  explicit-path loader; an absent profile leaves `package.path` unchanged.
- [ ] **WASM probe (gate).** A test next to `hub-client/src/pandoc/pandocHost.wasm.test.ts` runs the loader
  under the pinned pandoc.wasm with a stub profile in the share tree and checks that it loads, and that an
  absent profile yields the default list. (The primitives are already verified by a scratch probe;
  the real `main.lua` loading a profile is not.) A broken hub-client is expensive, so this gates the push.
- [ ] **Marker mapping.** The q2 mapping-file test above, with its mutation check.
- [ ] **Contract.** The schema keys match `CONTRACT.md` both ways; shared code reads modes and
  services only through one accessor (a static scan finds only literal names in the schema); the
  direction-2 guard passes in both CIs; q2\'s profile keys are a subset of the schema and `api_version`
  is equal.
- [ ] **Excluded entries.** Every `inert` excluded entry has a Rust test that builds the params blob
  for each corpus format and asserts the gate key is absent (a front-end change that starts emitting
  it fails and forces a decision); a `pending` entry has an expected-failure golden that flips when
  the feature lands. Mutation-check with a dummy entry.
- [ ] **Loader.** No profile runs the default list; a profile with an unknown mode, a bad value, a
  duplicate registration or a wrong `api_version` fails; a profile that exists but raises or cannot be read
  propagates the error; the log line names the profile.
- [ ] **Ordering.** The shim precedes `normalize`; `flags` precedes the gated entries; the crossref
  initialization precedes its users; the six marker-pair entries are present in every TeX-family
  list.
- [ ] **Entry-point markers** stay present and in position in Q1\'s list; q2\'s empty entry points
  are handled as today.
- [ ] **Packaging.** The inlined bundle, built with Q1\'s own `buildFilter`, still compiles under the
  200-local limit (the `luac -p` bundle check) and the seam\'s locals are recorded before and after.
- [ ] Update the marker-count and shim-position tests (`test_shim_group_shape_and_patch_markers`,
  `test_route_n_requires_post_init_position`) to the new structure in the same commit; the second
  must edit the profile\'s list, not `main.lua`\'s.

## Checklist

- [ ] Run the spike items first (epic): shim through the explicit-path helper, seam locals, lazy shortcode
  filter, mode timing, the real `main.lua` loading a profile under wasm.
- [ ] Write the tests above against the current `main.lua` so they fail first.
- [ ] Implement the registry publish, the loader, modes and services with Q1\'s list as the default.
- [ ] Write q2\'s profile and move the shim, probe and q2-only callers into `filter-host`.
- [ ] Write `CONTRACT.md`, the schema and the lock file, and the direction-2 guards for both CIs.
- [ ] Land in the shared repo; pull the subtree into q2 (plan 02 mechanism); run the q2 gates.
- [ ] Record the local-variable count before and after.

## Open design questions

- **Infrastructure entries.** Some "filters" are setup (`quarto_ast_pipeline()`, the meta-init
  entries, `flags`). They need an `always included` classification so no list can drop them by
  mistake. Which entries those are is partly answered by the survey.
- **Plural `filters=` entries** (`post-ipynb`, `post-render-typst`, `layout-lightbox`, `flags`) are
  sequential sub-passes addressable only as `name-j`; decide whether they count as members (plan 05).
