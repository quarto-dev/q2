---
title: "Typst CSS filter: style table body heads and foot rows"
date: 2026-12-17
description: "Make q2's Typst CSS property filter translate the CSS of cells in a table body's intermediate head rows and in the table foot, so gt can write row-group headings as body heads."
status: in-progress
---

Strand: `bd-znmicp5y` (discovered from `bd-qvn49405`, Q2-4). The user asked
to fix this before the gt PR (rstudio/gt#2188) is updated with Phase 2.

## Problem

`resources/pandoc-filters/filters/quarto-post/typst-css-property-processing.lua`
is q2's copy of Quarto 1's filter, identical to
`external-sources/quarto-cli/src/resources/filters/quarto-post/typst-css-property-processing.lua`.
Its `Table` handler (around line 273) calls `annotate_cell` on:
- `tab.head.rows`;
- each `body.body` (the body rows).

It skips each `body.head` (a body's intermediate head rows) and
`tab.foot.rows`. Cells there keep no CSS in Typst: no `fill`, `stroke`,
`align` or text settings.

Consequences for gt (branch `feature/quarto2-list-tables` in
`~/rooms/room-1/gt`, local commit 3bb5e9abb, not pushed):
- Row-group headings written as intermediate heads (`.list-table-body`
  with `header-rows="1"`) lost their fill and rules in Typst. So gt
  Phase 2 currently writes them as ordinary first body rows. In HTML a
  heading in a table without a stub is then `<td>`, not `<th>`.
- Footnote and source-note foot rows (`footer-rows`) lose their CSS
  (e.g. 90% font size) in Typst. The raw-HTML route loses it too, since
  Pandoc's HTML reader also puts them in the foot.

## Fix

1. In the q2 copy of the filter, also annotate the cells of each
   `body.head` and of `tab.foot.rows`. Keep the change minimal and
   commented: it's a vendored Quarto 1 file. Check whether
   `resources/vendored.toml` or a patch record needs a note that q2's copy
   now differs from upstream.
2. Check how Pandoc's Typst writer emits intermediate heads and the foot,
   so the CSS-derived cell attributes come out:
   - Q2-4's smoke test showed `table.cell(colspan: 3)[Italy]` followed by
     `table.hline()` after a body head;
   - the foot goes in `table.footer(...)`.
3. Pandoc recordings: `crates/quarto-core/tests/fixtures/pandoc-recordings/`
   holds copies of the filters under `recordings/share/<hash>/filters/`.
   Find out whether changing the filter needs the recordings re-captured
   (`cargo xtask capture-pandoc-recordings`?). Read the recording docs
   and `crates/xtask/src/capture_pandoc_recordings.rs` before touching
   anything.
4. Tests:
   - a smoke-all fixture rendered to Typst, with a list-table whose
     `.list-table-body` has `header-rows="1"` and a styled head cell, plus
     `footer-rows` with a styled foot cell;
   - assert `fill:`/`stroke:` on those cells in the `.typ` output
     (`ensureTypstFileRegexMatches`).
   - Model it on
     `crates/quarto/tests/smoke-all/markdown/list-table-multiple-bodies.qmd`
     (from Q2-4).
   - Run it with `SMOKE_FILTER=<name> cargo nextest run -p quarto -E
     'binary(integration) & test(=smoke_all::smoke_all)'`.
5. No upstream quarto-cli fix (decided 2026-12-17): the filter work in
   the two repos is being consolidated, and this will fall out of that.
   Instead, cc Gordon Woodhull (GitHub `gordonwoodhull`, who plans the
   consolidation) in the q2 PR body, i.e. a real `@`-mention there.
6. Verify: `cargo xtask verify --skip-hub-build --skip-hub-tests`. Then
   push `braid/bd-znmicp5y-<slug>` as `bugfix/bd-znmicp5y-<slug>`, open a
   PR, and monitor CI.

## Workflow notes

- Start the branch with `cargo xtask switch-task bd-znmicp5y --from main`.
  The user interrupted that command once, only because context was
  running out. Re-run it when resuming.
- The q2 checkout is on `main`. This plan file is untracked until the
  branch exists; commit it there.
- Ask before closing strands. `bd-qvn49405` (Q2-4) is merged but still
  open, waiting for the user's OK to close it.

## After the q2 fix: gt

Once released (q2 v2.0.55?), in gt `R/utils_render_qmd.R`
`render_as_qmd()`:
- restore `header-rows` on bodies whose split put a heading in
  `body$head` (`qmd_split_body()` already separates it; see the comment
  at `body_kvs`);
- gate it on the q2 version if gt can detect it. Otherwise make the
  minimum version 2.0.55 in the plan's design decision 5.

Then re-run the corpus (`TOOLS=q2lt claude-notes/phase0/render.sh`) and
compare Typst against the baseline with scratchpad
`tools/typdiff.py` (04 and 05 should still match). Update gt's plan
(Phase 2 notes). Ask before pushing to rstudio/gt#2188. Pushing needs
`git -c credential.helper= -c 'credential.helper=!gh auth git-credential' push https://cscheid@github.com/rstudio/gt.git feature/quarto2-list-tables`,
because SAML SSO blocks the SSH key.

## Progress (2026-12-17)

- [x] Filter patched: `body.head` and `tab.foot.rows` are annotated too.
- [x] Patch recorded in `resources/pandoc-filters/README.md` ("Ours vs.
      pinned"). The pandoc recordings are snapshots and were not
      re-captured (recent filter PRs didn't either). The
      `pandoc-request.golden.json` share-tree hash was regenerated
      (`TINYTEX_DIR=/nonexistent Q2_REGENERATE_GOLDEN=1 cargo nextest run
      -p quarto-core golden_file`).
- [x] Smoke fixture
      `crates/quarto/tests/smoke-all/typst/css-property-processing/body-heads-and-foot.qmd`
      fails before the fix, passes after. Note: the filter translates
      `text-align` only for start/end/center (left/right come from the
      cell's `align`).
- [x] gt (uncommitted on top of 3bb5e9abb): group headings written as body
      heads again. With this q2 build the corpus renders, and 04's PDF
      looks the same as the raw-HTML route. The extra `table.hline()`
      Pandoc puts after a body head falls on the heading's bottom rule.
      Foot rows now get gt's 90% font size in Typst.
- [x] `cargo xtask verify --skip-hub-build --skip-hub-tests`: 22,403 passed.
- [x] PR https://github.com/quarto-dev/q2/pull/1645 (cc `gordonwoodhull`); CI green.
- [x] gt follow-up committed locally (476e616ef), not pushed.
- [ ] After merge and release (2.0.55?): push gt to rstudio/gt#2188 (ask first); close bd-znmicp5y (ask first).
