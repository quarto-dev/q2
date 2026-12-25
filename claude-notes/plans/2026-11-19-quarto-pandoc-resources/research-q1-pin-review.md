---
title: 'Research: Quarto 1 changes from the pin to v1.12.4'
date: 2026-12-22
description: 'Review of what Quarto 1 changed between the recorded pin and the v1.12.4 pre-release, what it means for the plans and for q2, and what has to change if the pin moves.'
status: draft
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)

## Outcome

The user chose on 2026-12-22 to pin the tag `v1.12.4`, commit
`4550edb47a9e666dfdb4cfa4e19ce96706a04899`, once, before plan 01a seeds history
(epic decision 169). Nothing in the four new commits blocks a plan. The epic and
plans are updated to match.

## Scope and heads

- Old pin: `cda410214`. New candidate: `v1.12.4`, the latest pre-release on
  2026-12-22.
- `origin/main` is `eac53d6fb`, three commits past the tag. None of the three
  touches the six paths, so the tag and `main` are identical there.
- `fff52fa75`, the checkout that the row evidence used, is an ancestor of
  `v1.12.4` and is identical to it in the six paths.
- pandoc (3.13), Deno (v2.9.8), and Typst (0.15.1) pins are unchanged.
- `main.lua`, `pandoc/datadir`, the PDF and Beamer partials, and
  `tests/unit-lua` are unchanged. The file count per tree is unchanged.

## The four commits

| Commit | PR | Files in the six paths | Effect |
|---|---|---|---|
| `964585803` | #15415 | `callout.lua`, `modules/typst.lua`, `definitions.typ` | Typst `callout()` receives `kind` and `appearance`; string arguments are escaped |
| `0af78e312` | #15481 | `callout.lua`, `layout/typst.lua`, `modules/typst.lua`, `definitions.typ` | Typeless callouts get type `none`; an untitled Typst callout gets a default title only with the default appearance |
| `71559bac8` | #15516 | `quarto-post/docx.lua` | Word callouts add a closing paragraph only when the content doesn't end with one |
| `0f8bc6c0d` | #15471 | `layout/lightbox.lua` | HTML only |

No commit adds or removes a `param()` read.

## Merge of q2's patches

A three-way merge of every q2-patched vendored file on q2 `origin/main` (base
`v1.11.6`) gives the same result against `v1.12.4` as against `cda410214`:

- Two files conflict, `main.lua` and `quarto-post/docx.lua`. Both hunks are
  patch row 13, which plan 00 resolves by taking Quarto 1's side.
- `definitions.typ`, which #15415 and #15481 rewrite, merges cleanly.

## Row 13 and #15516

#15516 doesn't overlap row 13. `render_docx_fixups()` at `v1.12.4` is identical
to q2's backport once comment lines are removed, so plan 00 still drops the row.

## Row 14 (editorial marks)

The glued append still works on the rewritten `definitions.typ`, which still
ends with the highlighting `$endif$`. With pandoc 3.13 and `definitions.typ`
included as a partial:

- With `editorial-marks` unset, output is byte-identical to Quarto 1's, with and
  without highlighting definitions.
- With `editorial-marks` set, output is byte-identical to the own-line form.

This was a template-level check, not a replay of the recordings.

## q2's Typst callouts at the new pin

q2 builds callouts through `quarto.Callout` in `quarto2-shim.lua`, so it gets
the new arguments without a code change. These consequences follow from the
code and have not been run with the new filters:

- **`appearance="minimal"` reaches Typst as `"simple"`.** `callout.rs`
  rewrites `minimal` to `simple` plus `icon=false` before the cut, and the shim
  passes no `requested_appearance`. #15415 recovers `minimal` only when
  `tbl.requested_appearance` is `minimal`. The stock `callout()` ignores
  `appearance`, so only a redefined `callout()` or a byte comparison with
  Quarto 1 sees the difference.
- **Untitled simple and minimal callouts lose their title bar**, as in Quarto
  1, because q2 sends an empty title slot.
- **A redefined `callout()` without `..args` now fails**, as in Quarto 1.
- **Recorded and snapshot Typst callout calls gain `kind:` and `appearance:`.**

### A gap found on the way (not caused by the pin)

q2 ignores the document options `callout-appearance` and `callout-icon` in both
HTML and Typst, while a Quarto 1 dev build at `fff52fa75` applies them. The
per-callout attributes work. This is filed as `bd-vkb7q48c`. After the pin move
it also means that the new untitled rule fires in q2 only for per-callout
attributes.

## Row 18 and #13975

- Row 18 patches `quarto-post/latex.lua`, which is unchanged. Its premise holds.
- [#13975](https://github.com/quarto-dev/quarto-cli/issues/13975) (tall Typst
  callout headings) is still open. #15481 omits the title bar only when the
  title is `none`, and leaves the titled layout as it was. No analysis of #13975
  is in the plans, so there was no premise to re-read.

## Rows 15 to 21

The Quarto 1 files that these rows patch are unchanged from `cda410214` to
`v1.12.4`, and all six paths are unchanged from `fff52fa75` to `v1.12.4`. The
recorded evidence holds. The related issues #15559, #15560, and #15561 were open
on 2026-12-22. Decision 168 drops row 17: the q2-side change on
`exp/fig-alt-encode` leaves `layout/pandoc3_figure.lua` identical to Quarto 1's.

## TypeScript contract

- `filters.ts`, `format-typst.ts`, `format-pdf.ts`,
  `pull-git-subtree/cmd.ts`, and `book-render.ts` change only from `Deno.*` to
  `deno_ral` wrappers. `QUARTO_FILTER_PARAMS`, the Typst partial list, and the
  subtree rows are unchanged.
- `prepare-dist.ts` is unchanged. `tools/` gains check scripts that the 07b pull
  request has to pass in CI.
- [PR #14170](https://github.com/quarto-dev/quarto-cli/pull/14170) (Typst code
  annotations) is open and has merge conflicts; its last update is 2026-12-03.
  It adds the param `syntax-highlighting-mode` in `filters.ts`, patches the
  Skylighting function in `format-typst.ts`, and edits `definitions.typ`. If it
  merges before the first import, q2 needs the param and probably the patch, and
  row 14 needs its check again.

## What the re-pin changed, and what is left

The epic and plans 00, 01a, 02b, 03a, 07.1, 07.2, 08a, 08c, and one cite in the
subfloat research note now name the new pin. Statements that record a
measurement taken at `cda410214` keep that sha and say so.

Figures keyed to the pin:

| Figure | At `cda410214` | At `v1.12.4` |
|---|---|---|
| Commits touching the six paths (`rev-list`) | 2,579 | 2,583 |
| Non-merge, `--full-history` | 2,378 | 2,382 |
| Commits since `v1.11.6` in the six paths | 16 | 20 |
| `describe` | `v1.12.3-1-gcda410214` | `v1.12.4` |
| Default entries in `main.lua` | 94 | unchanged file |
| `param()` counts | 68 literal, 75 resolved | no reads added or removed |

The filtered history's commit count (2,778) needs a new `filter-repo` run.
The smoke-tier counts need a new run, because Quarto 1 added 26 `smoke-all`
documents.

Line cites that move:

| Cite | New line |
|---|---|
| `format-typst.ts` 138 to 144 | 139 to 145 |
| `format-pdf.ts` 275 | 280 |
| `filters.ts` 219 | 220 |
| `layout/lightbox.lua` 262 | 269 |
| `layout/lightbox.lua` 320 | 327 |

Cites into `layout/typst.lua` don't move. The `callout.lua` line numbers in the
`quarto2-shim.lua` comments shift and can be fixed in plan 00.

The recordings are captured again when plan 00 runs. The `callouts-docx` and
`callouts-typst` recordings both change.
