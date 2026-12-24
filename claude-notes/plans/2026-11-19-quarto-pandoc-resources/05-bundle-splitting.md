---
title: '05 - Declarative bundles: members as registry entries'
date: 2026-12-01
description: 'Turns the combineFilters bundles in Quarto 1''s filter list into declarative lists of named members, so a host profile can drop one member without losing its siblings. A prerequisite of the profile seam in plan 03a.'
status: done
id: "5"
depends-on: ["1b", "2a", "4a", "7.1"]
files:
  # in the quarto-pandoc-resources repo
  - filters/main.lua
  - filters/modules/filter_loader.lua
  - filters/modules/import_all.lua
  - filters/normalize/normalize.lua
  - filters/normalize/astpipeline.lua
  - filters/quarto-init/resourcerefs.lua
  - tests/unit-lua/
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** `quarto-pandoc-resources` (replay with `--share-dir`; no q2 pull, decision 82)
**Starts when done:** [01b repo machinery](01b-repo-machinery.md) (the luaunit runner), [02a q2 consumes the repo](02a-q2-consumes-repo.md) (02a adds q2's tree from the carry before this plan rewrites the carry), [04a replay mode](04a-replay-mode.md), [07.1 null-seam rehearsal](07.1-null-seam-rehearsal.md) (the plan-end differential re-run needs 07.1\'s `scripts/q1-differential`)
**Blocks:** [03a](03a-seam-shared-repo.md), [06a](06a-census.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

**Terms in this header.** The *registry skeleton*, the `QUARTO_HOST_DUMP` hook and the schemas are defined under "Schemas the loader and its tests share"; the *named `normalize` steps* and the *declarative bundles* under "Decisions" and "Checklist"; the *identity test* under "Test specification"; *patch row N* is plan 08a\'s numbering of q2\'s patches.

## Overview

Turns the `combineFilters` bundles in Quarto 1's filter list into declarative lists of named members, so a host profile can drop one member without losing its siblings. The plan also lands the registry skeleton, its schemas and the `QUARTO_HOST_DUMP` hook that plan [03a](03a-seam-shared-repo.md) builds the profile on.

## Depends on

- [1b](01b-repo-machinery.md): the luaunit runner.
- [2a](02a-q2-consumes-repo.md): q2's tree added from the carry before this plan rewrites the carry.
- [4a](04a-replay-mode.md): replay mode and the identity driver for the replay oracle.
- [7.1](07.1-null-seam-rehearsal.md): `scripts/q1-differential` for the plan-end differential re-run.

## Done when

the registry skeleton (with the schemas below and the `QUARTO_HOST_DUMP` hook), the declarative bundles and the named `normalize` steps are landed in the shared repo; the identity test and the replay oracle (plan 04a) show no change on the plan 00 baseline; the Q1 differential re-run is recorded. Record the repo tip SHA and the replay result here (decision 61).

Dependents rely on: plan [3a](03a-seam-shared-repo.md), the registry skeleton, the loader schemas and the `QUARTO_HOST_DUMP` hook; plan [6a](06a-census.md), the declarative registry for member-level screening; plan [9](09-gates-and-first-push.md), the declarative bundles and recorded replay result.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 37: Row 9 mechanism: split `resourceRefs()` into two members.
- 40: The Q1 differential runs at the end of each of plans 05, 03b and 08c.
- 46: The Q1 default-list identity check compares against a list generated from Q1 itself.
- 54: The registry rejects `filter` and `filters` on a default-group spec.
- 55: Plan 05 lands the registry skeleton; plan 03 adds the profile.
- 56: A profile registers through a facade, into the shim only.
- 61: Gate evidence is bound to commits.
- 67: The Q1 params blobs are captured in 07.1, not in plan 00.
- 75: A whole-bundle removal is one parent row with `members_removed`.
- 82: How a repo commit reaches q2.
- 100: Authors are normalized twice, as in Quarto 1: the Rust pass stays and the Lua author step stays.
- 106: The contract carries the construction order.
- 128: Each plan that changes the shared repo lands on `main`, then rebases the carry.
- 161: Plans cite Q1 by symbol where a line number drifts.
- 164: Everything that landed on q2 main before the epic lands goes into the shared repo, and none of it is assumed Q1-safe. The q2 changes this plan's files overlap are re-checked against the patch catalog (plan 08a) rather than assumed untouched.
- 165: The TeX family (latex and beamer) joins the oracle: the replay corpus and the differentials below.

## Why this is now a prerequisite

The profile (plan 03a) composes the filter list. A list is only as fine as its entries, and several
entries in Q1\'s list are bundles built with `combineFilters`: `normalize-combined-1` and
`normalize-combine-2` (its real name), the `pre-combined-*` entries, `post-figureCleanupCombined`, the
`finalize-combined*` entries, and `init-metadata-resource-refs`. A bundle is one traversal, so a
member cannot be dropped by dropping an entry. Two q2 patches depend on exactly that:

- **Image anchoring (patch row 9).** `init-metadata-resource-refs` is `combineFilters({ file_metadata(), resourceRefs() })`
  (`main.lua:248-251`). q2 needs `file_metadata()` and not `resourceRefs()`. The two must share a traversal because `resourceRefs`
  reads `currentFileMetadataState()`, which `file_metadata()` maintains while it walks (verified: `file_metadata()` is the single
  writer of `fileMetadataState`, in `common/filemetadata.lua`, and its position is positional). With declarative members the q2
  profile omits the image member, and no parameter, mode or patch is needed. **`resourceRefs()` is split into
  `resource_refs_image` and `resource_refs_raw` (decision 37).** The q2 profile lists `file_metadata` and `resource_refs_raw` and
  omits `resource_refs_image`. Dropping a single `resource_refs` member, or the whole entry, was tested and is not equivalent to
  q2\'s patch: the same table also carries the `RawInline` and `RawBlock` handlers that re-anchor raw `src` and `href` with
  `file.resourceDir`, which q2\'s book markers supply. On a synthetic single-file-book fixture (epub) the member drop and the
  whole-entry drop both changed that raw HTML, the split with the image member dropped matched the baseline (26 of 26, and 80 of
  80 on the corpus), and a control with both members reproduced the double anchoring, so the fixture discriminates. Nothing else
  needs `file_metadata()` here: the state it writes is reset after every entry (`runemulation.lua:102-104`: the loop calls
  `afterFilterPass()` after each entry; `main.lua` wires it to `resetFileMetadata()`), and only `resourceRefs` reads it
  (verified).
- **Book numbering (patch row 12) does not need this plan.** q2 *can* populate
  `currentFileMetadataState()` (plan 08c, row 12), so the patch reverts and `book_numbering` stays as
  Q1 wrote it. It is still one of 18 members of `pre-combined-figures-theorems-etc`, which matters for
  naming and for plans 06a and 06b.

The survey (unverified) found that the 20 members of the two pre bundles range from "obviously
excludable" to "format-specific back-end work that must stay"; plans 06a and 06b need them nameable too.

Separately, some entries mix concerns inside one filter (the survey\'s `SPLIT` rows: `normalize`, `astpipeline-process-tables`,
table-captions, code-annotations, fig-alt, `line_numbers`). Naming cannot separate those; they need a patch or a keep-with-reason
decision, which is a per-filter question the user takes in separate Tier 2 sessions.

## Inventory (verified on `main.lua` and `normalize/astpipeline.lua` in the carried tree)

The line numbers in this plan and in plan 03a are those of the tree before plan 00's rebase. The `name =` key of an entry is the stable reference; re-derive any line number after plan 00 (decision 161).

| Bundle (line) | Members, in order |
|---|---|
| `init-metadata-resource-refs` (the `name =` key of the entry in `main.lua`) | `file_metadata`, `resource_refs_image`, `resource_refs_raw` (the split of `resourceRefs`, decision 37) |
| `normalize-combined-1` (`astpipeline.lua`, by entry name) | `extract_latex_quartomarkdown_commands`, `forward_cell_subcaps`, `parse_extended_nodes`, `code_filename`, `normalize_fixup_data_uri_image_extension`, and an **anonymous** `Str` table (the `":::"` warning), named `fenced_div_warning` |
| `normalize` (`normalize/normalize.lua:30-58`; a composite with `combine`, not `combineFilters`) | steps `authors`, `citation`, `license`, `subtitle-inlines`, `jats-tags`, `shortcodes` (the prototype\'s names; re-derive at head) |
| `normalize-combine-2` (`astpipeline.lua`, by entry name; the real name, not `-combined-2`; no `traverser`) | `parse_md_in_html_rawblocks`, `parse_floatreftargets`, `parse_blockreftargets` |
| `pre-combined-hidden` (353) | `hidden`, `content_hidden` |
| `pre-combined-figures-theorems-etc` (405-425), 18 members | `file_metadata`, `index_book_file_targets`, `book_numbering`, `include_paths`, `resource_files`, `quarto_pre_figures`, `quarto_pre_theorems`, `docx_callout_and_table_fixup`, `engine_escape`, `line_numbers`, `bootstrap_panel_input`, `bootstrap_panel_layout`, `bootstrap_panel_sidebar`, `table_respecify_gt_css`, `table_classes`, `input_traits`, `resolve_book_file_targets`, `project_paths` |
| `post-combined-cites-bibliography` (451) | `indexCites`, `bibliography` |
| `post-figureCleanupCombined` (471) | `latexDiv`, `responsive`, `quartoBook`, `reveal`, `tikz`, `pdfImages`, `delink`, `figCleanup`, `responsive_table` (`reveal()` is itself a nested `combineFilters`, `quarto-post/reveal.lua:8`) |
| `finalize-combined` (608) | `file_metadata`, `mediabag_filter`, `inject_vault_content_into_rawlatex` |
| `crossref-combineFilters` (704) | `file_metadata`, `qmd`, `sections`, `crossref_figures`, `equations`, `crossref_theorems`, `crossref_callouts` |

Two more bundles live outside `main.lua` and are **not** in this plan: `crossref/crossref.lua:185` and
`quarto-init/quarto-init.lua:27`. They serve the standalone consumers, so the loader leaves them alone. There are **seven** plural
`filters=` entries (verified, `main.lua:296,467,523,526,554,592,663`): `flags`, `post-ipynb`, `post-render-typst`,
`post-render-dashboard`, `post-render-latex-fixups`, `post-render-email` and `layout-lightbox`. They are sequential sub-passes
addressable only as `name-j`, and the sub-pass count is per format, because each constructor returns `{}` on a format mismatch
(for typst `flags` has two sub-passes and `post-render-typst` three; for docx `flags` has two and the rest none).
`post-render-latex-fixups` matters most: plan 03b depends on it for the `\footnote` and `\sidenote` conversion. They are atomic
registry entries, not members (see "Design decisions: plural entries and normalize", below).

**Semantics (verified):** `combineFilters` is keyed by node type; per key it threads `current`
through the member functions in member order; key order across keys is `pairs` order, so unordered.

**Shared state and traps (verified):**

- `file_metadata()` is the single writer of `fileMetadataState` (`common/filemetadata.lua`) and the state is **reset after every
  entry, including skipped ones** (`runemulation.lua:102-104`; `main.lua:793`). Readers: `resourceRefs`, `include_paths`,
  `book_numbering`, `index_book_file_targets`, `resolve_book_file_targets`, `crossref/sections.lua:37,43,54`,
  `crossref/format.lua:268` and `common/error.lua:31`. A `file_metadata` member must therefore share a traversal with each
  consumer.
- `index_book_file_targets` and `resolve_book_file_targets` share
  `quarto_global_state.fileSectionIds`: in one walk, a link before its target heading does not
  resolve, and separate passes would change that. **Splitting is not neutral;** re-bundle
  consecutive members.
- **Metadata on a member\'s handler table is not Q1-safe:** `combineFilters` iterates every key with
  `pairs` and treats each value as a function (`common/pandoc.lua:25-35`). Member metadata lives in
  the registry, never on the handler.
- Construction effects: a `_G.__newindex` logger installed after the imports (a scratch copy, a replay
  of callouts-typst) saw only three global writes (`annotate_span`, `body_background_color`,
  `jsonDecodeArray`), none from the shortcode factory. Shortcode state is a file-local upvalue
  (`customnodes/shortcodes.lua:204,380`) that this method cannot see; a static scan or the lazy
  factory experiment settles the rest.

## What is known

Counts of recordings or outputs in this plan (47, 52, 80, 98, 101, 103 and the like) come from scratch runs on a larger scratch
corpus than the committed 24 recordings. They are history, not assertions: no command reproduces them from a clone, and nothing
in the tests depends on them.

- **`combineFilters` is a single-traversal optimization:** members that handle the same node type
  are interleaved in one walk. Splitting a bundle into separate passes changes how handlers on the
  same node type interleave. The design: register members by name, keep the bundle definition as
  data (an ordered list of member names, in the registry), let the profile name members, and have
  the loader rebuild the bundle with `combineFilters` from the chosen members, preserving member
  order and the single traversal. This preserves semantics and performance when no member is
  dropped. Not tested.
- **Entry shapes vary.** `filter=` versus `filters=` (plural: `flags`, `post-ipynb`), a `traverser`
  field, `print_ast`, and `flags`. A loader must keep all of them.
- **Construction-time effects.** Every `filter = x()` in a group table runs when `main.lua` loads,
  whether or not the entry is later assembled (for example `manuscript()` at `main.lua:643-646`,
  `combineFilters{...}` at 347 and 399). Pruning the list prunes execution only, not construction.
  Members must therefore be registered as constructors that run on demand, or the loader accepts
  that every factory still runs. `shortcodes_filter()` is the worked example: its constructor
  assigns a module-level `_shortcodes_filter` that `process_shortcodes()` reads
  (`customnodes/shortcodes.lua:204,380`, used by `quarto-post/foldcode.lua:27`), so it cannot be
  skipped until `process_shortcodes` builds the filter lazily (plan 08b, row 5).
- **Shared state.** Members such as `file_metadata()` produce state that siblings (`include_paths`,
  `project_paths`) read within one traversal. Dropping one member can change another\'s behavior.
- **The `-- [import]` inlining and the 200-local limit** apply to any code added to `main.lua`
  (margin is 25 of 200 at v1.11.6, v1.11.7 and v1.12.3, verified with a replica of `buildFilter`;
  q2\'s patched tree already overflows by one). The registry code goes in a `do` block or a module
  under `modules/`.
- The change touches `main.lua` and `normalize/astpipeline.lua`. q2 already modifies `astpipeline.lua` (58 changed lines, the
  `inline-css` patch, which plan 08b turns into a service). Checked: the hunks do not overlap (q2 edits at about `@@ -44,42`,
  `-107` and `-214`; this plan edits the return list near lines 298-345), so the order 05, 03a, 08b is textually safe; the
  services seam from plan 03a must precede row 7 anyway.

**Re-derived on the plan 00 tree (2026-12-23).** The table holds as written; the line numbers moved. The `normalize` steps
are `authors`, `citation`, `license`, `subtitle-inlines`, `jats-tags` and `shortcodes`. The registry names that plans 06a,
06b and 08a to 08c use are `<bundle>/<member>` for every member above (for example
`init-metadata-resource-refs/resource_refs_image` and `normalize/citation`), the entry's own name otherwise, and
`manuscript filtering unroll` for the second "manuscript filtering" entry. There are 135 of them.

**`combineFilters` semantics.** For each handler key, the functions of the members that have it are chained in member order:
each receives the previous result, `nil` keeps the current value, and a result of another type ends the chain early. A key
only one member has is used as it is. The order across keys is `pairs` order. `traverser` and `flags` belong to the entry,
not to a member. `TestMemberOrder` in `tests/unit-lua/filter-loader.test.lua` is the executable form.

## Schemas the loader and its tests share

Plan 05 lands the registry and the dump hook first (decision 55), so it owns both schemas; plans 03a, 03b, 06a and 06b, plan 01c\'s
identity job and plan 07.1\'s Q1-side dumper (`scripts/q1-dump-default-list`) refer here.

**Spec.** `{ name, display_name?, make | (members, combine), plural?, flags?, traverser?, print_ast? }`; a member is
`{ name, make }`.

- `make()` returns the entry\'s filter table. For a plural entry (`plural = true`, Q1\'s `filters=`) it returns the
  list of sub-filters, which the loader hands over as `filters`. Decision 54\'s validator recognizes a plural entry
  by `plural = true` and rejects the literal `filter` and `filters` keys on every default spec and member.
- A composite has `members` (each with its own `make`) and `combine`, a function from the list of member filters to
  one filter: `combineFilters` for the nine bundles in the table above, `normalize_when_active(normalize_filter(steps))` for
  `normalize` (so the later "rebuild with `combineFilters`" wording does not apply to `normalize`).
- `display_name` is the name in the emitted list when it differs from the registry key (the second "manuscript
  filtering"); `flags`, `traverser` and `print_ast` pass through as Q1 has them.
- **Origin.** The loader adds the default groups through `registry:add_default(spec, segment)`, which validates (decision 54) and
  records `origin = "default"` in a side table keyed by spec. The facade closures of plan 03a record `origin = "profile"`.
  `materialize(spec, chosen, origin)` takes the origin as an argument and uses an explicit `if spec.make then ... elseif origin ==
  "profile" then spec.filter else fail_(...)`, not the `spec.make ~= nil and spec.make() or spec.filter` idiom, which hides the
  fallback. A bundle member without `make` fails through `fail_()` naming the bundle and the member. `fail_(msg)` is
  `assert(false, "quarto-host-profile: " .. msg)`; the loader owns it, and the registry module receives it as an argument, because
  `error` is overridden in Q1.
- **Sealing.** After `register` returns, the loader sets `registry.sealed = true`; `add_default`, `add_entry` and
  `add_segment` each assert it is false.

**Dump.** Written to the file named by `QUARTO_HOST_DUMP` (read once with `os.getenv`; when it is unset or empty the hook runs no other code, in particular no `io.open`, and a test asserts it), after the `required` check and before any construction, so a rejected spec writes no file; the identity job deletes the file before each run, so a stale one is never compared. The dump holds no path, date or machine datum (no `PANDOC_SCRIPT_FILE`, no absolute path). `list` and `registry` are ordered arrays; the keys of the other objects come out in Lua `pairs` order, which is not stable across runs, so every comparison parses the file and compares the arrays and values, never the text.

```text
{ format, has_profile, modes, required, excluded,
  registry = [ { name, kind = "entry" | "member", segment, parent?, origin = "default" | "profile" } ],
  list     = [ { name, display_name, kind = "entry" | "marker", members? = [name],
                 traverser, flags, plural } ] }
```

`list` has one element per top-level element of the resolved list, markers included, so it compares element for
element with Q1\'s list (a bundle is one element carrying `members`, not flattened). Plan 05 writes `format`,
`has_profile`, `registry` and `list`; plan 03a adds `modes`, `required`, `excluded` and the `origin = "profile"`
rows. Plan 07.1\'s `scripts/q1-dump-default-list` emits the same `list` array from Q1\'s own `main.lua`. Classification and the ledger count only
`origin = "default"` names; a profile-made name (the shim) is checked only by "present in the resolved list". Plan 06a\'s
trace wrapper reads `display_name` and `plural` from `list` to map runtime names (`name-j`).

## Test specification (first)

- [x] **Identity.** With no member dropped, the rebuilt bundles produce the same output as Q1\'s current bundles on the committed
  recordings that plan 04a replays (the 24 sets plus the latex and beamer sets, decision 165; this plan does not need plan 04b\'s corpus; the identity mode of plan 04a\'s
  replay oracle) and the same list element for element (name, order, `traverser`, `flags`, plural-versus-single shape, against
  Q1\'s default list generated from Q1\'s own `main.lua` at the pin, decision 46; table identity is not assertable, see
  "Decisions", the no-profile bullet). This is the plan\'s central test. The list comparison runs here as a local script step: dump
  Q1\'s list with plan 07.1\'s `scripts/q1-dump-default-list`, dump the repo\'s list with the `QUARTO_HOST_DUMP` hook, and compare the
  two `list` arrays. Plan 01c later wires the same comparison into CI as the identity job.
- [x] **Member order and traversal.** A test with two members that handle the same node type shows the same
  interleaving before and after: it builds the bundle twice (Q1\'s `combineFilters{...}` literal and the rebuilt
  bundle) and asserts the order of a call log. Without the old build to compare against, no "before" exists.
- [x] **Dropping a member (luaunit, decision 55).** The bundle builder given a member list minus one builds the
  rest, and consecutive remaining members re-bundle into one traversal; for `init-metadata-resource-refs`, the
  list without `resource_refs_image` keeps `file_metadata()` and `resource_refs_raw`. The replay form on a single-file-book recording needs a profile, so it is in
  plan 03b\'s checklist. The Q1 side: a real Q1 book with a raw `<img>` renders identically with the split in
  place.
- [x] **Unknown, duplicate and empty members fail** with `assert(false, ...)`, never `error`; each luaunit case asserts
  `assertErrorMsgContains('quarto-host-profile:', ...)` plus the offending name, because a bare `assertError` passes
  while the registry module does not exist and `require` itself raises. A bundle named by its parent also fails
  ("name its members"), tested directly, because the default assembly flattens members and never exercises it. "Empty" means an
  empty member list, not an empty filter table: several constructors legitimately return `{}` on a format
  mismatch (`reveal()` outside revealjs). A member with no `make` fails the same way, with the bundle and member
  names (today `materialize()` calls `m.make()` unconditionally, so it fails with a nil call and no name).
- [x] **`normalize` steps.** A luaunit test asserts the six step names and their order from the inventory table\'s `normalize` row,
  and that the JATS step reads the handler\'s original `meta`; it fails on the current single-function
  `normalize`.
- [x] **Locals.** Both chunks that import `astpipeline.lua` and `normalize.lua` are measured: `main.lua` (25 spare
  at v1.11.6, at least 25 required after the seam) and the standalone `crossref/crossref.lua` chunk (107 locals in
  use; it imports both files, `crossref.lua:62-67`). A test at 0 added locals passes today, so the test is fail-first
  only as a mutation: a seam that inlines a group-table local into `main.lua` drops the spare count below 25. The
  `luac -p` bundle check passes.
- [x] **Standalone consumers.** `normalize_filter()` called with no arguments, as `crossref/crossref.lua:152-155`
  does, equals today\'s single-function filter on a sample `Meta`; a standalone `quarto_ast_pipeline()` call
  validates the specs on every call (it runs at render time through `common/pandoc.lua:218`).

## Checklist

- [x] (See the table above.) Derive the inventory from `main.lua` and `normalize/astpipeline.lua`: which entries are bundles, the
  members of each in order, and which pairs share state.
- [x] Re-derive the inventory on the plan 00 tree (Q1\'s head; the table above was derived on the carried tree) and add the
  `normalize` step names to it; record any change in the table.
- [x] Write down `combineFilters` semantics (interleaving per node type, traverser, flags) in this plan, with the
  member-order test above as its executable form.
- [x] Write the tests of the test specification and see each fail.
- [x] Land the registry skeleton (decision 55), including the schemas above: the registry module, the default groups,
  `materialize`, the no-profile loader with its explicit-path helper (`main.lua` bootstraps the loader with a bare
  `dofile` or `loadfile` of `modules/filter_loader.lua`; the helper inside the loader loads the other modules, and
  `load_file` fails through `fail_()` when a chunk returns nothing; pick `io.open` plus `load` or `loadfile`, not both,
  and note that `PANDOC_SCRIPT_FILE:match("(.*[/\\])")` is nil for a bare file name), the internal default-group call that validates every spec and
  member (decisions 54 and 56), and the `QUARTO_HOST_DUMP` hook; a luaunit test of the dump hook first (it fails on "dump file absent"); the CI identity job and `identity.sh` are plan 01c\'s (decision 67). Plan 03a adds the profile on top.
- [x] Implement declarative bundles behind the registry, with the identity test first. The "Dropping a member" test is a luaunit test of the bundle builder here; its replay form, with a throwaway
  profile, runs in plan 03b (decision 55), since this plan\'s loader has no profile discovery.
- [x] Verify the shim and `file_metadata()` interactions with the spike\'s measurements: re-run the replay oracle
  on the committed recordings that plan 04a replays and that cover the shim and books (the 24 sets), and record the result here.
- [x] **Rebase the carry onto the landed seam and own its conflicts (decision 128).** After this plan lands on the repo's `main`, rebase `q2-carry` onto `main` with the rows this plan replaces dropped (this plan replaces no carry row, so none is dropped; it re-expresses rows 3, 5, 6 and 9; plan 01a, decision 128). This plan owns the resolution when the rebase conflicts: the carry rows that edit the `main.lua` default list (this plan replaces that list with the registry) and the carry row whose guard sits in the `resourcerefs.lua` Image handler (this plan splits that handler into the member `resource_refs_image`) are the expected conflicts. Resolve each by re-expressing the carried patch against the new registry or member, not by keeping the old hunk, run the replay oracle (plan 04a) on the carry tip, and record the carry tip SHA and each conflict with its resolution here. Plan 03a and later plans start from that carry tip.
- [x] Record the member names that plans 06a, 06b and 08a to 08c depend on, in the inventory table.
- [x] Re-check that the q2 changes that landed on main (patch rows 15 to 20 of plan 08a) touch none of the files this plan rewrites: `main.lua`, `astpipeline.lua`, `normalize.lua` and `resourcerefs.lua` are unchanged since the baseline; the changed files are `crossref/format.lua`, `customnodes/floatreftarget.lua`, `layout/pandoc3_figure.lua`, `quarto-post/latex.lua` and `quarto-post/typst-css-property-processing.lua`. Confirm, per file, that no changed hunk adds or removes a bundle member or a handler key (the member table is the interface this plan builds on); the identity replay on the TeX sets is the check.
- [x] Gates for this plan in q2-side checks: `cargo fmt --all -- --check` with clippy and nextest, and golden regeneration runs with `TINYTEX_DIR=/nonexistent`.
- [x] Split `normalize` into named steps (ruling above), the `normalize` steps test first.
- [x] **Q1 differential (decision 40).** When this plan is done, re-run the 07.1 differential (`scripts/q1-differential`: a real
  Q1 dev tree, before and after, typst, docx, latex, beamer, html, epub, pptx and gfm plus a book), widened to revealjs, JATS and one
  extension, and record the result in this plan; every difference is on the allow-list. About a minute per tree. It is the only
  check that can see construction-order and key-order dependence, which the replay corpus cannot. The "after" tree is the repo\'s
  `main` tip at the end of this plan (never the `q2-carry` tip, which holds q2 patches that Q1 does not take); record its SHA here.

## Decisions

- Name **every** member (uniform, and plans 06a and 06b need them). A bare member name is not unique: `file_metadata` is a member
  of four bundles (`init-metadata-resource-refs`, `pre-combined-figures-theorems-etc`, `finalize-combined` and
  `crossref-combineFilters`), so members are named **`<bundle>/<member>`** in the registry, the assembly and plans 03b\'s and
  06b\'s ledger (verified by reading). Store each bundle as an ordered name list in the registry; the loader rebuilds the bundle
  with `combineFilters` over the chosen members **in original order, re-bundling consecutive members of one original bundle into
  one traversal** (a profile may drop members but not restructure bundles); give the anonymous `Str` member a name; leave the two
  standalone bundles alone. The order against plan 08b is textually safe (above).
- The bundle definitions live in a module under `modules/`, loaded by the loader\'s explicit-path helper
  (plan 03a), not in `main.lua`; the `do ... end` seam costs no locals either way.
- **The no-profile path runs through the registry too.** With no profile, `main.lua` builds Q1\'s default
  list from the registry and the declarative bundles, not from Q1\'s literal tables. Otherwise the identity
  tests of plans 03a and 01c (resolved list equals Q1\'s list) compare Q1\'s tables with
  themselves and cannot fail, and with it no literal Q1 table exists to compare table identities against, so the
  test would have to be against a fixture of names, order and shape, and the seam would first run in Q1 only at plan 07.2. The list is generated from Q1\'s own `main.lua` on each run, not checked in (above and plan 03a); the fixture alternative is the rejected one. The output side stays
  plan 07.2\'s.
- A profile may drop a member but not register a replacement for one: row 12 reverts, so no patch needs
  member replacement. Revisit only if one does.

## Design decisions: plural entries and normalize

- **Plural `filters=` entries are atomic registry entries named by the parent** (the seven above). The
  loader hands the original entry tables to `run_as_extended_ast`, so `coalesce_filters` applies its quirk
  by itself and the loader must not re-expand them; metadata is keyed by parent name in the registry,
  because coalesce drops it. Plan 06b\'s pruning granularity for these entries is the parent; the trace
  still shows `name-j`. The fixture comparison of the resolved list (plan 03a) covers it.
- **`normalize` is split into ordered, named steps**, so that q2\'s profile can drop the citation and license steps (the Tier 2
  ruling on citation and license metadata). The single `Meta` handler (`normalize/normalize.lua:30-58`) becomes an ordered list of
  named steps (the inventory table\'s `normalize` row), a composite whose `combine` is
  `normalize_when_active(normalize_filter(steps))`, run with the same data flow, with each step taking `(normalized, meta)`
  because the JATS step also reads the handler\'s original `meta` (the `meta.categories` read; verified). Citation and license are
  separate modules (`common/citations.lua`, `license.lua`), so dropping them needs only the split of the `Meta` handler into steps
  (verified: a scratch refactor into six named steps replayed byte-identical on 101 recordings, and dropping just the citation and
  license steps changed one output, the docx `custom.xml` `license` property). An internal split of the author step (skip check,
  normalization, `labels`, `biblio-config`) would be needed only if the author-normalization sub-step were dropped while `labels`
  and `biblio-config` stay; decision 100 keeps the whole author step, so the split is not built. Each sub-step must repeat the
  markdown-output skip check (`authors.lua:1037-1050`). The split must be shown Q1-neutral when the default step order and data flow are kept; the
  proof is luaunit plus the identity replay and the Q1 differential. Authors are normalized twice, as in Quarto 1 (decision 100).
- The other `SPLIT` rows (`astpipeline-process-tables`, `pre-table-captions`, `pre-code-annotations`, `quarto_pre_figures`,
  `line_numbers`) are not split for now: no q2 reason was found, and each follows the user\'s Tier 2 ruling.

## Design decisions: loader and construction

A scratch build of the whole plan on the carried tree (declarative bundles, registry, the loader of plan 03a,
six named `normalize` steps) replayed 80 of 80 recordings byte-identical natively and under pandoc.wasm, and 47
of 47 real Quarto 1 outputs identical; the choices it had to make, each inside this plan:

- **A profile names members, not parents.** Naming a bundle by its parent (`pre-combined-hidden`) is a hard error ("name its
  members"). Parents are not registry names, so classification and the ledger count members only; a parent shorthand would make
  that name set ambiguous. The one exception is a whole-bundle removal (decision 75, plan 03b): it is written as one ledger row on
  the parent with `members_removed`, which `gen-excluded` expands to member rows. A plural `filters=` parent is a registry name.
- **A nested bundle is one member.** `reveal()` is a nested `combineFilters` and becomes the member `reveal`.
- **The rebuilt entry keeps the bundle\'s name** (for the trace and `_filter_name`). Chosen members must be adjacent in the segment\'s name list and in ascending original index (dropping `resource_refs_image` leaves `file_metadata` and `resource_refs_raw` at original indices 1 and 3, so index contiguity is not the rule), and the loader asserts both; a name of another entry between two members is an error; non-contiguous members would need two entries
  and a naming scheme this plan does not provide.
- **Construction order.** The contract (plan 03a\'s `profile_contract.lua`, `construction_order`; decision 106) owns the segment construction order, and the default-groups module returns only segments. Q1 constructs every `filter = x()` at table-construction time in group order (init, normalize, pre, post, finalize, layout, crossref), not list order; the default path constructs everything in
  that order, including a crossref group that is gated out, and a profile constructs only the chosen entries.
  Constructing in list order gave identical output on 80 recordings, so the corpus cannot see the difference
  (inferred: only Q1 smoke would).
- **Key order across `combineFilters` keys** is `pairs` order; nothing depended on it in 80 recordings and 52
  Q1 outputs, and repeat runs were byte-identical (inferred beyond that).
- **`quarto_ast_pipeline()` keeps its original shape**, built from the same specs
  (`quarto_ast_pipeline_specs()` plus a materializer), because it also runs at run time (`common/pandoc.lua:218`) and in the standalone `crossref/crossref.lua:162`; it ignores any profile and validates the specs on every call. It reaches the materializer through a global that `import_all.lua` sets, not `require`, for the shadowing reason plan 03a gives.
- **A duplicate name is kept through a display name.** The second "manuscript filtering" entry gets a unique
  registry key and a `display_name`, so the emitted list keeps Q1\'s duplicate name.
- **Shared locals.** Only `_shortcodes_filter` mattered (plan 08b, row 5).

## Open design questions

None. The row 9 mechanism is decision 37: split `resourceRefs()` into an image member and a raw member.


## Record (2026-12-23)

All in the shared repo `~/src/quarto-pandoc-resources`, nothing pushed.

| Name | Value |
|---|---|
| Repo `main` tip | `d3466b1659a95134f90e4531d64e8588b46122b9` |
| Carry tip (`q2-carry`, 19 rows on that tip) | `fc9bb6653cb243114853fc9acb6ac2ce645a38f2` (was `d5b71776772e`) |
| Commits of this plan | `b40a61f6` (registry, bundles, steps), `95526ff5` (extension fixture), `7adacaaa` (identity job), `d3466b16` (book fixture) |

### Carry conflicts and resolutions (decision 128)

| Row | Conflict | Resolution |
|---|---|---|
| 3 (crossref gate and fail-fast) | rewrote the list `main.lua` no longer holds | the fail-fast stays in `main.lua`; the gate now inserts the `crossref` segment into the assembly |
| 5 (no Lua shortcode pass) | the `pre-shortcodes-filter` entry moved | the `flags` change and its comment moved to `modules/default_groups.lua`; the `crossref.lua` hunk applied unchanged |
| 6 (shim hook) | the splice point moved | `{ entries = quarto_pandoc_shim_filters }` between `init` and `normalize` in the assembly |
| uncataloged (docx internal metadata) | the `post-finalize` entry is now a marker | the `Meta` handler is in that marker's `make` |

Rows 1, 7 and 9 applied without a conflict; row 9's guard landed inside `resource_refs_image`.

Rows 15, 16, 18, 19 and 20 touch `crossref/format.lua`, `customnodes/floatreftarget.lua`, `quarto-post/latex.lua`,
`quarto-post/typst-css-property-processing.lua` and the two `hypersetup.latex` partials: none of the four files this plan
rewrote.

### Results

- **luaunit:** 27 tests in `filter-loader.test.lua`, seen failing first (no `filter_loader.lua`), all passing. The other
  `tests/unit-lua` files and the 125 script tests pass; `check-trees`, `check-bundle-chunks` and `check-lua-syntax` pass.
- **List identity:** `scripts/ci/identity.sh` is green: 94 entries, markers included, for typst, html, docx and latex
  against Quarto 1's own `main.lua` at `4550edb47`.
- **Replay oracle:** the carry's `filters/`, `pandoc/` and `formats/` were copied over q2's subtree without committing, and
  `cargo nextest run -p quarto-core` ran: `pandoc_replay_identity` passed with its 36 recordings (stderr included) and three
  mutation checks. 9833 passed, 6 failed, 36 skipped; see "Open for plan 03b".
- **Q1 differential (decision 40):** `scripts/q1-differential --q1-root ~/src/quarto-cli-qpr-scratch`, Deno 2.9.8,
  pandoc 3.13: 41 of 41 identical, no allow-listed difference. The fixtures already covered revealjs and JATS; the added
  extension fixture injects a filter at seven entry points and its output shows all seven, in order. The added book fixture
  is identical in html, epub, docx and latex, and its epub shows the markdown and raw image targets re-anchored. Its typst
  render fails the same way with Quarto 1's own trees, so typst is not listed for it. That run compared the book alone, on
  the same filter trees as the 41.
- **Standalone consumer:** `crossref/crossref.lua` run with pandoc on a document with a figure, a theorem, a table and
  citation and license metadata gives byte-identical JSON before and after.
- **Locals** (`luac -l -l -p` on the chunk as quarto-cli's `buildFilter` writes it): `main.lua` 179 to 177,
  `crossref/crossref.lua` 110 to 114, `quarto-init/quarto-init.lua` 13 to 13.

### Details and choices the plan left open

- **`main.lua` keeps the running order.** It passes `quarto_filter_loader.build` an assembly of segment names, entry-point
  markers and, in the carry, the shim's built entries. The specs are in `modules/default_groups.lua`, the registry in
  `modules/filter_registry.lua` and the loader in `modules/filter_loader.lua`. Plan 03a moves the markers and the order
  into the loader when it adds `assembly(ctx)`.
- **`add_entry`, `add_segment` and the profile facade are not built;** plan 03a adds them. `add_default`, sealing,
  `materialize(spec, chosen, origin)` and `materialize_specs` are.
- **A name from another segment is an error** in `resolve`, beyond the errors the test specification lists.
- **`resourceRefs()` stays** as the two members combined, for `quarto-init/quarto-init.lua`.
- **The locals floor of 25 spare is not met, and could not be:** plan 07.1 measured 21 spare at the pin before the seam.
  This plan leaves 23.
- **Two defects in the plan 01c identity job, fixed here** (`scripts/check-identity`, tests first): it compared the dump's
  `name` (the registry key) instead of the emitted name, and it did not point the params blob's `/scrubbed/q1` paths at the
  extracted Quarto 1 tree. Neither could show before a loader existed.

### Replay on the plan 04b corpus

Plan 04b landed before this plan did and grew the corpus to 101 recordings. With the carry tip `fc9bb665` copied over the
subtree again, `cargo nextest run -p quarto-core -E 'test(/pandoc/)'` replayed them: the identity oracle passed with its
three mutation checks, and `pandoc_replay_mutations` passed, the `single-file-book-guard` mutation included (run on its own,
because the first attempt could not execute a test binary that had been deleted from `target/`). The only other failures
are the six of "Open for plan 03b". After the rebase onto 4b, the gate (`cargo fmt --check`, clippy and nextest for
`quarto-core` and `xtask`) passed on the unmodified tree: 10240 passed, 36 skipped.

### Open for plan 03b

The first q2 pull of the carry fails six `quarto-core` tests until they are updated. Five assert literal text of the old
`main.lua`: `pandoc_filters::test_shim_group_shape_and_patch_markers` and `test_shim_splice_position`,
`pandoc_filters_patch::test_docx_fixups_is_registered` and `test_main_lua_assignment_gate_converted`, and
`pandoc_shim::test_route_n_requires_post_init_position`, whose text replacement now matches nothing. The sixth,
`pandoc_request_prepare::golden_file_is_structurally_current`, is the expected golden regeneration.
