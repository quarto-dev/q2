---
title: '02a - q2 consumes the shared repo'
date: 2026-12-01
description: 'Replaces q2''s vendored resources/pandoc-filters tree with a subtree of quarto-pandoc-resources, adds q2''s filter-host directory, keeps rendered output byte-identical to the plan 00 baseline, and updates the registry, lints, README, pins, the TeX template handling and the sync xtask.'
status: draft
id: "2a"
depends-on: ["0", "1a", "2b"]
files:
  # in q2
  - resources/pandoc-resources/
  - resources/pandoc-filters/
  - crates/quarto-core/filter-host/filters/quarto2-shim.lua
  - crates/quarto-core/filter-host/filters/quarto2-shim-probe.lua
  - resources/vendored.toml
  - .gitattributes
  - AGENTS.md
  - crates/quarto-core/Cargo.toml
  - crates/quarto-core/build.rs
  - crates/quarto-core/src/pandoc_filters/mod.rs
  - crates/quarto-core/src/pandoc_filters/bundle.rs
  - crates/quarto-core/src/pandoc_filters/params.rs
  - crates/quarto-core/src/pandoc_filters/format_defaults.rs
  - crates/quarto-core/src/stage/stages/typst_compile.rs
  - crates/quarto-core/src/crossref/section_number.rs
  - crates/quarto-core/tests/integration/main.rs
  - crates/quarto-core/tests/integration/pandoc_filters.rs
  - crates/quarto-core/tests/integration/pandoc_filters_patch.rs
  - crates/quarto-core/tests/integration/pandoc_shim.rs
  - crates/quarto-core/tests/integration/pandoc_transport.rs
  - crates/quarto-core/tests/integration/book_numbering_pipeline.rs
  - crates/quarto-core/tests/integration/latex_template_manifest.rs
  - crates/quarto-core/tests/integration/beamer_template_manifest.rs
  - crates/quarto-core/tests/integration/typst_generic_font_families.rs
  - crates/xtask/src/main.rs
  - crates/xtask/src/pull_pandoc_resources.rs
  - crates/xtask/src/vendored/outdated.rs
  - crates/xtask/src/lint/pandoc_pin.rs
  - crates/xtask/src/lint/vendored_pandoc_filters.rs
  - dev-docs/pandoc-wasm-bump.md
  - dev-docs/pandoc-resources-pull.md
  - dev-docs/pandoc-resources-pins.toml
  - resources/typst-packages/README.md
  - resources/tex-fixup-source/README.md
  - .claude/skills/upgrade-vendored-deps/SKILL.md
  - .github/workflows/pandoc-resources-pull-check.yml
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2
**Starts when done:** [00](00-absorb-q1-head.md), [01a](01a-repo-seed.md), [02b](02b-staleness-alarm.md) (02b merges to `main` first and 02a branches from it)
**Blocks:** [03b](03b-seam-q2-side.md), [04b](04b-corpus.md), [05](05-bundle-splitting.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

## Depends on

- [0](00-absorb-q1-head.md): the baseline commit and regenerated artifacts to match byte for byte.
- [1a](01a-repo-seed.md): the seeded repo and the `q2-carry` branch to add as a subtree.
- [2b](02b-staleness-alarm.md): the alarm workflow merged to `main`, which this plan branches from.

## Done when

q2 takes the repo from a subtree synced by the xtask (`add` run from the local clone, using the unpushed `q2-carry` branch, a per-row stack, so output is byte-identical to the plan 00 baseline while q2\'s patches still exist); the byte-identity guard, the golden-stability and render-parity tests, the lints and the xtask tests pass unchanged; the checklist\'s gate commands are green and `git rev-parse HEAD` (q2) and `git -C ~/src/quarto-pandoc-resources rev-parse HEAD` are recorded in this plan as the commits the gates ran on (decision 61).

Dependents rely on: plan [3b](03b-seam-q2-side.md), q2 consuming the repo as a subtree; plan [4b](04b-corpus.md), the subtree switch, after which the identity driver is re-run; plan [5](05-bundle-splitting.md), q2's tree added from the carry before this plan rewrites the carry; plan [9](09-gates-and-first-push.md), the q2 subtree consumption and its recorded SHAs.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 9: A host profile, discovered by presence at a fixed path.
- 16: Baseline freeze rule.
- 39: q2\'s staleness alarm is a gate before the first public push, and it lands early on q2\'s `main`.
- 61: Gate evidence is bound to commits.
- 68: Windows and second-machine checks.
- 91: Q2-side gates and reports are explicit.
- 95: q2 has a downgrade path, never a revert.
- 120: Plan 02b\'s workflow file is byte-identical to the development branch\'s copy only when the alarm PR lands.
- 122: `pull`, `re-add` and `pull-check` have three source policies, selected by the form of `--ref`.
- 128: Each plan that changes the shared repo lands on `main`, then rebases the carry.

## Overview

"q2 first." q2 stops owning a vendored copy of the filters, the pandoc data directory and the Typst,
LaTeX and Beamer template partials, and takes them from the repo as one git subtree synced by an
xtask. The first conversion changes no rendered output and no embedded byte relative to the plan 00
baseline. Everything that rearranges filters (plans 05, 03a, 03b and 08a to 08c) comes afterward, with
the replay oracle (plans 04a and 04b) as the identity proof. Plan 04b re-runs the identity driver
after this plan\'s switch, which is where the template rename is proved by output.

The staleness alarm (the scheduled q2 workflow that watches the repo and Q1) is plan [02b](02b-staleness-alarm.md).
It needs only plan 00\'s pin, not this plan\'s subtree, so it can land first.

## What exists today (verified against the branch after the TeX rebase; plan 00 refreshes the contents)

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
  `FORMATS_DOCX_DIR` with `include_dir!`, and `TYPST_PACKAGES_DIR` (`mod.rs:85`) is an eighth site (the count and the line assume `feature/tex-output`, which adds the `latex-template` and `beamer-template` roots; on `main` alone there are six sites and the line is 65).
- Share tree: `share_tree_entries()` (`pandoc_request/share.rs:32-44`; the hash is at 54-65) collects `filters/`,
  `pandoc/datadir/` and `formats/docx` only. `share_tree_version` is SHA-256 over, for each entry
  sorted by logical path, the path length (8 bytes, little endian), the path, the byte length and
  the bytes. `extract_share_tree` (`bundle.rs:38-63`) extracts the same three. The templates are
  not in the share tree: `pandoc_target/tex_template.rs:71-117` copies the vendored directory\'s
  top-level files (`vendored.files()` is non-recursive, so the layout is assumed flat) into request
  files at `<temp_root>/pandoc-tex-template/`, `pandoc-beamer-template/` or
  `pandoc-typst-template/` (`pandoc_write.rs:639` names the Typst one; the TeX and Beamer names are at
  `pandoc_target/tex.rs:340-345`). The recordings embed
  `pandoc-typst-template`.
- The `extract_*_template` functions in `bundle.rs` have no production caller, only the two
  manifest tests (and a test in `typst_compile.rs`).
- Readers of the pins and of the README (verified by grep):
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

## Design

- **Subtree**, not submodule, not a published crate (reasons below), at `resources/pandoc-resources/`.
  The repo mirrors Q1\'s layout (plan 01a), so the prefix holds the six mirrored paths plus the repo-level
  files.
- **q2 embeds only the five tree prefixes**, through one explicit list in the staging code, tested:
  `filters/`, `pandoc/datadir/`, `formats/typst/pandoc/quarto/`, `formats/pdf/pandoc/` and
  `formats/beamer/pandoc/`. `tests/unit-lua/`, `scripts/`, `CONTRACT.md`, `PINS.toml`, `NOTICE`, `.github/`
  and the other repo-level files are not embedded, and `vendored.toml` claims them so the coverage lint
  stays quiet.
- **q2 skips the reference copies** (`latex.template`, `latex.common`, `beamer.template`) at stage time through one named constant
  of file names, tested. They are four files, not three: Q1\'s `formats/beamer/pandoc/` also holds a `latex.common` (verified,
  `git ls-tree` of the rewritten history). The skip belongs where templates are staged, the `vendored.files()` loop at
  `pandoc_target/tex_template.rs:71-76`: without it the reference copies are staged into the request files silently and
  `latex.common` shadows pandoc\'s partial, and no test catches it (verified in a scratch move).
  `bundle.rs::extract_latex_template` and `extract_beamer_template` extract them too; they have no production caller. The manifest
  tests change from "reference copies absent, exactly 23 and 22 flat files" to "the authored and pandoc-derived files match the
  manifest, and the named reference copies are present and ignored".
- **The manifests move to a q2-owned directory outside the subtree**, and the two `include_str!`
  paths in `latex_template_manifest.rs` and `beamer_template_manifest.rs` follow.
- **q2\'s host side is `crates/quarto-core/filter-host/filters/...`** (the profile, the shim, the probe and
  the services): a fourth `include_dir!` collected into `share_tree_entries()` and `extract_share_tree`
  under logical `filters/` paths, hashed with the share tree by construction. If the shim keeps its
  logical path and bytes, `share_tree_version` is unchanged by the move. During the carry step the
  directory holds q2\'s current shim; plan 03b turns it into the profile. It sits outside the registry\'s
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
  (`tex_goldens`, `tex_q1_ported`, and the others named in plan 04b ("The corpus") and plan 06b) pass unchanged.
- [ ] **Embed list and templates.** The embed list and the reference-copy skip are tested: a reference
  copy and a non-tree file (`tests/unit-lua/`, `CONTRACT.md`) are present under the prefix and absent
  from the embedded trees and the staged request files; the manifest tests assert the new shape.
- [ ] **Host-directory collision.** A test fails when any two of the three sources (the repo trees, `formats/docx`, the host
  directory) produce the same logical path. `share_tree_entries()` sorts and then `dedup_by` rel_path, keeping the first collected
  (`share.rs:36-47`), so fix the collection order (repo, docx, host) and compare **case-insensitively** (`extract_share_tree`
  writes to a case-insensitive filesystem on Windows). `extract_share_tree` (`bundle.rs:38-63`) uses `Dir::extract`, which
  overwrites in call order, so its order is the reverse rule of the dedup; have it consume `share_tree_entries()` instead of
  extracting the directories itself, in the same commit that adds the host directory, so that the two cannot disagree (otherwise
  native and WASM can disagree on a duplicate). The lowercase-compare test over the four sources works as written and is empty
  today (verified). The test uses only embedded data, so it carries no cfg gate; it covers the repo-tree against repo-tree case
  too, and `share_tree_entries()` `debug_assert`s uniqueness after lowercasing.
- [ ] **Subtree integrity.** A q2-owned manifest outside the subtree records the repo commit and a
  SHA-256 over the sorted (path, bytes) of the whole subtree (the same construction as
  `share_tree_version`); a hand edit fails offline, with no git needed, with `resources/pandoc-resources was edited by hand (hash <X>, manifest <Y>); never edit the subtree; run cargo xtask pull-pandoc-resources pull, or git checkout the prefix`. The sync xtask writes it.
- [ ] **Staged templates.** The template rename is proved here by hash and manifest; its proof by output
  (the replay swaps the staged template directories too) is plan 04b\'s re-run of the identity driver after this
  plan\'s switch (plan 04a builds the replay mode, plan 04b starts after this plan), so the rename is proved by
  output, not only by hash.
- [ ] **Lint coverage.** The updated `vendored-registry`, `vendored-pandoc-filters` and
  `pandoc-pin-agreement` lints fail when the subtree is edited by hand or when the pins disagree
  (mutation-check each, including the missing-README case that passes silently today).
- [ ] **xtask tests.** The subtree command has unit tests for argument handling and a dry-run mode, for each mode below, with hermetic fixtures like `pull_extension_subtree.rs`. The re-add test builds a branch
  with an add, two pulls and an ordinary commit between them, advances its base, and asserts that the result\'s
  tree differs from the pre-rebase tree only in the advanced files, that the integrity manifest verifies, and that
  a non-subtree merge in the range aborts the mode. The existing
  `production_subtrees_table_rows_are_well_formed` assertion (prefix starts with
  `resources/extension-subtrees/`) is relaxed for this row. A **source-policy test** (hermetic, with a fixture repo and a hand-written `manifest.json`) asserts each policy: a local `--from` with a SHA pulls and does not read the manifest; a remote `--from` with a SHA is refused; a tag below v0.1.0 is refused, and v0.1.0 itself is accepted as a downgrade target; a tag whose `^{tree}` differs from `root_tree` stops with the quoted message; a tag whose tree matches pulls; `pull-check` with a branch name pulls into the throwaway branch and leaves the manifest, the pin file and the registry version unchanged; `re-add --from <URL> --ref v0.1.0` takes the release policy and `re-add --ref <sha>` with a remote `--from` is refused; `re-add` with neither option re-adds the recorded split from the stripped squash commit\'s tree, and `re-add --ref <sha>` with no `--from` is an error; a branch name passed to `pull` is refused with the release-policy message; `pull-check` with a SHA and a remote `--from` pulls into the throwaway branch (decision 122).

## The sync xtask

One command, `cargo xtask pull-pandoc-resources`, **a sibling of `pull-extension-subtree`, not a row in its `subtrees()` table**:
a row would make `pull-extension-subtree` pull the repo from its remote during development, against the local-path workflow, and
the registry lint would then demand a `GitTrack::Branch` upstream (`vendored_registry.rs:268-294`). It takes `--ref` as an
unqualified tag or `refs/tags/...` (both fetch correctly). Its modes:

- **add** (`--from <path-or-url> --ref <branch-or-tag>`): `git rm` the vendored tree in one commit and
  `git subtree add --squash` in the next (verified: `git subtree add` refuses an existing prefix);
  writes the integrity manifest. During development the source is the local clone.
- **pull**: `git subtree pull --squash` with a marker message such as `SUBTREE-DEV pull`, with two source policies, selected by
  the form of `--ref` (decision 122; `pull-check` has a third). A **SHA** selects the *local policy*: `--from` must be a local
  path, the pull accepts any commit of that clone and skips the manifest check (the development pulls of plans 03b and 08a to 08c,
  which pull a carry tip; no release exists yet), and a SHA with a remote `--from` is refused. A **`v*` tag** selects the *release
  policy*, whether `--from` is a remote or a local clone: the tag must be at or after v0.1.0 (a downgrade may name v0.1.0 itself),
  and its `<tag>^{tree}` must equal the `root_tree` of the release\'s `manifest.json`, fetched with `gh release download <tag>
  --pattern manifest.json` from the repo `--from` names, or from the registry's upstream repo when `--from` is a local clone
  (decision 122); otherwise the pull stops with `ref <X> is not a published release, or its tree id differs from manifest.json;
  pass an existing v* tag (git ls-remote --tags <from> 'v*')`. `--ref` may name an older tag: that is a **downgrade** (decision
  95), it prints `downgrade` and takes the same path; a `git revert` of a subtree merge is never used, because it leaves the
  `git-subtree-split` trailers pointing at the reverted squash. Either way it rewrites the manifest,
  `dev-docs/pandoc-resources-pins.toml` and the `resources/vendored.toml` version, and prints the rebuild chain to run afterward,
  exactly the AGENTS.md commands, in order: `npm run build:wasm` (from `hub-client/`), `cargo xtask build-q2-preview-spa`, `cargo
  xtask build-hub-mcp-bundle`, `cargo xtask build-agents-docs` (the docs are rendered with q2, so a filter change can change them)
  and `cargo build --bin q2`. A pull that changes the tree\'s bytes changes `share_tree_version`, so it also prints the
  regeneration of `pandoc-request.golden.json` (`Q2_REGENERATE_GOLDEN=1 cargo nextest run -p quarto-core golden_file`; only
  `share_tree_version` and `job_id` should move), and, only after the epic closes, the recapture of the recordings (during the
  epic the recordings stay at the baseline, decision 16). A unit test asserts that the printed text names each command.
- **re-add at the tip**: one mode for both the end of development and each rebase. It strips every subtree commit since the
  merge-base (the squash commits carry `git-subtree-dir`, the merges are dropped), rebases or replays the rest, and re-adds the
  subtree at the recorded split (the tree of the squash commit it just stripped) when it gets neither option, or at `--from
  <path-or-url> --ref <sha-or-tag>` (the same two policies as pull, selected by the form of `--ref`; `--ref` without `--from` is
  an error), rewriting the integrity manifest (a manifest commit in the range is dropped with the subtree
  commits, not replayed with a stale hash). It refuses, as `/git-revise` does, a merge in the range that is not a subtree merge (a
  `--no-ff` sub-task merge or a merge of `main`), because `--no-merges` would drop its conflict resolution silently. There is no
  separate strip mode: stripping is re-add\'s first phase. Dropping only the tip merge is enough when it is the sole subtree merge
  in the range, but any later pull (the pull-check PRs) adds merges mid-branch, and a plain `git rebase` then replays the squash
  commit at the root and conflicts on `README.md` (verified). See "Landing".
- **pull-check**: pull the repo into a throwaway branch and run the narrow tests of plan 02b\'s scheduled
  workflow; it never pushes. It has a third source policy (decision 122): it takes any ref of the repo (the nightly passes `main`\'s HEAD, which is no `v*` tag and has no manifest), skips the manifest check, and writes nothing outside the throwaway branch, so its result says whether `main` would pull cleanly, not that `main` is a release.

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

The strategy (epic, "Landing"; the steps are carried out by plan [10](10-final-assembly.md)):

1. During development q2 pulls from the local repo clone with `git subtree pull --squash` (committed
   with a marker message) and never edits the prefix; the integrity manifest and the lint guard it. The
   development branch is not rebased after the subtree is added; the assembled branch of step 2 is the one that
   follows `main` (step 3).
2. At the end, `/git-revise squash` drops the subtree commits and squashes the rest; then the xtask re-adds the subtree once, from
   the published repo at the `v0.1.0` tag under the release policy (plan 10, step 2), and the result must equal `git rev-parse
   'v0.1.0^{tree}'`. Outside the prefix, plan 10\'s `comm -13` check prints exactly `dev-docs/pandoc-resources-pins.toml`, plus
   `resources/vendored.toml` when `main` did not change it, and a per-file patch comparison prints nothing, or only lines that a
   conflict resolution legitimately alters, for a file both sides changed; the replay oracle and `cargo xtask verify` (WASM leg)
   re-run on the assembled branch (decision 61). The squashed q2 commits need not build individually.
3. After any later rebase onto `main`, run the xtask\'s re-add mode: strip every subtree commit in the range, rebase, and re-add
   at the recorded split (verified: the result equals the pre-rebase tree plus the advanced files only). This is the one accepted
   exception to the user\'s linear-history preference (as in the julia-engine precedent, whose subtree merge commits are reachable
   from `main`): `git subtree add` and `pull` make a merge commit by design, and the subtree is dropped and re-added around each
   rebase.
4. The q2 PR lands as a merge commit, not a squash, so the subtree trailers survive.

## Checklist

- [ ] **Gates (decision 91).** Add to the gates below: `cargo xtask lint` (vendored-registry, pandoc-pin-agreement, vendored-pandoc-filters, external-sources-in-macro, committed-render-output; on the TeX base also `tinytex-pin-agreement` and `unledgered-skip`, which the move does not trip; also `git ls-files 'resources/pandoc-resources/**/*.html'` must list nothing), `cargo nextest run -p xtask`, and the Windows cross-check `cargo clippy -p quarto-core -p xtask --all-targets --target x86_64-pc-windows-msvc -- -D warnings` (the plan adds a git-subprocess xtask, a case-insensitive collision test and `.gitattributes` work). The WASM leg of `cargo xtask verify` is required here, not recommended: `recordingParity` and `goldenParity` read the live embedded tree.
- [ ] **End-to-end check (decision 91).** After the switch, render a fixture with `cargo run --bin q2 -- render <fixture> --to docx` and `--to typst` (and `--to epub` on a book), record the invocation and a snippet, and note that the output was inspected. Report the count and one line on each changed golden and snapshot. Once, by hand, add a file under `filter-host/filters`, rebuild and confirm that `share_tree_version` changed.
- [ ] **Regression guards (decision 91).** The byte-identity guard, golden stability, render parity and the host-directory collision test pass on creation (the collision directory is empty today): label them as regression guards and record the mutation check that turns each red (a synthetic duplicate for the collision test).
- [ ] **Embed tracking (decision 91).** `include_dir` 0.7 tracks edited and deleted files but not a new file in an embedded directory (its tracking is nightly-only), and `check-noop-rebuild` cannot see the gap. Add `crates/quarto-core/build.rs` (build-dependency `quarto-build-support`, as five other crates use it), calling `watch_dir` on each `include_dir!` root: the five `resources/pandoc-resources` trees (`filters`, `pandoc/datadir`, `typst-template`, `latex-template`, `beamer-template`), `filter-host/filters`, `resources/formats` and `resources/typst-packages`. Test it by adding a file under `filter-host/filters` and checking that a second `cargo build -p quarto-core` recompiles.
- [ ] Confirm plan 01a produced the `q2-carry` stack whose tip tree matches q2\'s tree after plan 00. The seeded history alone
  cannot stand in: its tip is Q1 without q2\'s patches (32 filter files and 2 Typst files differ, and `editorial-marks.typ` is
  missing; verified against the rewritten history).
- [ ] Add the xtask and its tests (above); use `add` to switch q2 over from the local carry. Tests: a `pull` of an older tag succeeds, prints `downgrade` and leaves a manifest that verifies; a tag with no matching `manifest.json` and a branch name are refused with the message above; a SHA with a remote `--from` is refused as the local policy requires.
- [ ] Make `pandoc_pin.rs` report a missing README or inventory file as a `Violation` instead of returning `Err`
  (`pandoc_pin.rs:27`, and the `read_to_string(...)?` at `:119-121`). Verified: with the subtree added and the old directory
  removed, `cargo xtask lint` exits 1 with the single line `reading .../resources/pandoc-filters/README.md` and no violation list,
  masking every other lint; with a stub README the run shows 20 `vendored-pandoc-filters` violations (one per "Ours vs. pinned"
  path) and 29 `vendored-registry` ones. Do the same for `vendored_pandoc_filters.rs:30-33`, which passes silently on a missing
  README.
- [ ] Update the `include_dir!` paths and doc comments in `mod.rs` (lines 58-76 carry stale "not yet wired into a render" text;
  rewrite, do not copy), and `bundle.rs` where it names paths; add the embed list. Five of the eight `include_dir!` sites in
  `mod.rs` change (filters, datadir and the three template trees; `FORMATS_DIR`, `FORMATS_DOCX_DIR` and `TYPST_PACKAGES_DIR`
  stay), and the filter-host directory adds a ninth. In a scratch move the failures came in this order: these paths (compile), the
  two manifest `include_str!` paths (compile), the manifest tests once the reference copies exist (test), the silent
  reference-copy staging above, the shim readers once the shim moves to the host directory (test), the README readers, then the
  two lint constants and their unit tests (lint).
- [ ] Add `crates/quarto-core/filter-host/filters/...` holding q2\'s current shim and probe, and the
  collision test. Before `add`, rebase `q2-carry` with its rows for `quarto2-shim.lua` and the probe dropped (plan 01a made them carry rows), so each file sits in one place and the collision test passes from creation; run the identity oracle on the new carry tip and record that tip here (decision 128). Plan 03b then only turns the shim into the profile.
- [ ] Rewrite the registry entry starting from the TeX branch\'s version (five upstream paths, four guards, the Pandoc-pin
  coupling note for the 7 pdf and 6 beamer `.latex` partials), keeping the `tex-fixup-source` asset. The upstream becomes
  `quarto-dev/quarto-pandoc-resources`; the version is a release tag of it; keep the Q1 commit as recorded provenance. One asset
  with `paths = ["resources/pandoc-resources"]` claims every repo-level file under the prefix: the registry lint is
  directory-granular, and the one asset silenced all 29 uncovered-directory violations (verified), so no per-file entries are
  needed. The `procedure` file must exist. The `subtree-split` version source is checked by `outdated` only, never by the offline
  lint, so the lint no longer verifies the version, and the dropped `upstream.paths` list means the staleness alarm must read
  `PINS.toml`. Before v0.1.0 exists, `add` and each development pull write the pulled commit SHA as the registry version, and the
  cutover re-add from the `v0.1.0` tag sets `v0.1.0` (plan 10).
- [ ] **Where the pins live (split by fact).**
  1. The repo release q2 is at: the `git-subtree-split` trailer plus the registry version (`subtree-split` kind). The release\'s
     `manifest.json` asset (written by plan 01b\'s publish job: the release commit, and per tree the split id and tree id; the
     release notes are only a rendering of it) is the machine-readable record of that release; `pull` (release policy) must
     compare the trailer against it, as the repo\'s `scripts/verify-q1-subtrees` does for Q1.
  2. The hash of the subtree bytes: the q2-owned manifest above, `dev-docs/pandoc-resources-pins.toml`, written by the sync xtask.
  3. The facts the repo owns (the Q1 commit and the pandoc targets): `PINS.toml` in the repo (plan 01a;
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
- [ ] Update `.gitattributes`. Line 17 (`resources/pandoc-filters/** text eol=lf`) already covers the templates and manifests
  where they sit today (verified with `git check-attr`); the gap is the new paths. Add `resources/pandoc-resources/** text
  eol=lf`, `crates/quarto-core/filter-host/** text eol=lf` (it covers `ledger.jsonl` and the generated Lua) and the manifest path,
  with a check that the subtree holds no binary file (`git grep -I --files-without-match ''` under the prefix lists nothing;
  otherwise add a `-text` override, since `text` on a binary rewrites its bytes), and keep the old line until the directory is
  empty. These lines are required, not hygiene: in a `git -c core.autocrlf=true clone` a tracked file without the attribute checks
  out with CRLF, and with the lines `template.tex` checks out LF and its sha256 equals the manifest (verified). Test it that way:
  clone with autocrlf on and run the integrity-manifest check and, from plan 03b on, `gen-excluded --check` (plan 03b creates it)
  on the filter-host files. The Windows run itself is the manual suite dispatch on the q2 PR (decision 68, plan 09 and plan 10).
- [ ] Replace steps 10 and 11 of `dev-docs/pandoc-wasm-bump.md:56-65` with a pointer to the merged
  bump procedure (below).
- [ ] Plan [02b](02b-staleness-alarm.md)\'s alarm is already on q2\'s `main` when the subtree lands (02b merges first); switch its
  Q1-pin source from the frozen base commit to `PINS.toml` (the workflow reads the frozen base until the subtree lands, then
  `PINS.toml`; decision 39). This edit is made on the development branch only, so the final PR carries it and `main`\'s copy is
  not touched in between (decision 120).
- [ ] Write the pull-day runbook, `dev-docs/pandoc-resources-pull.md`: read the pulled tree\'s diff before running any test (`git
  diff HEAD^1 HEAD -- resources/pandoc-resources` on the pull commit, whose first parent is the pre-pull tip) (the gates execute
  the pulled Lua, so read it first); the xtask pull (when `PINS.toml`\'s `quarto-cli.commit` moved, update `QUARTO_CLI_PIN` and
  `ROUTE_N_ARITY_RECORDED_AGAINST_PIN` and re-check the seven arity rows, because the `QUARTO_CLI_PIN == PINS.toml` test fails
  otherwise), the rebuild chain it prints, the recapture of the recordings and the request golden (once the epic closes, the
  maintainer re-records the recordings with `cargo xtask capture-pandoc-recordings`; nothing triggers it), and the narrow tests,
  `cargo nextest run -p quarto-core -E 'binary(integration) & (test(pandoc_filters) | test(pandoc_shim) | test(pandoc_goldens) |
  test(tex_goldens) | test(pandoc_replay_identity))'` (compare the pass count with the same run on the pre-pull tip; the identity
  driver is Unix-only); after the rebuild chain, `q2 mcp --launcher-info` and `q2 docs llms --embed-info` must each name the
  current commit with no `(dirty)` marker, and `q2 preview` has no such probe, so its rebuild is confirmed by the chain\'s exit
  status; after a recapture, review every changed file under `reference/` and every `pandoc-input.json` diff with the capture
  `date` churn filtered out, and require each remaining change to trace to a line of `git log --oneline <old>..<new>` (a recapture
  that is not reviewed this way makes the replay oracle compare a tree with its own output); the pull PR description lists the
  repo commit range (`git log --oneline <old>..<new>`). A **Downgrade** section: never `git revert` a subtree merge, because it
  leaves the `git-subtree-split` trailers pointing at the reverted squash; run `cargo xtask pull-pandoc-resources pull --from <the
  repo's URL> --ref <older v* tag>` (`pull` has no default `--from`; decision 122), then the printed rebuild chain
  and the golden and recordings regeneration. A bad release is withdrawn by publishing a higher tag whose notes say do not pull
  the bad one. A **Trust** paragraph: repo Lua is as trusted as the q2 binary (the vendored filters already use `pandoc.pipe`,
  `os.execute` and write-mode `io.open`); the checks before a pulled tree runs are the tag rule, the `manifest.json` comparison
  and the integrity manifest, and none of them judges what the Lua does, so the human diff review is the control.
- [ ] Update AGENTS.md: the lint bullet naming `vendored-pandoc-filters` and `pandoc-pin-agreement`
  (about line 661), a "never edit the subtree" rule, and the stale-embed trap (a pull changes the
  embedded filters, so run the rebuild chain the xtask prints: WASM, preview SPA, hub-mcp bundle, agents docs,
  then `q2`). A note that `vendored_pandoc_filters.rs:30-33` passes silently when its README is missing, which makes it vacuous after the move (mutation-check it),
  and that `subtree-split` version sources return `None` on shallow CI clones (`vendored_registry.rs:17,363`),
  so the release-tag check is skipped there.
- [ ] Every new q2 test is a module of the `integration` binary (`tests/integration/main.rs`, alphabetical;
  `.claude/rules/integration-tests.md`); lowercase-compare the collision test, and set `.gitattributes` `eol=lf` before the subtree hash test lands. The xtask\'s hermetic fixture repos (as in `pull_extension_subtree.rs`) set `core.autocrlf=false`, a local `user.name` and `user.email` and `protocol.file.allow=always`, and build expected paths with `Path::join`. `git subtree` is a shell script, so the Windows run needs Git for Windows\' bash: the cross-check type-checks only, and the manual Windows dispatch covers the autocrlf clone, the loader\'s listing of `modules/` and `git subtree`. `re-add` removes the prefix with `remove_dir_all` and holds no lock or probe handle into it (`.claude/rules/cross-platform.md`).
- [ ] Update the other path references (found by `grep -rl pandoc-filters` and by a scratch move): `pandoc_filters_patch.rs:25`,
  `pandoc_filters.rs:27, 81, 96, 230` (27 resolves `import("./quarto2-shim.lua")` through `FILTERS_DIR`, and 230 reads the shim
  source, so both must look in the host directory once the shim moves), `pandoc_shim.rs:401` (the probe) and `410-415`,
  `crates/quarto-core/src/stage/stages/typst_compile.rs:967` (the test
  `test_vendored_packages_cover_every_embedded_preview_import`, not production code; it scans `FILTERS_DIR`, `TYPST_TEMPLATE_DIR`,
  the built-in extensions and the subtree roots, so add the host directory to its scan list and repoint `TYPST_TEMPLATE_DIR` for
  the rename), the unit tests of the two lints (`vendored_pandoc_filters.rs:96, 108, 128` and `pandoc_pin.rs:246` hard-code the
  README path), `vendored.toml:135, 141, 199, 221` (procedure and prose), `typst_generic_font_families.rs:17`,
  `format_defaults.rs:14, 315, 329`, `crates/quarto-core/tests/integration/pandoc_transport.rs:613`,
  `book_numbering_pipeline.rs:183`, `crates/quarto-core/src/crossref/section_number.rs:9`, `pandoc_filters/params.rs:40`,
  `latex_template_manifest.rs:10` and `beamer_template_manifest.rs:10` (`include_str!` of the two `.sha256` files),
  `resources/typst-packages/README.md:68`, `resources/tex-fixup-source/README.md:8`, `dev-docs/pandoc-wasm-bump.md:56-65`,
  `.claude/skills/upgrade-vendored-deps/SKILL.md:148-152`, and the stale comments in `params.rs` that cite `main.lua:718` and
  `main.lua:737-752` where the guard is at `main.lua:749-765` (re-check after plan 00).
- [ ] Make `xtask vendored outdated` check the new repo\'s `vMAJOR.MINOR.PATCH` release tags (the per-tree
  `split/...` tags do not start with `v` and are ignored), and report when Q1 has moved past the repo\'s
  recorded commit by more than the staleness threshold (the thresholds are plan 02b\'s).
- [ ] Re-verify the `@preview` Typst package agreement (`typst-packages` asset) and the pandoc pin
  across CI, dev-setup and README.
- [ ] Gates: `cargo clippy -p quarto-core -p xtask --all-targets -- -D warnings`, `cargo nextest run -p quarto-core
  -p xtask`, and the render-parity tests in `crates/quarto` (`cargo nextest run -p quarto -E 'binary(integration) &
  test(tex_)'`); recommend the workspace run and `cargo xtask verify` (the WASM leg, because `quarto-core` embeds
  these trees). Record `git rev-parse HEAD` (q2) and `git -C ~/src/quarto-pandoc-resources rev-parse HEAD` in this
  plan as the commits the gates ran on (decision 61); the recording commit is the parent of the note commit.

## Alternatives considered (facts)

- **Submodule.** A submodule under `resources/` would be in the tree, so the `external-sources/` prohibition does not apply. The
  costs: CI uses plain `actions/checkout` and no `.gitmodules` exists, `git worktree add` does not initialize submodules (this
  repo is worktree-heavy), `git ls-files` shows one gitlink so the registry coverage lint sees one path, and fresh clones fail to
  build without `submodule init`.
- **Vendor copy plus an xtask.** Today\'s model with a script. No history link; needs an equality
  check like the registry\'s `copy_of`.
- **Published crate.** No bytes in the q2 tree, so the registry and README lints do not apply as
  written; local iteration needs `[patch]`; Q1 cannot consume a crate.

## Merged pandoc-bump procedure

One procedure, from `dev-docs/pandoc-wasm-bump.md:56-65` and Q1\'s `update-pandoc.ts` (verified
against both; `update-pandoc.ts` downloads pandoc\'s source archive, q2\'s steps do the same by hand):

1. Bump `PANDOC_PIN` (q2) or the `configuration` file (Q1).
2. Run the repo\'s `scripts/regenerate-templates <version>` (plans 01a and 01b own the repo\'s scripts).
3. Add the version to `PINS.toml` `pandoc.targets` if it is new; run the pin check, which names the
   consumer that drifts.
4. Commit in the repo and release; pull into q2 (the xtask rewrites the manifests) and, for Q1, pull
   the split tags.
5. q2-only steps: the pandoc.wasm sha, recordings, goldens and `DIVERGENCES.md`.
6. Q1-only steps: Q1\'s update checklist and its manual diff against the reference copies.

## Notes

- **The share tree has three sources.** `formats/docx` (`resources/formats/README.md`, version v1.11.3)
  is in the hashed tree but comes from a different vendored asset outside the repo, so the hash covers
  the repo trees, `formats/docx` and the filter-host directory. The split is documented in the contract
  (plan 03a); `formats/docx` stays a q2 asset.
- **The typst-template tree** carries the one repo-only partial, `editorial-marks.typ`, and the guarded
  include in `definitions.typ` (plan 08c, row 14).
- **WASM is in scope.** The hub-client\'s pandoc.wasm path reads the hash and the share tree through the
  wasm export (`wasm-quarto-hub-client/src/lib.rs:2164-2186`, `warmPandocRunner.ts:215`); nothing there
  names the template directories. Plan 03b adds the wasm test (it extends the existing wasm tests), and the sync xtask prints the embed
  rebuild chain after a pull.
