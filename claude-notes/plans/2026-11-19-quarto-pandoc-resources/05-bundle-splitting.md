---
title: '05 - Declarative bundles: members as registry entries'
date: 2026-11-19
date-modified: 2026-11-20
description: 'Turns the combineFilters bundles in Quarto 1''s filter list into declarative lists of named members, so a host profile can drop one member without losing its siblings. A prerequisite of the profile seam in plan 03.'
status: draft  # Granularity, re-bundling and row 12 settled 2026-11-20; needs the spike results.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repo changed:** `quarto-pandoc-resources` (and q2 through the subtree)
**Runs:** after plan 04 (it needs the identity proof), before plan 03
**Depends on:** [04 replay oracle](04-replay-oracle.md)

## Why this is now a prerequisite

The profile (plan 03) composes the filter list. A list is only as fine as its entries, and several
entries in Q1\'s list are bundles built with `combineFilters`: `normalize-combined-1` and
`normalize-combine-2` (its real name), the `pre-combined-*` entries, `post-figureCleanupCombined`, the
`finalize-combined*` entries, and `init-metadata-resource-refs`. A bundle is one traversal, so a
member cannot be dropped by dropping an entry. Two q2 patches depend on exactly that:

- **Image anchoring (patch row 9).** `init-metadata-resource-refs` is `combineFilters({
  file_metadata(), resourceRefs() })` (`main.lua:248-251`). q2 needs `file_metadata()` and not
  `resourceRefs()`. The two must share a traversal because `resourceRefs` reads
  `currentFileMetadataState()`, which `file_metadata()` maintains while it walks (verified
  2026-11-20: `file_metadata()` is the single writer of `fileMetadataState`, in
  `common/filemetadata.lua`, and its position is positional). With declarative members the q2
  profile omits `resource_refs`, and no parameter, mode or patch is needed.
- **Book numbering (patch row 12) does not need this plan.** q2 *can* populate
  `currentFileMetadataState()` (plan 08, row 12), so the patch reverts and `book_numbering` stays as
  Q1 wrote it. It is still one of 18 members of `pre-combined-figures-theorems-etc`, which matters for
  naming and for plan 06.

The survey (unverified) found that the 20 members of the two pre bundles range from "obviously
excludable" to "format-specific back-end work that must stay"; plan 06 needs them nameable too.

Separately, some entries mix concerns inside one filter (the survey\'s `SPLIT` rows: `normalize`,
`astpipeline-process-tables`, table-captions, code-annotations, fig-alt, `line_numbers`). Naming
cannot separate those; they need a patch or a keep-with-reason decision, which is a per-filter
question left to the review sessions.

## Inventory (verified 2026-11-20, `main.lua` and `normalize/astpipeline.lua` in the carried tree)

| Bundle (line) | Members, in order |
|---|---|
| `init-metadata-resource-refs` (`main.lua:248`) | `file_metadata`, `resourceRefs` |
| `normalize-combined-1` (`astpipeline.lua:309`) | `extract_latex_quartomarkdown_commands`, `forward_cell_subcaps`, `parse_extended_nodes`, `code_filename`, `normalize_fixup_data_uri_image_extension`, and an **anonymous** `Str` table (the `":::"` warning), which needs a name |
| `normalize-combine-2` (`astpipeline.lua:331`; the real name, not `-combined-2`; no `traverser`) | `parse_md_in_html_rawblocks`, `parse_floatreftargets`, `parse_blockreftargets` |
| `pre-combined-hidden` (353) | `hidden`, `content_hidden` |
| `pre-combined-figures-theorems-etc` (405-425), 18 members | `file_metadata`, `index_book_file_targets`, `book_numbering`, `include_paths`, `resource_files`, `quarto_pre_figures`, `quarto_pre_theorems`, `docx_callout_and_table_fixup`, `engine_escape`, `line_numbers`, `bootstrap_panel_input`, `bootstrap_panel_layout`, `bootstrap_panel_sidebar`, `table_respecify_gt_css`, `table_classes`, `input_traits`, `resolve_book_file_targets`, `project_paths` |
| `post-combined-cites-bibliography` (451) | `indexCites`, `bibliography` |
| `post-figureCleanupCombined` (471) | `latexDiv`, `responsive`, `quartoBook`, `reveal`, `tikz`, `pdfImages`, `delink`, `figCleanup`, `responsive_table` (`reveal()` is itself a nested `combineFilters`, `quarto-post/reveal.lua:8`) |
| `finalize-combined` (608) | `file_metadata`, `mediabag_filter`, `inject_vault_content_into_rawlatex` |
| `crossref-combineFilters` (704) | `file_metadata`, `qmd`, `sections`, `crossref_figures`, `equations`, `crossref_theorems`, `crossref_callouts` |

Two more bundles live outside `main.lua` and are **not** in this plan: `crossref/crossref.lua:185` and
`quarto-init/quarto-init.lua:27`. They serve the standalone consumers, so the loader leaves them
alone. Plural `filters=` entries (`post-ipynb`, `post-render-typst`, `layout-lightbox`, `flags`) are
sequential sub-passes addressable only as `name-j`; decide whether they count as members (open
question below).

**Semantics (verified):** `combineFilters` is keyed by node type; per key it threads `current`
through the member functions in member order; key order across keys is `pairs` order, so unordered.

**Shared state and traps (verified):**

- `file_metadata()` is the single writer of `fileMetadataState` (`common/filemetadata.lua`) and the
  state is **reset after every entry, including skipped ones** (`runemulation.lua:114-116`;
  `main.lua:793`; the earlier text omitted this). Readers: `resourceRefs`, `include_paths`,
  `book_numbering`, `index_book_file_targets`, `resolve_book_file_targets`,
  `crossref/sections.lua:37,43,54`, `crossref/format.lua:268` and `common/error.lua:31`. A
  `file_metadata` member must therefore share a traversal with each consumer.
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
  skipped until `process_shortcodes` builds the filter lazily (plan 08).
- **Shared state.** Members such as `file_metadata()` produce state that siblings (`include_paths`,
  `project_paths`) read within one traversal. Dropping one member can change another\'s behavior.
- **The `-- [import]` inlining and the 200-local limit** apply to any code added to `main.lua`
  (margin is 25 of 200 at v1.11.6, v1.11.7 and v1.12.3, verified with a replica of `buildFilter`;
  q2\'s patched tree already overflows by one). The registry code goes in a `do` block or a module
  under `modules/`.
- The change touches `main.lua` and `normalize/astpipeline.lua`. q2 already modifies
  `astpipeline.lua` (58 changed lines, the `inline-css` patch, which plan 08 turns into a service).
  Checked 2026-11-20: the hunks do not overlap (q2 edits at about `@@ -44,42`, `-107` and `-214`; this
  plan edits the return list near lines 298-345), so the order 05, 03, 08 is textually safe; the
  services seam from plan 03 must precede row 7 anyway.

## Test specification (first)

- [ ] **Identity.** With no member dropped, the rebuilt bundles produce the same output as Q1\'s
  current bundles on the plan 04 corpus (the identity mode of the replay oracle) and the same list
  element for element. This is the plan\'s central test.
- [ ] **Member order and traversal.** A test with two members that handle the same node type shows
  the same interleaving before and after.
- [ ] **Dropping a member.** Omitting `resource_refs` from `init-metadata-resource-refs` leaves
  `file_metadata()` running and changes only the image targets; `file_metadata` state is still
  available to later entries.
- [ ] **Unknown, duplicate and empty members fail** with `assert(false, ...)`, never `error`.
- [ ] **Locals.** The registry code adds no more than a recorded number of main-chunk locals; the
  `luac -p` bundle check passes.

## Checklist

- [x] (Done 2026-11-20; see the table above.) Derive the inventory from `main.lua` and `normalize/astpipeline.lua`: which entries are
  bundles, the members of each in order, and which pairs share state.
- [ ] Write down `combineFilters` semantics (interleaving per node type, traverser, flags).
- [ ] Implement declarative bundles behind the registry, with the identity test first.
- [ ] Verify the shim and `file_metadata()` interactions still hold with the spike\'s measurements.
- [ ] Record the member names that plans 06 and 08 depend on.

## Decisions

- Name **every** member (uniform, and plan 06 needs them); store each bundle as an ordered name list in
  the registry; the loader rebuilds the bundle with `combineFilters` over the chosen members **in
  original order, re-bundling consecutive members of one original bundle into one traversal** (a profile
  may drop members but not restructure bundles); give the anonymous `Str` member a name; leave the two
  standalone bundles alone. The order against plan 08 is textually safe (above).
- The bundle definitions live in a module under `modules/`, loaded by the loader\'s explicit-path helper
  (plan 03), not in `main.lua`; the `do ... end` seam costs no locals either way.
- A profile may drop a member but not register a replacement for one: row 12 reverts, so no patch needs
  member replacement. Revisit only if one does.

## Open design questions

- **Plural `filters=` entries:** do `post-ipynb`, `post-render-typst`, `layout-lightbox` and `flags`
  count as members (`name-j`)? `coalesce_filters` drops `traverser` and metadata for them
  (`runemulation.lua:168-173`), which a rebuilding loader must reproduce.
- **The SPLIT rows** need per-filter decisions that the user owns (the Tier 2 sessions).
