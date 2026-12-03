---
title: '00 - Absorb Quarto 1''s head into q2 (baseline refresh)'
date: 2026-12-01
description: 'Refreshes q2''s vendored filters, data directory and template partials from Quarto 1 v1.11.6 to Quarto 1''s head as its own reviewed step, recaptures the recordings, goldens and TeX baselines, and records the pin, so every later step is checked against a head baseline.'
status: draft
id: "0"
depends-on: []
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 only (no subtree yet)
**Starts when done:** nothing inside the epic. It starts only after the TeX epic is on `main` and this branch has been rebased onto it once (see the first checklist item).
**Blocks:** [01a](01a-repo-seed.md), [02a](02a-q2-consumes-repo.md), [02b](02b-staleness-alarm.md), [04a](04a-replay-mode.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

## Depends on

Nothing inside the epic. Plan 00 starts only after the TeX epic is on `main` and this branch has been rebased onto it once (see the first checklist item).

## Done when

the baseline commit and the regenerated-artifacts commit exist on the development branch (not pushed); every output change in the 24 recordings, the 53 TeX snapshots and the 62 smoke fixtures is attributed; the 40-character Q1 pin is recorded in the README pins, `resources/vendored.toml` and the two Rust constants; and the plan records, under a `## Recorded values` heading, OLD-BASE (`git merge-base HEAD origin/main`, taken after the rebase), the fetch date, the pin sha, the q2 commit SHAs it ran on (decision 61), BASELINE-SHARE-VERSION (`jq -r .share_tree_version crates/quarto-core/schemas/pandoc-request.golden.json`) and BASELINE-RECORDING-ID (the new `recordings/share/<id>`), the two share-tree digests plans 03b, 04b and 06b call the baseline.

Dependents rely on: plan [1a](01a-repo-seed.md), the frozen Q1 pin and the q2 vendored tree as plan 00 leaves it; plan [2a](02a-q2-consumes-repo.md), the baseline commit and regenerated artifacts to match byte for byte; plan [2b](02b-staleness-alarm.md), the rebased branch and the Q1 pin recorded in the README pins; plan [4a](04a-replay-mode.md), the baseline recordings and the baseline share-tree id; plan [9](09-gates-and-first-push.md), the baseline commit and recorded values.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 7: Base: Q1\'s head.
- 61: Gate evidence is bound to commits.
- 66: The pin is recorded as a 40-character commit sha.
- 67: The Q1 params blobs are captured in 07.1, not in plan 00.
- 85: Prototype inputs are committed first.

## Overview

The repo is seeded from Quarto 1\'s head (epic decision 7), but q2\'s vendored copy is v1.11.6 plus
q2\'s patches. Plan 02a switches q2 to the subtree and must change no output, and the identity
oracle (plan 04a\'s replay mode, used by plans 05, 03a, 03b and 08a to 08c) compares against a baseline. If the seed moved in the same step as
the switch, output would change for two reasons, Q1\'s upstream changes and the refactors, and the
oracle could not tell them apart. So q2 first takes Quarto 1\'s head by itself, reviews the resulting
output changes once, and records the pin. That commit is the baseline.

## What moves between v1.11.6 and Q1\'s head

The base is `cda410214`, Q1\'s `origin/main` when the plans were written; its five trees show no diff against v1.12.3, and it pins
pandoc 3.13 (verified). Q1\'s `main` has moved on (to `07cd4e352` at the last check), and the six paths are byte-identical to
`cda410214` there (checked with a path-limited `rev-list` on a fresh blobless clone), so `cda410214` stays a valid base. Record
the fetch date and the commit actually chosen when the base is frozen; the local checkout is shallow, so fetch first. Facts below
are from extracting the trees of v1.11.6, v1.11.7, v1.11.9 and v1.12.3 and running `git merge-file` with q2\'s tree as "ours" (the
extraction and diffs were read; the `merge-file` results are an agent\'s and were not re-run):

- `filters/main.lua` gains `pre-citation-title` (with an import) and `post-render-docx-fixups`
  (v1.11.7), and `finalize-section-ids` (v1.12.x). `modules/import_all.lua` gains `theorems` and
  `definitionlist`. `normalize/astpipeline.lua` gains `astpipeline-process-definition-lists`.
- `quarto-post/docx.lua` gains `render_docx_fixups()`, **byte-identical to q2\'s backport** (only the
  `QUARTO-PATCH` comment lines differ), so patch row 13 disappears. The two files that both sides edit
  conflict once each, only because both added the same text in the same place; the other overlaps
  merge clean.
- `quarto-pre/theorem.lua` is refactored (about 115 lines; appearance logic moves to a new
  `modules/theorems.lua`), and `callout.lua` and `proof.lua` change. This changes Typst theorem output
  although the `@preview/theorion:0.4.1` pin is unchanged.
- `customnodes/floatreftarget.lua` gains `resolve_margin_caption_location` (beamer, slide and dashboard
  "margin" captions become "bottom" plus a warning). It merges clean with q2\'s four patched sites but
  changes TeX behavior.
- `definitionlist.lua` is the Div-based definition list that pampa already desugars before pandoc runs
  (`pampa/src/pandoc/desugar.rs:61,99`; `is_valid_definition_list_div`). q2\'s untracked draft
  `2026-09-30-definition-list-diagnostic.md` is a parser-side change about Pandoc-style `Term` / `: def` lines and does not touch
  Div handling, so there is no overlap (verified: a `.definition-list` fixture rendered to typst gives a real `DefinitionList`, so
  the Lua filter finds no such Div in q2\'s wire AST). Classify `astpipeline-process-definition-lists` in plan 03b (candidate
  `dropped`, redundant with pampa\'s desugar, or left running as harmless) and add one definition-list fixture to plan 04b\'s
  corpus so the oracle would see a change.
- **Author names with particles change at head.** The carried `authors.lua` drops name particles ("Ludwig van Beethoven" prints as
  "Ludwig Beethoven" in typst); Q1\'s head fixes it (`kDroppingParticle`, `kNonDroppingParticle`, `authors.lua:424-432`). The
  recapture will show that difference for such names; attribute it to the head fix.
- Template trees: v1.11.7 adds a `pdfstandard` KOMA-Script guard to `formats/pdf/pandoc/template.tex`;
  v1.12.3 changes `tables.tex` in pdf and beamer, beamer `toc.tex`, Typst `typst-show.typ` and Typst
  `definitions.typ` (`terms` hanging indent, `csl-settings`; the file q2 patches, with far-apart hunks).
- Three new registry names appear: `pre-citation-title`, `astpipeline-process-definition-lists`,
  `finalize-section-ids`. Plan 03b\'s classification test needs them classified.
- The pandoc pins agree at 3.13, and the unmodified `.latex` partials are identical (verified with
  pandoc 3.13 at v1.11.6 and v1.12.3).

Effects on q2:

- `share_tree_version` changes, so `pandoc-request.golden.json` and the structural-currency test
  (`pandoc_request_prepare.rs`) change.
- The recordings keep their own frozen share tree, so replay is unaffected, but the baseline\'s
  `reference/` outputs must be **recaptured** at head with native pandoc 3.13 (Unix only, never run by
  CI), and the diff of every `reference/` file reviewed. **The typst recordings need more than new
  references:** `typst_request_matches_the_recorded_native_run` (`pandoc_request_prepare.rs:647-676`)
  compares the live staged `pandoc-typst-template/` bytes with each recording\'s
  `fs/__q2_tmp__/pandoc-typst-template/`, and the refresh changes `definitions.typ` and `typst-show.typ`,
  so that test fails until the typst recordings are recaptured (verified by reading the test).
- **A recapture reproduces the outputs but not the inputs** (verified in a scratch copy: the 18 docx, pptx and typst `reference/`
  files came back byte-identical, the six epub references equal under `quarto-output-extract compare`, but 85 files changed). The
  causes are machine-specific values: `quarto-cli-path` and `quarto-environment.paths.TinyTexBinDir` in the params blob (24
  recordings), `typst-available-fonts` (6 typst), the ambient `QUARTO_PYTHON` captured into `env.json` (24),
  `meta.listing-item.date-modified` from the staged fixture\'s mtime (24), and the builtin-extensions cache path in `lua_path`
  (3). None reaches the 18 strict outputs. Without scrub rules the recapture diff is 24 x 3 files of noise, which defeats "every
  output change is attributed". The scrub (placeholders in `pandoc-recording rewrite`, a constant mtime in the capture staging,
  only the four request-env keys recorded) lands before the baseline recapture.
- The import recordings (`import-recordings/`) are native pandoc *reader* runs with an empty share tree
  and no `--lua-filter`, so they do not depend on `resources/pandoc-filters` and need no refresh
  (verified: `cargo xtask capture-import-recordings` in a scratch copy changed 0 files).
- The Typst goldens, the 53 TeX snapshots (`tex_goldens`) and the 62-fixture Q1 LaTeX smoke tier (count with `grep -c '^\[\[fixture\]\]' crates/quarto/tests/smoke-all/tex/q1/manifest.toml`)
  (`crates/quarto/tests/smoke-all/tex/q1/`) change where the items above reach them.
- `pandoc-goldens/DIVERGENCES.md` says to delete the accepted divergences "once Q1 bundles pandoc
  3.12 or later" (its line 52 also names `PANDOC_PIN` 3.12.1; it is 3.13), and Q1 now does.

## Test specification (first)

- [ ] **The refresh is exactly Q1\'s head plus q2\'s patches.** The vendored tree equals the archive of Q1\'s pinned commit for
  the five trees, plus q2\'s patch rows 1 to 12 and 14 (row 13 is dropped), and a script proves it by diffing against `git
  archive`. The diff shows the patches and nothing else. The script skips the four reference copies q2\'s template directories
  never held (`formats/pdf/pandoc/latex.common` and `latex.template`, `formats/beamer/pandoc/beamer.template` and `latex.common`;
  q2 holds 23 and 22 files, Q1 25 and 24), and expects the four q2-only files (`crossref_numbering.lua`, `quarto2-shim.lua`,
  `quarto2-shim-probe.lua`, `typst-template/editorial-marks.typ`) as additions (verified by a three-way merge of the 309 files in
  a scratch copy: 266 identical to head, 2 conflicts, `main.lua` and `quarto-post/docx.lua`).
- [ ] **A stderr baseline exists.** The recordings store no stderr (their manifest lists argv, env, fs, capture and reference
  only; verified), so the "outputs plus stderr" gate of plans 04a and 06b has nothing to compare against until the recapture
  writes one. The recapture stores each capture\'s pandoc stderr as `stderr.txt` in the recording (plan 04a), with absolute paths
  and ANSI codes normalized, because identity mode replays under `/tmp/q2-pandoc-replay/<name>` and compares against it. At
  v1.11.6 only `tables-pptx` writes stderr on replay (185 bytes, a `floatreftarget` warning that carries the replay path and ANSI
  codes; verified).
- [ ] **Every output change is attributed.** The recordings are recaptured and, for each of the 24, the
  diff against the old `reference/` is read and classified (theorem Typst output, margin captions,
  `definitions.typ`, and so on). Per AGENTS.md, the commit message reports the snapshot counts and
  kinds and lists the files, and calls out anything surprising.
- [ ] **TeX baselines.** The 53 `tex_goldens` snapshots and the 62 smoke fixtures are re-run; diffs are
  attributed to margin captions, `tables.tex`, `toc.tex` or `pdfstandard`, or flagged. The accepted
  divergences that DIVERGENCES.md says to delete are removed, and the stale pandoc version fixed.
- [ ] **Lints and gates.** `cargo xtask lint` (pins agree), `cargo clippy -p quarto-core -p xtask
  -p quarto-pandoc-recording --all-targets -- -D warnings`, `cargo nextest run -p quarto-core -p xtask
  -p quarto-pandoc-recording` and `cargo nextest run -p quarto -E 'binary(integration) & test(tex_)'` (the 62 TeX
  smoke fixtures and `tex_q1_ported` live in `crates/quarto`, not `quarto-core`) are green; the workspace run and `cargo xtask
  verify` (the WASM leg, because `quarto-core` embeds these trees) are recommended before the
  step is called done.
- [ ] **The pin is recorded** (decision 66). The 40-character Q1 commit sha (head has no tag; the nearest tag may be
  added as a comment) is written to the README pins, `resources/vendored.toml` and the Rust constants
  `QUARTO_CLI_PIN` (`pandoc_filters/mod.rs:32`, compared with the README line "quarto-cli tag:", which becomes
  "quarto-cli commit:" in the same commit) and `ROUTE_N_ARITY_RECORDED_AGAINST_PIN` (`pandoc_shim.rs:2363`; re-verify
  the seven `ROUTE_N_GLOBAL_ARITY` rows against head\'s `crossref/format.lua` first, because
  `test_arity_table_is_pinned` goes red on any bump). Plan 02a then changes no format. The freeze begins: no further
  Q1 changes enter until the first push.
- [ ] **The Q1 params blob is not captured here** (decision 67): it needs a Q1 dev tree, Deno and the dumper that plan 07.1 writes (`scripts/q1-dump-default-list`), none of which exist at this step. Plan 07.1 captures it at the frozen pin.

## Checklist

- [ ] Create `claude-notes/plans/2026-11-19-quarto-pandoc-resources/09-evidence/` with an empty `.gitkeep` (plans 01b, 01c and 07.1 write into it before plan 09 starts; decision 85).
- [ ] Copy the prototypes that later plans cite into `claude-notes/plans/2026-11-19-quarto-pandoc-resources/prototypes/` (decision
  85). Copy these files by exact path, never the scratch trees (the directories hold 1 to 5 GB each, with up to 15,000 `.qmd`
  files). `S` is `/private/tmp/claude-502/-Users-gordon-src-q2`; several scratch checkouts hold copies of the same script, and the
  paths below name the canonical one:
  - `S/65edb682-fb06-4487-b250-4d7185a732a5/scratchpad/qpr-git-spike/qpr-git-harness.sh` and `.../qpr-git-spike/gitconfig` (the spike);
  - `S/c74fc342-9c67-4c4f-9441-d0cf8861c528/scratchpad/qpr4d/ci/scripts/import-from-q1` (the `import-from-q1` prototype);
  - `S/c74fc342-9c67-4c4f-9441-d0cf8861c528/scratchpad/qpr4d/ci/scripts/ci/resplit-guard.sh`;
  - `S/c74fc342-9c67-4c4f-9441-d0cf8861c528/scratchpad/qpr4d/ci/scripts/ci/identity.sh` and `.../qpr4c/identity.sh`.

  The eleven reachability-twin fixtures of plan 04b are in none of them; plan 04b writes them from its own text. A reboot may
  clear the scratch directories, so copy first; if a path is gone, say so here and rebuild that script from the plan text that
  cites it. Name the `prototypes/` path in the header of every plan that cites one.
- [ ] **Recordings already differ from the planning-time baseline.** Main\'s author-names change (#1388) re-recorded the four
  `citations-*` recordings (16 files: `env.json`, `fs/__q2_tmp__/pandoc-input.json`, `manifest.json` and the docx and epub
  captures). The count stays 24; expect those files in the recapture diff as already changed, not as a Q1 effect.
- [ ] **Prerequisites.** The plan starts only when `git merge-base --is-ancestor feature/tex-output origin/main` succeeds (at the
  last check it did not: `feature/tex-output`, tip `1369cebe7`, is 16 commits ahead of `origin/main`, and `main` has one commit it
  lacks, #1450). `0ac753bd8` is already an ancestor of `HEAD` (verified). Then rebase once onto the new `main` with `git rebase
  --onto origin/main 1369cebe7` (or the then-current TeX tip, since the tip moves (it was `10c1389a5` at the last check); a plain
  `git rebase main` would replay the 16 TeX commits when the TeX epic lands as a squash; the earlier tip `72dbc18bd` is no longer
  an ancestor, so never use it). Re-check `git merge-base --is-ancestor 0ac753bd8 HEAD`, and record `git merge-base HEAD
  origin/main` (40 characters, taken after the rebase) in this plan, under `## Recorded values`, as OLD-BASE, which decision 61\'s
  diff check needs. Inputs on this machine: pandoc 3.13, typst 0.14.2, `luac` and `git-filter-repo`; nothing else is needed until
  plan 01a.
- [ ] Add an `--out-dir <dir>` option to `cargo xtask capture-pandoc-recordings` (it takes no arguments today and
  hardcodes the worktree root through `current_worktree_root()`; verified), a `formats` field on `Fixture` and an
  `--only <fixture>` filter (`FORMATS` is one global list and the loop is fixtures times formats, so adding a
  fixture re-captures all 24 and overwrites the baseline; verified at `capture_pandoc_recordings.rs:28,153`).
  Plan 04a reuses both. A full capture costs about six minutes on a cold build (3.3 GB of `target`).
- [ ] Land the recording scrub rules (see "Effects on q2") as their own commit, **before** the baseline
  recapture, with two tests: no committed recording holds an absolute path outside the placeholders (add it in the
  same commit as the recapture, because the existing 24 recordings stay unscrubbed until then), and two captures at
  v1.11.6 with `--out-dir` differ by zero files after the scrub (the scrub\'s done-condition).
- [ ] Make `rewrite_run` (`quarto-pandoc-recording/src/rewrite.rs`) copy the capture\'s `stderr.txt` into
  `recordings/<name>/stderr.txt` with ANSI codes and absolute paths normalized as plan 04a says. `scripts/pandoc-capture.sh`
  already writes the file, but `rewrite.rs` does not copy it and `meta.json` has no field for it (verified), so
  without this item the baseline stderr is never captured. Unit test in `crates/quarto-pandoc-recording`; fixture:
  `tables-pptx` at v1.11.6 gives the 185-byte warning.
- [ ] Write `scripts/verify-vendored-pandoc-filters-at-pin` (the script the first test item names), which runs
  `git -C external-sources/quarto-cli archive <sha> <the five paths> | tar -x -C $SCRATCH`, then `diff -r`s the
  result against `resources/pandoc-filters`, skipping the four reference copies, listing the four q2-only files as
  additions and expecting nothing else beyond patch rows 1 to 12 and 14. Plan 01a\'s q2-carry tip check reuses it.
- [ ] Fetch quarto-cli (`git -C /Users/gordon/src/q2/external-sources/quarto-cli fetch origin`, the main repo\'s link, because a worktree\'s `external-sources/` may lack it; check that clone\'s branch and `git status` first, since other sessions share it; the local checkout is shallow and behind)
  and freeze the base at `cda410214` (the epic\'s Q1 head; choose a later commit only when the count in this item is not 0 for it, and record the choice). Done when a path-limited count on a blobless clone
  (`git clone --filter=blob:none --no-checkout https://github.com/quarto-dev/quarto-cli q1`, then
  `git -C q1 rev-list --count <base>..origin/main -- src/resources/filters src/resources/pandoc/datadir
  src/resources/formats/typst/pandoc/quarto src/resources/formats/pdf/pandoc src/resources/formats/beamer/pandoc
  tests/unit-lua`) is 0 and the fetch date and full sha are in this plan.
- [ ] Refresh `resources/pandoc-filters/{filters,pandoc/datadir,typst-template,latex-template,beamer-template}`
  from that commit (the procedure in AGENTS.md, "Updating Local Resources"), re-applying patch rows 1 to 12 and 14 and dropping row 13 (per file: `git merge-file <q2 file> <base from
  git archive v1.11.6> <head from git archive>` in a scratch copy; resolve the two same-text conflicts,
  `main.lua` and `quarto-post/docx.lua`, by taking head for row 13); the verify script above is the done-condition. A directory-level copy deletes
  the four q2-only files named in the test specification; restore them. Do not copy the four reference
  copies into the template directories (plan 02a adds them with the subtree and skips them at stage time).
  Head adds four filters (`modules/definitionlist.lua`, `modules/theorems.lua`,
  `quarto-finalize/section-ids.lua`, `quarto-pre/citation-title.lua`); give each its README "Ours vs.
  pinned" and `vendored.toml` entries in the same commit, or the `vendored-pandoc-filters` lint fails.
- [ ] Rewrite the sibling manifests (`latex-template.sha256`, `beamer-template.sha256`; no regeneration command
  exists, so write them with `shasum -a 256` over the flat tree in the format `manifest()` parses,
  `crates/quarto-core/tests/integration/latex_template_manifest.rs:12-22`) and the README pins, update
  `vendored.toml`, and regenerate `pandoc-request.golden.json` with `Q2_REGENERATE_GOLDEN=1 cargo nextest run -p
  quarto-core -E 'binary(integration) & test(pandoc_request_prepare::)'`. Done when `latex_template_manifest::` and
  `pandoc_request_prepare::` pass. The golden is intentionally re-captured by every later plan that changes embedded
  bytes (05, 03a, 03b, 08a, 08b and 08c).
- [ ] Recapture the recordings (`cargo xtask capture-pandoc-recordings`) and goldens, and review the diffs as
  described above. Delete the old share-tree directory (`recordings/share/3d7e7579d6444f8b`) so only the new id
  remains, and update plan 04a\'s and plan 04b\'s citations of it.
- [ ] Run the TeX tests and smoke tier; update the accepted divergences.
- [ ] Commit as its own reviewed commits (baseline, then regenerated artifacts), with the snapshot report in the
  message; do not push. The first commit is known red for `typst_request_matches_the_recorded_native_run`, the
  request-golden structural test, `test_arity_table_is_pinned`, `test_readme_records_the_pins` and the manifest
  tests, and is gated by the verify script; the second turns them green, and all of them pass before the second is
  committed.
- [ ] Record the q2 commit SHAs of the two commits, the pin and OLD-BASE in this plan, and note them in the epic (decision 61).

## Recorded values

Fill this table as the checklist items finish. The names in capitals are the ones the epic\'s "Cross-plan artifacts" table and
plans 03b, 04b, 06b, 09 and 10 read.

| Name | Value | Command that produced it | SHA it ran on |
|---|---|---|---|
| FETCH-DATE | | `date -u +%F` after the fetch | |
| PIN-SHA | | the 40-character Q1 commit frozen above | |
| BASELINE-COMMIT | | the baseline commit | |
| REGENERATED-COMMIT | | the regenerated-artifacts commit | |
| OLD-BASE | | `git merge-base HEAD origin/main`, after the rebase onto the TeX epic | |
| BASELINE-SHARE-VERSION | | `jq -r .share_tree_version crates/quarto-core/schemas/pandoc-request.golden.json` | |
| BASELINE-RECORDING-ID | | the new `recordings/share/<id>` directory name | |

## Open design questions

None. The two questions this plan carried are answered above: `definitionlist.lua` does not overlap
q2\'s definition-list work, and the import recordings need no refresh.
