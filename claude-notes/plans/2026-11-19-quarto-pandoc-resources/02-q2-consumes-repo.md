---
title: '02 - q2 consumes the shared repo'
date: 2026-11-19
date-modified: 2026-11-24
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
  `FORMATS_DOCX_DIR` with `include_dir!`, and `TYPST_PACKAGES_DIR` (`mod.rs:85`) is an eighth site.
- Share tree: `share_tree_entries()` (`pandoc_request/share.rs:32-44`; the hash is at 54-65) collects `filters/`,
  `pandoc/datadir/` and `formats/docx` only. `share_tree_version` is SHA-256 over, for each entry
  sorted by logical path, the path length (8 bytes, little endian), the path, the byte length and
  the bytes. `extract_share_tree` (`bundle.rs:38-63`) extracts the same three. The templates are
  not in the share tree: `pandoc_target/tex_template.rs:71-117` copies the vendored directory\'s
  top-level files (`vendored.files()` is non-recursive, so the layout is assumed flat) into request
  files at `<temp_root>/pandoc-tex-template/`, `pandoc-beamer-template/` or
  `pandoc-typst-template/` (`pandoc_write.rs:595-597` names the Typst one; the TeX and Beamer names are at
  `pandoc_target/tex.rs:340-345`). The recordings embed
  `pandoc-typst-template`.
- The `extract_*_template` functions in `bundle.rs` have no production caller, only the two
  manifest tests (and a test in `typst_compile.rs`).
- Readers of the pins and of the README (verified by grep, 2026-11-20):
  - `pandoc-pin-agreement`, `crates/xtask/src/lint/pandoc_pin.rs:27`: the README line
    ``- pandoc version: `...` ``; a missing file is a hard error.
  - `vendored-pandoc-filters`, `crates/xtask/src/lint/vendored_pandoc_filters.rs:21`: the "Ours vs.
    pinned" paths must exist. **A missing README passes silently** (`:30-33`).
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
  time through one named constant of file names, tested. They are four files, not three: Q1\'s
  `formats/beamer/pandoc/` also holds a `latex.common` (verified, `git ls-tree` of the rewritten history).
  The skip belongs where templates are staged, the `vendored.files()` loop at
  `pandoc_target/tex_template.rs:71-76`: without it the reference copies are staged into the request
  files silently and `latex.common` shadows pandoc\'s partial, and no test catches it (verified in a
  scratch move, round 4). `bundle.rs::extract_latex_template` and `extract_beamer_template` extract them
  too; they have no production caller. The manifest tests change from "reference copies absent,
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
  case-insensitive filesystem on Windows). `extract_share_tree` (`bundle.rs:38-63`) uses `Dir::extract`,
  which overwrites in call order, so its order is the reverse rule of the dedup; have it consume
  `share_tree_entries()` instead of extracting the directories itself, so the two cannot disagree. The
  lowercase-compare test over the four sources works as written and is empty today (verified, round 4).
- [ ] **Subtree integrity.** A q2-owned manifest outside the subtree records the repo commit and a
  SHA-256 over the sorted (path, bytes) of the whole subtree (the same construction as
  `share_tree_version`); a hand edit fails offline, with no git needed. The sync xtask writes it.
- [ ] **Staged templates.** Plan 04\'s replay swaps the staged template directories too, so the
  template rename is proved by output, not only by hash.
- [ ] **Lint coverage.** The updated `vendored-registry`, `vendored-pandoc-filters` and
  `pandoc-pin-agreement` lints fail when the subtree is edited by hand or when the pins disagree
  (mutation-check each, including the missing-README case that passes silently today).
- [ ] **xtask tests.** The subtree command has unit tests for argument handling and a dry-run mode, for each mode below, with hermetic fixtures like `pull_extension_subtree.rs`. The re-add test builds a branch
  with an add, two pulls and an ordinary commit between them, advances its base, and asserts that the result\'s
  tree differs from the pre-rebase tree only in the advanced files, that the integrity manifest verifies, and that
  a non-subtree merge in the range aborts the mode. The existing
  `production_subtrees_table_rows_are_well_formed` assertion (prefix starts with
  `resources/extension-subtrees/`) is relaxed for this row.

## The sync xtask

One command, `cargo xtask pull-pandoc-resources`, **a sibling of `pull-extension-subtree`, not a row in
its `subtrees()` table**: a row would make `pull-extension-subtree` pull the repo from its remote during
development, against the local-path workflow, and the registry lint would then demand a
`GitTrack::Branch` upstream (`vendored_registry.rs:268-294`; read 2026-11-24). It takes `--ref` as an
unqualified tag or `refs/tags/...` (both fetch correctly). Its modes:

- **add** (`--from <path-or-url> --ref <branch-or-tag>`): `git rm` the vendored tree in one commit and
  `git subtree add --squash` in the next (verified: `git subtree add` refuses an existing prefix);
  writes the integrity manifest. During development the source is the local clone.
- **pull**: `git subtree pull --squash` with a marker message such as `SUBTREE-DEV pull`, then rewrites the
  manifest and prints the rebuild chain to run afterward, exactly the AGENTS.md commands, in order: `npm run
  build:wasm` (from `hub-client/`), `cargo xtask build-q2-preview-spa`, `cargo xtask build-hub-mcp-bundle`,
  `cargo xtask build-agents-docs` (the docs are rendered with q2, so a filter change can change them) and `cargo
  build --bin q2`. A pull that changes the tree\'s bytes changes `share_tree_version`, so it also prints the regeneration of
  `pandoc-request.golden.json`, and, only after the epic closes, the recapture of the recordings (during the epic
  the recordings stay at the baseline, decision 16). A unit test asserts that the printed text names
  each command.
- **re-add at the tip**: one mode for both the end of development and each rebase. It strips every subtree
  commit since the merge-base (the squash commits carry `git-subtree-dir`, the merges are dropped), rebases
  or replays the rest, and re-adds the subtree at the recorded split, rewriting the integrity manifest (a manifest commit in the range is
  dropped with the subtree commits, not replayed with a stale hash). It refuses, as `/git-revise` does, a merge in
  the range that is not a subtree merge (a `--no-ff` sub-task merge or a merge of `main`), because `--no-merges`
  would drop its conflict resolution silently. There is no separate strip mode: stripping is re-add\'s first
  phase. Dropping only the tip merge is
  enough when it is the sole subtree merge in the range, but any later pull (the pull-check PRs) adds
  merges mid-branch, and a plain `git rebase` then replays the squash commit at the root and conflicts
  on `README.md` (verified 2026-11-30). See "Landing".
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
   development branch is not rebased after the subtree is added; the assembled branch of step 2 is the one that
   follows `main` (step 3).
2. At the end, `/git-revise squash` drops the subtree commits and squashes the rest; then the xtask
   re-adds the subtree at the tip from the repo\'s first release, `v0.1.0`, and the result is checked against the development branch\'s last subtree tree. Outside the prefix, `git diff
   --name-only` against the development tip lists only files `main` changed; the replay oracle and `cargo xtask
   verify` (WASM leg) re-run on the assembled branch (decision 61). The squashed q2 commits need not build individually.
3. After any later rebase onto `main`, run the xtask\'s re-add mode: strip every subtree commit in the range,
   rebase, and re-add at the recorded split (verified: the result equals the pre-rebase tree plus the
   advanced files only). This is
   the one accepted exception to the user\'s linear-history preference (ruled 2026-11-24, as in the
   julia-engine precedent, whose subtree merge commits are reachable from `main`): `git subtree add` and
   `pull` make a merge commit by design, and the subtree is dropped and re-added around each rebase.
4. The q2 PR lands as a merge commit, not a squash, so the subtree trailers survive.

## Scheduled pull check (the staleness alarm lands before the first public push)

The alarm part of this workflow (the staleness warning described after step 3; it compares a Q1 commit with Q1\'s `main`, so it needs no public
repo; before the subtree lands that commit is the frozen base, decision 62) is a gate before the first public push
(decision 39); the pull-and-test part follows once the repo is public.

A scheduled q2 workflow (alongside the release nightly at 03:00 ET and the hub-client e2e nightly at 07:00
UTC) that watches the repo\'s `main`:

1. `git ls-remote` the repo\'s `main` and compare it with the last `main` commit this workflow tested, kept in an
   `actions/cache` entry. If they are equal, stop (most nights cost one `ls-remote`). The integrity manifest is
   not the comparison: it records the release-tag commit q2 pulled, and `main` is usually ahead of the last
   release, so that comparison would almost never stop.
2. Otherwise run the xtask\'s pull-check on a throwaway branch and, on Linux only, the narrow tests:
   `pandoc_filters`, `pandoc_shim`, `pandoc_goldens`, plan 04\'s replay oracle and the TeX goldens.
3. A failure fails the workflow run; nothing is pushed or merged.

It uses `rust-cache` like the existing workflows. A cold narrow build is probably 10 to 25 minutes
(inferred); the earlier figure of 32 to 49 minutes for the full test-suite workflow does not match recent
runs (`gh run list` on 2026-11-24 shows 66 to 75 minutes between creation and last update, which includes
queueing and re-runs, so it is not a clean wall time); re-measure from job durations before citing one.
The workflow installs pandoc, and `pandoc_pin.rs:28-31` hard-lists two workflow files (`WORKFLOW_RELS`), so
add the new workflow (or a shared source) there, and `tex_pin.rs:23-26` likewise if it runs the TeX goldens.
Its test filters use the single `integration` binary (`binary(integration) & test(<module>::)`). It is
non-gating, so it sits outside the "keep `verify` and CI in sync" rule like the release pipeline; say so in
AGENTS.md. The wasm probe does not run in this workflow unless it is added (`build:wasm`, minutes); the
first signal for a wasm break would then be the pull PR. The repo does not trigger q2 CI (no cross-repo token). Real pulls follow release tags,
as Q1\'s do, from release tags `vMAJOR.MINOR.PATCH` (the per-tree `split/<release>/<tree>` tags of plan 01 are for Q1);
the nightly checks `main` so a breaking change is seen before the next release. The nightly also warns when
q2\'s recorded Q1 commit (`PINS.toml`) is more than 10 six-path Q1 commits or 6 weeks behind Q1\'s `main` (the
round-4 prototype\'s thresholds); that staleness alarm also covers the repo\'s own scheduled import workflow being
disabled after 60 days without activity (plan 01). It also warns when the repo\'s `import-dry-run` workflow has not
run for 10 days (`gh api repos/<owner>/quarto-pandoc-resources/actions/workflows/import-dry-run.yml/runs?per_page=1`),
a direct check of the pause. A warning opens or updates one labeled issue in q2 (`issues: write`) and does not fail
the run; the round-4 prototype failed the run and declared `issues: write` without using it, so nobody was told.
The workflow checks out with `fetch-depth: 0` (as `nightly.yml` does), because `git subtree pull` needs the
history and `subtree-split` version sources return `None` on a shallow clone, and sets the committer to
`github-actions[bot]` before the pull, which creates a merge commit. The nightly runs the classification and
replay tests, because the repo\'s CI cannot run q2\'s profile test, so an import PR can be green in the repo and red
in q2.

## Checklist

- [ ] Confirm plan 01 produced the `q2-carry` stack whose tip tree matches q2\'s tree after plan 00. The
  seeded history alone cannot stand in: its tip is Q1 without q2\'s patches (32 filter files and 2 Typst
  files differ, and `editorial-marks.typ` is missing; verified against round 3\'s rewritten history).
- [ ] Add the xtask and its tests (above); use `add` to switch q2 over from the local carry.
- [ ] Make `pandoc_pin.rs` report a missing README or inventory file as a `Violation` instead of returning
  `Err` (`pandoc_pin.rs:27`, and the `read_to_string(...)?` at `:119-121`). Verified 2026-11-30: with the subtree added and the old directory
  removed, `cargo xtask lint` exits 1 with the single line `reading .../resources/pandoc-filters/README.md`
  and no violation list, masking every other lint; with a stub README the run shows 20
  `vendored-pandoc-filters` violations (one per "Ours vs. pinned" path) and 29 `vendored-registry` ones.
  Do the same for `vendored_pandoc_filters.rs:30-33`, which passes silently on a missing README.
- [ ] Update the `include_dir!` paths and doc comments in `mod.rs` (lines 58-76 carry stale
  "not yet wired into a render" text; rewrite, do not copy), and `bundle.rs` where it names paths; add the
  embed list. Five of the eight `include_dir!` sites in `mod.rs` change (filters, datadir and the three template trees;
  `FORMATS_DIR`, `FORMATS_DOCX_DIR` and `TYPST_PACKAGES_DIR` stay), and the filter-host directory adds a ninth.
  In a scratch move (round 4) the failures came in this order: these paths (compile), the two manifest
  `include_str!` paths (compile), the manifest tests once the reference copies exist (test), the silent
  reference-copy staging above, the shim readers once the shim moves to the host directory (test), the
  README readers, then the two lint constants and their unit tests (lint).
- [ ] Add `crates/quarto-core/filter-host/filters/...` holding q2\'s current shim and probe, and the
  collision test.
- [ ] Rewrite the registry entry starting from the TeX branch\'s version (five upstream paths, four
  guards, the Pandoc-pin coupling note for the 7 pdf and 6 beamer `.latex` partials), keeping the
  `tex-fixup-source` asset. The upstream becomes `quarto-dev/quarto-pandoc-resources`; the version
  is a release tag of it; keep the Q1 commit as recorded provenance. One asset with
  `paths = ["resources/pandoc-resources"]` claims every repo-level file under the prefix: the registry
  lint is directory-granular, and the one asset silenced all 29 uncovered-directory violations
  (verified 2026-11-30), so no per-file entries are needed. The `procedure` file must exist. The
  `subtree-split` version source is checked by `outdated` only, never by the offline lint, so the lint
  no longer verifies the version, and the dropped `upstream.paths` list means the staleness alarm must
  read `PINS.toml`.
- [ ] **Where the pins live (split by fact).**
  1. The repo release q2 is at: the `git-subtree-split` trailer plus the registry version
     (`subtree-split` kind).
  2. The hash of the subtree bytes: the q2-owned manifest above, for example
     `dev-docs/pandoc-resources-pins.toml`, written by the sync xtask.
  3. The facts the repo owns (the Q1 commit and the pandoc targets): `PINS.toml` in the repo (plan 01;
     keys `[quarto-cli].commit` and `[pandoc].targets`). New q2 tests: `QUARTO_CLI_PIN` equals
     `quarto-cli.commit`, and `PANDOC_PIN` is in `pandoc.targets`. The registry\'s `subtree-split` version
     is the release tag, because a recorded split sha can match several releases when a tree did not
     change between them.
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
  and keep the old line until the directory is empty. These lines are required, not hygiene: in a
  `git -c core.autocrlf=true clone` a tracked file without the attribute checks out with CRLF, and with
  the lines `template.tex` checks out LF and its sha256 equals the manifest (verified, round 4). Test it that way: clone with autocrlf on and run the integrity-manifest check. The Windows run itself is the manual suite dispatch on the q2 PR (decision 68, Landing step 4).
- [ ] Replace steps 10 and 11 of `dev-docs/pandoc-wasm-bump.md:56-65` with a pointer to the merged
  bump procedure (below).
- [ ] Land the staleness alarm on q2\'s `main` early, in its own PR, before the first public push (Gates item 6,
  decisions 60 and 62): until the subtree lands it compares Q1\'s `main` with the frozen base commit recorded in the
  workflow (`cda410214`, plan 00), not `QUARTO_CLI_PIN`, which is still `v1.11.6` on `main`; then it reads
  `PINS.toml`. It skips the `import-dry-run` check until the repo is public; record one successful run (`gh run list --workflow=<name> --branch main`) in this plan.
  The lag is measured on a blobless clone, not with `git ls-remote`:
  `git clone --filter=blob:none --no-checkout https://github.com/quarto-dev/quarto-cli q1 && git -C q1 rev-list
  --count cda41021442b20964e10e265b9dcdf81f490c18e..origin/main -- src/resources/filters src/resources/pandoc/datadir
  src/resources/formats/typst/pandoc/quarto src/resources/formats/pdf/pandoc src/resources/formats/beamer/pandoc
  tests/unit-lua` (the full sha, from plan 01), and the threshold is more than 10 such commits or a frozen base whose
  commit date is more than 6 weeks old. A schedule trigger fires only once the workflow is on `main`, so give it
  `on: workflow_dispatch` as well and run it once by hand to produce the evidence. The alarm PR lands on q2\'s
  `main` separately (it needs the user\'s push permission), and its file stays byte-identical to the development
  branch\'s copy, or the final PR conflicts. Add the
  rest of the workflow (above) once the repo is public.
- [ ] Write the pull-day runbook, `dev-docs/pandoc-resources-pull.md`: the xtask pull, the rebuild chain it prints,
  the recapture of the recordings and the request golden, and the narrow tests to run.
- [ ] Update AGENTS.md: the lint bullet naming `vendored-pandoc-filters` and `pandoc-pin-agreement`
  (about line 661), a "never edit the subtree" rule, and the stale-embed trap (a pull changes the
  embedded filters, so run the rebuild chain the xtask prints: WASM, preview SPA, hub-mcp bundle, agents docs,
  then `q2`). A note that `vendored_pandoc_filters.rs:30-33` passes silently when its README is missing, which makes it vacuous after the move (mutation-check it),
  and that `subtree-split` version sources return `None` on shallow CI clones (`vendored_registry.rs:17,363`),
  so the release-tag check is skipped there.
- [ ] Every new q2 test is a module of the `integration` binary (`tests/integration/main.rs`, alphabetical;
  `.claude/rules/integration-tests.md`); lowercase-compare the collision test, and set `.gitattributes`
  `eol=lf` before the subtree hash test lands.
- [ ] Update the other path references (found by `grep -rl pandoc-filters`, verified 2026-11-30, and by a
  scratch move, round 4): `pandoc_filters_patch.rs:25`, `pandoc_filters.rs:27, 81, 96, 230` (27 resolves
  `import("./quarto2-shim.lua")` through `FILTERS_DIR`, and 230 reads the shim source, so both must look in
  the host directory once the shim moves), `pandoc_shim.rs:401` (the probe) and `410-415`,
  `crates/quarto-core/src/stage/stages/typst_compile.rs:967` (scans only `FILTERS_DIR` for `@preview` imports; scan the host directory too),
  the unit tests of the two lints (`vendored_pandoc_filters.rs:96, 108, 128` and `pandoc_pin.rs:246`
  hard-code the README path), `vendored.toml:135, 141, 199, 221` (procedure and prose),
  `typst_generic_font_families.rs:17`, `format_defaults.rs:14, 315, 329`,
  `crates/quarto-core/tests/integration/pandoc_transport.rs:613`, `book_numbering_pipeline.rs:183`,
  `crates/quarto-core/src/crossref/section_number.rs:9`, `pandoc_filters/params.rs:40`,
  `latex_template_manifest.rs:10` and `beamer_template_manifest.rs:10` (`include_str!` of the two
  `.sha256` files), `resources/typst-packages/README.md:68`, `resources/tex-fixup-source/README.md:8`,
  `dev-docs/pandoc-wasm-bump.md:56-65`, `.claude/skills/upgrade-vendored-deps/SKILL.md:148-152`,
  and the stale comments in `params.rs` that cite `main.lua:718` and `main.lua:737-752` where the
  guard is at `main.lua:749-765` (re-check after plan 00).
- [ ] Make `xtask vendored outdated` check the new repo\'s `vMAJOR.MINOR.PATCH` release tags (the per-tree
  `split/...` tags do not start with `v` and are ignored), and report when Q1 has moved past the repo\'s
  recorded commit by more than the staleness threshold.
- [ ] Re-verify the `@preview` Typst package agreement (`typst-packages` asset) and the pandoc pin
  across CI, dev-setup and README.
- [ ] Gates: `cargo clippy -p quarto-core -p xtask --all-targets -- -D warnings`, `cargo nextest run -p quarto-core
  -p xtask`, and the render-parity tests in `crates/quarto` (`cargo nextest run -p quarto -E 'binary(integration) &
  test(tex_)'`); recommend the workspace run and `cargo xtask verify` (the WASM leg, because `quarto-core` embeds
  these trees). Record `git rev-parse HEAD` (q2) and `git -C ~/src/quarto-pandoc-resources rev-parse HEAD` in this
  plan as the commits the gates ran on (decision 61); the recording commit is the parent of the note commit.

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
3. Add the version to `PINS.toml` `pandoc.targets` if it is new; run the pin check, which names the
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
