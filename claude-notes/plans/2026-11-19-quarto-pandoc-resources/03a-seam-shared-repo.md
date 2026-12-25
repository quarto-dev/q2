---
title: '03a - Registry and profile seam, shared repo side'
date: 2026-12-01
description: 'Publishes every filter entry in a registry and adds one generic seam, a host profile found at a fixed path next to main.lua, through which a host composes the filter list, selects modes and supplies services; the shared-repo half, with the contract. Q1 runs unchanged without a profile.'
status: done
id: "3a"
depends-on: ["5", "1c"]
files:
  # in the quarto-pandoc-resources repo; the registry module is not named yet
  - CONTRACT.md
  - filters/main.lua
  - filters/modules/filter_loader.lua
  - filters/modules/import_all.lua
  - filters/modules/profile_contract.lua
  - filters/modules/profile_contract.lock
  - scripts/gen-host-lock
  - .github/workflows/ci.yml
  - tests/unit-lua/
  # in q2
  - claude-notes/plans/2026-11-19-quarto-pandoc-resources/09-evidence/permissions.md
  - claude-notes/plans/2026-11-19-quarto-pandoc-resources/09-evidence/linux-recapture.md
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** `quarto-pandoc-resources` (CONTRACT.md, the schema, the loader, the registry and the repo CI)
**Starts when done:** [05 declarative bundles](05-bundle-splitting.md) (the registry skeleton, decision 55), [01c identity job](01c-identity-job.md) (the repo identity job and the Q1 params blobs)
**Blocks:** [03b](03b-seam-q2-side.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

**Terms in this header.** The `register` facade, sealing, `assembly`, modes and services are defined under "The contract"; the `required` set under "Required entries"; the *excluded table* and the ledger are plan 03b\'s ("Excluded entries" here gives the representation); the *dump* is the `QUARTO_HOST_DUMP` file plan 05 introduces; *direction-2 guards* are defined under "The contract"; the *lock file* records the schema and `api_version` the contract checks.

The seam is split across two plans because it spans two repositories. This plan is the shared-repo half; [plan 03b](03b-seam-q2-side.md) pulls it into q2 and writes q2\'s profile, the excluded table, the ledger and the q2-side tests.

## Depends on

- [5](05-bundle-splitting.md): the registry skeleton, the loader schemas and the `QUARTO_HOST_DUMP` hook.
- [1c](01c-identity-job.md): the repo identity job and the Q1 params blobs.

## Done when

profile discovery, the `register` facade and sealing, `assembly`, modes, services, the `required` set and its loader assertion, and the dump additions are in the shared repo with every repo-side test below green in the repo\'s CI; `CONTRACT.md`, the schema and the lock file exist with the direction-2 guards passing; the repo tip SHA is recorded here (decision 61).

Dependents rely on: plan [3b](03b-seam-q2-side.md), the shared-repo loader, contract and profile discovery; plan [9](09-gates-and-first-push.md), the shared-repo seam with its recorded tip SHA.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 9: A host profile, discovered by presence at a fixed path.
- 14: Unclassified entries do not run.
- 29: The profile\'s `excluded` table is generated one way from plan 06\'s ledger.
- 46: The Q1 default-list identity check compares against a list generated from Q1 itself.
- 52: A Typst partial the repo adds is a declared Q1 change, enforced in CI.
- 54: The registry rejects `filter` and `filters` on a default-group spec.
- 55: Plan 05 lands the registry skeleton; plan 03 adds the profile.
- 56: A profile registers through a facade, into the shim only.
- 61: Gate evidence is bound to commits.
- 74: The ledger derives the `excluded` status; "latest corpus" is file order.
- 75: A whole-bundle removal is one parent row with `members_removed`.
- 88: The generated `excluded` table is a sibling file.
- 97: Contract skew is loud.
- 106: The contract carries the construction order.
- 107: The marker-pair count is a repo test.
- 113: `CONTRACT.md` gets a Contributing section.
- 128: Each plan that changes the shared repo lands on `main`, then rebases the carry.
- 134: The lock file holds `{api_version, schema_sha256}`.
- 136: Process gaps in plans 01b, 02a, 02b and 03a.
- 145: The documents the epic leaves behind stand without the epic.
- 160: The lock file is `filters/modules/profile_contract.lock`.
- 164: Everything that landed on q2 main before the epic lands goes into the shared repo, and Q1 picks it up through the repo. None of it is assumed Q1-safe: each q2-originated change has its own patch-catalog row (plan 08a) with a Q1-safety analysis. The `param()` reads those rows add (rows 15 to 20) must be picked up by this plan's param table and schema.
- 165: The TeX family (latex and beamer) joins the oracle. The TeX marker table below must agree with the behavior of patch rows 16 and 18.
- 166: q2 embeds the trees through the `quarto-resources` crate. This plan has no q2 embedding step; it only changes the shared repo.

## Overview

Q1\'s `main.lua` has three layers: imports define factory functions (`shortcodes_filter()`,
`code_annotations()`, ...); local group tables (`quarto_init_filters`, `quarto_pandoc_shim_filters`
(q2\'s patch), `quarto_normalize_filters`, `quarto_pre_filters`, `quarto_crossref_filters`,
`quarto_layout_filters`, `quarto_post_filters`, `quarto_finalize_filters`) bind those factories to
entries of the form `{name, filter, flags, traverser}`; and about 55 lines at the bottom
(`main.lua` lines 731-784 of the carried tree, which includes q2\'s shim patch; re-check after plan 00)
concatenate the groups into `quarto_filter_list` and call `run_as_extended_ast`. Only the third layer
needs to differ between hosts. Today q2 changes behavior through gate parameters (the decision hides
inside each filter) and through patches spliced into that third layer.

The design publishes every named entry, and with plan 05 every bundle member, in a registry, and
lets a **host profile** compose the list. Q1 has no profile and its list is today\'s list. Because a
profile names what runs, a filter that Q1 adds in a future release does not run in q2 until someone
classifies it: q2\'s test requires every registry name to appear in the profile\'s list or its
excluded table, and an unclassified name fails hard (decision 14). The excluded table is the sibling file `modules/quarto-host-excluded.lua`, which plan 03b generates beside the profile (decision 88); `CONTRACT.md` names it as the profile\'s companion file.

## Spike background

Counts of recordings or outputs in this plan (80 and 103, for example) come from scratch runs on a larger scratch corpus than the
committed 24 recordings. They are history, not assertions: no command reproduces them from a clone.

A throwaway spike (branch `spike/filter-registry`, commit `58f53899e`) proved that a registry plus an assembly list reproduces
Q1\'s list, and that q2\'s 24 recordings replay byte-equal with it; the record is [the registry spike
note](research-registry-spike.md). The carried tree\'s default list has **93** entries. Q1\'s own `main.lua` at the base builds 94
top-level entries for each of typst, html, docx and latex (verified, by dumping the list), against 90 at v1.11.6.

## Design

Items marked inferred are not yet tested; the spike (epic) tests them first.

**Discovery by presence at a fixed path, no parameter.** `main.lua` looks for `modules/quarto-host-profile.lua` in the directory
of `PANDOC_SCRIPT_FILE`: it lists `modules/` and, when the name appears, runs `io.open`, `loadfile` and `pcall` on the file
(decision 9, below). An absent file means no profile and Q1 runs its current concatenation unchanged (no new file, no behavior
change, and the seam is upstreamable as behavior-neutral). A file that exists but cannot be read, loaded or run is an error,
raised with `assert(false, ...)`. The loader logs which profile it used. No parameter is added, so `QUARTO_FILTER_PARAMS` is
unchanged, the standalone consumers are unaffected, and the four recorded-request tests need no scrub.

Why not `pcall(require, ...)` (verified): `init.lua:257` **appends** `filters/?.lua` to `package.path`, after `./?.lua` and
`./?/init.lua`, so a stray `./modules/quarto-profile.lua` in pandoc\'s working directory wins (a scratch run with pandoc 3.13
printed "true cwd"). q2\'s native runs use the q2 process working directory (`execute_with` passes `None` to `execute_in` in
`pandoc_write.rs`, and `current_dir` is set only for `Some`) and Q1\'s is the document directory, so a stray
file would make Q1 load a "profile" and break "Q1 unchanged". The missing-module error text can be matched but hides the
shadowing, and the `init.lua:286-307` require wrapper restores `package.path` only on success, so a failed `pcall(require, ...)`,
which is Q1\'s normal path, leaves it extended (verified, native and pandoc.wasm: 438 to 568 and 260 to 301 characters). The
explicit-path loader needs no `package.path`, matches no error text, and works in dev and packaged mode because `modules/` is
copied verbatim. The loader primitives were probed under the pinned pandoc.wasm 3.13 and natively with identical results:
`PANDOC_SCRIPT_FILE` gives the share-tree `filters/` path, `io.open` reads a file there and returns `nil` plus "No such file or
directory" for an absent one, and `loadfile` plus running the chunk work. The error number differs, though: `io.open` of an absent
file returns errno 2 natively and 44 under pandoc.wasm (verified), so a loader must not test the number, and a loader that treats
every `io.open` failure as "absent" would also swallow "Permission denied" (errno 13, native) and silently run the unshimmed list.
Presence by directory listing (`pandoc.system.list_directory` returned the same 28 names natively and under wasm) is **the rule**
(decision 9): the loader lists `modules/` and treats the profile as present when its file name appears; once present, `io.open`,
`loadfile` and `pcall` failures are errors, never "absent". The shim loads through the same helper. Three loader details (verified
natively and under pandoc.wasm 3.13): the listing call is **not** wrapped in `pcall`, because a missing, unreadable or
non-directory `modules/` raises the same text on both hosts, a missing `modules/` cannot reach the loader anyway (`main.lua:15`
has already loaded `modules/import_all.lua`), and a `pcall` would bring back error-text matching, which decision 9 exists to
avoid; the name comparison is **lower-cased**, because the pandoc.wasm file system is case-sensitive while an APFS or NTFS
checkout is not, so a stray `Quarto-Host-Profile.lua` then fails loudly at `io.open` on one host instead of being "absent" on the
other (inferred for Windows); and the loader\'s own variables live in the `do ... end` block that also holds the resolver.
Measured with Q1\'s real `buildFilter` at `cda410214`, where `main.lua` is the same as at the pin (verified): `main.lua` has 25 spare locals as it stands and **33** with the
seam, which replaces the group tables by one local, so the seam frees 8 and costs none. The loader runs before the group tables
are built, because every `filter = x()` constructor runs at load and some read modes (spike item 4). The registry code sits in a
`do ... end` block, which costs no main-chunk locals (verified with the replica of `buildFilter`, 25 spare; 33 with the seam,
verified with the real one); the count is recorded before and after (checklist).

**The module is named `quarto-host-profile`.** Q1 already has `param("quarto_profile")` for project
profiles (`customnodes/content-hidden.lua:12,134`; verified), so the name differs on purpose.

**The profile returns six things** (the contract\'s `profile_keys`; the loader rejects any other key).

```lua
-- modules/quarto-host-profile.lua (illustrative, q2's filter-host)
return {
  api_version = 1,
  register = function(host) end,       -- add entries and the shim segment
  excluded = {},                        -- generated by gen-excluded (plan 03b; see "Excluded entries (representation)" in this plan)
  assembly = function(ctx) return {} end, -- ordered segments naming entries and bundle members
  modes = { crossref_numbering = "external" },   -- validated enums
  services = { inline_css = function(html) return html end },
}
```

- **`assembly(ctx)`** returns the ordered list as named segments. **`ctx`** is `{ mode = <validated modes>, format =
  _quarto.format, FORMAT = FORMAT, param = param }` (it has no `groups`, which nothing defines, and no `registry`, which would
  hand `assembly()` the live registry and its `specs`; q2\'s assembly reads only `ctx.mode` and `ctx.param`). No new predicate
  shape is needed: `_quarto.format` (`pandoc/datadir/_format.lua`, loaded before `main.lua`) already has `isLatexOutput` and the
  rest (verified). It runs per render. **One branching function built from named segments, not per-format lists** (about eight
  copies of a roughly 90-name list would drift). The only format-dependent decisions in `main.lua` are the crossref group gate and
  the external/LaTeX/Typst fail-fast (the `assign_crossref_numbers` guard and the group gate in `main.lua`; verified, cited by
  name because line numbers move at every refresh); everything else self-gates inside filters (about 202 `_quarto.format.is*` call
  sites; the 16 `post-render-*` constructors return `{}` on a mismatch). Leave those entries in the list and let them self-gate
  until plans 06a and 06b prove them inert per format. The crossref group is out for the formats that Rust marks
  `crossref-numbering = external` (docx, pptx, odt, gfm, **and** s5, dzslides, slidy, slideous: `insert_crossref_numbering_mode` in `params.rs`) and in for
  typst, epub and the TeX family. Document-level inputs also feed it: row 9 needs `param("single-file-book")`. **The loader owns
  the user-filter entry-point markers** (`pre-ast`, `post-ast`, `pre-quarto`, `post-quarto`, `pre-render`, `post-render`,
  `pre-finalize`, `post-finalize`): the profile returns segments (schema below), and the loader inserts the markers at the fixed
  segment boundaries. Otherwise a profile that omits a marker silently re-routes user filters, because the injector inserts before
  the named marker and falls back to `pre-quarto` with a warning (`ast/emulatedfilter.lua:39-79`; verified). Q1\'s `post-quarto`
  marker is also a real filter (`file_metadata()`); it must stay. q2\'s default entry points are empty, but q2 forwards entry
  points for post-bucket Lua and JSON user filters (the `entry_points` construction in `pandoc_write.rs` and the `quarto-filters` entry-point forwarding in `params.rs`; verified), so the loader
  handles both.
- **The assembly schema: named segments that mirror Q1\'s group tables.** Q1\'s `main.lua` builds its list by concatenating seven
  group tables between eight user-filter markers (verified in the carried tree, from `quarto_filter_list` onward). A segment is
  one of those groups, and the order is Q1\'s:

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
  `shim` (decision 56: `add_entry(spec)` always targets `shim`, and `add_segment("shim", specs)` is the only segment
  call) and both record `origin = "profile"` (plan 05, "Schemas"); a profile-made entry may hand over a built `filter`; a
  `members` bundle is rejected, as is an entry for a default segment. A duplicate name fails. It cannot replace an
  entry or add a member to a bundle (plan 05 gives members no replacement). The loader sets `registry.sealed = true`
  when `register` returns, and every mutator asserts it; a test keeps a facade closure alive past `register` and
  calls it afterwards.
- **`modes`** are static, validated enums that the shared code reads when it needs to behave
  differently inside a filter that still runs. A mode is an enum of two or three values chosen by
  the host, and its meaning lives in shared code. The loader rejects unknown mode names and values.
  Defined today: `crossref_numbering` (`internal`, `external`, `off`). There is no citation mode:
  the per-occurrence citeproc patch (plan 08a, row 11) lands unguarded only if its catalog row's Q1-safety analysis
  (decision 164) shows a Q1 `.typ` difference that the user declares; otherwise it needs a guard. **Subfloat parentage is not a mode** (verified): no shared reader reads a
  `subfloat_parents` value; readers read `float.parent_id` unconditionally, and
  `crossref-preprocess-floats` is its only writer and sits in the crossref group, which does not run
  for external-numbering formats. It is an assembly and shim question: the "filters" choice for those
  formats means the profile includes that one entry outside the group, and a future Rust parent model supplies `parent_id` from the shim. That choice does not fit today\'s rules: a
profile cannot move a name to another segment (the assembly rule above) or add one to a default segment (decision
56), so it needs a repo-defined segment for that entry, a contract change made with the subfloat work. The modes list is otherwise complete for what the patches need
  (verified: a diff of q2\'s tree against v1.11.6 and a grep of `param(` in Q1, which has 117 lines in
  59 files; the carried tree has 130 in 65 after the q2 changes that landed on main, the new file being `quarto-post/latex.lua`; recount after plan 00).
- **`services`** are functions for operations the shared code cannot do or does differently: `inline_css` (Q1\'s default shells
  out to `juice`). Each service has a default in the shared repo (`inline_css` defaults to Q1\'s `juice` shell-out), so no profile
  is needed to run Q1. The accessor (`_quarto.host`, with `mode(name)` and `service(name)`) and a defaults table live in a module
  that `import_all.lua` loads, and the loader only fills it, because standalone consumers (`crossref/crossref.lua`,
  `quarto-init.lua`, `qmd-reader.lua`) never load the loader and `quarto_ast_pipeline()` also runs there. Before the loader has
  filled it, `mode()` falls back to the no-profile derivation below and `service()` to the defaults table; neither fails (defining
  `_quarto.host` inside the loader would leave it nil in those consumers).
- **`api_version` and unknown keys**: the loader checks `api_version` and fails on a mismatch, and it fails on an unknown top-level profile key or an unknown field in an `excluded` row with `quarto-host-profile: unknown key '<k>' (the profile is ahead of this repo's schema; in q2 run cargo xtask pull-pandoc-resources pull --from <the repo's URL> --ref <newer v* tag>)` (decision 97). Because additive fields do not bump `api_version`, this is what makes a q2 profile that uses `when` or `formats` fail loudly against a repo that predates them, instead of being ignored.

The profile\'s identity (its `api_version`, its modes and the repo commit) goes into the request manifest
of plan 04a\'s trace commit, so a replay or a leave-one-out run can say which profile produced a result.

**The shared repo has one seam and no q2 names.** The shim, its probe, q2\'s services and q2\'s list live in
`crates/quarto-core/filter-host/filters/...` (plan 02a). The repo\'s own CI runs only Q1\'s default list,
which needs no shim, so no stub or skip is needed.

**The crossref numbering mode, in full.** One tri-state replaces a user-facing parameter, two
predicates and a fail-fast guard. `assign_crossref_numbers()` is `internal`; `crossref_present()` is
anything but `off`. With no profile the mode derives from Q1\'s `enable-crossref`, exactly as today: the no-profile loader sets `host.modes.crossref_numbering = param("enable-crossref", true) and "internal" or "off"` (the contract\'s static `default = "internal"` would make the dump\'s `modes` lie when `enable-crossref` is false).
q2\'s profile derives it from the q2-private `crossref-numbering` parameter that Rust already emits
per format (`insert_crossref_numbering_mode` in `params.rs`), and its assembly includes or excludes the crossref group. The
fail-fast guard for `external` with LaTeX or Typst leaves the shared `main.lua`: only q2\'s profile
can choose `external`, and it never does for TeX, so the guard becomes an assertion in the profile. A q2 test (plan 03b)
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
- The TeX marker pairs and the TeX params are q2-side (a q2-owned mapping file and a Rust test); they are in [plan 03b](03b-seam-q2-side.md). With the TeX family in the oracle (decision 165), the marker table must also cover the markers that patch rows 16 (margin-table wrap for the longtable fix-up) and 18 (callout titles in `quarto-post/latex.lua`) emit or depend on, and compare them with the markers `crates/quarto-core/src/tex_fixup` consumes. Plan 03b owns that comparison; this plan only records the dependency.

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

1. **Repo to host:** `api_version`, `register`, `assembly`, `modes`, `services` and the construction order. The construction order (init, normalize, pre, post, finalize, layout, crossref, the order of Q1\'s table definitions in `main.lua`) differs from the assembly order (init, normalize, pre, crossref, layout, post, finalize), and plan 05 relies on it; `CONTRACT.md` and `profile_contract.lua` (`construction_order`) state both, and a luaunit test generates the construction order from Q1\'s own `main.lua` at the pin and fails when it differs from the schema (decision 106).
2. **Host to Q1 internals:** `filter-host` calls into Q1 code. Seven globals have guarded arities
   (`ROUTE_N_GLOBAL_ARITY` in `crates/quarto-core/tests/integration/pandoc_shim.rs`: `refPrefix`, `refNumberOption`,
   `subrefNumber`, `refHyperlink`, `refDelim`, `crossrefOption`, `nbspString`). The closed PR\'s
   "eight sanctioned globals" has an eighth, `renderEquation` (arity 4, called at
   `route_equation` in `quarto2-shim.lua`, which now also passes `alt`), which is **not** in the guarded table (verified), so the guard has a gap that
   the work closes. Also depended on: `_quarto.ast.add_handler`, `_quarto.format.isTypstOutput`, the
   `by_ast_name` and `custom_node_schema` shapes (`Q1_SLOT_MAPPING`) and the Route-R and Route-N node
   names. The only guard today is `test_arity_table_is_pinned` (same file), which fires on a q2
   pin bump, not on a repo change.

   **Analysis item (no ruling taken): the shim's newer reads of Q1 internals.** The shim reads or writes
   more Q1 state than the list above: `crossref.index.entries` through `indexAddEntry` and
   `crossref.categories.by_ref_type` (`route_proof`, `route_crossref_resolved_ref`), `crossref.using_theorems`,
   `crossref.maxHeading`, `order.chapter` (read by the patched `crossref/format.lua`, patch row 15) and
   `_quarto.modules.crossref_numbering.assign_crossref_numbers()` (`route_proof`), plus `renderEquation`'s
   `alt` argument. None is in the guarded set. The analysis decides, per item, whether it joins the
   direction-2 guards (existence check in the repo CI, arity or shape pin in q2) or is covered by the patch
   row's own test. The `assign_crossref_numbers()` call also conflicts with the rule that shared code
   reads modes only through one accessor. Ruled (decision 167): the shim switches to `_quarto.host.mode("crossref_numbering")` and the scan covers it; the alternative (keep the module call and exempt `filter-host`) was rejected.

**Decided:** a repo-root `CONTRACT.md` plus a machine-readable schema,
`filters/modules/profile_contract.lua` (`api_version`, modes with allowed values and defaults,
services with signatures and defaults, the entry-point markers). The author of a seam change bumps
`api_version` in the same commit; only a breaking change bumps (an additive change with a default
does not). The lock file, `filters/modules/profile_contract.lock` (JSON; decision 160), holds `{api_version, schema_sha256}`; the schema, including the param table and the required set, is inside the hashed text (the whole of `profile_contract.lua`, after CRLF normalization; `scripts/gen-host-lock` writes both the table and the hash), so a schema edit without a lock edit fails CI (decision 134).
`CONTRACT.md` also has a section "Q1 internals a host may rely on" (direction 2), the Q1 parameters the host supplies (68 distinct literal `param("...")` keys by grep, including prefix families; plan 06b\'s parse counted 75 once `param(kFoo)` constant reads resolve; both figures predate the q2 changes that landed on main and are re-measured after plan 00). Patch rows 15 to 20 (decision 164) add reads that the scan must pick up: `param("language", {})` indexed by `"crossref-" .. ref .. "-title"` and `param("callout-" .. type .. "-title", ...)` in `quarto-post/latex.lua`. These are dynamic prefix families, which a literal scan cannot resolve, so the scan records them as families (`callout-*-title`, `crossref-*-title` under `language`). q2 supplies them through `insert_language_filter_params` in `params.rs` (top-level `toc-title-document`, `code-summary`, `callout-*`, `crossref-*`, `environment-*`), so they need no `unsupplied_params` entry. The schema carries them as a table (key, default, family), generated by a scan that also resolves `k*` constant reads (so it reaches the 75) and checked against the lock file in the repo CI, so a new `param()` key changes the lock file; q2 supplies a subset through `params.rs` and records the rest (decision 97), the template variables the host sets (`editorial-marks`, plan 08c row 14, which q2 sets on every Typst render), the docx icons (`formats/docx/*.png`, via
`params.rs:41-53`, a q2 asset outside the repo), the three-source share-tree split (repo trees,
`formats/docx`, `filter-host`) and the `@preview` Typst versions (`fontawesome:0.5.0`,
`marginalia:0.3.1`, `theorion:0.4.1`, unchanged across v1.11.6, v1.11.7 and v1.12.3).

**Repo-only Typst partials are a Q1 change (decision 52).** Q1 stages Typst partials from a fixed list (the partial list in
`format-typst.ts` (lines 139-145 at the pin)), and pandoc resolves every partial a template names when it
parses the template, so a partial referenced from `definitions.typ` (or another Typst template) that is not on Q1\'s list fails
every Q1 Typst render with exit 97. That list is the only place in Q1 that enumerates files the repo adds (a dummy module was
harmless; a dummy partial failed; `typst-gather` and `copy-typst-partials.ts` tolerated it). So `CONTRACT.md` says: a new
referenced Typst partial is a declared Q1 change. It goes on the declared-Q1-changes list, the repo file
`scripts/ci/q1-declared-partials.txt` (one partial name per line; created empty by plan 01b; it is not the differential allow-list
of plan 07.1), together with the one-line addition to Q1\'s partial list, and it does not land before Q1 carries that line. A repo
CI check (plan 01b) passes when every partial that the Typst templates reference is on Q1\'s list at the pinned commit or on the
declared list, and fails, naming the partial, otherwise; `editorial-marks.typ` is the first entry of the declared list (plan 08c
row 14). Once the pin moves to a Q1 commit that carries the line, the entry is deleted from the file.

**The direction-2 guards run in the repo\'s CI as well as in q2.** The repo\'s CI checks that every global
and arity the contract lists exists in the shared code (the check is host-neutral: it tests that public
globals exist), so a Q1-side rename fails in the repo, not at a later q2 pull. q2 keeps its own test (the
arity table, widened to cover `renderEquation`, and `PROFILE_API_RECORDED_AGAINST`, mirroring the arity
pin pattern) as a second check. Q1 precedent: `dev-docs/cross-project-dependencies.md` and
`.claude/rules/filters/{cross-project-consumers,filter-params}.md` (prose and a checklist; nothing
enforces them).

## Required entries

Some entries are setup: dropping one breaks others or silently disables them. Verified: `init-quarto-meta-init` sets
`quarto_global_state.active_filters`, which `normalize` reads at `main.lua:276-279` (dropping it crashes pandoc deep in
`options.lua:15` with no hint of the cause); `flags` fills the global `flags` table (dropping it disables every flag-gated entry
and changes no recorded output, so the corpus cannot see it). The registry carries a **`required` set**, held in a registry module
and not on the entry tables, because `coalesce_filters` copies only `filter`, `name` and `flags` for plural entries
(`runemulation.lua:168-173`) and would lose the tag. Initial set, each with a one-line reason and its reader:
`init-quarto-meta-init`, `init-quarto-custom-meta-init`, `normalize-capture-reader-state` and `flags`, **in Q1\'s default order**
(the order the loader checks; any other order fails every unmodified run, verified). A profile must still name them (decision 14
stands: nothing runs unless named); after resolving, the loader asserts that each required name is present exactly once and that
required names keep their default relative order. None of the four lives in the crossref group, so the group gate cannot affect
the assertion (verified); plural entries such as `flags` pass as one name, because the loader hands the original entry table
through (verified). The loader checks the order of the `required` array (in Q1\'s default order), and a luaunit test checks that
the array equals the default list\'s subsequence. The readers are wider than the one-line reasons say (verified by reading):
`init-quarto-meta-init` also configures `active_filters` (read at `main.lua:276-279`, `main.lua:491-502` and
`crossref/crossref.lua:154-157`), the includes and the crossref options; `flags` also writes `crossref.maxHeading`
(`normalize/flags.lua:28`, read by `crossref/format.lua`); `normalize-capture-reader-state` also deletes
`meta.quarto_pandoc_reader_opts`; and `init-quarto-custom-meta-init` has one reader, `get_meta` in
`customnodes/content-hidden.lua`, reached only from `pre-combined-hidden` (dropping it changed no output on 103 recordings). The
`crossref/crossref.lua:137` list also names `init-quarto-meta-init`, so the registry\'s duplicate check scopes to `main.lua`\'s
tables. `quarto_ast_pipeline()` members and `normalize` are not required; their fate belongs to plans 06a and 06b. Tests:
`required` is a third classification status; a luaunit test that every required name exists in Q1\'s default list; plan 06b\'s
leave-one-out skips required entries; a mutation check that dropping `flags` fails the loader assertion; plan 04b adds a fixture
that sets a flag-gated feature. `CONTRACT.md` and the schema list the required set (a lock-file edit).

## Excluded entries (representation)

```lua
excluded = {
  ["pre-llms-conditional-content"] = {
    status = "inert",            -- "inert" | "dropped"
    reason = "...",
        gate = { param = "llms-txt" },   -- or { flag = "..." }
    -- when = { param = "single-file-book" },  -- optional: excluded only when truthy (decision 29)

    owner = "gordon",
    revisit = "<plan or strand>",
  },
}
```

Entries awaiting a Tier 2 ruling (`excluded-pending` in the ledger) stay in the list and have no table row (decision 74); which
of them are excluded is the user\'s decision. The representation and its tests (below) are settled. **The table is generated, one
way, from the ledger** (schema below) by a small xtask: edits go to the ledger, the generated file carries a header saying so (it
names `crates/quarto-core/filter-host/ledger.jsonl` by relative path and carries no date, commit or machine datum, and the
generator iterates a `BTreeMap` in sorted order, never `serde_json::Value` order), and a drift test fails when the two disagree.
The schema gains an optional **`formats`** list (additive, so `api_version` does not bump): an entry excluded for typst and epub
only stays in the list for the other formats. `excluded[name]` is a single row, so one name carries either a `formats` list or a
`when`, not both (the one `when` case, row 9, has no `formats`). The Rust test builds a fresh `QUARTO_FILTER_PARAMS` blob for each
run with the `when` key set to the YAML boolean `true` (truthy means neither nil nor `false`; a string is truthy) and crosses the
format list with the condition list. The classification test then resolves per format: every registry name appears in each
format\'s resolved list, in the excluded table for that format, or in a **group the assembly gates out for that format** (the
seven crossref names are out for the external-numbering formats and are deliberately not in `excluded`; read literally, the
shorter rule fails for them, verified by reading). An optional **`when`** (decision 29) limits an entry to renders where a
parameter is truthy: the profile omits `resource_refs_image` only for a single-file book (plan 08b, row 9). `gate` records what an
entry self-gates on; `when` records when the profile omits it. A `required` name may never appear in `excluded`, with or without
`formats` or `when` (decision 29): dropping a required entry is a change to the repo\'s `required` set, a contract change, not a
ledger row. `evidence` and `run_id` stay in the ledger and are not embedded in the profile, which loads at run time and must stay
small. The mapping from ledger rows to `status`, `gate`, `owner`, `revisit`, `formats` and `when` is in plan
[03b](03b-seam-q2-side.md)\'s ledger schema (decisions 74 and 75).

## Test specification (first)

The q2-side tests (identity, classification, shadowing, WASM gate, silent fallback, Q-20-3, marker mapping, excluded entries and the marker-count updates) are in [plan 03b](03b-seam-q2-side.md); the repo-side tests are here.

- [x] **Identity (repo CI).** With no profile, the resolved list equals Q1\'s default list, generated from Q1\'s own `main.lua` at
  the pinned commit on each run (decision 46; plan 01c has the job), element for element: name (a duplicate display name such as
  the second "manuscript filtering" is kept through a separate display name), order, `traverser`, `flags` and plural-versus-single
  shape. Table identity cannot be asserted, because plan 05 builds the default list through the registry and every entry is built
  fresh. The output side of the claim (Q1\'s output on a corpus is unchanged) needs a Q1 binary, so plan 07.2 proves it. The
  default groups are transcribed from Q1 at the pinned commit, because a seam transcribed at v1.11.6 lacks `pre-citation-title`,
  `finalize-section-ids` and the `astpipeline-process-definition-lists` spec at Q1\'s head, and Q1 then loses them with no error
  (92 entries against 94; verified by dumping the list from Q1\'s own `main.lua` and from the seamed loader with a real Q1 params
  blob); this is why the expected list is generated. New entries use the `make = function() ... end` shape.
- [x] **Spec shape (repo CI, decisions 54 and 56).** The loader\'s internal default-group call rejects a spec, or a
  member, with `filter` or `filters` (including `quarto_ast_pipeline_specs()`, also through the standalone
  materializer), failing through `fail_()` with a message naming the entry; `materialize()` keeps the fallback only
  for profile-made entries. Tests: a default-group spec with `filter =` fails the loader with the entry\'s name; a
  default member with no `make` fails the same way; a shim entry with a built `filter` still loads; a profile calling `add_segment("pre", ...)` or
  `add_segment("extra", ...)` (decision 56), registering a `members` bundle, or touching
  the registry after `register` returns fails; and the identity job
  fails on spike item 7\'s import result (the v1.11.6 seam plus the real import to the base, where
  `astpipeline-process-definition-lists` landed as `filter = _quarto.modules.definitionlist.definition_list_filter()`),
  then passes once that entry is rewritten with `make`.
- [x] **Unknown, duplicate and empty names fail** with a clear message through `assert(false, ...)`.
- [x] **Contract.** The schema keys match `CONTRACT.md` both ways; shared code reads modes and
  services only through one accessor (a static scan finds only literal names in the schema); the
  direction-2 guard passes in both CIs; q2\'s profile keys are a subset of the schema and `api_version` is equal (the q2 halves of this test run in plan 03b); an unknown profile key and an unknown `excluded` field each fail with the message above (one luaunit case each); the param table matches a fresh run of the scan (decision 134), not a literal grep.
- [x] **Controls.** These pass against Q1\'s current `main.lua` and are meaningful only after the seam: no-profile
  default list, entry-point markers in position, the ordering rows and packaging. State each as "green before, must
  stay green"; they are not fail-first. The shadowing test (plan 03b) has as its fail-first form its mutation (a `require`-based
  loader), because nothing loads a profile before the loader exists.
- [x] **Loader.** No profile runs the default list; a profile with an unknown mode, a bad value, a
  duplicate registration or a wrong `api_version` fails; a profile that exists but raises (through
  `assert(false, ...)`, never `error`, which does not raise under Q1\'s override) or cannot be read
  propagates the error; the log line names the profile; a profile that omits or reorders a `required`
  entry fails the loader assertion.
- [x] **Ordering.** The shim precedes `normalize`; `flags` precedes the gated entries; the crossref initialization precedes its
  users; the TeX marker-pair check is q2-side (plan 03b). The table also carries the writer-reader pairs that a profile can break
  without crashing (verified by grep and mutation): `parse_extended_nodes` (member of `normalize-combined-1`) with
  `post-render_extended_nodes` (dropping the first changed 15 of 80 outputs with exit 0), and the `flags.*` writers with their
  gated readers: `normalize/astpipeline.lua:165` (`has_tables`, reader `pre-scope-resolution`; dropping the writer changed 4 of
  80), `customnodes/content-hidden.lua:103` (`has_conditional_content`, written inside `parse_extended_nodes`, readers
  `pre-combined-hidden/*` and `pre-llms-conditional-content`) and `quarto-pre/shortcodes-handlers.lua:102` (writer
  `pre-shortcodes-filter`, which never runs in q2, so its reader is unreachable). `crossref/custom.lua:21`
  (`has_custom_crossrefs`) has no reader anywhere, so it gets no row. Generate the table from the `flags.<name> =` writers mapped
  to registry names and skip flags without readers. The check is a machine-read provides-and-needs row per pair, not prose.
- [x] **Entry-point markers** stay present and in position in Q1\'s list; q2\'s empty entry points are handled as today. `CONTRACT.md` states that user filters (`filters:`, `_extensions`) are injected by file path at the marker names and never enter the registry, and that the marker names (`pre-quarto`) and the registry segments (`pre`, `post`, `shim`) are separate namespaces; one luaunit case injects a user filter named like a registry entry and asserts that nothing collides.
- [x] **Construction order (decision 106).** A luaunit test reads the seven table definitions in Q1\'s own `main.lua` at the pin, derives the
  construction order, and fails when it differs from the schema\'s `construction_order`; a mutation that swaps two definitions makes it fail.
- [x] **Marker pair.** Q1\'s `buildFilter` deletes everything from the first `-- [import]` to the last `-- [/import]`. A repo test derives the set of files `buildFilter` inlines (it does not list them) and fails unless each carries exactly one pair (decision 107; at Q1 `origin/main` that is `main.lua`, `quarto-init/quarto-init.lua`, `crossref/crossref.lua` and `normalize/normalize.lua`, and `qmd-reader.lua` carries none), and unless no seam text, comment or string contains either marker (decision 107). Plan 07.2 repeats the count in Q1.
- [x] **Packaging.** The inlined bundle, built with Q1\'s own `buildFilter`, still compiles under the
  200-local limit (the `luac -p` bundle check) and the seam\'s locals are recorded before and after.
## Checklist

- [x] Read the epic\'s "Spike results" before the first test: they settle shim-through-the-helper output identity, mode timing,
  `main.lua` loading an adjacent file under wasm, and the seam\'s locals with Q1\'s real `buildFilter` (25 spare without the
  seam, 33 with it in the real `prepare-dist` chunk). Nothing there needs rerunning. The shim\'s Rust tests against the loaded
  shim and the lazy shortcode filter are not covered by a spike; this plan writes them.
- [x] Write the repo-side tests above against the current `main.lua` so they fail first (the controls excepted), including
  the spec-shape rejection (decision 54). Plan 01c owns the repo-CI identity job (decision 67); plan 05 lands only the luaunit test of the dump hook (it fails first on "dump file absent"). This plan extends the dump with the profile case, and its fail-first form is "the dump lacks `modes`, `required` and `excluded`". (The loader-failure tests that reach a q2 user and the silent-fallback request check are in
  plan 03b.)
- [x] On plan 05\'s registry skeleton (decision 55), implement profile discovery, the `register` facade and the
  sealing (decision 56), `assembly`, modes and services, with Q1\'s list as the default,
  including the `required` set and its loader assertion, the listing-based presence test, the `formats` and `when`
  fields of the excluded schema (decision 29; representation in plan 03b), and the dump hook\'s additions (plan 05 lands the hook and owns the schema, "Schemas": this plan adds `modes`, `required`, `excluded` and the `origin = "profile"` rows), the schema the Rust classification test of plan 03b reads.
- [x] Fill in the `CONTRACT.md` stub that plan 01a created, and write the schema and the lock file, and the direction-2 guards for both CIs.
- [x] **`scripts/gen-host-lock`** (decision 145): one command that rescans the `param()` keys (plan 01c's `scripts/scan-param-keys`, the scan of decision 134, which resolves `k*` constant reads), regenerates the param table inside `filters/modules/profile_contract.lua` from the scan, and then writes `{api_version, schema_sha256}` to the lock file, where `schema_sha256` is the SHA-256 of the bytes of `profile_contract.lua` after CRLF normalization (`.gitattributes` enforces LF, but the hash does not rely on it). A hand edit of the table without a rerun fails the same lock check. A schema edit without a lock edit fails CI with `host schema changed without a lock edit; run scripts/gen-host-lock and commit the lock file`. Test first: edit the schema, then separately a table row by hand, in a scratch copy and assert the failure text for each, then run the script and assert green.
- [x] **Contributing section in `CONTRACT.md` (decisions 113 and 145).** Three recipes. Each is split into the shared repo's half (its CI) and q2's half (q2's CI), and each ends in a named command and the test that fails if the step is skipped. Write them so that the text stands without the epic: no plan file and no decision number, only the rule and the command.
  - **Add a filter entry.** Repo: add the registry entry, run `scripts/gen-host-lock`, and decide whether it joins `required` (the spec-shape test and the lock check fail otherwise). q2: append a row to `crates/quarto-core/filter-host/ledger.jsonl` (a new entry's row starts as `review-queue` with `reach` null, the unmeasured value; only the leave-one-out driver measures it) and run `cargo xtask gen-excluded`; the classification test fails when a default-list entry is neither classified nor excluded.
  - **Add a `param()` key.** Run `scripts/gen-host-lock` (it rescans the param table), recapture each blob with `scripts/capture-q1-params <format> --q1-root <q1 checkout>`, and in q2 supply the key in `params.rs` or list it in `unsupplied_params`; the stale-blob guard fails and names the key, and q2's pull-check fails with the key's name.
  - **Add a format.** Add the format to `FORMATS` in `capture_pandoc_recordings.rs` (or to a fixture's `formats` field), capture at least one recording set with `cargo xtask capture-pandoc-recordings --only <fixture>` and add the format's row to the per-format counts of the recording-manifest test (the floor test fails for a format with no row), and, for Typst, add the partial to the repo's partial list that CI compares with Q1's. A step that has no command yet says so and names the file to edit by hand.
- [x] Turn plan 01c\'s identity comparison green with the loader and the extended dump, and re-record the expected message there.
- [x] Turn plan 01b\'s `windows-latest` no-profile loader luaunit test and its silent-stderr test green. Green on staging in run `51364863436`.
- [x] Land in the shared repo and record the repo tip SHA here (decision 61): the repo\'s CI (identity, loader, spec-shape,
  ordering, contract and direction-2 tests, packaging) is green on it. Then rebase `q2-carry` onto `main` with the rows this plan replaces dropped (plan 01a), own any conflict that rebase meets (resolve each by re-expressing the carried patch against the new code, not by keeping the old hunk, and record each conflict with its resolution here; decision 128), run the replay oracle (plan 04a) on the carry tip, and record the carry tip SHA here: plan 03b pulls the subtree into q2 from the carry tip, not from `main`, because `main` alone lacks the q2 patches the carry still holds (decision 128). Push to the staging repo under permission row 2 of plan 09 and record the run id here: that run is the one that records plan 01c\'s identity comparison and plan 01b\'s Windows job green (decision 136). Pushed; the run is `51364863436`.
- [x] Record the local-variable count before and after (25 spare and 33 spare, measured; re-measure at the real head).
- [x] Recount the `param(` figures after plan 00 (127 lines in 63 files on the repo\'s `main` now, 89 distinct keys) and update the counts quoted above and in the schema.
- [x] Add the shim's newer Q1-internal reads to the direction-2 analysis (see "The contract"), (the `assign_crossref_numbers()` accessor question is ruled: option b, decision 167).
- [x] Gates for every repo-side change here: the repo's luaunit and CI jobs; in q2, `cargo fmt --all -- --check` with the clippy and nextest gates, and any golden regeneration runs with `TINYTEX_DIR=/nonexistent`.

### Carried over from finished plans

These two items were left open by plans [01c](01c-identity-job.md) and [04a](04a-replay-mode.md). Do them first: a nonzero
recapture diff reopens plan 00.

- [x] **Linux recapture (decision 68, from plan 04a).** Run `cargo xtask capture-pandoc-recordings --out-dir <dir>` on Linux with
  pandoc 3.13, and require zero diff against the committed recordings for the strict files and
  `quarto-output-extract compare` equality for the six epubs. Try a local Linux container first (Docker through Colima), which
  needs no push; if that does not work, ask the owner to approve pushing a q2 branch with a `workflow_dispatch` job. Record the
  command, platform and result in `09-evidence/linux-recapture.md`, which plan 09 reads as Gate 2 evidence. A nonzero diff makes
  the Linux capture the baseline, and the owner decides (decision 131).
- [x] **Import dry run (from plan 01c).** Run `51364378826` on staging succeeded.

## Record (2026-12-23)

Landed on the shared repo\'s `main`. The seam is `45b6aa73`; `1489dd51` fixes the two loader test files for Windows.
The replay, gate and Linux results below were run with the carry at `128182c7`, which differs from the carry tip in those
two test files only.

| Name | Value |
|---|---|
| Repo `main` tip (decision 61), on staging | `1489dd51d370251e012cf5aa29c93f1461ce702e` |
| Carry tip (`q2-carry`, 19 rows on that tip) | `66f625d2b2d110a37bc572f7f114027d258d3ecb` (was `fc9bb6653cb2`) |

### Results

- **luaunit:** 39 tests in `host-profile.test.lua` (failing first: no `host.lua`), 26 in `filter-loader.test.lua`, and
  the other files pass. 141 script tests pass, 16 of them new in `test_host_contract.py`. Those 16 were written
  before the scripts but were not run before the scripts existed.
- **Identity:** `scripts/ci/identity.sh` is green: 94 entries, markers included, for typst, html, docx and latex
  against Quarto 1\'s `main.lua` at `4550edb47`. No CI job is expected red any more.
- **Q1 differential:** `scripts/q1-differential --q1-root ~/src/quarto-cli-qpr-scratch`: 45 of 45 identical, no
  allow-listed difference.
- **Replay oracle:** the carry\'s `filters/`, `pandoc/` and `formats/` were copied over q2\'s subtree without
  committing. `cargo nextest run -p quarto-core`: `pandoc_replay_identity::live_tree_reproduces_every_recording`, its
  three mutation checks and `pandoc_replay_mutations` passed; 9834 passed, 8 failed, 36 skipped (see "Open for plan
  03b"). The subtree was restored.
- **Linux recapture:** no difference in what the oracle compares; see [the evidence](09-evidence/linux-recapture.md).
- **Locals** (`luac -l -p` on the chunk as quarto-cli\'s `buildFilter` writes it): `main.lua` 177 before this plan
  and 175 after (25 spare), `crossref/crossref.lua` 114 and 114. `scripts/check-bundle-chunks` passes.
- **End to end** (pandoc 3.13, `filters/main.lua` with the docx params blob and `filters/qmd-reader.lua`, output
  inspected): a profile that names the default list gives the same dumped list (94), the same native output and the
  same stderr as no profile. A shim entry that rewrites a `Str` runs between `init-knitr-syntax-fixup` and
  `normalize-draft` and changes the output. `crossref_numbering = "external"` removes every crossref entry and the
  "Figure" caption number. `api_version = 2` fails with
  `quarto-host-profile: api_version 2 does not match this repo's 1; this indicates a Quarto build inconsistency; please report`.

### Carry conflicts and resolutions (decision 128)

No row was dropped.

| Row | Conflict | Resolution |
|---|---|---|
| 3 (crossref gate and fail-fast) | the assembly left `main.lua` | the fail-fast stays in `main.lua`; `host.default_modes()` returns `external` when `crossref-numbering` is `external`, which leaves the crossref segment out |
| 6 (shim hook) | the splice point left `main.lua` | without a profile, the loader registers `quarto_pandoc_shim_filters` in the `shim` segment |
| 7 (`inline-css`) | the `juice` function moved to `modules/host.lua` | the carry replaces the service\'s default; `astpipeline.lua` is as on `main` |
| uncataloged (docx internal metadata) | the `post-finalize` marker moved to the loader | the `Meta` handler is in the loader\'s `marker_filters` |

`scripts/check-host-contract` fails on the carry tip with "param table is stale", because the carry rows add `param()`
reads. The carry is never pushed, so its lock file is left as on `main`.

### Choices the plan left open

- The `juice` call moved now from `astpipeline.lua` to the `inline_css` default in `modules/host.lua`, so the default
  is the code that runs.
- The loader logs the profile with `quarto.log.info`, which prints only under `--verbose`, so a profile adds nothing
  to the stderr the recordings compare.
- The loader checks `required` only for a profile\'s assembly. A luaunit test checks the array against the default
  list.
- The construction-order test is part of `scripts/check-host-contract`, not luaunit, because it reads Quarto 1\'s
  `main.lua` from a clone.
- The schema holds `running_order`, which the loader follows; `quarto_filter_loader.build()` takes no assembly.
- The contract\'s named internals record the file that defines each, so that a rename is found.
- The Contributing recipes name `cargo xtask gen-excluded`, `ledger.jsonl` and `unsupplied_params`, which plan 03b
  creates.
- **Shim reads of Q1 internals:** `indexAddEntry` and `renderEquation` (with `alt`) are guarded functions;
  `crossref.categories.by_ref_type`, `using_theorems` and `maxHeading` are guarded names; `order.chapter` stays with
  patch row 15\'s own test; the mode read goes through the accessor (decision 167).

### Open for plan 03b

- The first pull of the carry fails eight `quarto-core` tests until they are updated. Six are the ones plan
  [05](05-bundle-splitting.md) listed. The other two are
  `pandoc_filters_patch::test_enable_crossref_param_reads_are_exhaustively_allow_listed` and `test_marker_inventory`:
  `modules/host.lua` now holds one `param("enable-crossref"` read and, in the carry, a `QUARTO-PATCH` marker.
- With a profile, the carry\'s splice does not run, so q2\'s profile must register the shim. Row 6 can then be
  dropped.
- The shim still calls `assign_crossref_numbers()`; it switches to `_quarto.host.mode("crossref_numbering")`
  (decision 167). `scripts/check-host-contract` scans only the repo\'s trees, so q2 scans `filter-host` itself.
- q2\'s profile computes `modes.crossref_numbering` from `param("crossref-numbering")` and `enable-crossref`, as
  `host.default_modes()` does in the carry.
- A plan that adds a `param()` read or changes the schema on the repo\'s `main` runs `scripts/gen-host-lock` (plans
  08a to 08c).
- Row 7\'s seam item in plan [08b](08b-seam-consumers.md) is partly done: the service and its default exist, so it
  only puts q2\'s implementation in the profile and drops the carry\'s hunk in `modules/host.lua`.

## Deferred to the owner

Nothing is left for the owner. Both actions ran with the owner\'s approval after the plan landed
([permissions](09-evidence/permissions.md), row 2).

- [x] Push the shared repo\'s `main` to the staging repo. The first run (`51363932479`) failed in `windows-loader`;
  run `51364863436` on `1489dd51` is green in every job (decision 136).
- [x] Run `import-dry-run.yml` on staging `main`: run `51364378826` succeeded.

## Open design questions

- **Shim access to the crossref numbering mode (ruled, decision 167).** The shim reads the mode through `_quarto.host.mode("crossref_numbering") == "internal"` (option b), not `assign_crossref_numbers()`. The accessor scan covers `filter-host` with no exemption.

Rulings on the q2 side (the ledger schema and the `excluded` representation) are in plan 03b. Apart from the question above, the design settles three
points: infrastructure entries become a `required` set, plural `filters=` entries are atomic (plan 05), and the profile\'s
presence is tested by listing `modules/`.
