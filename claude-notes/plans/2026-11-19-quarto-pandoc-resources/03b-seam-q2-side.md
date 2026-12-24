---
title: '03b - Registry and profile seam, q2 side'
date: 2026-12-01
description: 'Pulls the shared repo''s seam into q2 and writes q2''s host profile, the generated excluded table, the ledger schema and bootstrap, the classification and drift tests, and the WASM gate.'
status: done
id: "3b"
depends-on: ["3a", "2a", "4b"]
size: 2
files:
  # in q2; the ledger is new, named from the plan
  - crates/quarto-core/filter-host/ledger.jsonl
  - crates/quarto-core/filter-host/filters/quarto2-shim.lua
  - crates/quarto-core/filter-host/filters/quarto2-shim-probe.lua
  - crates/quarto-core/src/pandoc_filters/mod.rs
  - crates/quarto-core/src/pandoc_filters/bundle.rs
  - crates/quarto-core/src/pandoc_filters/harness.rs
  - crates/quarto-core/src/pandoc_filters/params.rs
  - crates/quarto-core/src/pandoc_filters/diagnostics.rs
  - crates/quarto-core/schemas/pandoc-request.golden.json
  - crates/quarto-core/tests/integration/main.rs
  - crates/quarto-core/tests/integration/pandoc_shim.rs
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 (`filter-host`, the `gen-excluded` xtask, tests, hub-client wasm tests)
**Starts when done:** [03a seam, shared repo](03a-seam-shared-repo.md), [02a q2 consumes the repo](02a-q2-consumes-repo.md), [04b corpus](04b-corpus.md)
**Blocks:** [06a](06a-census.md), [08a](08a-upstream-fixes.md), [08b](08b-seam-consumers.md), [08c](08c-q2-rust-rows.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

This plan is the q2 half of the seam; [plan 03a](03a-seam-shared-repo.md) is the shared-repo half (the loader, the contract and the repo-side tests).

## Depends on

- [3a](03a-seam-shared-repo.md): the shared-repo loader, contract and profile discovery.
- [2a](02a-q2-consumes-repo.md): q2 consuming the repo as a subtree.
- [4b](04b-corpus.md): the corpus and identity driver that prove the profile changes no output.

## Done when

q2\'s profile resolves to today\'s chain element for element, the replay oracle shows identical output, the classification and drift tests and the WASM gate pass, the clippy, nextest and WASM-gate commands named in the checklist pass, and the Q1 differential re-run is recorded; record `git rev-parse HEAD` (q2) and the repo tip SHA here (decision 61).

Dependents rely on: plan [6a](06a-census.md), the profile and ledger seam on the q2 side; plan [8a](08a-upstream-fixes.md), the q2-side registry and profile seam; plan [8b](08b-seam-consumers.md), the q2-side registry and profile seam; plan [8c](08c-q2-rust-rows.md), the q2-side registry and profile seam; plan [9](09-gates-and-first-push.md), the q2 seam with its recorded SHAs.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 10: q2 owns its host side in `crates/quarto-core/filter-host/filters/...`.
- 14: Unclassified entries do not run.
- 16: Baseline freeze rule.
- 21: CI.
- 29: The profile\'s `excluded` table is generated one way from plan 06\'s ledger.
- 35: The assembly schema is named segments mirroring Q1\'s group tables.
- 37: Row 9 mechanism: split `resourceRefs()` into two members.
- 40: The Q1 differential runs at the end of each of plans 05, 03b and 08c.
- 42: The ledger bootstrap is written in plan 03.
- 53: The pruning ledger lives at `crates/quarto-core/filter-host/ledger.jsonl`.
- 55: Plan 05 lands the registry skeleton; plan 03 adds the profile.
- 61: Gate evidence is bound to commits.
- 74: The ledger derives the `excluded` status; "latest corpus" is file order.
- 75: A whole-bundle removal is one parent row with `members_removed`.
- 76: `removed` needs a run on a reachable fixture.
- 88: The generated `excluded` table is a sibling file.
- 91: Q2-side gates and reports are explicit.
- 97: Contract skew is loud.
- 126: The census writes `census.jsonl`; the loop driver writes `reach`.
- 128: Each plan that changes the shared repo lands on `main`, then rebases the carry.
- 145: The documents the epic leaves behind stand without the epic.
- 164: Everything on q2 main before the epic lands goes into the shared repo and is not assumed Q1-safe; each q2-originated change has its own patch-catalog row with a Q1-safety analysis (plan 08a owns the rows). Here the rule governs the shim move: the shim\'s reads of Q1 internals are an explicit analysis item below.
- 165: The TeX family (latex, beamer; pdf shares latex\'s pandoc leg) joins the oracle, so the classification test and the params blobs cover it.
- 166: Embedding goes through the `quarto-resources` crate; the `filter-host/filters` root is an in-package `include_dir!` in `quarto-core`.

## Overview

The shared repo\'s loader finds `modules/quarto-host-profile.lua`; q2 supplies that file from `crates/quarto-core/filter-host/`, together with the shim, its probe and q2\'s services. This plan moves the q2-only pieces there, generates the profile\'s `excluded` table from the ledger, and adds the q2-side tests that no repo CI can run (they need q2\'s Rust, its replay tool and pandoc.wasm).

## The filter-host directory and the hash

The three repo trees reach `pandoc_filters/mod.rs` as `&'static Dir` references to `quarto_resources::PANDOC_FILTERS_*` items; the embed lives in the `quarto-resources` crate, whose package root is `resources/` (decision 166). The `filter-host` directory is not under `resources/`, so it is an in-package `include_dir!` in `quarto-core`, rooted at `$CARGO_MANIFEST_DIR/filter-host/filters` (never at `filter-host` itself: `ledger.jsonl` and the generator\'s inputs stay outside the embed root, so a ledger append never moves `share_tree_version`). Give its static the same `&Dir` shape as its neighbors, collect it in `share_tree_entries()` with no special case, and add it to `extract_share_tree` in `pandoc_filters/bundle.rs`, which extracts the share tree separately from `share_tree_entries()`. Extend the existing `crates/quarto-core/build.rs` (today it only copies two ts-packages bundles into `OUT_DIR`) with `quarto_build_support::watch_dir` for this root if the no-op-rebuild check (`cargo xtask check-noop-rebuild`) shows the embed is not tracked; the `resources/` trees are watched by `resources/build.rs` (plan 02a). `share_tree_entries()` sorts and then dedups by path, so a colliding path silently drops one file: a collision test asserts that no `filter-host` path equals a repo path (compared case-insensitively, because `extract_share_tree` writes to a case-insensitive filesystem on Windows) and covers both `share_tree_entries()` and `extract_share_tree`. Update `entries_are_sorted_unique_and_cover_the_three_trees` in `pandoc_request/share.rs` for the fourth root. The generated `excluded` table is `filter-host/filters/modules/quarto-host-excluded.lua`, next to the profile (this fixes the file name that decision 88 left open). A test asserts that no `share_tree_entries()` path ends in `.jsonl` or sits outside `filters/`. The xtask and the tests read the ledger by file path, never through the embed. This epic edits no pampa Lua file (`io_wasm.rs`, `os_wasm.rs`, `lua/filter.rs`, `lua/shortcode.rs`), so `.claude/rules/wasm.md`\'s `wasm_lua.rs` requirement does not apply: the loader, the registry, the validation and the dump run inside pandoc (native, or pandoc.wasm in the worker) on the request-built mount at `constants().share_root`, not on the `/project/` VFS. The WASM proof is the pandoc.wasm gate (`recordingParity` and `goldenParity` load the live profile). The dump hook, the shadowing test and the Q-20-3 loader-failure tests run native only; nothing in this plan exercises the dump under WASM. Every new q2 test here is a module of the `integration` binary, listed alphabetically in `tests/integration/main.rs`.


## Failures that reach a q2 user (verified against `pandoc_filters/diagnostics.rs` and under pandoc.wasm)

- A Lua error at load time (a syntax error in the profile, a non-table return, an `api_version`
  mismatch, an unknown segment or mode) makes pandoc exit non-zero with `Error running filter
  '.../main.lua': <message>`, and q2 turns a non-zero exit into **Q-20-3**, whose title carries pandoc\'s
  stderr (native and browser). No new Q- code is needed, so the `error-docs-page-missing` and `error-docs-sidebar-unlisted` lints do not apply; add one line to the existing stub `docs/errors/pandoc/Q-20-3.qmd`: a message that starts with `quarto-host-profile:` is a Quarto build inconsistency, so report it with the full stderr; in a development build, run `cargo xtask build-all`, and if the message persists, re-pull the subtree with `cargo xtask pull-pandoc-resources pull`. A user cannot supply a profile (the share tree comes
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
  right for Q1 and unsafe for q2, so q2\'s request construction fails with **Q-0-1** (Internal Error; not a render warning) when `share_tree_entries()` lacks `filters/modules/quarto-host-profile.lua`, with the text `embedded filter tree lacks filters/modules/quarto-host-profile.lua; rebuild the embeds (cargo xtask build-all) or re-pull the subtree (cargo xtask pull-pandoc-resources pull --from <clone> --ref <tag-or-sha>)`; test it.


## TeX marker pairs and the params the filters read for TeX

These were part of the ordering invariants in plan 03a; they are q2-side because the mapping file and its Rust test live in q2.

- **The TeX marker pairs.** `crates/quarto-core/src/tex_fixup/` resolves text markers that Lua
  emits. The Rust pass does not depend on filter order (it reads Pandoc\'s written `.tex`; nothing
  in `tex_fixup/` names a filter) but on the set of entries that emit them. Six pairs have a marker:

| Marker | Lua emitter | Registry entry | Rust slot |
|---|---|---|---|
| `%quarto-define-uuid:` | `customnodes/floatreftarget.lua` (the `%quarto-define-uuid:` raw inlines) | `post-render_extended_nodes` | `Guids` (`floats.rs`, `DEFINE_START`) |
| `%quartopost-sidecaption-206BE349` | `layout/latex.lua` (`latexWrapSignalPostProcessor`) via `layout/columns.lua` | `layout-columns` | `Sidecaption` (`margin.rs`, `SIDECAPTION_BEGIN`) |
| `% quarto-tables-in-margin-AB1927C9` | `quarto-post/latex.lua` (the margin-table raw blocks) | `post-render-latex` | `TableColumnMargin` (`margin.rs`, `MARGIN_TABLES_BEGIN`) |
| `5CB6E08D-list-annote-N` | `quarto-pre/code-annotation.lua` | `pre-code-annotations` | `CodeListAnnotation` (`annotations.rs`) |
| `%bib-loc-124C8010` | `quarto-post/bibliography.lua` | `post-combined-cites-bibliography` | `BiblatexRefsDiv`, `NatbibRefsDiv` (`bibliography.rs`, `BIB_PLACEHOLDER`) |
| `{?quarto-cite:ID}` | `layout/cites.lua` | `layout-cites-preprocess`, `layout-cites` | `BiblatexCite`, `NatbibCite` (`bibliography.rs`, the cite regex) |

  The Rust `Slot` enum has **20** slots in all (`tex_fixup/mod.rs`, `enum Slot`; verified): `Sidecaption`,
  `CalloutFloatHold`, `TableColumnMargin`, `Guids`, `BiblatexRefsDiv`, `NatbibRefsDiv`,
  `SuppressBiblatexBibliography`, `BiblatexCite`, `SuppressNatbibBibliography`, `NatbibCite`,
  `IndexAndSuppressCiteprocBibliography`, `CleanReferencesChapter`, `LongtableBottomCaption`, `SideNote`,
  `CaptionFootnote`, `CodeAnnotation`, `CodeListAnnotation`, `TableSidenote`, `LongtableSidenote`,
  `PlaceCiteprocBibliography`. The other 14 act on writer output that depends on Lua behavior without a
  marker (inferred). Also depended on without a marker: tcolorbox from callouts
  (`quarto-post/latex.lua`, the callout `tcolorbox` raw inlines), `\footnote` and `\sidenote` conversion from `render_latex_fixups`
  (`post-render-latex-fixups`, `render_latex_fixups` in `quarto-post/latex.lua`), and the `sidenotes` package from
  `layout/meta.lua` (`layout-meta-inject-latex-packages`). Any TeX-family list must keep those
  entries plus the crossref group.

  A literal grep is fragile: `%quartopost-sidecaption-206BE349` is built by concatenation
  (`layout/latex.lua`, `'%quartopost-' .. token`), so grepping for the whole marker in
  `filters/` finds nothing; the tokens `206BE349`, `AB1927C9`, `5CB6E08D` and `124C8010` do grep.
  **Decided: a q2-owned mapping file**, slot to `{token, lua_entries[]}`, with a Rust test that asserts
  each token occurs in the vendored Lua (grep the unique token), each listed entry exists in the
  registry, and each entry is in the resolved list for every TeX-family format (use the
  `run_probe_filter` pattern in `harness.rs`). Mutation check: drop an entry and the `tex_goldens`
  snapshot must diff. It stays q2-side because the shared repo carries no q2 names and `tex_fixup` is a q2
  module. Q1\'s TypeScript postprocessor (`format-pdf.ts`) consumes the same markers, so shared token data
  is an optional later, Q1-safe step (nothing reads it by default).

**Params the filters read for TeX** (`tex_params.rs`, `params.rs`): `pdf-engine` (`init.lua`),
`reference-location` and `citation-location` (`layout/meta.lua`), `text-highlighting`
(`quarto-pre/code-annotation.lua`), `cite-method` (`layout/meta.lua`,
`quarto-post/bibliography.lua`, `init.lua`), and `number-sections` and `number-depth` for
beamer (`crossref/sections.lua`). Pruning a filter that reads one of these changes TeX
output. `TinyTexBinDir` is read only by `init.lua`.


## Excluded entries (representation)

The representation of the `excluded` table (its shape, `formats`, `when` and the classification rule) is specified in plan [03a](03a-seam-shared-repo.md), "Excluded entries (representation)", because 03a implements it and starts before this plan. This plan\'s generator produces that shape from the ledger (next section).


## Ledger schema (decisions 74 and 75)

The ledger is `crates/quarto-core/filter-host/ledger.jsonl` (decision 53): append-only, one JSON object per line, one or more rows per entry (the last row per name wins). Plans 06a and 06b append rows and refer here; this plan writes the bootstrap rows and the generator.  `origin` is not a ledger column (it exists only in the dump\'s `registry`, plan 05 "Schemas"); the dump\'s `name` is the ledger\'s `entry`.

| Column | Type | Nullable | Written by | Maps to |
|---|---|---|---|---|
| `entry` | text | no | bootstrap, loop | the registry name (`<bundle>/<member>` for a member; the parent name for a plural `filters=` entry or, with `members_removed`, a whole bundle) |
| `verdict` | `kept`, `removed`, `review-queue`, `excluded-pending` | no | bootstrap (`kept`), loop | `removed` selects the `status` below; `kept`, `review-queue` and `excluded-pending` never reach the table (decision 74) |
| `reason` | text | no | loop, human | `excluded[name].reason` |
| `evidence` | text | yes | loop | stays in the ledger; a `dropped` row must name a Rust test or transform path plus a fixture (decision 76) |
| `run_id` | text | yes | loop | stays in the ledger |
| `corpus_id` | text | no | loop (`"bootstrap"` for bootstrap rows) | the generator\'s "latest corpus" rule below |
| `baseline_share_tree_id` | text | no | loop (plan 00\'s BASELINE-RECORDING-ID, the `recordings/share/<id>` name, for bootstrap rows) | stays in the ledger |
| `tier` | `1` or `2` (plan 06b\'s tiers) | yes | human | stays in the ledger |
| `needs_rust` | boolean | yes | human | stays in the ledger |
| `side` | `rust`, `lua`, `undecided`, `rust-relies-on-lua` | yes (null at bootstrap) | human | selects `inert` or `dropped` |
| `reach` | `q2`, `synthetic`, `none` | yes (null at bootstrap: unmeasured) | loop driver, joining plan 06a's `census.jsonl` with plan 04b's `corpus-manifest.json` (decision 126) | stays in the ledger; the evidence rule for `kept` (plan 06b) |
| `fixture` | text (a recording or corpus fixture name) | yes; required on `excluded-pending` rows | human, loop | stays in the ledger; the generator checks that `census.jsonl` has a line for this entry and fixture with `ran = true` (decision 74) |
| `gate` | `{ param = "..." }` or `{ flag = "..." }` (a JSON object) | yes at bootstrap; required on rows that derive `inert` (decision 74) | human, loop | `excluded[name].gate` |
| `owner` | text | yes at bootstrap; required on rows that become excluded | human | `excluded[name].owner` |
| `revisit` | text | yes at bootstrap; required on rows that become excluded | human | `excluded[name].revisit` |
| `formats` | list of format names | yes | human, loop | `excluded[name].formats` |
| `when` | `{ param = "..." }` (a JSON object) | yes | human, loop | `excluded[name].when`; a row sets at most one of `formats` and `when` |
| `members_removed` | list of member names | yes; only on a parent row | loop | the generator expands it to member rows (decision 75) |

**Status mapping (decision 74).** The table has two statuses. For `verdict == "removed"`, `status = "dropped"` iff `side ==
"rust"`, otherwise `"inert"`. `kept`, `review-queue` and `excluded-pending` rows stay in the list and never reach the table. A row
that derives `inert` must carry `gate`, `owner` and `revisit`; a row that derives `dropped` must carry `owner` and `revisit` (its
Rust twin replaces the gate; decision 74). The generator fails with the entry name when a required field is missing, so an entry
with no known gate stays in the list until someone finds the gate or writes the Rust replacement and marks `side = rust` (decision
74). A row that sets both `formats` and `when` also fails in the generator. The generator writes
`crates/quarto-core/filter-host/filters/modules/quarto-host-excluded.lua` (inside the embed root, decision 88; the ledger sits one
level up, outside it); the profile loads it through the loader\'s explicit-path helper, and `--check` compares bytes after CRLF
normalization (decision 88).

**Which rows the generator reads (decision 74).** The generator takes the last row per name in file order. "The latest corpus" is
the `corpus_id` of the last real (non-bootstrap) row in the file. A name whose last row carries `"bootstrap"` is read as `kept`. A
name whose last row carries an older real `corpus_id` gets no excluded row, so it appears in neither the list nor the table, and
the classification test fails hard (decision 14) until the name is re-judged on the latest corpus. That staleness rule applies
only to rows that would exclude the name: a stale `kept` row leaves the name in the list and passes. If the file has no real row
yet (the state at the first push), every name reads as `kept` and the table is empty (decision 74).

**Whole-bundle removal (decision 75).** Plan 05 forbids naming a bundle by its parent in an assembly, so dropping a whole bundle means excluding every member; leave-one-out proves single-member removals only. A whole-bundle removal is therefore one ledger row on the parent with `members_removed: [...]`, verified by the combined run (plan 06b, stage 6). `gen-excluded` expands it into one excluded row per listed member, each carrying the parent row\'s `status`, `reason`, `gate`, `owner` and `revisit`. The classification test counts the expanded member names. The expansion runs after the per-name pass and overrides any older row for a listed member, bootstrap `kept` rows included; a member row from the same or a later real corpus than the parent row is an error, and so is a listed member that is `required` (decisions 29 and 75).

## Test specification (first)

- [x] **Generator rules of decisions 74, 75 and 88.** A `removed` or `excluded-pending` row on a `required` name fails in the generator (decision 29); an `inert` row without `gate`, `owner` or `revisit`, or a `dropped` row without `owner` or `revisit` (a `dropped` row needs no `gate`, decision 74), fails with `row '<name>' lacks <field>; an excluded entry needs owner and revisit, and a gate when it is inert; add the field or keep the entry in the list` (tests: an `inert` row without `gate` fails; a `dropped` row without `gate` passes); a row with both `formats` and `when` fails; a `members_removed` row naming a `required` member fails; a member row from the same or a later real corpus than its parent fails; a name that is both in the hand-written assembly and in the generated table fails (mutation check: add a duplicate); with no real row the table is empty; a stale `kept` row passes.
- [x] **Harness hook for the dump.** `harness.rs` takes no environment (`run_main_lua(ast_json, to_format, params_blob_json, out)`), so `QUARTO_HOST_DUMP` (decision 55) cannot be set through it today: extend it with an environment pass-through (q2\'s native pandoc spawn calls `.env_remove("QUARTO_HOST_DUMP")` unless the harness sets it, so an exported variable never makes a production render write a file; a test asserts it, and `pandoc_request_contract`\'s env-key check asserts that a request\'s `env` never carries the key), then build the params blob per format from the recordings\' `env.json` (docx, pptx, epub, typst, and gfm, odt, latex and beamer once plan 04b\'s recordings exist; decision 165) and from `tex_params` where a TeX-family recording has no `env.json`. The classification test covers exactly those formats. HTML, revealjs and dashboard are native in q2 (`PandocTarget::for_identifier` returns `None` for them), so a render of them builds no pandoc request, has no filter list and needs no blob; the Q1 differential below covers them.
- [x] **Message texts of the classification tests.** A default entry that is neither classified in the ledger nor excluded fails with `entry '<name>' is in the repo's default list but neither classified in the ledger nor excluded; append a row for '<name>' to crates/quarto-core/filter-host/ledger.jsonl and run cargo xtask gen-excluded, or exclude it with its required fields; see CONTRACT.md, Contributing`; a profile that drops a member the repo no longer defines fails with `profile drops member '<m>' of '<bundle>' that the repo no longer defines; update crates/quarto-core/filter-host/...` (the Rust test emits this one, so it carries no `quarto-host-profile:` prefix; the loader has no q2 names). The arity-pin test fails with `QUARTO_CLI_PIN changed: update ROUTE_N_ARITY_RECORDED_AGAINST_PIN and re-check the seven arity rows; see dev-docs/pandoc-resources-pull.md`, and the drift test fails with `generated quarto-host-excluded.lua is out of date; run cargo xtask gen-excluded`. Each test asserts the text.
- [x] **`dev-docs/filter-host.md`** (decision 145): the document a maintainer needs to change the ledger without the epic. It holds the ledger schema table above (columns, types, who writes them, what each feeds), `cargo xtask gen-excluded` and `--check`, the classification and drift tests with the message texts above, and how to add a ledger row. It cites no plan file and no decision number, only the rule. `CONTRACT.md`'s Contributing section (plan 03a) links it.
- [x] **User filters through q2\'s profile.** For each q2 format the dumped `list` (plan 05) contains the eight entry-point markers in the order pre-ast, post-ast, pre-quarto, post-quarto, pre-render, post-render, pre-finalize, post-finalize; one `render_document_to_file` case injects a Lua and a JSON user filter at two markers, each writing its name to a file, and asserts the order relative to a named neighbor. A user filter file named like a registry entry (`normalize.lua`) neither collides nor is renamed: user filters are injected by path and never enter the registry (`CONTRACT.md` says so, plan 03a).
- [x] **Regression guards pass on creation.** The identity test (the profile resolves to today\'s chain) is a regression guard, not a fail-first test: record the mutation check that turns it red (drop one entry from the profile).
- [x] **Identity (q2 CI).** q2\'s profile resolves to today\'s chain element for element (the
  shim between init and normalize), and the replay oracle (plan 04a) shows identical output.
- [x] **Classification (q2 CI, decision 21).** Every registry name with `origin = "default"` appears in a list or in an `excluded` table with a reason (profile-made names, the shim, are checked only by presence in the resolved list); an unclassified name fails hard (decision 14); mutation-check with a dummy entry. The
  check runs on the profile\'s list and excluded table, per format (a `formats` entry applies only to
  the formats it names; a group the assembly gates out for a format counts as classified only when the mode
  licenses the omission, that is `mode.crossref_numbering ~= "internal"` for the crossref group, the value the
  assembly itself reads: checked on the dumped registry, omitting the crossref group on epub and typst without
  that mode passed the rule as first written, so the rule must read the mode), the list is resolved once with no condition and once per `when` condition in the table, and each name the
  profile omits under a condition must match an entry for it (mutation-check: drop row 9\'s `when` entry and the
  single-file-book resolution fails; decision 29); a required name that is missing fails, and a required name in
  `excluded` fails, for any `formats` value (decision 29; mutation-check it
  with `init-quarto-custom-meta-init` excluded for epub, which otherwise passes here and fails only in the loader at
  render time). The test needs a dump hook in the loader (luaunit cannot load `main.lua`).
- [x] **Shadowing.** A `modules/quarto-host-profile.lua` file in the working directory is ignored by the explicit-path loader; an
  absent profile leaves `package.path` unchanged. The stray file goes in the recording\'s `fs/` directory
  (`fs/modules/quarto-host-profile.lua`), because the replay tool runs pandoc with its working directory at
  `/tmp/q2-pandoc-replay/<name>`; a stray file in the harness\'s own directory passes vacuously (verified, with a mutation that
  loads the profile by `require` and then loads the stray).
- [x] **WASM gate.** `recordingParity.wasm.test.ts` and `goldenParity.wasm.test.ts` read the **live** embedded tree through
  `wasm.get_pandoc_share_tree()` (verified) and re-render each
  document through Rust, so they load the profile on every run as soon as it is embedded, with no swap on the TypeScript side. So do `pandocHandler`, `pdfChain` and `warmPandoc` (all `.wasm.test.ts`); run all of them at the gate. The
  stored recording trees are read by `pandocHost.wasm.test.ts` and `pandocLoader.wasm.test.ts` through `loadRecording`
  (`hub-client/src/test-utils/pandocRecordings.ts`, `loadRecording`), which builds the tree from `share/<id>.manifest.json`; that lists files by
  name, so a new file is invisible to it. Swap a tree there by walking the directory (the analogue of plan 04a\'s `--share-dir`;
  verified), and do **not** recapture: the recordings stay at the baseline (decision 16). The new test extends one of these
  existing wasm tests instead of adding a probe: it covers the absent-profile default list and the loader\'s failure messages.
  Running the gate costs a nightly `build:wasm` (estimated 15 to 30 minutes and several GB). (A scratch prototype with a stub
  profile ran 59 of 59 wasm tests, and the listing-based loader replayed one recording under pandoc.wasm byte-identical to the
  native baseline; the real loader and the `quarto-host-profile` file name do not exist yet.) A broken hub-client is expensive, so
  this gates the push.
- [x] **Silent fallback.** Request construction fails when the embedded share tree lacks the profile. The test checks the logical
  path in `share_tree_entries()` after the `filter-host` directory is merged in (decision 10), so it cannot pass against the repo
  trees alone. `share_tree_entries()` is a `OnceLock` static and the embedded tree cannot be changed in a test, so write the check
  as a function over an entries slice (`assert_host_profile_present(&[ShareEntry])`), call it where the request reads
  `share_tree_version()` (the `PandocRequest` construction in `stage/stages/pandoc_write.rs`; `pandoc_request/typst_pdf.rs` also reads the version, and `import/request.rs` builds a request over an empty tree through `empty_share_tree_version()`, which the check must not reject), and test it with a synthetic slice, plus one render
  through `render_document_to_file` that shows it runs. Without a profile a Typst render exits 0 with changed output (verified).
- [x] **Loader failures reach the user as Q-20-3.** A profile with a syntax error, one that returns `5`, one that raises and one
  with `api_version = 99` each make pandoc exit 83 with `Error running filter '.../main.lua': ...quarto-host-profile: <message>`;
  feeding that stderr to `classify_pandoc_completion` gives Q-20-3 with the message kept (verified with a prototype loader and a
  scratch Rust test). No new error code is needed.
- [x] **Q-20-3 docs line.** Add the one line the design text promises to `docs/errors/pandoc/Q-20-3.qmd` (a message that starts with
  `quarto-host-profile:` is a Quarto build inconsistency, so report it with the full stderr), then run
  `q2 render --strict docs/errors/pandoc/Q-20-3.qmd`.
- [x] **Marker mapping.** The q2 mapping-file test above, with its mutation check.
- [x] **Contract (q2 half).** q2\'s profile keys are a subset of the schema in `CONTRACT.md` and `api_version` is equal; q2 keeps its own direction-2 test, the arity table widened to cover `renderEquation` plus `PROFILE_API_RECORDED_AGAINST`, mirroring the arity pin pattern (plan 03a runs the repo-side halves). **Params (decision 97):** every key in the schema\'s param table read by a non-excluded filter is either produced by `params.rs` or listed in a q2-owned `unsupplied_params` list (seed the list from the keys `params.rs` supplies now, including `insert_language_filter_params`\'s top-level `toc-title-document`, `code-summary`, `callout-*`, `crossref-*` and `environment-*` keys, so those are not listed as unsupplied) in `filter-host` with an owner and a reason; a new repo key fails the pull-check PR with the key\'s name. A test loads q2\'s profile against the lock-file schema, so a profile field the repo lacks fails here too.
- [x] **Excluded entries.** Every `inert` excluded entry whose gate is a `param` has a Rust test that
  builds the params blob for each corpus format from a fixture that actually uses the feature (a document with `code-fold`, a notebook link and so on; a blob from a fixture without the feature passes vacuously) and asserts the gate key is absent (a front-end change that
  starts emitting it fails and forces a decision); an entry gated by a `flag` is computed in Lua from the
  AST (`normalize/flags.lua`) and is not in the blob, so its test renders a fixture that contains the trigger node through the trace and
  asserts the flag stays false (a fixture without the trigger passes vacuously); an `excluded-pending` entry stays in the list, has no table row, and its ledger row names a fixture in the `fixture` column on which the entry runs (the census `ran` field of `census.jsonl`, plan 06a; decision 74). The generator rejects an `excluded-pending` row without `fixture`, and, when `census.jsonl` exists, a row whose fixture has no `ran = true` line for the entry. No `excluded-pending` row exists before plan 06b, so the check is vacuous until then; mutation-check it with a dummy row and a dummy entry.
- [x] **Ordering (q2 resolved list).** The shared ordering table of plan 03a is checked against each of q2\'s resolved lists, with the shim-after-`init` and shim-before-`normalize` rules, which stay in `filter-host`; the six marker-pair entries are present in every TeX-family list.
- [x] **Ledger and generator (decisions 74 and 75).** Unit tests for `gen-excluded`: `removed` with `side = rust` becomes `dropped` and with any other `side` becomes `inert`; `excluded-pending`, `kept` and `review-queue` rows emit nothing; a `members_removed` parent row expands to one row per member; a name whose last row is from an older real corpus emits no row and the classification test fails on it; a `dropped` row with null or empty `evidence` is rejected; `--check` fails when the generated file differs from the checked-in one (compared after CRLF normalization on both sides, decision 88; a second run on the same ledger is byte-identical).
- [x] Widen `ROUTE_N_GLOBAL_ARITY` / `test_arity_table_is_pinned` (`pandoc_shim.rs`) to cover `renderEquation`, add `PROFILE_API_RECORDED_AGAINST`, and assert that q2\'s profile keys are a subset of the schema and that `api_version` is equal (the q2 half of the contract test above).
- [x] Update the marker-count and shim-position tests (`test_shim_group_shape_and_patch_markers`,
  `test_route_n_requires_post_init_position`) to the new structure in the same commit; the second
  edits the contract\'s segment layout (`modules/profile_contract.lua`), not `main.lua`\'s list and not a profile,
  because a profile cannot place the shim anywhere but between `init` and `normalize` (decision 35); keep a second
  test for the orderings a profile can break (`flags`, the pairs). Verified: swapping shim and `init` in the layout
  fails pandoc in `common/options.lua:15` on the crossrefs fixture.


## Checklist

- [x] **Gates at each landing (decision 91).** `cargo clippy -p quarto-core -p xtask --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo nextest run -p quarto-core -p xtask`, `cargo xtask lint`, the Windows cross-check `cargo clippy -p quarto-core -p xtask --all-targets --target x86_64-pc-windows-msvc -- -D warnings` (the drift test compares generated Lua text), and the WASM gate. Record an end-to-end `cargo run --bin q2 -- render <fixture> --to docx` and `--to typst` with the invocation, a snippet and a note that the output was inspected (the profile loads in every non-HTML render). Regenerate goldens with `TINYTEX_DIR=/nonexistent` set, so a locally installed TeX cannot change them. Report the count and one line on each regenerated golden and snapshot. After landing, run the pull-day rebuild chain of plan 02a (`cargo xtask pull-pandoc-resources`\' printed chain) or note that `q2 preview` and `q2 mcp` were not refreshed.
- [x] Pull the subtree into q2 from the carry tip recorded in plan 03a (`cargo xtask pull-pandoc-resources pull --from <clone> --ref <carry tip>`, plan 02a's local policy; decision 128); run the q2 gates:
  `cargo clippy -p quarto-core -p xtask --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo nextest run -p quarto-core`, and the
  WASM gate (`cd hub-client && npm run build:wasm && npm run test:wasm`; the `pretest` step downloads pandoc.wasm, so
  it needs the network). Because the plan extends `hub-client/src/pandoc/*.wasm.test.ts`, also run `npm run build:all`
  and add the changelog entry in the two-commit workflow. Record `git rev-parse HEAD` (q2) and the repo tip SHA here
  (decision 61).
- [x] Write the q2-side tests above against the pulled tree and the current q2 code so they fail first, each for its own reason (the pull above supplies the dump hook the classification test reads; before it, that test would fail only on a missing file): the loader-failure tests that reach a q2 user (Q-20-3), the silent-fallback request check, the classification test and the `gen-excluded` tests.
- [x] Write the bootstrap ledger (decision 42): `crates/quarto-core/filter-host/ledger.jsonl` (decision 53) with one `kept` row
  per registry name, and write the ledger schema table above (it adds `gate`, `owner`, `revisit`, `formats`, `when` and
  `members_removed`, which the `excluded` schema needs and the ledger could not yet produce). A registry name is an entry or a
  bundle member (`entry/member`): a registry transcribed at v1.11.6 (re-count from the registry dump at the pinned head, which has
  more default entries) has 133 names, 75 entries and 58 members, so the ledger starts with 133 rows (134 after decision 37\'s
  split of `resourceRefs()`), not 93 (verified from the registry dump; 93 counts default-list entries, plural and duplicate
  entries included). Each bootstrap row carries `verdict: "kept"`, `reason: "bootstrap: runs today"`, `corpus_id: "bootstrap"`,
  plan 00\'s `baseline_share_tree_id`, `reach: null` (unmeasured) and null `tier`, `needs_rust`, `run_id`, `side` and `evidence`;
  the evidence rule for `kept` (plan 06b) applies only to rows from a real corpus, and any later row for a name supersedes its
  bootstrap row.
- [x] Add the generator for the profile\'s `excluded` table (an xtask beside `gen_math_spec.rs`, with a `--check` mode that the
  drift test runs), reading the bootstrap ledger; with every row `kept` the generated table starts empty (a thin `gen-excluded`
  with three unit tests produces `return {}`). The ledger is append-only and the generator takes the last row per name, with the
  "latest corpus" rule and the status mapping of the ledger schema above (decisions 74 and 75), so that a `removed` row from an
  older corpus cannot mask a newer `kept`.
- [x] Write q2\'s profile and move the shim, probe and q2-only callers into `filter-host`. `pandoc_filters/harness.rs` builds the paths `filters/quarto2-shim.lua` and `filters/quarto2-shim-probe.lua` (`run_shim_lua_script`, `run_main_lua_capturing_ast`); repoint them, and keep the tests that read `FILTERS_DIR` for the probe working (`pandoc_shim.rs`).
- [x] **Analyze the shim\'s reads of Q1 internals (decision 164).** The shim is q2-owned, but it reaches into Q1\'s Lua state, and Q1 will pick the repo up, so none of these reads may be assumed stable. For each, record the Q1 source it reads, how it breaks if Q1 changes, and the luaunit or `pandoc_shim` test that pins it: `crossref.index` and `indexAddEntry`, `crossref.categories.by_ref_type` (including `custom_ref_command`), `crossref.using_theorems`, `crossref.maxHeading`, `_quarto.modules.crossref_numbering.assign_crossref_numbers()` (decision 167: replace it in `route_proof` with `_quarto.host.mode("crossref_numbering") == "internal"`, so it leaves the pin list; add a test that fails if the shim reads a mode before the profile loads), `refNumberOption` (already in the arity table), and `renderEquation`\'s alt argument. Widen `ROUTE_N_GLOBAL_ARITY` only for what is a global function; pin the others by a test that fails when the read goes missing. If a read cannot be pinned, stop and ask the user.
- [x] The replay-based drop-member test (plan 05 proves the bundle builder with luaunit; decision 55): with a throwaway profile
  through the replay tool\'s `--share-dir`, omitting `resource_refs_image` on plan 04b\'s single-file-book recording leaves
  `file_metadata()` and `resource_refs_raw` running; a control that keeps both members shows the double anchoring.
- [x] The shim\'s Rust tests against a loaded shim: after the shim moves to `filter-host`, run `cargo nextest run
  -p quarto-core -E 'binary(integration) & test(pandoc_shim::)'` with the profile loading the shim through the
  explicit-path helper (plan 02a runs these earlier, but on the carry\'s `import`, not the loader).
- [x] **Q1 differential (decision 40).** When this plan is done, re-run the 07.1 differential (`scripts/q1-differential`: a real
  Q1 dev tree, before and after, typst, docx, latex, html, epub, pptx and gfm plus a book), widened to revealjs, JATS and one
  extension, and record the result in this plan; every difference is on the allow-list. About a minute per tree. It is the only
  check that can see construction-order and key-order dependence, which the replay corpus cannot. This plan changes no file in the
  shared repo, so the "after" tree is the repo\'s `main` tip that plan 03a recorded (never the `q2-carry` tip, which holds q2 patches
  that Q1 does not take); record that SHA here.


## Record (2026-12-23)

| Name | Value |
|---|---|
| Repo `main` tip (decision 61), the Quarto 1 differential's "after" tree | `1489dd51d370251e012cf5aa29c93f1461ce702e` |
| Carry tip pulled into q2 | `66f625d2b2d110a37bc572f7f114027d258d3ecb` |
| q2 commit the gates ran on (the code tip) | `e9d36d597fe2deb7c05ead27e5348f7d42844541` |

### Results

- **Failing first:** the pull alone failed eight `quarto-core` tests (9834 passed). The generator tests ran against a
  stub (16 of 17 failed), and the new integration module ran before the profile existed (11 of 24 failed). The
  loader-failure, stray-profile, marker-position, ordering, classification and user-filter tests passed on creation and
  are regression guards.
- **Mutations**, each red: dropping `post-render-latex` from the profile (identity, classification, marker mapping and
  six `tex_goldens`); deleting a ledger row (classification); a `require`-based loader (stray profile).
- **Snapshots:** none added, modified or removed. The request golden's `share_tree_version` and `job_id` changed.
- **Ledger:** 135 bootstrap rows, one per default registry name; the excluded table is empty.
- **WASM gate:** `npm run build:wasm` and `npm run test:wasm` pass (615 of 615); `npm run build:all` passes.
- **Quarto 1 differential:** `scripts/q1-differential --q1-root <q1 checkout>`: 45 of 45 identical, no allow-listed
  difference.
- **End to end:** `q2 render f.qmd --to docx` and `--to typst` on a document with a callout, a figure and `@fig-a`,
  with `TINYTEX_DIR=/nonexistent`. Inspected: both show "Note", "A callout body.", "See Figure 1." and
  "Figure 1: A figure".
- **Windows cross-check:** it can't run from macOS, because `wasmtime`, `tree-sitter` and `aws-lc-sys` compile C for
  the target. The new platform code is `#[cfg(unix)]` test code (the JSON user filter and the replays). A Windows user
  should run `cargo clippy -p quarto-core -p xtask --all-targets -- -D warnings`.
- **Not refreshed:** `q2 preview` and `q2 mcp` embeds (the pull-day chain beyond `build:wasm` and `cargo build`).

### The shim's reads of Quarto 1's Lua

Every read is pinned by `the_shims_quarto_reads_are_pinned` or `test_q1_handler_registry_is_populated`'s arity rows,
so a Quarto 1 change that removes one fails a test.

| Read | Quarto 1 source | How a change breaks the shim |
|---|---|---|
| `indexAddEntry` (and `crossref.index.entries`) | `crossref/index.lua` | A proof is missing from the index, so references to it fail |
| `crossref.categories.by_ref_type`, `custom_ref_command` | `mainstateinit.lua`, `crossref/custom.lua` | Floats and custom references lose their category |
| `crossref.using_theorems` | `mainstateinit.lua` | The theorem preamble is missing |
| `crossref.maxHeading` | `crossref/options.lua` | Chapter-level section references number wrongly |
| `renderEquation(eq, label, alt, order)` | `crossref/equations.lua` | Equations render wrongly |
| `refNumberOption` and the other six globals | `crossref/format.lua`, `crossref/options.lua`, `common/pandoc.lua` | Resolved references render wrongly |

`order.chapter` is read by the patched `crossref/format.lua`, not the shim (patch row 15). The mode read goes through
`_quarto.host.mode` (decision 167), and `the_shim_reads_no_mode_at_load` pins when it happens.

### Where a test is narrower than the specification

- The user-filter render asserts the order of the Lua and JSON filters relative to each other, not to a named registry
  neighbor; the dump test asserts the eight markers per format.
- No render test proves that the profile presence check runs; it has a test on a synthetic entry list, and every
  Pandoc-format render passes through it.
- The excluded-gate test reads the recorded params blobs, not a blob built from a fixture per feature. The table is
  empty, so the first `inert` row needs that fixture.

### Choices the plan left open

- The profile names all 135 entries by hand and applies the table's `formats` and `when` rows itself.
- The shim still loads through `main.lua`'s import (carry row 6); the profile registers it, and loads it by path when
  the import is gone. Row 6 can be dropped with a carry change.
- The `external` guard for LaTeX and Typst is in the profile's `assembly`. The carry's `main.lua` still has its own,
  which fires first, so the profile's test runs the profile alone.
- The arity table has nine rows: `renderEquation` and `indexAddEntry` joined it, so the pin message says "nine".
- The drop-member test removes the row 9 guard from `resourcerefs.lua` first, since the carry already skips the
  re-anchoring. Plan 08b replaces that guard with the profile's omission.
- The unsupplied parameters have one seeded reason, "not reviewed key by key".

### Fixed outside this plan's area

The WASM gate was already red from plan 04b's larger corpus (`test:ci` runs `test:wasm`):

- A `.typ` request did not mount `bibliography:` or `csl:`, so margin citations under `citeproc: true` failed in the
  browser. It mounts them now (`pandoc_target/typst.rs`).
- The recording adapter in `hub-client/src/test-utils/` did not handle the output, extension-cache and second input
  roots, or the `/call` stub.
- The Rust-request parity net now skips `synthetic` recordings and project (book) recordings, which a single-document
  render cannot reproduce. `downloadBook.wasm.test.ts` covers books.

### Open for later plans

- `CONTRACT.md` does not link `dev-docs/filter-host.md`: it lives in the shared repo, which this plan did not change.
  The next plan that changes the repo adds the link.
- A plan that drops a carry row or adds a `param()` read updates the profile, `unsupplied-params.json` or the ledger.

## Open design questions

None. The ledger and `excluded` rules are in the ledger schema above and in decisions 74 and 75; the questions of the shared design are in plan 03a.
