---
title: '02 - q2 consumes the shared repo'
date: 2026-11-19
description: 'Replaces q2''s vendored resources/pandoc-filters tree with a subtree of quarto-pandoc-resources, keeping rendered output byte-identical and updating the registry, lints, and README.'
status: draft  # Depends on plan 01; mechanics to review.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repo changed:** q2

## Overview

"q2 first." Once plan 01 has produced the repo, q2 stops owning a vendored copy of the filters,
the pandoc data directory, and the Typst template partials, and takes them from the repo as a git
subtree, synced by an xtask. The first conversion must change no rendered output at all; the
registry and assembly refactor (plan 03) and the pruning (plan 06) come afterward.

## What exists today (verified 2026-11-19)

- `resources/pandoc-filters/` holds `filters/`, `pandoc/datadir/`, `typst-template/`, and a
  `README.md` with an "Ours vs. pinned" section.
- `resources/vendored.toml` has an `[[asset]] id = "pandoc-filters"` entry (version `v1.11.6`,
  upstream quarto-cli tags, three upstream paths, guards `xtask lint::vendored_pandoc_filters`,
  `xtask lint::pandoc_pin`, and the `pandoc_transport` / `pandoc_typst_writer` integration tests,
  procedure `resources/pandoc-filters/README.md#updating`). The `typst-packages` asset's notes say
  the pinned `@preview/<name>:<version>` imports in the filters and the template must change
  together.
- `crates/quarto-core/src/pandoc_filters/mod.rs` embeds three trees with `include_dir!`
  (`.../pandoc-filters/filters`, `.../pandoc/datadir`, `.../typst-template`).
- Runtime layout: `filters/` and `pandoc/datadir/` must be siblings under one root (the data
  directory's `init.lua` builds the filter search path two levels up); `bundle.rs` materializes it.
- The `extension-subtrees` precedent: `resources/extension-subtrees/julia-engine/` synced with
  `cargo xtask pull-extension-subtree julia-engine`.
- Lints that touch this tree: `vendored-registry`, `vendored-pandoc-filters`,
  `pandoc-pin-agreement`. The vendored-registry lint fails on any file under `resources/` that no
  registry entry claims.

## Test specification (first)

- [ ] **Byte-identity guard.** Before changing anything, record a digest of the embedded trees
  (the three `include_dir!` roots) and of the materialized share tree. After the switch, a test or
  script proves they are identical, except for the paths that move by decision. If a path moves, the
  difference list is reviewed and recorded here.
- [ ] **Golden stability.** `PandocRequest` goldens (which include `share_tree_version`) either
  stay unchanged or change only because of a deliberate, reviewed path rename; record which.
- [ ] **Render parity.** The existing `pandoc_transport`, `pandoc_typst_writer`,
  `pandoc_goldens`, `book_numbering_pipeline`, and `typst_generic_font_families` integration tests
  pass unchanged.
- [ ] **Lint coverage.** The updated `vendored-registry`, `vendored-pandoc-filters`, and
  `pandoc-pin-agreement` lints fail when the subtree is edited by hand or when the pins disagree
  (mutation-check each).
- [ ] **xtask test.** The subtree-pull command has a unit test for argument handling and a dry-run
  mode, following the julia-engine command.

## Checklist

- [ ] Confirm plan 01 produced a pushed `main` whose tree matches q2's current tree (or differs by
  recorded, reviewed amounts).
- [ ] Add the xtask (extend `pull-extension-subtree` or add a sibling command) and the subtree at
  its target path. Do the first import as its own commit.
- [ ] Update the three `include_dir!` paths if the layout moves; update `bundle.rs` and the
  harness where they name paths.
- [ ] Replace the `pandoc-filters` registry entry: upstream becomes
  `quarto-dev/quarto-pandoc-resources`, version becomes a commit or tag of that repo. Keep the
  Q1 tag it was cut from as recorded provenance.
- [ ] Rewrite the README: the "Ours vs. pinned" section moves to the shared repo (or becomes a
  pointer), and the update procedure becomes the subtree pull. Keep what the lints need.
- [ ] Update the lints and their unit tests to the new layout and sources.
- [ ] Re-verify the `@preview` Typst package agreement (`typst-packages` asset) and the pandoc pin
  across CI, dev-setup, and README.
- [ ] Delete the now-duplicate vendored copy in the same commit as the switch, so there is never
  two sources of truth.
- [ ] Gates: `cargo clippy` and `cargo nextest run` for `quarto-core` and `xtask`; recommend the
  workspace run and `cargo xtask verify` (WASM leg, because `quarto-core` embeds these trees).
- [ ] Update `claude-notes/instructions` or `dev-docs` pages that describe re-vendoring, if any.

## Open design questions

- **Subtree path and layout.** Keep `resources/pandoc-filters/` as the subtree prefix (smallest
  change), or move to a name matching the repo? If the repo mirrors Q1's `src/resources/` layout,
  the Typst partials land at `.../formats/typst/pandoc/quarto/`, not `typst-template/`.
- **Does the share-tree hash change?** `PandocRequest.share_tree_version` hashes sorted
  `(path, bytes)` of the share tree (inferred from the type's documentation). A rename changes the
  hash and therefore the request goldens and any consumer that pins the hash (the wasm host?).
  Settle what the hash covers before choosing the layout.
- **Resolved 2026-11-20: they stay in q2 as an overlay, a fourth `include_dir!` collected into `share_tree_entries()` (plan 03, "Decided design"). The q2-only files** (`quarto2-shim.lua`, `quarto2-shim-probe.lua`,
  `modules/crossref_numbering.lua`, `typst-template/editorial-marks.typ`): do they move to the
  shared repo (plan 01 question) or stay in q2 as an overlay? An overlay needs a mechanism, because
  the share tree is built from embedded directories.
- **Sync direction and discipline.** Subtree pull only, with q2 never editing the subtree in place
  (as with the julia engine), or allow q2 to commit to the subtree and push back? The julia-engine
  rule is "change it in the fork, then sync"; the analogous rule here would be "change it in
  quarto-pandoc-resources". Not yet decided for this repo.
- **Pin granularity.** A git tag per sync, or a commit hash recorded in `vendored.toml`? The
  registry's `version_sources` mechanism needs something it can read.
- **`xtask vendored outdated`** currently checks quarto-cli tags for this asset. It should check
  the new repo; decide whether it also reports "Q1 has a newer tag than this repo's base".
- **WASM.** The hub-client's pandoc.wasm path materializes the same share tree
  (`pandoc_request`). Confirm nothing there reads the old path.

## Review findings (2026-11-20)

Evidence is marked: verified means a reviewer read or ran it; inferred means deduced.

**Baseline.** This plan starts from `feature/tex-output` (the epic\'s decision 11). That branch
already edits the `pandoc-filters` registry entry and adds `latex-template/` and `beamer-template/`;
rewrite the entry from its version, not from main\'s.

**The share-tree hash question is answered** (verified,
`crates/quarto-core/src/pandoc_request/share.rs:37-67`):

- `share_tree_version` is SHA-256 over, for each entry sorted by logical path, the path length (8
  bytes little-endian), the path, the byte length, the bytes. It covers `filters/`,
  `pandoc/datadir/` and `formats/docx` only. `formats/docx` comes from the separate `formats`
  asset, outside the new repo\'s scope, so the share tree\'s content is split across two sources.
- `typst-template/` (and the TeX epic\'s two template trees) are **not** hashed, so renaming them
  changes nothing in the hash or in `pandoc-request.golden.json:59`. Moving the subtree prefix does
  not change it either, because the paths are logical.
- Any byte change to the three hashed trees does change it. `golden_file_is_structurally_current`
  (`pandoc_request_prepare.rs:745`) then fails. Regenerate with
  `Q2_REGENERATE_GOLDEN=1 cargo nextest run -p quarto-core golden_file`, and rebuild the wasm,
  because `hub-client/src/services/pandocRequest.wasm.test.ts` deep-equals the golden against it.
  The hash also keys the hub-client cache (`warmPandocRunner.ts:215`) and the wasm export
  (`wasm-quarto-hub-client/src/lib.rs:2164-2186`).
- The recordings under `crates/quarto-core/tests/fixtures/pandoc-recordings/` store a 1.9 MB copy
  of the share tree (`share_tree: 3d7e7579d6444f8b`). A byte change in the hashed trees needs
  `cargo xtask capture-pandoc-recordings` (Unix only, native pandoc 3.13).

So a pure move with identical bytes is neutral, and the "byte-identity guard" can be a plain digest
of the three hashed trees plus a separate digest of each template tree.

**`git subtree add` refuses an existing prefix** (verified: `fatal: prefix ... already exists`). The
checklist item "delete the duplicate in the same commit as the switch" is not possible as one
commit. Either `git rm` the vendored tree in a first commit and run `subtree add` in the second, or
add the subtree at a new prefix and move afterward. Record which.

**The subtree brings the whole repo under the prefix.** Its `README.md` replaces
`resources/pandoc-filters/README.md`. Three things read that file (verified): `pandoc_pin.rs:27`
(a hard error if it is missing), `vendored_pandoc_filters.rs:21`, and the integration test
`pandoc_filters.rs:89-121`, which requires the lines ``- pandoc version: `3.13` `` and
``- quarto-cli tag: `v1.11.6` ``. Either the shared README carries those lines, or those readers
move to a q2-owned file outside the subtree. The registry\'s `version_sources` also reads it.
`.gitattributes:17` (`resources/pandoc-filters/** text eol=lf`) must follow any prefix change.
Narrow `include_dir!` paths keep the extra files (LICENSE, CI config, tests) out of the binary.

**Reusing the xtask** (verified, `crates/xtask/src/pull_extension_subtree.rs`): a `SubtreeConfig`
row is `{name, prefix, remote_url, remote_branch}`. The unit test
`production_subtrees_table_rows_are_well_formed` asserts the prefix starts with
`resources/extension-subtrees/`, so a row at `resources/pandoc-filters` needs that assertion
relaxed. The `vendored-registry` lint (`vendored_registry.rs`, about lines 260-300) requires a
same-prefix asset with the same remote and branch for each row. `vendored outdated` finds the last
split with `find_last_split` and queries quarto-cli tags; it needs a new upstream query. A
`subtree-split` version source is checked only by `outdated`, not by the offline lint, so the
offline lint would stop guarding the Q1 tag.

**Alternatives, as facts only:**

- *Submodule.* The epic\'s stated reason ("`external-sources/` is forbidden, so submodules do not
  fit") conflates two things: a submodule under `resources/` would be in the tree. The real costs
  are that CI uses plain `actions/checkout` with no `.gitmodules` today, `git worktree add` does not
  initialize submodules (this repo is worktree-heavy), `git ls-files` shows one gitlink so the
  registry coverage lint sees a single path, and fresh clones fail to build without
  `submodule init`.
- *Vendor copy plus an xtask.* Today\'s model with a script. No history link; needs an equality
  check like the registry\'s `copy_of` mechanism.
- *Published crate.* Several foundation crates went to crates.io. No bytes in the q2 tree, so the
  registry and README lints do not apply as written; local iteration needs a `[patch]`; Q1 cannot
  consume a crate.

**Other path references a move must update** (verified by grep): `pandoc_filters_patch.rs:25`,
`pandoc_filters.rs:96`, `pandoc_shim.rs:410-415`, `typst_generic_font_families.rs:17`,
`format_defaults.rs:301` (comment), comments in `main.lua` and `quarto2-shim.lua`, and the recorded
share tree\'s `main.lua` comments naming the README.

**Add the TeX gates** to the render-parity list: `latex_template_manifest` and
`beamer_template_manifest` (quarto-core).

**The WASM question is partly answered:** the hub-client reads the hash and the share tree through
the wasm export above; nothing there names the template directories. Not exercised.

**Overlay checklist (from the 2026-11-20 design).** Add the overlay `include_dir!`, collect it into
`share_tree_entries()` and `extract_share_tree` under `filters/`, and add the collision test (an
overlay path that equals a repo path fails). Keep the shim\'s logical path and bytes so
`share_tree_version` and the request golden do not change at the move; verify that with the
byte-identity guard before any other edit.

### TeX pass (2026-11-20, against the rebased branch)

Evidence is marked verified (read or run by a reviewer) unless noted.

- **Template staging is independent of the repo layout.** Templates are request files, not share
  tree entries: `pandoc_target/tex_template.rs:71-117` copies the vendored directory\'s top-level
  files (`vendored.files()` is non-recursive, so the flat layout is assumed) into
  `<temp_root>/pandoc-tex-template/`, `pandoc-beamer-template/` or `pandoc-typst-template/`. The
  recordings embed `pandoc-typst-template`, which the rename does not touch. `extract_share_tree`
  and `share_tree_entries()` touch only filters, datadir and `formats/docx`.
- **Production callers of the template constants** are `pandoc_target/tex.rs:337-346` and
  `stage/stages/pandoc_write.rs:595-597`; the three `extract_*_template` functions in `bundle.rs`
  have no production caller, only the two manifest tests (and `typst_compile.rs:969`, a test).
- **A new `quarto-assembly` parameter breaks four tests unless handled.**
  `pandoc_request_prepare.rs:355-368` (`scrub_params`) removes volatile keys, and
  `check_against_recordings` (`:383-468`) then asserts the full decoded `QUARTO_FILTER_PARAMS`
  equals the recorded `env.json` for docx, pptx, epub and typst
  (`docx_request_matches_the_recorded_native_run` and its three siblings). The TeX epic\'s
  `TinyTexBinDir` scrub is the precedent. Choose: teach `scrub_params` the key, or re-capture the
  recordings (Unix only). Reported by a reviewer, not run.
- **Files to touch on a rename or move:** `resources/vendored.toml:112-165` and `:200`,
  `resources/pandoc-filters/README.md:33-82` and `:294-308`, `dev-docs/pandoc-wasm-bump.md:56-65`,
  `.claude/skills/upgrade-vendored-deps/SKILL.md:148-152`, and the two manifest tests\'
  `include_str!` paths. `vendored_pandoc_filters.rs` and `pandoc_pin.rs` read only the README\'s
  "Ours vs. pinned" list and `## Source` pins and name no template directory; the TeX branch did
  not change them.
- **Registry starting point.** Rewrite from the TeX version of the `pandoc-filters` entry (five
  upstream paths, four guards, about 25 lines of notes), keeping the Pandoc-pin coupling note for
  the 7 pdf and 6 beamer `.latex` partials and the separate `tex-fixup-source` asset (a q2-only
  README at `resources/tex-fixup-source`).
- **Merge hot spots when this plan lands:** `vendored.toml` (the `pandoc-filters` entry and the
  asset after `typst-packages`), the README (lines 50-83 inserted by the TeX branch),
  `pandoc_filters/mod.rs` (lines 58-76), `bundle.rs` (lines 96-111, adjacent to
  `extract_share_tree`) and `params.rs` (the builder QPR adds `quarto-assembly` to).

### Decided 2026-11-20: q2 skips the reference copies

- q2 embeds `formats/pdf/pandoc`, `formats/beamer/pandoc` and `formats/typst/pandoc/quarto` as the
  repo has them. `stage_template` (`pandoc_target/tex_template.rs:71-117`) skips a named list of
  reference copies (`latex.template`, `latex.common`, `beamer.template`), so they never become
  request files. Keep the list in one constant and test it.
- `latex_template_manifest` and `beamer_template_manifest` change their assertion from "reference
  copies absent, exactly 23 and 22 files" to "the authored and pandoc-derived files match the
  manifest, and the named reference copies are present and ignored". The manifests move to a
  q2-owned directory outside the subtree, and the two `include_str!` paths follow.
- q2 takes a true subtree. The prefix is q2\'s choice (for example `resources/pandoc-resources/`,
  holding the mirrored layout); the repo layout is `filters/`, `pandoc/datadir/` and the three
  `formats/**/pandoc` paths.
