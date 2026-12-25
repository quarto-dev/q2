---
title: 'Research: verification history of the QPR plans'
date: 2026-12-02
description: 'Records which claims of the shared-resources epic were checked against code, by which review, and which agent claims were not re-run.'
status: draft  # History only: what each review checked. The epic's "Not verified" list is the current state.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)

"Verified" means checked against code or run; "inferred" means deduced and not tested. The epic keeps the list of what is
still not verified. This note keeps how each earlier review checked the rest, moved out of the epic so the epic states only the
current plan.


Checked against code on 2026-11-19 and 2026-11-20 (the second by four read-only agents plus the
tex pass; each claim is marked in the child notes): the spike branch contents, the 92-entry list
and its duplicate name, the `error` override, the subfloat deferral and its consumers, the
never-set gate parameters, the patch inventory and the closed status of PR #14913, the Q1
packaging and consumer docs, the license headers, `share_tree_version` coverage, the local-variable
margin, `dofile` under packaging, the six marker pairs, and about 38 of 92 survey rows.

**Added by the 2026-11-20 cross-cutting review and the design session that followed** (two read-only
agents, plus my own re-checks): Q1\'s pandoc pin by tag, the q2-only Typst partial, the arity table, the
missing `git-filter-repo`, the shallow quarto-cli clone, the `quarto_profile` name collision, the
`main.lua` line numbers, the row 11 outputs, the epub appendix repro and one-line fix in a real Q1
build, the `package.path` shadowing and leak, the explicit-path probe under pandoc.wasm and natively,
the subtree strip-and-replay and per-tree split-and-pull experiments in scratch repos, and the
conditional-partial behavior in pandoc 3.13. Agent claims that I did not re-run: the base-tag
`merge-file` results, the `buildFilter` replica, the 24-recording replay, the census counts, the
`pdftotext` equality in row 11 and the rebase-breaks-subtree experiment (I confirmed the subtree
strip-and-replay separately).

**Added by the 2026-11-24 review** (four read-only agents in scratch copies; I re-ran the `tbl-cap`
fixture, the plural-entry count and the tag-name collision myself): the 93-entry list and the spike\'s output
identity on 24 recordings; epub identity under `quarto-output-extract compare`; recapture reproduces
outputs but not inputs (85 files change); the Q1 smoke recipe at Q1\'s head (typst and docx); the
explicit-path loader prototype natively and under pandoc.wasm; the 12-of-93 leave-one-out result and the
15-minute full loop; the seven plural entries; per-tree subtree add and pull from tags at the real prefixes
(a port of the tool\'s git calls); the `split/<release>/<tree>` ref constraint; the pandoc-derived scope of
the TeX and Typst partials. Agent claims I did not re-run: the leave-one-out and fixture sweeps, the
471-commit `#N` count, the prototype loader runs, the recapture in a scratch copy, the license
line-match counts and the survey spot-check.

**Added by the round-4 review (2026-11-30 to 12-01)** (two agents in scratch copies; I re-checked that the recordings
store no stderr, that docx books fail with Q-5-33 on `main`, that the two parity wasm tests read the live tree, that
the round-3 default list lacks `pre-citation-title` and `finalize-section-ids`, that `prepare-dist` inlines eight
filters, that `theorems.lua:71` reads `el.attr.identifier` unguarded, and the import script\'s dry-run return order):
plan 02\'s move in a scratch copy (110 of 110 targeted `quarto-core` tests, `cargo xtask lint` green, 24 of 24
identity replays); loader failures mapping to Q-20-3; the reachability twins on `main` 0.48.0; an epub book recording
showing the double anchoring; the census counts (75 ran, 18 changed); 07a\'s whole shape at Q1\'s head with the
round-3 seam (58 of 59 differential comparisons and 99 of 103 smoke outputs identical, the rest allow-listed or
nondeterministic), a real `prepare-dist`, `quarto check` and `validate-bundle` with the seam (33 spare locals), the
negative control and the files-added variant; `check-history` against 31 mutations; split ids under three
`git-filter-repo` versions; a first-push rehearsal against a local bare remote; and the import replay with its
silent mis-merge. Agent claims I did not re-run: the render and differential counts, the mutation results, the
split-id differences, the twin results and the build timings.
