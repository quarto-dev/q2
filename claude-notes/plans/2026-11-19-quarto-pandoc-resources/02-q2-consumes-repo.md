---
title: '02 - q2 consumes the shared repo'
date: 2026-11-19
date-modified: 2026-11-20
description: 'Replaces q2''s vendored resources/pandoc-filters tree with a subtree of quarto-pandoc-resources, adds q2''s filter-host directory, keeps rendered output byte-identical to the plan 00 baseline, and updates the registry, lints, README, pins, the TeX template handling and the sync xtask.'
status: draft  # Rewritten 2026-11-20 with the settled design: one subtree at resources/pandoc-resources/, filter-host, split pins, never edit the subtree, strip-and-re-add landing.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repo changed:** q2
**Runs:** after plans 00 and 01, before plans 04, 05, 03 and 08. The switch uses the repo\'s unpushed
`q2-carry` branch (a per-row stack), so it is byte-identical to the plan 00 baseline while q2\'s
patches still exist (plan 01).

## Overview

"q2 first." q2 stops owning a vendored copy of the filters, the pandoc data directory and the Typst,
LaTeX and Beamer template partials, and takes them from the repo as one git subtree synced by an
xtask. The first conversion changes no rendered output and no embedded byte relative to the plan 00
baseline. Everything that rearranges filters (plans 05, 03, 08) comes afterward, with the replay
oracle (plan 04) as the identity proof.

## What exists today (verified, against the rebased branch; plan 00 refreshes the contents)

- `resources/pandoc-filters/` holds `filters/`, `pandoc/datadir/`, `typst-template/`,
  `latex-template/`, `beamer-template/`, two `.sha256` manifests, and a `README.md` with an
  "Ours vs. pinned" section and a `## Source` section with the pins.
- `resources/vendored.toml` has one `pandoc-filters` asset: a version (`v1.11.6` today), upstream
  quarto-cli tags with five upstream paths, four guards (`xtask lint::vendored_pandoc_filters`,
  `quarto-core test(latex_template_manifest)`, `test(beamer_template_manifest)`,
  `xtask lint::pandoc_pin`, plus the `pandoc_transport` and `pandoc_typst_writer` integration
  tests), about 25 lines of notes, and the separate `tex-fixup-source` asset (a README only).
- `crates/quarto-core/src/pandoc_filters/mod.rs` embeds `FILTERS_DIR`, `DATADIR_DIR`,
  `TYPST_TEMPLATE_DIR`, `LATEX_TEMPLATE_DIR`, `BEAMER_TEMPLATE_DIR`, `FORMATS_DIR`,
  `FORMATS_DOCX_DIR` with `include_dir!`.
- Share tree: `share_tree_entries()` (`pandoc_request/share.rs:37-67`) collects `filters/`,
  `pandoc/datadir/` and `formats/docx` only. `share_tree_version` is SHA-256 over, for each entry
  sorted by logical path, the path length (8 bytes, little endian), the path, the byte length and
  the bytes. `extract_share_tree` (`bundle.rs:38-63`) extracts the same three. The templates are
  not in the share tree: `pandoc_target/tex_template.rs:71-117` copies the vendored directory\'s
  top-level files (`vendored.files()` is non-recursive, so the layout is assumed flat) into request
  files at `<temp_root>/pandoc-tex-template/`, `pandoc-beamer-template/` or
  `pandoc-typst-template/` (`pandoc_write.rs:595-597`). The recordings embed
  `pandoc-typst-template`.
- The `extract_*_template` functions in `bundle.rs` have no production caller, only the two
  manifest tests (and a test in `typst_compile.rs`).
- Readers of the pins and of the README (verified by grep, 2026-11-20):
  - `pandoc-pin-agreement`, `crates/xtask/src/lint/pandoc_pin.rs:27`: the README line
    ``- pandoc version: `...` ``; a missing file is a hard error.
  - `vendored-pandoc-filters`, `crates/xtask/src/lint/vendored_pandoc_filters.rs:21`: the "Ours vs.
    pinned" paths must exist. **A missing README passes silently** (`:37-40`).
  - `crates/quarto-core/tests/integration/pandoc_filters.rs:89-122`: the README tag and pandoc
    lines; panics if missing.
  - `crates/quarto-core/tests/integration/pandoc_shim.rs:410-415`: asserts that the README text
    contains the probe path (a content reader, not only a path to update).
  - `vendored-registry`: `resources/vendored.toml:119-120` (`version "v1.11.6"`, a `file-contains`
    check on `README.md`). It is wired to the subtree table (`vendored_registry.rs:268-294`): each
    `subtrees()` row needs a `track` asset whose git upstream is on that row\'s branch, so "the
    upstream becomes the new repo, the Q1 commit becomes provenance" is forced.
  - Constants: `QUARTO_CLI_PIN` and `PANDOC_PIN` (`crates/quarto-core/src/pandoc_filters/mod.rs:31-32`),
    `ROUTE_N_ARITY_RECORDED_AGAINST_PIN` (`pandoc_shim.rs:2363`, which turns `test_arity_table_is_pinned`
    red when the pin is bumped). `PANDOC_PIN` is also read by `pandoc_wasm_constants.rs`, the CI
    workflows and `dev_setup.rs`.
  - Precedent for a q2-owned pin file outside `resources/`: `tex_pin.rs` reads `dev-docs/tex.md` on
    purpose.
- The `extension-subtrees` precedent: `crates/xtask/src/pull_extension_subtree.rs`, with a
  `SubtreeConfig {name, prefix, remote_url, remote_branch}` row and hermetic fixture tests.

## Decisions already made

- **Subtree**, not submodule, not a published crate (reasons below), at `resources/pandoc-resources/`.
  The repo mirrors Q1\'s layout (plan 01), so the prefix holds the six mirrored paths plus the repo-level
  files.
- **q2 embeds only the five tree prefixes**, through one explicit list in the staging code, tested:
  `filters/`, `pandoc/datadir/`, `formats/typst/pandoc/quarto/`, `formats/pdf/pandoc/` and
  `formats/beamer/pandoc/`. `tests/unit-lua/`, `scripts/`, `CONTRACT.md`, `PINS.toml`, `NOTICE`, `.github/`
  and the other repo-level files are not embedded, and `vendored.toml` claims them so the coverage lint
  stays quiet.
- **q2 skips the reference copies** (`latex.template`, `latex.common`, `beamer.template`) at stage
  time through one named constant, tested. The manifest tests change from "reference copies absent,
  exactly 23 and 22 flat files" to "the authored and pandoc-derived files match the manifest, and
  the named reference copies are present and ignored".
- **The manifests move to a q2-owned directory outside the subtree**, and the two `include_str!`
  paths in `latex_template_manifest.rs` and `beamer_template_manifest.rs` follow.
- **q2\'s host side is `crates/quarto-core/filter-host/filters/...`** (the profile, the shim, the probe and
  the services): a fourth `include_dir!` collected into `share_tree_entries()` and `extract_share_tree`
  under logical `filters/` paths, hashed with the share tree by construction. If the shim keeps its
  logical path and bytes, `share_tree_version` is unchanged by the move. During the carry step the
  directory holds q2\'s current shim; plan 03 turns it into the profile. It sits outside the registry\'s
  coverage roots (`resources`, `hub-client/public`, `crates/*/vendor`; verified: the lint fails on any
  unclaimed `git ls-files` entry under them), so it needs no registry entry.
- **No new parameter.** The profile is discovered by presence at a fixed path (epic decision 9), so
  `QUARTO_FILTER_PARAMS` is unchanged and the four recorded-request tests need no scrub.
- **q2 never edits the subtree.** A change belongs in `quarto-pandoc-resources`, then a pull, as with
  the julia engine.

## Test specification (first)

- [ ] **Byte-identity guard.** Before changing anything, record a digest of each embedded tree (the
  three hashed trees and each template tree) and of the materialized share tree, at the plan 00
  baseline. After the switch, a script proves they are identical. Paths that move by decision (the
  template directories) are listed and reviewed.
- [ ] **Golden stability.** `pandoc-request.golden.json`, `share_tree_version` and the four
  recorded-request tests (`docx_request_matches_the_recorded_native_run` and its pptx, epub and
  typst siblings) pass unchanged.
- [ ] **Render parity.** `pandoc_transport`, `pandoc_typst_writer`, `pandoc_goldens`,
  `book_numbering_pipeline`, `typst_generic_font_families`, the TeX tests
  (`tex_goldens`, `tex_q1_ported`, and the others named in plan 06) pass unchanged.
- [ ] **Embed list and templates.** The embed list and the reference-copy skip are tested: a reference
  copy and a non-tree file (`tests/unit-lua/`, `CONTRACT.md`) are present under the prefix and absent
  from the embedded trees and the staged request files; the manifest tests assert the new shape.
- [ ] **Host-directory collision.** A test fails when any two of the three sources (the repo trees,
  `formats/docx`, the host directory) produce the same logical path. `share_tree_entries()` sorts and then
  `dedup_by` rel_path, keeping the first collected (`share.rs:36-47`), so fix the collection order
  (repo, docx, host) and compare **case-insensitively** (`extract_share_tree` writes to a
  case-insensitive filesystem on Windows).
- [ ] **Subtree integrity.** A q2-owned manifest outside the subtree records the repo commit and a
  SHA-256 over the sorted (path, bytes) of the whole subtree (the same construction as
  `share_tree_version`); a hand edit fails offline, with no git needed. The sync xtask writes it.
- [ ] **Staged templates.** Plan 04\'s replay swaps the staged template directories too, so the
  template rename is proved by output, not only by hash.
- [ ] **Lint coverage.** The updated `vendored-registry`, `vendored-pandoc-filters` and
  `pandoc-pin-agreement` lints fail when the subtree is edited by hand or when the pins disagree
  (mutation-check each, including the missing-README case that passes silently today).
- [ ] **xtask tests.** The subtree command has unit tests for argument handling and a dry-run mode, for
  each mode below, with hermetic fixtures like `pull_extension_subtree.rs`. The existing
  `production_subtrees_table_rows_are_well_formed` assertion (prefix starts with
  `resources/extension-subtrees/`) is relaxed for this row.

## The sync xtask

One command, `cargo xtask pull-pandoc-resources` (extend `pull-extension-subtree` or add a sibling),
with these modes:

- **add** (`--from <path-or-url> --ref <branch-or-tag>`): `git rm` the vendored tree in one commit and
  `git subtree add --squash` in the next (verified: `git subtree add` refuses an existing prefix);
  writes the integrity manifest. During development the source is the local clone.
- **pull**: `git subtree pull --squash` with a marker message such as `SUBTREE-DEV pull`, then rewrites the
  manifest and prints the rebuild chain to run afterward (the preview SPA, hub-mcp bundle and WASM
  embeds go stale after a pull; see AGENTS.md).
- **re-add at the tip**: drop the tip subtree merge and re-add the subtree at the current tip, for the end
  of development and after each rebase (see "Landing").
- **pull-check**: pull the repo into a throwaway branch and run the narrow tests below; it never pushes.

## Landing: how the subtree behaves during development and at the end

Verified in scratch repos with `git subtree add` and `pull --squash`, as the xtask does:

- **Pulling from a branch with different history works.** A pull from `q2-carry` and then from `main`
  merged clean (a squash pull diffs against q2\'s own previous squash tree); a pull from an unrelated,
  fully rewritten history also merged clean. So replacing the carry with the final history is safe.
- **A rebase breaks a subtree.** Rebasing a branch holding a subtree add and two pulls onto an advanced
  `main`, with plain `git rebase` and with `--rebase-merges`, left the files at the repo root and the
  prefix gone. A squash-merged PR also drops the `git-subtree-dir` and `git-subtree-split` trailers the
  xtask greps.
- **Stripping works.** Replaying the non-subtree commits of a development branch (the squash commits
  carry a `git-subtree-dir` or "Squashed" mark, and `--no-merges` drops the merges) onto a fresh branch
  with one final subtree add gave a tree identical to the development branch\'s, and a later
  `git subtree pull` works on it.

The strategy (epic, "Landing"):

1. During development q2 pulls from the local repo clone with `git subtree pull --squash` (committed
   with a marker message) and never edits the prefix; the integrity manifest and the lint guard it. The
   development branch is never rebased.
2. At the end, `/git-revise squash` drops the subtree commits and squashes the rest; then the xtask
   re-adds the subtree at the tip from the repo\'s public commit, and the result is checked against the
   development branch\'s last subtree tree. The squashed q2 commits need not build individually.
3. After any later rebase onto `main`, drop the tip subtree merge, rebase, and re-add with the xtask.
4. The q2 PR lands as a merge commit, not a squash, so the subtree trailers survive.

## Scheduled pull check (after the repo is public)

A scheduled q2 workflow (alongside the release nightly at 03:00 ET and the hub-client e2e nightly at 07:00
UTC) that watches the repo\'s `main`:

1. Read the commit q2 last pulled from the integrity manifest and `git ls-remote` the repo\'s `main`.
   If they are equal, stop (most nights cost one `ls-remote`).
2. Otherwise run the xtask\'s pull-check on a throwaway branch and, on Linux only, the narrow tests:
   `pandoc_filters`, `pandoc_shim`, `pandoc_goldens`, plan 04\'s replay oracle and the TeX goldens.
3. A failure fails the workflow run; nothing is pushed or merged.

It uses `rust-cache` like the existing workflows. A cold narrow build is probably 10 to 25 minutes
(inferred); the full test-suite workflow took 32 to 49 minutes of wall time across its matrix on its last
six runs (verified). The repo does not trigger q2 CI (no cross-repo token). Real pulls follow release tags,
as Q1\'s do; the nightly checks `main` so a breaking change is seen before the next release.

## Checklist

- [ ] Confirm plan 01 produced the `q2-carry` stack whose tip tree matches q2\'s tree after plan 00.
- [ ] Add the xtask and its tests (above); use `add` to switch q2 over from the local carry.
- [ ] Update the `include_dir!` paths and doc comments in `mod.rs` (lines 58-76 carry stale
  "not yet wired into a render" text; rewrite, do not copy), and `bundle.rs` where it names paths; add the
  embed list.
- [ ] Add `crates/quarto-core/filter-host/filters/...` holding q2\'s current shim and probe, and the
  collision test.
- [ ] Rewrite the registry entry starting from the TeX branch\'s version (five upstream paths, four
  guards, the Pandoc-pin coupling note for the 7 pdf and 6 beamer `.latex` partials), keeping the
  `tex-fixup-source` asset. The upstream becomes `quarto-dev/quarto-pandoc-resources`; the version
  is a release tag of it; keep the Q1 commit as recorded provenance. Add entries (policy `native` or a
  claim) for the repo-level files under the prefix that are not embedded.
- [ ] **Where the pins live (split by fact).**
  1. The repo release q2 is at: the `git-subtree-split` trailer plus the registry version
     (`subtree-split` kind).
  2. The hash of the subtree bytes: the q2-owned manifest above, for example
     `dev-docs/pandoc-resources-pins.toml`, written by the sync xtask.
  3. The facts the repo owns (the Q1 commit and `pandoc-targets`): `PINS.toml` in the repo (plan 01).
     New q2 tests: `QUARTO_CLI_PIN` equals `PINS.quarto_cli_commit`, and `PANDOC_PIN` is in
     `PINS.pandoc_targets`.
  4. The three README readers (`pandoc_pin.rs:27`, `vendored_pandoc_filters.rs:21`,
     `pandoc_filters.rs:89-122`) and the `pandoc_shim.rs:410-415` content check move to the q2-owned
     file. The q2-only "Ours vs. pinned" list becomes the **filter-host inventory**: each file in the
     directory is documented there and the lint checks the directory against it (today\'s lint only checks
     that the listed paths exist).
  Update the stale README lines too: `README.md` lists `quarto-pre/book-numbering.lua` as "new
  (ours)", but it exists in Q1 and is patched.
- [ ] Update `.gitattributes`. Line 17 (`resources/pandoc-filters/** text eol=lf`) already covers the
  templates and manifests where they sit today (verified with `git check-attr`); the gap is the new
  paths. Add `text eol=lf` for the subtree prefix, the filter-host directory and the manifest directory,
  and keep the old line until the directory is empty. Windows autocrlf is not covered by CI, and
  `sha256` equality on CRLF would fail there.
- [ ] Replace steps 10 and 11 of `dev-docs/pandoc-wasm-bump.md:56-65` with a pointer to the merged
  bump procedure (below).
- [ ] Add the scheduled pull-check workflow (above) once the repo is public.
- [ ] Update the other path references: `pandoc_filters_patch.rs:25`, `pandoc_filters.rs:96`,
  `pandoc_shim.rs:410-415`, `typst_generic_font_families.rs:17`, `format_defaults.rs:301`,
  `dev-docs/pandoc-wasm-bump.md:56-65`, `.claude/skills/upgrade-vendored-deps/SKILL.md:148-152`,
  and the stale comments in `params.rs` that cite `main.lua:718` and `main.lua:737-752` where the
  guard is at `main.lua:749-765` (re-check after plan 00).
- [ ] Make `xtask vendored outdated` check the new repo\'s tags, and report when Q1 has moved past the
  repo\'s recorded commit.
- [ ] Re-verify the `@preview` Typst package agreement (`typst-packages` asset) and the pandoc pin
  across CI, dev-setup and README.
- [ ] Gates: clippy and nextest for `quarto-core` and `xtask`; recommend the workspace run and
  `cargo xtask verify` (the WASM leg, because `quarto-core` embeds these trees).

## Alternatives considered (facts)

- **Submodule.** The epic\'s earlier reason ("`external-sources/` is forbidden") conflated two
  things: a submodule under `resources/` would be in the tree. The real costs: CI uses plain
  `actions/checkout` and no `.gitmodules` exists, `git worktree add` does not initialize submodules
  (this repo is worktree-heavy), `git ls-files` shows one gitlink so the registry coverage lint sees
  one path, and fresh clones fail to build without `submodule init`.
- **Vendor copy plus an xtask.** Today\'s model with a script. No history link; needs an equality
  check like the registry\'s `copy_of`.
- **Published crate.** No bytes in the q2 tree, so the registry and README lints do not apply as
  written; local iteration needs `[patch]`; Q1 cannot consume a crate.

## Merged pandoc-bump procedure

One procedure, from `dev-docs/pandoc-wasm-bump.md:56-65` and Q1\'s `update-pandoc.ts` (verified
against both; `update-pandoc.ts` downloads pandoc\'s source archive, q2\'s steps do the same by hand):

1. Bump `PANDOC_PIN` (q2) or the `configuration` file (Q1).
2. Run the repo\'s `scripts/regenerate-templates <version>` (plan 01).
3. Add the version to `PINS.toml` `pandoc-targets` if it is new; run the pin check, which names the
   consumer that drifts.
4. Commit in the repo and release; pull into q2 (the xtask rewrites the manifests) and, for Q1, pull
   the split tags.
5. q2-only steps: the pandoc.wasm sha, recordings, goldens and `DIVERGENCES.md`.
6. Q1-only steps: Q1\'s update checklist and its manual diff against the reference copies.

## Settled notes

- **The share tree has three sources.** `formats/docx` (`resources/formats/README.md`, version v1.11.3)
  is in the hashed tree but comes from a different vendored asset outside the repo, so the hash covers
  the repo trees, `formats/docx` and the filter-host directory. The split is documented in the contract
  (plan 03); `formats/docx` stays a q2 asset.
- **The typst-template tree** carries the one repo-only partial, `editorial-marks.typ`, and the guarded
  include in `definitions.typ` (plan 08, row 14).
- **WASM is in scope.** The hub-client\'s pandoc.wasm path reads the hash and the share tree through the
  wasm export (`wasm-quarto-hub-client/src/lib.rs:2164-2186`, `warmPandocRunner.ts:215`); nothing there
  names the template directories. Plan 03 adds the probe test, and the sync xtask prints the embed
  rebuild chain after a pull.
