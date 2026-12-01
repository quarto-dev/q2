---
title: '03 - Filter registry and host profile seam'
date: 2026-11-19
date-modified: 2026-11-24
description: 'Publishes every filter entry in a registry and adds one generic seam, a host profile found at a fixed path next to main.lua, through which a host composes the filter list, selects modes and supplies services. Q1 runs unchanged without a profile; q2 owns its profile in filter-host. Includes the contract.'
status: draft  # Rewritten 2026-11-20 with the settled design: explicit-path loader, quarto-host-profile, contract in the repo with guards in both CIs, hard-fail classification, WASM probe gate.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** `quarto-pandoc-resources` first, then q2 (through the subtree and `filter-host`)
**Runs:** after plan 05 (declarative bundles and the registry skeleton, decision 55) and plan 04 (the identity
proof)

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
The spike omits `post-render-docx-fixups`: the carried tree\'s default list has **93** entries, and the
spike\'s assertion fails with "length differs: 92 vs 93" until the entry is added (verified 2026-11-24).
`QUARTO2_SPIKE_ASSERT_IDENTICAL=1` checks the length and the per-entry table identity against Q1\'s
own list. The commit message says "intended to be behaviour-identical".

What was established on 2026-11-20: **list identity**, shown by rerunning pandoc 3.13 with and without
the spike variables on one param set (both dumped the same 92 names and the assertion passed; both then
failed identically at `main.lua:832` because the hand-made params were too sparse). **Output identity
was shown on 2026-11-24:** with `post-render-docx-fixups` added to the spike\'s list (93 entries), all
24 recordings replay byte-equal (epub equal under `quarto-output-extract compare`) with
`QUARTO2_SPIKE_ASSEMBLY=1` and `QUARTO2_SPIKE_ASSERT_IDENTICAL=1` (table identities asserted). A
separate scratch prototype of the explicit-path loader, with the shim loaded by `dofile` from a stub
profile, was byte-identical on all 18 docx, pptx and typst recordings natively and under pandoc.wasm
3.13 (the first `assign_crossref_numbers()` call comes after "profile loaded"; epub and TeX are not in
that comparison). The 241-of-243 test result in the earlier plan was an observation on 2026-10-05 against
tag v1.11.3 and was not rerun. The duplicate `"manuscript filtering"` was renamed to
`"... (unroll)"` (`main.lua:646` in the spike), so its name list is not byte-identical to Q1\'s. The
survey\'s 92-name list predates `post-render-docx-fixups` (added 2026-10-21, `08a1d37da`) and
the entries Q1 added since (plan 00). Q1\'s own `main.lua` at the base builds 94 top-level entries for each of
typst, html, docx and latex (verified 2026-12-01, spike item 7, by dumping the list), against 90 at v1.11.6.

## Design

Items marked inferred are not yet tested; the spike (epic) tests them first.

**Discovery by presence at a fixed path, no parameter.** `main.lua` looks for
`modules/quarto-host-profile.lua` in the directory of `PANDOC_SCRIPT_FILE`: it lists `modules/` and, when
the name appears, runs `io.open`, `loadfile` and `pcall` on the file (the amended decision 9, below). An
absent file means no profile and Q1 runs its current concatenation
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
the chunk work. The error number differs, though: `io.open` of an absent file returns errno 2 natively
and 44 under pandoc.wasm (verified 2026-11-24), so a loader must not test the number, and a loader that
treats every `io.open` failure as "absent" would also swallow "Permission denied" (errno 13, native) and
silently run the unshimmed list. Presence by directory listing (`pandoc.system.list_directory` returned
the same names natively and under wasm; the round-2 prototype counted 28) is **the rule** (ruled 2026-11-24; it amends the wording of epic
decision 9): the loader lists `modules/` and treats the profile as present when its file name appears;
once present, `io.open`, `loadfile` and `pcall` failures are errors, never "absent". The shim loads through the same helper. Three loader details came out of the
round-2 prototype (verified natively and under pandoc.wasm 3.13): the listing call is **not** wrapped in
`pcall`, because a missing, unreadable or non-directory `modules/` raises the same text on both hosts, a
missing `modules/` cannot reach the loader anyway (`main.lua:11` has already loaded
`modules/import_all.lua`), and a `pcall` would bring back error-text matching, which the amended decision exists
to avoid; the name comparison is **lower-cased**, because the pandoc.wasm file system is case-sensitive while
an APFS or NTFS checkout is not, so a stray `Quarto-Host-Profile.lua` then fails loudly at `io.open` on one
host instead of being "absent" on the other (inferred for Windows); and the loader\'s own variables live in
the `do ... end` block that also holds the resolver. Measured with Q1\'s real `buildFilter` at `cda410214` (verified
2026-11-30): `main.lua` has 25 spare locals as it stands and **33** with the seam, which replaces the group tables by
one local, so the seam frees 8 and costs none. The loader runs before the group tables are
built, because every `filter = x()` constructor runs at load and some read modes (spike item 4). The
registry code sits in a `do ... end` block, which costs no main-chunk locals (verified with the replica
of `buildFilter`, 25 spare; 33 with the seam, verified with the real one); the count is recorded before and after
(checklist).

**The module is named `quarto-host-profile`.** Q1 already has `param("quarto_profile")` for project
profiles (`customnodes/content-hidden.lua:12,134`; verified), so the name differs on purpose.

**The profile returns six things** (the contract\'s `profile_keys`; the loader rejects any other key).

```lua
-- modules/quarto-host-profile.lua (illustrative, q2's filter-host)
return {
  api_version = 1,
  register = function(registry) end,   -- add entries and the shim segment
  excluded = {},                        -- generated by gen-excluded (plan 06; see "Excluded entries" below)
  assembly = function(ctx) return {} end, -- ordered segments naming entries and bundle members
  modes = { crossref_numbering = "external" },   -- validated enums
  services = { inline_css = function(html) return html end },
}
```

- **`assembly(ctx)`** returns the ordered list as named segments. **`ctx`** is
  `{ mode = <validated modes>, format = _quarto.format, FORMAT = FORMAT, param = param }` (earlier drafts also listed `groups`, which nothing defines, and `registry`, which would hand `assembly()` the live registry and its `specs`; q2\'s assembly reads only `ctx.mode` and `ctx.param`).
  No new predicate shape is needed: `_quarto.format` (`pandoc/datadir/_format.lua`, loaded before
  `main.lua`) already has `isLatexOutput` and the rest (verified). It runs per render.
  **One branching function built from named segments, not per-format lists** (about eight copies of
  a roughly 90-name list would drift). The only format-dependent decisions in `main.lua` are the
  crossref group gate and the external/LaTeX/Typst fail-fast (the `assign_crossref_numbers` guard and
  the group gate in `main.lua`; verified, cited by name because line numbers move at every refresh); everything else self-gates inside filters (about 202 `_quarto.format.is*` call
  sites; the 16 `post-render-*` constructors return `{}` on a mismatch). Leave those entries in the
  list and let them self-gate until plan 06 proves them inert per format. The crossref group is out
  for the formats that Rust marks `crossref-numbering = external` (docx, pptx, odt, gfm, **and** s5,
  dzslides, slidy, slideous: `params.rs:352-366`) and in for typst, epub and the TeX family.
  Document-level inputs also feed it: row 9 needs `param("single-file-book")`.
  **The loader owns the user-filter entry-point markers** (`pre-ast`, `post-ast`, `pre-quarto`,
  `post-quarto`, `pre-render`, `post-render`, `pre-finalize`, `post-finalize`): the profile returns
  segments (schema below), and the loader inserts the markers at the fixed segment boundaries. Otherwise a profile that
  omits a marker silently re-routes user filters, because the injector inserts before the named
  marker and falls back to `pre-quarto` with a warning (`ast/emulatedfilter.lua:39-79`; verified).
  Q1\'s `post-quarto` marker is also a real filter (`file_metadata()`); it must stay. q2\'s default
  entry points are empty, but q2 forwards entry points for post-bucket Lua and JSON user filters
  (`pandoc_write.rs:1030-1049`, `params.rs:100-130`; verified), so the loader handles both.
- **The assembly schema: named segments that mirror Q1\'s group tables (ruled 2026-11-24).** Q1\'s `main.lua`
  builds its list by concatenating seven group tables between eight user-filter markers (verified in the
  carried tree, from `quarto_filter_list` onward). A segment is one of those groups, and the order is Q1\'s:

  ```text
  [pre-ast] init (shim) normalize [post-ast]
  [pre-quarto] pre crossref [post-quarto]
  [pre-render] layout post [post-render]
  [pre-finalize] finalize [post-finalize]
  ```

  `assembly(ctx)` returns a table keyed by segment name (`init`, `shim`, `normalize`, `pre`, `crossref`,
  `layout`, `post`, `finalize`); each value is an ordered list of names: an entry name, a
  `<bundle>/<member>` name (plan 05), or the parent name of a plural `filters=` entry. An absent segment is
  skipped, which is how q2 omits `crossref` for the external-numbering formats (it reads
  `ctx.mode.crossref_numbering`). The loader concatenates the segments in Q1\'s fixed order and inserts the
  markers at the boundaries above, so a profile cannot reorder segments, move a name to another segment or
  omit a marker. `shim` exists only when the profile supplies it, between `init` and `normalize`: it must
  follow `init`, because `crossrefOption()` indexes `crossref.options` that `init` sets, and precede
  `normalize`, whose class-keyed dispatcher would otherwise fire on the shim\'s wire `Div`. The
  `post-quarto` marker is content (`file_metadata()`), so the loader never omits it. With no profile the
  default assembly is Q1\'s tables as built (plan 05 builds them through the registry). Q1 has no profile,
  so the default segmentation is exactly its current list, which the identity tests assert.
- **`register(facade)`** receives a facade, not the registry (decision 56): `{ add_entry = function(spec), add_segment =
  function(segment, specs) }`, closures over the registry, so a profile cannot reach `registry.specs`. Both fail unless the segment is
  `shim` (decision 64: `add_entry(spec)` always targets `shim`, and `add_segment("shim", specs)` is the only segment
  call) and both record `origin = "profile"` (plan 05, "Schemas"); a profile-made entry may hand over a built `filter`; a
  `members` bundle is rejected, as is an entry for a default segment. A duplicate name fails. It cannot replace an
  entry or add a member to a bundle (plan 05 gives members no replacement). The loader sets `registry.sealed = true`
  when `register` returns, and every mutator asserts it; a test keeps a facade closure alive past `register` and
  calls it afterwards.
- **`modes`** are static, validated enums that the shared code reads when it needs to behave
  differently inside a filter that still runs. A mode is an enum of two or three values chosen by
  the host, and its meaning lives in shared code. The loader rejects unknown mode names and values.
  Defined today: `crossref_numbering` (`internal`, `external`, `off`). There is no citation mode:
  the per-occurrence citeproc patch (plan 08, row 11) lands unguarded, because its only Q1 effect is a
  cosmetic `.typ` difference. **Subfloat parentage is not a mode** (verified): no shared reader reads a
  `subfloat_parents` value; readers read `float.parent_id` unconditionally, and
  `crossref-preprocess-floats` is its only writer and sits in the crossref group, which does not run
  for external-numbering formats. It is an assembly and shim question: the "filters" choice for those
  formats means the profile includes that one entry outside the group, and a future Rust parent model supplies `parent_id` from the shim. That choice does not fit today\'s rules: a
profile cannot move a name to another segment (the assembly rule above) or add one to a default segment (decision
56), so it needs a repo-defined segment for that entry, a contract change made with the subfloat work. The modes list is otherwise complete for what the patches need
  (verified: a diff of q2\'s tree against v1.11.6 and a grep of `param(` in Q1, which has 117 lines in
  59 files; this tree has 127 in 64).
- **`services`** are functions for operations the shared code cannot do or does differently:
  `inline_css` (Q1\'s default shells out to `juice`). Each service has a default in the shared repo (`inline_css` defaults to Q1\'s `juice` shell-out), so no profile is needed to run Q1.
  The accessor (`_quarto.host`, with `mode(name)` and `service(name)`) and a defaults table live in a module that
  `import_all.lua` loads, and the loader only fills it, because standalone consumers (`crossref/crossref.lua`,
  `quarto-init.lua`, `qmd-reader.lua`) never load the loader and `quarto_ast_pipeline()` also runs there. Before the
  loader has filled it, `mode()` falls back to the no-profile derivation below and `service()` to the defaults table;
  neither fails (the prototype defined `_quarto.host` inside the loader, so it was nil in those consumers).
- **`api_version`**: the loader checks it and fails on a mismatch, so a subtree pull cannot skew the
  seam against q2\'s module silently.

The profile\'s identity (its `api_version`, its modes and the repo commit) goes into the request manifest
of plan 04\'s trace commit, so a replay or a leave-one-out run can say which profile produced a result.

**The shared repo has one seam and no q2 names.** The shim, its probe, q2\'s services and q2\'s list live in
`crates/quarto-core/filter-host/filters/...` (plan 02). The repo\'s own CI runs only Q1\'s default list,
which needs no shim, so no stub or skip is needed.

**The crossref numbering mode, in full.** One tri-state replaces a user-facing parameter, two
predicates and a fail-fast guard. `assign_crossref_numbers()` is `internal`; `crossref_present()` is
anything but `off`. With no profile the mode derives from Q1\'s `enable-crossref`, exactly as today: the no-profile loader sets `host.modes.crossref_numbering = param("enable-crossref", true) and "internal" or "off"` (the contract\'s static `default = "internal"` would make the dump\'s `modes` lie when `enable-crossref` is false).
q2\'s profile derives it from the q2-private `crossref-numbering` parameter that Rust already emits
per format (`params.rs:366`, within the format table at 352-366), and its assembly includes or excludes the crossref group. The
fail-fast guard for `external` with LaTeX or Typst leaves the shared `main.lua`: only q2\'s profile
can choose `external`, and it never does for TeX, so the guard becomes an assertion in the profile. A q2 test
runs the profile with `crossref-numbering: external` on a `latex` or `typst` context and expects the assertion\'s
message; it fails before the move, when the guard is still in `main.lua` and the profile has none.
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

## Failures that reach a q2 user (verified 2026-11-24 against `pandoc_filters/diagnostics.rs` and under pandoc.wasm)

- A Lua error at load time (a syntax error in the profile, a non-table return, an `api_version`
  mismatch, an unknown segment or mode) makes pandoc exit non-zero with `Error running filter
  '.../main.lua': <message>`, and q2 turns a non-zero exit into **Q-20-3**, whose title carries pandoc\'s
  stderr (native and browser). No new Q- code is needed, so the `error-docs-page-missing` and
  `error-docs-sidebar-unlisted` lints do not apply. A user cannot supply a profile (the share tree comes
  from q2\'s embedded trees), so `api_version` and classification failures are build-time defects that q2\'s
  contract test and CI catch, never runtime conditions.
- Loader messages start with a fixed prefix, `quarto-host-profile:`, and the `api_version` message ends
  with "this indicates a Quarto build inconsistency; please report". Add one Rust test per loader failure
  (syntax, non-table, version, unknown mode, duplicate registration) that feeds pandoc\'s stderr to
  `classify_pandoc_completion` and asserts Q-20-3 and the prefix. Log "profile loaded" only when a profile
  is present, so Q1\'s stderr stays byte-identical (stderr that is not warning-shaped on a successful run is
  dropped, so the line is invisible to q2 users anyway).
- **Q1\'s `error` override does not raise** (`common/log.lua:28` logs and returns; verified native and
  wasm). A profile with a top-level `error("x")` followed by `return {...}` loads and renders. The loader
  and every profile use `assert(false, ...)`, and the loader test below must too, or it passes vacuously.
  Put a note in `CONTRACT.md` for profile authors.
- **An absent or unreadable profile is silent in q2** (verified: callouts-typst without the profile exits
  0 and gains stray `#block[ ]` wrappers from the unshimmed wire Divs). "Absent means Q1\'s default list" is
  right for Q1 and unsafe for q2, so q2\'s request construction fails (an internal error, not a render
  warning) when `share_tree_entries()` lacks `filters/modules/quarto-host-profile.lua`; test it.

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
- The assembly is not purely declarative: the `assign_crossref_numbers` guard in `main.lua` (cited by name; line numbers move) has a `fail(...)` check and the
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
prefix families; q2 supplies a subset through `params.rs`), the template variables the host sets (`editorial-marks`, plan 08 row
14, which q2 sets on every Typst render), the docx icons (`formats/docx/*.png`, via
`params.rs:41-53`, a q2 asset outside the repo), the three-source share-tree split (repo trees,
`formats/docx`, `filter-host`) and the `@preview` Typst versions (`fontawesome:0.5.0`,
`marginalia:0.3.1`, `theorion:0.4.1`, unchanged across v1.11.6, v1.11.7 and v1.12.3).

**Repo-only Typst partials are a Q1 change (decision 52).** Q1 stages Typst partials from a fixed list
(`format-typst.ts:134-142`), and pandoc resolves every partial a template names when it parses the template, so a
partial referenced from `definitions.typ` (or another Typst template) that is not on Q1\'s list fails every Q1 Typst
render with exit 97. Round 4 showed that list is the only place in Q1 that enumerates files the repo adds (a dummy
module was harmless; a dummy partial failed; `typst-gather` and `copy-typst-partials.ts` tolerated it). So
`CONTRACT.md` says: a new referenced Typst partial goes on plan 07\'s allow-list together with the one-line Q1 list
addition, and does not land before Q1 carries that line. A repo CI check compares the partials the Typst templates
reference with Q1\'s list at the pinned commit (read from the same Q1 checkout as the identity check of decision 46)
and fails on a difference; `editorial-marks.typ` is the first entry.

**The direction-2 guards run in the repo\'s CI as well as in q2.** The repo\'s CI checks that every global
and arity the contract lists exists in the shared code (the check is host-neutral: it tests that public
globals exist), so a Q1-side rename fails in the repo, not at a later q2 pull. q2 keeps its own test (the
arity table, widened to cover `renderEquation`, and `PROFILE_API_RECORDED_AGAINST`, mirroring the arity
pin pattern) as a second check. Q1 precedent: `dev-docs/cross-project-dependencies.md` and
`.claude/rules/filters/{cross-project-consumers,filter-params}.md` (prose and a checklist; nothing
enforces them).

## Required entries (ruled 2026-11-24)

Some entries are setup: dropping one breaks others or silently disables them. Verified 2026-11-24:
`init-quarto-meta-init` sets `quarto_global_state.active_filters`, which `normalize` reads at
`main.lua:276-279` (dropping it crashes pandoc deep in `options.lua:15` with no hint of the cause);
`flags` fills the global `flags` table (dropping it disables every flag-gated entry and changes no
recorded output, so the corpus cannot see it). The registry carries a **`required` set**, held in a
registry module and not on the entry tables, because `coalesce_filters` copies only `filter`, `name` and
`flags` for plural entries (`runemulation.lua:168-173`) and would lose the tag. Initial set, each with a
one-line reason and its reader: `init-quarto-meta-init`, `init-quarto-custom-meta-init`,
`normalize-capture-reader-state` and `flags`, **in Q1\'s default order** (the order the loader checks; the
round-2 prototype took the array in the epic\'s earlier order and failed every unmodified run, verified). A
profile must still name them (decision 14 stands: nothing runs unless named); after resolving, the loader
asserts that each required name is present exactly once and that required names keep their default relative
order. None of the four lives in the crossref group, so the group gate cannot affect the assertion (verified);
plural entries such as `flags` pass as one name, because the loader hands the original entry table through
(verified). The loader checks the order of the `required` array (in Q1\'s default order), and a luaunit test checks that the array equals the default list\'s subsequence. The readers are wider than the one-line
reasons say (verified by reading, round 2): `init-quarto-meta-init` also configures `active_filters`
(read at `main.lua:276-279`, `main.lua:491-502` and `crossref/crossref.lua:154-157`), the includes and the
crossref options; `flags` also writes `crossref.maxHeading` (`normalize/flags.lua:28`, read by
`crossref/format.lua`); `normalize-capture-reader-state` also deletes `meta.quarto_pandoc_reader_opts`; and
`init-quarto-custom-meta-init` has one reader, `get_meta` in `customnodes/content-hidden.lua`, reached only
from `pre-combined-hidden` (dropping it changed no output on 103 recordings). The `crossref/crossref.lua:137`
list also names `init-quarto-meta-init`, so the registry\'s duplicate check scopes to `main.lua`\'s tables. `quarto_ast_pipeline()` members and `normalize` are not
required; their fate is plan 06\'s. Tests: `required` is a third classification status; a luaunit test
that every required name exists in Q1\'s default list; plan 06\'s leave-one-out skips required entries; a
mutation check that dropping `flags` fails the loader assertion; plan 04 adds a fixture that sets a
flag-gated feature. `CONTRACT.md` and the schema list the required set (a lock-file edit).

## Excluded entries (representation)

```lua
excluded = {
  ["pre-llms-conditional-content"] = {
    status = "inert",            -- "inert" | "pending" | "dropped"
    reason = "...",
        gate = { param = "llms-txt" },   -- or { flag = "..." }
    -- when = { param = "single-file-book" },  -- optional: excluded only when truthy (decision 65)

    owner = "tier2",
    revisit = "<plan or strand>",
  },
}
```

Which pending entries stay pending is a Tier 2 decision, the user\'s. The representation and its tests
(below) are settled. **The table is generated, one way, from plan 06\'s ledger** by a small xtask (ruled
2026-11-24): edits go to the ledger, the generated file carries a header saying so, and a drift test fails
when the two disagree. The schema gains an optional **`formats`** list (additive, so `api_version` does not
bump): an entry excluded for typst and epub only stays in the list for the other formats. `excluded[name]` is a single row, so one name carries either a `formats` list or a `when`, not both (the one `when` case, row 9, has no
`formats`). The Rust test builds a fresh `QUARTO_FILTER_PARAMS` blob for each run with the `when` key set to the
YAML boolean `true` (truthy means neither nil nor `false`; a string is truthy) and crosses the format list with
the condition list. The classification test then resolves per format: every registry name appears in each format\'s resolved list,
in the excluded table for that format, or in a **group the assembly gates out for that format** (the seven
crossref names are out for the external-numbering formats and are deliberately not in `excluded`; read
literally, the shorter rule fails for them, verified by reading in round 2). An optional **`when`** (decision 65) limits an entry to renders where a parameter is truthy: the profile omits
`resource_refs_image` only for a single-file book (plan 08, row 9). `gate` records what an entry self-gates on;
`when` records when the profile omits it. A `required` name may never appear in `excluded`, with or without
`formats` or `when` (decision 48): dropping a required entry is a change to the repo\'s `required`
set, a contract change, not a ledger row. `evidence` and `run_id` stay in the ledger and are not embedded
in the profile, which loads at run time and must stay small.

## Test specification (first)

- [ ] **Identity (repo CI).** With no profile, the resolved list equals Q1\'s default list, generated from Q1\'s own
  `main.lua` at the pinned commit on each run (decision 46; plan 01 has the job), element for element: name (a duplicate display name such as the second "manuscript filtering" is kept through a
  separate display name), order, `traverser`, `flags` and plural-versus-single shape. Table identity cannot be
  asserted, because plan 05 builds the default list through the registry and every entry is built fresh. The output side of the claim
  (Q1\'s output on a corpus is unchanged) needs a Q1 binary, so plan 07a proves it. The default groups are transcribed
  from Q1 at the pinned commit: round 3\'s seam, transcribed at v1.11.6, lacks `pre-citation-title`,
  `finalize-section-ids` and the `astpipeline-process-definition-lists` spec at Q1\'s head, and Q1 then loses them with
  no error (92 entries against 94; verified in round 4 by dumping the list from Q1\'s own `main.lua` and from the
  seamed loader with a real Q1 params blob), which is why the expected list is generated. New entries use the
  `make = function() ... end` shape.
- [ ] **Spec shape (repo CI, decisions 54 and 56).** The loader\'s internal default-group call rejects a spec, or a
  member, with `filter` or `filters` (including `quarto_ast_pipeline_specs()`, also through the standalone
  materializer), failing through `fail_()` with a message naming the entry; `materialize()` keeps the fallback only
  for profile-made entries. Tests: a default-group spec with `filter =` fails the loader with the entry\'s name; a
  default member with no `make` fails the same way; a shim entry with a built `filter` still loads; a profile calling `add_segment("pre", ...)` or
  `add_segment("extra", ...)` (decision 64), registering a `members` bundle, or touching
  the registry after `register` returns fails; and the identity job
  fails on spike item 7\'s import result (the v1.11.6 seam plus the real import to the base, where
  `astpipeline-process-definition-lists` landed as `filter = _quarto.modules.definitionlist.definition_list_filter()`),
  then passes once that entry is rewritten with `make`.
- [ ] **Identity (q2 CI).** q2\'s profile resolves to today\'s chain element for element (the
  shim between init and normalize), and the replay oracle (plan 04) shows identical output.
- [ ] **Classification (q2 CI, decision 47).** Every registry name with `origin = "default"` appears in a list or in an `excluded` table with a reason (profile-made names, the shim, are checked only by presence in the resolved list); an unclassified name fails hard (decision 14); mutation-check with a dummy entry. The
  check runs on the profile\'s list and excluded table, per format (a `formats` entry applies only to
  the formats it names; a group the assembly gates out for a format counts as classified only when the mode
  licenses the omission, that is `mode.crossref_numbering ~= "internal"` for the crossref group, the value the
  assembly itself reads: checked on the dumped registry, omitting the crossref group on epub and typst without
  that mode passed the rule as first written, so the rule must read the mode), the list is resolved once with no condition and once per `when` condition in the table, and each name the
  profile omits under a condition must match an entry for it (mutation-check: drop row 9\'s `when` entry and the
  single-file-book resolution fails; decision 65); a required name that is missing fails, and a required name in
  `excluded` fails, for any `formats` value (decision 48; mutation-check it
  with `init-quarto-custom-meta-init` excluded for epub, which otherwise passes here and fails only in the loader at
  render time). The test needs a dump hook in the loader (luaunit cannot load `main.lua`).
- [ ] **Unknown, duplicate and empty names fail** with a clear message through `assert(false, ...)`.
- [ ] **Shadowing.** A `modules/quarto-host-profile.lua` file in the working directory is ignored by the
  explicit-path loader; an absent profile leaves `package.path` unchanged. The stray file goes in the
  recording\'s `fs/` directory (`fs/modules/quarto-host-profile.lua`), because the replay tool runs pandoc with
  its working directory at `/tmp/q2-pandoc-replay/<name>`; a stray file in the harness\'s own directory passes
  vacuously (verified 2026-11-30, with a mutation that loads the profile by `require` and then loads the stray).
- [ ] **WASM gate.** `recordingParity.wasm.test.ts` and `goldenParity.wasm.test.ts` read the **live** embedded
  tree through `wasm.get_pandoc_share_tree()` (`recordingParity.wasm.test.ts:58`, `goldenParity.wasm.test.ts:61`;
  verified in round 4) and re-render each document through Rust, so they load the profile on every run as soon as
  it is embedded, with no swap on the TypeScript side. The stored recording trees are read by
  `pandocHost.wasm.test.ts` and `pandocLoader.wasm.test.ts` through `loadRecording` (`pandocRecordings.ts:92`),
  which builds the tree from `share/<id>.manifest.json`; that lists files by name, so a new file is invisible to
  it. Swap a tree there by walking the directory (the analogue of plan 04\'s `--share-dir`; verified 2026-11-30),
  and do **not** recapture: the recordings stay at the baseline (decision 16). The new test extends one of these
  existing wasm tests instead of adding a probe: it covers the absent-profile default list and the loader\'s
  failure messages. Running the gate costs a nightly `build:wasm` (estimated 15 to 30 minutes and several GB;
  not run in round 4). (A scratch prototype with a stub profile ran 59 of 59 wasm tests,
  verified 2026-11-24, and the listing-based loader replayed one recording under pandoc.wasm byte-identical
  to the native baseline, verified in round 2; the real loader and the `quarto-host-profile` file name do
  not exist yet.) A broken hub-client is expensive, so this gates the
  push.
- [ ] **Silent fallback.** Request construction fails when the embedded share tree lacks the profile. The
  test checks the logical path in `share_tree_entries()` after the `filter-host` directory is merged in
  (decision 10), so it cannot pass against the repo trees alone. `share_tree_entries()` is a `OnceLock` static
  and the embedded tree cannot be changed in a test, so write the check as a function over an entries slice
  (`assert_host_profile_present(&[ShareEntry])`), call it where the request reads `share_tree_version()`
  (`pandoc_write.rs`, about line 1331), and test it with a synthetic slice, plus one render through
  `render_document_to_file` that shows it runs. Without a profile a Typst render exits 0 with changed output
  (verified again in round 4).
- [ ] **Loader failures reach the user as Q-20-3.** A profile with a syntax error, one that returns `5`, one that
  raises and one with `api_version = 99` each make pandoc exit 83 with
  `Error running filter '.../main.lua': ...quarto-host-profile: <message>`; feeding that stderr to
  `classify_pandoc_completion` gives Q-20-3 with the message kept (verified in round 4 with round 3\'s loader and a
  scratch Rust test). No new error code is needed.
- [ ] **Marker mapping.** The q2 mapping-file test above, with its mutation check.
- [ ] **Contract.** The schema keys match `CONTRACT.md` both ways; shared code reads modes and
  services only through one accessor (a static scan finds only literal names in the schema); the
  direction-2 guard passes in both CIs; q2\'s profile keys are a subset of the schema and `api_version`
  is equal.
- [ ] **Excluded entries.** Every `inert` excluded entry whose gate is a `param` has a Rust test that
  builds the params blob for each corpus format and asserts the gate key is absent (a front-end change that
  starts emitting it fails and forces a decision); an entry gated by a `flag` is computed in Lua from the
  AST (`normalize/flags.lua`) and is not in the blob, so its test renders a fixture through the trace and
  asserts the flag stays false; a `pending` entry has an expected-failure golden that flips when
  the feature lands. Mutation-check with a dummy entry.
- [ ] **Controls.** These pass against Q1\'s current `main.lua` and are meaningful only after the seam: no-profile
  default list, entry-point markers in position, the ordering rows and packaging. State each as "green before, must
  stay green"; they are not fail-first. The shadowing test\'s fail-first form is its mutation (a `require`-based
  loader), because nothing loads a profile before the loader exists.
- [ ] **Loader.** No profile runs the default list; a profile with an unknown mode, a bad value, a
  duplicate registration or a wrong `api_version` fails; a profile that exists but raises (through
  `assert(false, ...)`, never `error`, which does not raise under Q1\'s override) or cannot be read
  propagates the error; the log line names the profile; a profile that omits or reorders a `required`
  entry fails the loader assertion.
- [ ] **Ordering.** The shim precedes `normalize`; `flags` precedes the gated entries; the crossref
  initialization precedes its users; the six marker-pair entries are present in every TeX-family
  list. The table also carries the writer-reader pairs that a profile can break without crashing
  (verified by grep and mutation, 2026-11-30): `parse_extended_nodes` (member of
  `normalize-combined-1`) with `post-render_extended_nodes` (dropping the first changed 15 of 80 outputs with exit 0),
  and the `flags.*` writers with their gated readers: `normalize/astpipeline.lua:165` (`has_tables`, reader
  `pre-scope-resolution`; dropping the writer changed 4 of 80), `customnodes/content-hidden.lua:103`
  (`has_conditional_content`, written inside `parse_extended_nodes`, readers `pre-combined-hidden/*` and
  `pre-llms-conditional-content`) and `quarto-pre/shortcodes-handlers.lua:102` (writer `pre-shortcodes-filter`,
  which never runs in q2, so its reader is unreachable). `crossref/custom.lua:21` (`has_custom_crossrefs`) has
  no reader anywhere, so it gets no row. Generate the table from the `flags.<name> =` writers mapped to registry
  names and skip flags without readers. The check is a machine-read
  provides-and-needs row per pair, not prose.
- [ ] **Entry-point markers** stay present and in position in Q1\'s list; q2\'s empty entry points
  are handled as today.
- [ ] **Packaging.** The inlined bundle, built with Q1\'s own `buildFilter`, still compiles under the
  200-local limit (the `luac -p` bundle check) and the seam\'s locals are recorded before and after.
- [ ] Update the marker-count and shim-position tests (`test_shim_group_shape_and_patch_markers`,
  `test_route_n_requires_post_init_position`) to the new structure in the same commit; the second
  edits the contract\'s segment layout (`modules/profile_contract.lua`), not `main.lua`\'s list and not a profile,
  because a profile cannot place the shim anywhere but between `init` and `normalize` (decision 35); keep a second
  test for the orderings a profile can break (`flags`, the pairs). Verified: swapping shim and `init` in the layout
  fails pandoc in `common/options.lua:15` on the crossrefs fixture.

## Checklist

- [ ] Run the spike items first (epic): the 2026-11-24 prototype settled shim-through-the-helper output
  identity, mode timing and `main.lua` loading an adjacent file under wasm (details in the epic\'s spike
  list) and, on 2026-11-30, the seam\'s locals with Q1\'s real `buildFilter` (25 spare without the seam, 33 with it
  in the real `prepare-dist` chunk); still open: the shim\'s Rust tests against the loaded shim and the lazy shortcode
  filter.
- [ ] Write the tests above against the current `main.lua` so they fail first (the controls below excepted), including the loader-failure tests,
  the spec-shape rejection (decision 54) and the silent-fallback request check. The repo-CI identity test fails first
  on "dump file absent", because nothing writes the dump yet.
- [ ] On plan 05\'s registry skeleton (decision 55), implement profile discovery, the `register` facade and the
  sealing (decision 56), `assembly`, modes and services, with Q1\'s list as the default,
  including the `required` set and its loader assertion, the listing-based presence test, the `formats` and `when`
  fields of the excluded schema (decision 65), and the dump hook\'s additions (plan 05 lands the hook and owns the schema, "Schemas": plan 03 adds `modes`, `required`, `excluded` and the `origin = "profile"` rows), the schema the Rust classification test reads.
- [ ] Write the bootstrap ledger (decision 42): `crates/quarto-core/filter-host/ledger.jsonl` (decision 53) with one `kept` row per registry name,
  and extend the ledger schema (plan 06) with `gate`, `owner`, `revisit` and `formats`, which the `excluded`
  schema needs and the ledger could not yet produce. A registry name is an entry or a bundle member
  (`entry/member`): round 3\'s registry has 133 names, 75 entries and 58 members, so the ledger starts with 133
  rows (134 after decision 37\'s split of `resourceRefs()`), not 93 (verified in round 4 from the registry dump;
  93 counts default-list entries, plural and duplicate entries included). Each bootstrap row carries `verdict:
  "kept"`, `reason: "bootstrap: runs today"`, `corpus_id: "bootstrap"`, plan 00\'s `baseline_share_tree_id`,
  `reach: null` (unmeasured) and null `tier`, `needs_rust`, `run_id`, `side` and `evidence`; the evidence rule for
  `kept` (plan 06) applies only to rows from a real corpus, and any later row for a name supersedes its bootstrap
  row.
- [ ] Add the generator for the profile\'s `excluded` table (an xtask beside `gen_math_spec.rs`, with a
  `--check` mode that the drift test runs), reading the bootstrap ledger; with every row `kept` the generated
  table starts empty (a thin `gen-excluded` with three unit tests produced `return {}` in round 4). The ledger is
  append-only and the generator takes the last row per name, so it reads only rows whose `corpus_id` is the latest corpus (or `bootstrap`, for a name no real corpus has
  judged yet); otherwise a `removed` row from an older corpus can mask a newer `kept`.
- [ ] Write q2\'s profile and move the shim, probe and q2-only callers into `filter-host`.
- [ ] The drop-member test moved from plan 05 (decision 63): with a throwaway profile through the replay tool\'s
  `--share-dir`, omitting `resource_refs_image` on plan 04\'s single-file-book recording leaves `file_metadata()`
  and `resource_refs_raw` running; a control that keeps both members shows the double anchoring.
- [ ] Write `CONTRACT.md`, the schema and the lock file, and the direction-2 guards for both CIs.
- [ ] Land in the shared repo; pull the subtree into q2 (plan 02 mechanism); run the q2 gates:
  `cargo clippy -p quarto-core -p xtask --all-targets -- -D warnings`, `cargo nextest run -p quarto-core`, and the
  WASM gate (`cd hub-client && npm run build:wasm && npm run test:wasm`; the `pretest` step downloads pandoc.wasm, so
  it needs the network). Because the plan extends `hub-client/src/pandoc/*.wasm.test.ts`, also run `npm run build:all`
  and add the changelog entry in the two-commit workflow. Record `git rev-parse HEAD` (q2) and the repo tip SHA here
  (decision 61).
- [ ] The shim\'s Rust tests against a loaded shim: after the shim moves to `filter-host`, run `cargo nextest run
  -p quarto-core -E 'binary(integration) & test(pandoc_shim::)'` with the profile loading the shim through the
  explicit-path helper (plan 02 runs these earlier, but on the carry\'s `import`, not the loader).
- [ ] Record the local-variable count before and after (25 spare and 33 spare, measured 2026-11-30; re-measure
  at the real head).
- [ ] **Q1 differential (ruled 2026-11-30, decision 40).** When this plan is done, re-run the 07a-0 differential
  (`scripts/q1-differential`: a real Q1 dev tree, before and after, typst, docx, latex, html, epub, pptx and gfm
  plus a book), widened to revealjs, JATS and one extension, and record the result in this plan; every
  difference is on the allow-list. About a minute per tree. It is the only check that can see construction-order
  and key-order dependence, which the replay corpus cannot.

## Open design questions

None. The assembly schema was ruled on 2026-11-24, the ledger bootstrap on 2026-11-30 (decision 42), and the rule
that a `required` name may never appear in `excluded` on 2026-12-01 (decision 48).

Settled earlier. The three this plan carried were ruled on 2026-11-24 and are written into the design above:
infrastructure entries become a `required` set, plural `filters=` entries are atomic (plan 05), and the
profile\'s presence is tested by listing `modules/`.
