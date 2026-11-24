---
title: '00 - Absorb Quarto 1''s head into q2 (baseline refresh)'
date: 2026-11-20
date-modified: 2026-11-24
description: 'Refreshes q2''s vendored filters, data directory and template partials from Quarto 1 v1.11.6 to Quarto 1''s head as its own reviewed step, recaptures the recordings, goldens and TeX baselines, and records the pin, so every later step is checked against a head baseline.'
status: draft  # Written 2026-11-20 after the design session; starts only after the TeX epic is on main and this branch is rebased once.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repo changed:** q2 only (no subtree yet)
**Runs:** first, after the TeX epic is on `main` and this branch has been rebased onto it once

## Overview

The repo is seeded from Quarto 1\'s head (epic decision 7), but q2\'s vendored copy is v1.11.6 plus
q2\'s patches. Plan 02 switches q2 to the subtree and must change no output, and the identity
oracle of plans 04, 05, 03 and 08 compares against a baseline. If the seed moved in the same step as
the switch, output would change for two reasons, Q1\'s upstream changes and the refactors, and the
oracle could not tell them apart. So q2 first takes Quarto 1\'s head by itself, reviews the resulting
output changes once, and records the pin. That commit is the baseline.

## What moves between v1.11.6 and Q1\'s head

Q1\'s `origin/main` was `cda410214` (2026-11-17) when this plan was written; its five trees show no
diff against v1.12.3, and it pins pandoc 3.13 (verified). By 2026-11-24 `origin/main` had moved to
`a63cc8951`, eight commits on, and none of the eight touches the six paths (verified by the 2026-11-24
review with a path-limited `rev-list` on a fresh blobless clone), so `cda410214` stays a valid base.
Record the fetch date and the commit actually chosen when the base is frozen; the local checkout is
shallow, so fetch first.
Facts below are from extracting the trees of v1.11.6, v1.11.7, v1.11.9 and v1.12.3 and running
`git merge-file` with q2\'s tree as "ours" (the extraction and diffs were read; the `merge-file` results
are an agent\'s and were not re-run):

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
  `2026-09-30-definition-list-diagnostic.md` is a parser-side change about Pandoc-style `Term` / `: def`
  lines and does not touch Div handling, so there is no overlap (verified 2026-11-24: a
  `.definition-list` fixture rendered to typst gives a real `DefinitionList`, so the Lua filter finds no
  such Div in q2\'s wire AST). Classify `astpipeline-process-definition-lists` in plan 03 (candidate
  `dropped`, redundant with pampa\'s desugar, or left running as harmless) and add one definition-list
  fixture to plan 04\'s corpus so the oracle would see a change.
- **Author names with particles change at head.** The carried `authors.lua` drops name particles
  ("Ludwig van Beethoven" prints as "Ludwig Beethoven" in typst); Q1\'s head fixes it
  (`kDroppingParticle`, `kNonDroppingParticle`, `authors.lua:424-432`; verified 2026-11-24). The
  recapture will show that difference for such names; attribute it to the head fix.
- Template trees: v1.11.7 adds a `pdfstandard` KOMA-Script guard to `formats/pdf/pandoc/template.tex`;
  v1.12.3 changes `tables.tex` in pdf and beamer, beamer `toc.tex`, Typst `typst-show.typ` and Typst
  `definitions.typ` (`terms` hanging indent, `csl-settings`; the file q2 patches, with far-apart hunks).
- Three new registry names appear: `pre-citation-title`, `astpipeline-process-definition-lists`,
  `finalize-section-ids`. Plan 03\'s classification test needs them classified.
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
- **A recapture reproduces the outputs but not the inputs** (verified 2026-11-24 in a scratch copy:
  the 18 docx, pptx and typst `reference/` files came back byte-identical, the six epub references
  equal under `quarto-output-extract compare`, but 85 files changed). The causes are machine-specific
  values: `quarto-cli-path` and `quarto-environment.paths.TinyTexBinDir` in the params blob (24
  recordings), `typst-available-fonts` (6 typst), the ambient `QUARTO_PYTHON` captured into `env.json`
  (24), `meta.listing-item.date-modified` from the staged fixture\'s mtime (24), and the
  builtin-extensions cache path in `lua_path` (3). None reaches the 18 strict outputs. Without scrub
  rules the recapture diff is 24 x 3 files of noise, which defeats "every output change is
  attributed". The scrub (placeholders in `pandoc-recording rewrite`, a constant mtime in the capture
  staging, only the four request-env keys recorded) lands before the baseline recapture.
- The import recordings (`import-recordings/`) are native pandoc *reader* runs with an empty share tree
  and no `--lua-filter`, so they do not depend on `resources/pandoc-filters` and need no refresh
  (verified: `cargo xtask capture-import-recordings` in a scratch copy changed 0 files).
- The Typst goldens, the 53 TeX snapshots (`tex_goldens`) and the 51-fixture Q1 LaTeX smoke tier
  (`crates/quarto/tests/smoke-all/tex/q1/`) change where the items above reach them.
- `pandoc-goldens/DIVERGENCES.md` says to delete the accepted divergences "once Q1 bundles pandoc
  3.12 or later" (its line 52 also names `PANDOC_PIN` 3.12.1; it is 3.13), and Q1 now does.

## Test specification (first)

- [ ] **The refresh is exactly Q1\'s head plus q2\'s patches.** The vendored tree equals the archive of
  Q1\'s pinned commit for the five trees, plus q2\'s patch rows 1 to 12 and 14 (row 13 is dropped), and
  a script proves it by diffing against `git archive`. The diff shows the patches and nothing else. The
  script skips the four reference copies q2\'s template directories never held
  (`formats/pdf/pandoc/latex.common` and `latex.template`, `formats/beamer/pandoc/beamer.template` and
  `latex.common`; q2 holds 23 and 22 files, Q1 25 and 24), and expects the four q2-only files
  (`crossref_numbering.lua`, `quarto2-shim.lua`, `quarto2-shim-probe.lua`, `typst-template/editorial-marks.typ`)
  as additions (verified by a three-way merge of the 309 files in a scratch copy, round 4: 266 identical
  to head, 2 conflicts, `main.lua` and `quarto-post/docx.lua`).
- [ ] **A stderr baseline exists.** The recordings store no stderr (their manifest lists argv, env, fs,
  capture and reference only; verified), so the "outputs plus stderr" gate of plans 04 and 06 has nothing
  to compare against until the recapture writes one. The recapture stores each capture\'s pandoc stderr as
  `stderr.txt` in the recording (plan 04), with absolute paths and ANSI codes normalized, because identity
  mode replays under `/tmp/q2-pandoc-replay/<name>` and compares against it. At v1.11.6 only `tables-pptx`
  writes stderr on replay (185 bytes, a `floatreftarget` warning that carries the replay path and ANSI
  codes; verified in round 4).
- [ ] **Every output change is attributed.** The recordings are recaptured and, for each of the 24, the
  diff against the old `reference/` is read and classified (theorem Typst output, margin captions,
  `definitions.typ`, and so on). Per AGENTS.md, the commit message reports the snapshot counts and
  kinds and lists the files, and calls out anything surprising.
- [ ] **TeX baselines.** The 53 `tex_goldens` snapshots and the 51 smoke fixtures are re-run; diffs are
  attributed to margin captions, `tables.tex`, `toc.tex` or `pdfstandard`, or flagged. The accepted
  divergences that DIVERGENCES.md says to delete are removed, and the stale pandoc version fixed.
- [ ] **Lints and gates.** `cargo xtask lint` (pins agree), `cargo clippy -p quarto-core --all-targets
  -- -D warnings` and `cargo nextest run -p quarto-core` are green; the workspace run and `cargo xtask
  verify` (the WASM leg, because `quarto-core` embeds these trees) are recommended before the
  step is called done.
- [ ] **The pin is recorded.** The Q1 commit (and the nearest tag) is written to the README pins and
  `resources/vendored.toml`, and the freeze begins: no further Q1 changes enter until the first push.

## Checklist

- [ ] Land the recording scrub rules (see "Effects on q2") as their own commit, **before** the baseline
  recapture. `cargo xtask capture-pandoc-recordings` hardcodes the worktree root and cannot target
  another directory (verified); either run it in a copy or give the xtask an output-directory option (a
  small change). A full capture costs about six minutes on a cold build (3.3 GB of `target`).
- [ ] Fetch quarto-cli (the local checkout is shallow and behind) and choose and record the head
  commit.
- [ ] Refresh `resources/pandoc-filters/{filters,pandoc/datadir,typst-template,latex-template,beamer-template}`
  from that commit (the procedure in AGENTS.md, "Updating Local Resources"), re-applying patch rows 1
  to 12 and 14 and dropping row 13; resolve the two same-text conflicts. A directory-level copy deletes
  the four q2-only files named in the test specification; restore them. Do not copy the four reference
  copies into the template directories (plan 02 adds them with the subtree and skips them at stage time).
  Head adds four filters (`modules/definitionlist.lua`, `modules/theorems.lua`,
  `quarto-finalize/section-ids.lua`, `quarto-pre/citation-title.lua`); give each its README "Ours vs.
  pinned" and `vendored.toml` entries in the same commit, or the `vendored-pandoc-filters` lint fails.
- [ ] Rewrite the sibling manifests (`latex-template.sha256`, `beamer-template.sha256`) and the
  README pins, update `vendored.toml`, and regenerate `pandoc-request.golden.json`.
- [ ] Recapture the recordings (`cargo xtask capture-pandoc-recordings`) and goldens, and review the
  diffs as described above.
- [ ] Run the TeX tests and smoke tier; update the accepted divergences.
- [ ] Commit as its own reviewed commits (baseline, then regenerated artifacts), with the snapshot
  report in the message; do not push.

## Open design questions

None. The two questions this plan carried are answered above: `definitionlist.lua` does not overlap
q2\'s definition-list work, and the import recordings need no refresh.
