---
title: '08a - Patch catalog and the upstream-fix rows (4, 8, 10, 11, 15 to 20)'
date: 2026-12-01
description: 'Holds the catalog of every q2 change to the Quarto 1 Lua filters and template partials, analyzes each for Quarto 1 safety, and lands the rows that need no seam: plain fixes (4, 8, 10, 15, 17, 20), the rows whose Q1 safety a differential fixture must show or the user must rule on (11, 16, 18, 19), and the row that drops at the refresh (21).'
status: done
id: "8a"
depends-on: ["1c", "3b", "4a", "4b"]
files:
  # in the quarto-pandoc-resources repo
  - filters/main.lua
  - filters/crossref/format.lua
  - filters/customnodes/floatreftarget.lua
  - filters/layout/pandoc3_figure.lua
  - filters/modules/callouts.lua
  - filters/quarto-post/docx.lua
  - filters/quarto-post/latex.lua
  - filters/quarto-post/typst.lua
  - filters/quarto-post/typst-brand-yaml.lua
  - filters/quarto-post/typst-css-property-processing.lua
  - scripts/q1-differential-allowlist.txt
  - scripts/q1-differential-fixtures.txt
  - scripts/ci/fixtures/
  # in q2
  - crates/quarto-core/schemas/pandoc-request.golden.json
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** `quarto-pandoc-resources` (the rows below) and q2 (the subtree pull and the regenerated `crates/quarto-core/schemas/pandoc-request.golden.json`, decisions 82 and 83)
**Starts when done:** [01c identity job](01c-identity-job.md), [03b registry and profile seam, q2 side](03b-seam-q2-side.md), [04a replay mode](04a-replay-mode.md), [04b corpus](04b-corpus.md)
**Blocks:** [07.2](07.2-q1-proof-of-concept.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

## Depends on

- [1c](01c-identity-job.md): the repo identity job.
- [3b](03b-seam-q2-side.md): the q2-side registry and profile seam.
- [4a](04a-replay-mode.md): replay mode for the identity oracle.
- [4b](04b-corpus.md): the corpus the oracle runs over.

## Done when

the catalog is re-verified against the tree at Q1\'s head (plan 00; rows 13 and 21 are absorbed there), rows 4, 8, 10, 11 and 15 to 20 are landed in the
shared repo as commits with their tests (a row whose Q1 analysis shows an output change lands only after the user rules on it), `pandoc-request.golden.json` is regenerated in each commit that moved
`share_tree_version`, row 11 is added to `scripts/q1-differential-allowlist.txt` (plan 07.1 creates it empty), and the identity oracle (plan 04a, replay in
identity mode) is green. Evidence to record: the repo tip SHA and the q2 SHA the oracle ran on.

Dependents rely on: plan [8b](08b-seam-consumers.md), the upstream fixes already landed in the shared repo; plan [9](09-gates-and-first-push.md), the upstream fixes and their recorded SHAs.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 11: Seams land in the shared repo; every change there is Q1-safe or allow-listed.
- 164: Everything that landed on q2 main before the epic lands goes into the shared repo, and Q1 picks it up; none of it is assumed Q1-safe. Each q2-originated change has its own catalog row with a Q1-safety analysis.
- 165: The TeX family (latex, beamer) joins the oracle and the Q1 differentials.
- 166: Embedding goes through the `quarto-resources` crate.
- 37: Row 9 mechanism: split `resourceRefs()` into two members.
- 82: How a repo commit reaches q2.
- 83: The golden file moves in a fixed order.
- 93: Each worker has its own checkout.
- 128: Each plan that changes the shared repo lands on `main`, then rebases the carry.
- 133: Checkpoints and gates in the seam rows.
- 142: A red differential has a fixed triage.

## Overview

Every q2 patch should become something that works unchanged in Quarto 1 and Quarto 2 (the user\'s direction). The seams land in
the shared repo and Q1 takes them (epic decision 11), so a patch can land there only if it is safe for Q1 as written, or it is a
declared, allow-listed Q1 change (plan 07.2). The shared repo defines open points; q2 fills them in through its profile. This is
dependency inversion: the shared code depends on an interface it owns, and each host supplies the implementation.

Evidence is marked: verified means a reviewer read the diff against Q1 (`git archive` or a real Q1
dev build) and the cited code; inferred means deduced. The catalog is against v1.11.6 (rows 15 to 21 are q2 changes made after that pin was vendored); plan 00 refreshes
the tree to Q1\'s head and re-checks it. This plan\'s Done-when needs plan 04a\'s identity oracle (replay in identity mode) and plan 04b\'s margin-citation fixture for row 11, so both are listed under Starts when done.

This plan holds the catalog for all 21 rows. After plan 00's refresh absorbs rows 13 and 21, 19 remain. This plan lands rows 4, 8, 10, 11 and 15 to 20. Plans [08b](08b-seam-consumers.md) (rows 1 to 3, 5, 6, 7, 9) and
[08c](08c-q2-rust-rows.md) (rows 12 and 14, and the row 13 note) carry the design and test text for their own rows.

Decision 164 governs rows 15 to 21: everything that landed on q2 main before this epic lands goes into the shared repo, and Q1 picks it up
through the repo. None of it is assumed Q1-safe. Each row below carries its own analysis: a luaunit test or a differential fixture that shows
Q1\'s output byte-identical, or an explicitly declared change. If the analysis shows that Q1\'s output changes, the worker stops and asks the
user; widening the differential allow-list is a new ruling (decisions 130 and 142), so the worker never adds an entry itself.
The pdf and beamer partials are no longer unpatched: rows 20 and 21 patch them.
The profile and its fields are in [plan 03a](03a-seam-shared-repo.md) and [plan 03b](03b-seam-q2-side.md).

## Correction: PR 14913 is closed, not merged

The old patch inventory called several patches "upstream backports". **PR
[quarto-dev/quarto-cli#14913](https://github.com/quarto-dev/quarto-cli/pull/14913)
(`crossref.numbering: external`) is closed, not merged** (`gh pr view`: closed 2026-10-07, no merge
commit). Its author closed it with the comment that "this is going to need a more comprehensive
approach, since q2 needs a few things to work differently, and it only needs to run part of the Lua
filter pipeline". That is this epic. So the eight patches labeled
`QUARTO-PATCH(upstream PR ...#14913)` are q2-carried, and they are the first design target.

**PR [#15077](https://github.com/quarto-dev/quarto-cli/pull/15077) (docx `fig-alt`) is merged**
(commit `c1800b927`, 2026-10-19) and is in the tags v1.11.7 and later (`git tag --contains`). That
patch disappears at Q1\'s head (plan 00).

## The catalog

Changed lines against v1.11.6 (verified). Files are under `resources/pandoc-filters/filters/` unless
noted; the template partials sit under `resources/pandoc-filters/latex-template/` and `beamer-template/`. The last column is the settled disposition.

| # | Patch | Lines | What it does | Q1-safe as written? | Disposition |
|---|---|---|---|---|---|
| 1 | `modules/crossref_numbering.lua` (new), `modules/import_all.lua` | 32, 3 | Two predicates: `crossref_present()` and `assign_crossref_numbers()`. | Yes: equal to Q1\'s check while `crossref-numbering` is unset | Stays in the shared repo; recast as the `crossref_numbering` mode |
| 2 | `customnodes/floatreftarget.lua` (4 sites), `modules/callouts.lua`, `layout/ipynb.lua` (q2 changed only a comment there, but lines 126 and 131 are live `param("enable-crossref", true)` reads that the accessor must also cover) | 16, 10, 5 | Call `crossref_present()` in place of `param("enable-crossref", true)`. | Yes | Read the mode through the one accessor |
| 3 | `main.lua`: crossref group gate and fail-fast | part of 56 | Gate the group on `assign_crossref_numbers()`; fail fast when `external` meets LaTeX or Typst. | Yes (`enable-crossref` equals the old gate; the fail-fast needs `external`) | The shared default assembly keeps the gate (no-profile list equals Q1\'s); q2\'s profile omits the group for external numbering; guard becomes an assertion in the profile |
| 4 | `crossref/format.lua` (the `startAppendix` guard only), `modules/callouts.lua` (nil guard) | 2 of the 18 changed lines in `format.lua` (row 15 holds the rest), part of 10 | Guard `crossref.startAppendix == nil` and a missing `callout.order`. | Yes: only changes values that crashed before | Plain upstream fix |
| 5 | `main.lua`, `crossref/crossref.lua`: shortcode flag | part of 56, 4 | `flags = { "has_shortcodes" }` becomes `{ "q2_lua_shortcodes_disabled" }`, a flag nothing sets; `shortcodes_filter()` still called. | **No:** Q1\'s shortcode filter would never run | Make `process_shortcodes` lazy; the profile omits `pre-shortcodes-filter`; revert both patches |
| 6 | `main.lua`: shim import and splice; `quarto2-shim.lua`, `quarto2-shim-probe.lua` | part of 56; 828, 23 | Imports the shim and splices `quarto_pandoc_shim_filters` between init and normalize. | **No:** imports a file not in the repo | `filter-host`; the profile registers the shim and places it |
| 7 | `normalize/astpipeline.lua` | 58 | Replaces Q1\'s `juice` call (`quarto run juice.ts`) with `quarto.config.cli_path()` and `call inline-css`. | **No:** `quarto call inline-css` does not exist in Q1; the `pcall` logs an error and returns the HTML unprocessed, so Q1 typst loses its `juice` step | `inline_css` service with `juice` as the default |
| 8 | `modules/mediabag.lua`, `quarto-finalize/mediabag.lua`, `quarto-post/typst-brand-yaml.lua` (one hunk) | 21, 2, part of 8 | `typst_root_relative()`: rebase mediabag paths against param `typst-root-dir`; no-op when absent. | Yes | Plain upstream, with a luaunit test; stays an ordinary parameter |
| 9 | `quarto-init/resourcerefs.lua` | 6 | Skip image re-anchoring when param `single-file-book` is set. | **No:** `single-file-book` is a Q1 parameter (`quarto-post/book.lua:27`, `quarto-finalize/book-cleanup.lua:6`, `quarto-pre/book-links.lua:5,25`) | `resourceRefs()` is split into `resource_refs_image` and `resource_refs_raw` (plan 05, decision 37); the profile omits `resource_refs_image` when `single-file-book` is set and lists `resource_refs_raw`; revert the patch |
| 10 | `quarto-post/typst-brand-yaml.lua` (other hunk) | part of 8 | Accept a `brand` metadata value that is a plain string as well as Inlines (q2 serializes MetaString). | Yes: adds a case | Plain upstream fix in the shared filter (settled below) |
| 11 | `quarto-post/typst.lua` | 47 | Per-occurrence citeproc replacements, so a `Cite` keeps its locator, prefix and suffix. | **No, at the byte level** (verified by experiment, see "Evidence"): 4 of 20 Q1 Typst documents differ, only in `\(` versus `(`; the PDF text is identical | **Lands unguarded.** The `.typ` text difference goes on plan 07.2\'s allow-list; no mode |
| 12 | `quarto-pre/book-numbering.lua` | 109 | Reads the `quarto-book-item-*` Pandoc attributes instead of `currentFileMetadataState().file`; about 100 of the 109 lines are re-indentation. | **No** as written: Q1 never stamps those attributes | **Revert**, with a Rust epub appendix stamp as a stopgap (design 5, plan 08c); no seam |
| 13 | `main.lua`, `quarto-post/docx.lua`: `post-render-docx-fixups` | 23, part of 56 | Backport of PR 15077. | Yes: upstream code. Verified: v1.11.7\'s `render_docx_fixups()` is byte-identical to the backport (only the `QUARTO-PATCH` comment lines differ) | **Gone at Q1\'s head** (plan 00 drops it) |
| 14 | `formats/typst/pandoc/quarto/editorial-marks.typ` (new, 71 lines), `definitions.typ` (3 lines, `QUARTO2-PATCH (GH #1102)`) | new file, 3 | Appends a `$editorial-marks.typ()$` partial call to `definitions.typ`. | **No:** Q1 has neither the partial nor the call, and a missing partial is a hard pandoc error (exit code 97, verified) | **Shared partial plus a conditional include** (design 7, plan 08c) |
| 15 | `crossref/format.lua` (`formatNumberOption`: the chapter component) | about 16 of the 18 changed lines in the file | When `order.chapter` is present (Rust\'s chapter number or appendix letter for a merged book, passed by the shim\'s `assign_order`), it replaces the `section`, `maxHeading` and `startAppendix` logic and is composed as `chapter.order`, also in the list-style branch. | Inferred only; `order.chapter` is never set in Q1, so Q1 takes the old branches. Analysis: a luaunit test that runs `formatNumberOption` with and without `order.chapter` and shows Q1\'s result unchanged | Plain commit with the luaunit test (a q2-only feature kept apart from row 4\'s upstream nil-guard) |
| 16 | `customnodes/floatreftarget.lua` (the longtable fix-up) | 10 | A table float in a margin column is wrapped in `margintable` after the longtable fix-up, which bypasses the generic `LatexEnvironment` wrapper. | **No, and ruled:** Q1 emits no `margintable` for a plain margin table on the longtable path (a Q1 bug). Q1 already wraps the `tbl-colwidths` case in `columns.lua`, so q2\'s unguarded wrap double-wraps it and fails with `Not in outer par mode` (reproduced and compiled). The user ruled the guarded fix (quarto-cli#15561) | Lands as a guarded fix: the plain case is a declared change on the allow-list (decision 130); the `tbl-colwidths` case stays byte-identical |
| 17 | `layout/pandoc3_figure.lua` (`figure_renderer`) | 10 | Keeps an image alt that differs from the figure caption as the `alt` attribute before the caption overwrites it (q2\'s alt normalization puts `fig-alt` there). | **Open.** Analysis: a luaunit test for the three cases (alt equals caption, alt differs, `alt` attribute present) and a differential fixture, an implicit figure with `fig-alt` rendered to LaTeX | Land only if both show Q1 byte-identical; otherwise stop and ask the user |
| 18 | `quarto-post/latex.lua` (`latexCalloutBoxDefault`, `latexCalloutBoxSimple`) | 18 | A numbered callout title takes `crossref-<type>-title` from the `language` param when set (default box and simple box); the simple box otherwise falls back to the localized `callout-<type>-title` instead of the English category prefix. | **No for the simple-box fallback:** Q1 supplies `callout-*` terms through `languageFilterParams`, so a non-English `lang` changes Q1\'s simple-box title. The default-box `crossref-<type>-title` half is Q1-neutral only if no Q1 catalog defines one; verify with a grep of Q1\'s language files | Lands unguarded as a declared Q1 bug fix, on the allow-list (decision 130; quarto-cli#15557, related #8281 and #14466) |
| 19 | `quarto-post/typst-css-property-processing.lua` | 13 | The `Table` handler also translates the CSS of cells in each body\'s intermediate head rows and in the foot rows. | **No, and ruled:** Q1 Typst output changes for CSS-styled cells in those rows (reproduced: Q1 renders `table.footer([Total], [7],)` for footer cells with `background-color` and `font-weight`; q2 styles them) | Lands unguarded as a declared Q1 bug fix, on the allow-list (decision 130; quarto-cli#15560) |
| 20 | `latex-template/hypersetup.latex`, `beamer-template/hypersetup.latex` (and the manifests `latex-template.sha256`, `beamer-template.sha256`) | 2 each | `pdfauthor={$for(author-meta)$$author-meta$$sep$; $endfor$}`: q2 sets `author-meta` as a list. Q1 head keeps `pdfauthor={$author-meta$}`. | Expected yes (a string iterates once under `$for$`); verify with a Q1 render using a string author and a list author, `latex` and `beamer` | Plain commit once the Q1 render shows identical `.tex` |
| 21 | `latex-template/template.tex` | 8 | After `$document-metadata.latex()$` and only under `pdfstandard`, defines KOMA-Script\'s `\komascript_documentmetadata_test:` as a no-op unless it exists (backport of quarto-cli#15154). | Yes: byte-identical in Q1 head (`formats/pdf/pandoc/template.tex`) | **Drops at plan 00\'s refresh**, with row 13; a `pdfstandard` fixture confirms (07.2) |
| 22 | `modules/filter_loader.lua` (the `post-finalize` marker) | 19 | Docx only: drops eleven metadata keys that Quarto and the filters set for their own use, so pandoc does not write them as custom document properties (GH #1650). | **No, and ruled:** Q1\'s docx `docProps/custom.xml` loses `biblio-config`, `header-includes`, `include-before`, `include-after` and `labels`; no other part of the file differs on the two documents compared | Lands unguarded as a declared Q1 change, on the allow-list (the user, 2026-12-23) |

**Result:** the plain commits are rows 1, 2, 3, 4, 8, 10, 15 and 20 (15 and 20 with the analysis shown); four rows need a seam (5, 6, 7, 9); row 11
lands unguarded as a declared change; rows 16, 17, 18 and 19 wait on a differential fixture or a user ruling before they land; row 12 reverts; rows 13 and 21 are gone at Q1\'s head (plan 00); row 14 is a shared
partial. The patch in `crossref/crossref.lua` (row 5) is likely dead for q2: q2\'s Rust never references
`crossref.lua`, `quarto-init.lua` or `qmd-reader.lua` (grep of `quarto-core` and `pampa` source, no
hits), so it can revert to Q1\'s original; nothing else was found to depend on it.

Row details worth keeping:

- Rows 1 and 2 answer a question Q1 conflated under `enable-crossref`: should captions still show
  numbers, versus should Quarto compute them.
- Row 5\'s comment says `shortcodes_filter()` must still be called "because it assigns
  `_shortcodes_filter`, which `process_shortcodes()` walks with" (`quarto-post/foldcode.lua:27`). A
  constructor with a hidden global side effect (`customnodes/shortcodes.lua:204,380`) is why the entry
  cannot simply be left out.
- Row 11 populates `citeprocInstances` from Pass 0\'s citeproc-processed copy and uses it when
  `use_citeproc` is true.
- Row 12\'s comment says q2 still emits the comment markers that Q1\'s channel reads (the unpatched
  `orange-book` extension reads them through `quarto.doc.file_metadata()`) and that Q1\'s
  `file.appendix` was never set, so Q1\'s appendix branch was dead too. The patch does not say why
  `currentFileMetadataState()` cannot be populated in q2; it can (design 5, plan 08c).

## The designs for this plan\'s rows

Seven kinds of patch, five mechanisms. This plan carries designs 1 and 6; plan 08b carries 2, 3 and 4, and
plan 08c carries 5 and 7. The profile and its fields are in [plan 03a](03a-seam-shared-repo.md).

1. **Plain commits (rows 4, 8, 10).** No mechanism. Upstream as ordinary fixes with a luaunit test for each parameter: row 8 is
   behind a parameter Q1 never sets (`typst-root-dir`) and returns the path unchanged when it is absent. Row 10 is the shared fix,
   which only adds a case Q1\'s reader never produces (inferred) and so is Q1-safe. Keep the carried guard,
   `pandoc.utils.type(meta.brand) == 'string'`, with a luaunit case. Do not write "not a table" instead:
   `pandoc.utils.type(meta.brand)` is `Inlines`, `string`, `table` (a Map), `List`, `Blocks` or `boolean` (for `brand: true`),
   verified, and "not a table" would also accept `brand: true`, which Q1 rejects today. The root cause is general: q2\'s JSON
   writer emits a YAML string scalar as `MetaString` (`pampa/src/writers/json.rs:1682`) where Q1\'s pandoc YAML reader yields
   `MetaInlines`, and 33 lines in the filters test `== 'Inlines'` (one of them in the shim); only `brand` has been seen to bite. Record that difference in
   `CONTRACT.md` under "what the host supplies", so the next key that bites has a documented home (a shim `Meta` handler for that
   key; the shim has no `Meta` handler today). A global Rust-side normalization is rejected: it changes the recorded request JSON
   and the four recorded-request goldens.
6. **Row 11: unguarded.** The difference is cosmetic: Typst renders `\(` as a plain `(`, and the `pdftotext` output of the four
   differing documents is identical (reported by the experiment\'s agent, not re-checked). So the patch lands in the shared file
   as it is, with no mode, as a fix-class commit with a test that pins the new `.typ` text, and Q1\'s Typst `.typ` text changes
   only for documents with margin citations under citeproc: the patched code runs only when `marginCitations()` and `cite_method()
   == 'citeproc'` (`typst.lua:47`); a `citeproc: true` document without `citation-location: margin` rendered identically, and with
   margin citations only `\(` became `(` (verified). Plan 07.2\'s allow-list carries it ("margin citations with citeproc, Typst:
   `\(` becomes `(` in `.typ` text; PDF unchanged"). The candidate mode `citation_rendering` is dropped.

## The analyses for rows 15 to 21 (decision 164)

Each row is analyzed, not assumed. The harness is plan 07.1\'s `scripts/q1-differential` (it renders latex and beamer as well as typst, docx and the
rest; decision 165) and plan 07.2\'s fixture list; luaunit tests run the way plan 01b\'s luaunit item does.

The evidence below that names Q1 `fff52fa75` holds at the pin: the six paths are byte-identical between `fff52fa75` and
`v1.12.4` (checked 2026-12-22, decision 169). Re-run it only if a later pin changes those files.

- **Row 15 (chapter component).** A luaunit test calls `formatNumberOption` with `order.chapter` unset (Q1\'s result, with `chapters` on and
  off, a chapter-alpha option and a started appendix) and set. The unset results equal Q1\'s original function, run side by side from `git archive`.
  **Evidence (2026-12-21, Q1 `fff52fa75` against q2 `main`):** `evidence/row15-format-number-option.lua` runs both `formatNumberOption` variants under `pandoc lua` over 1,920 combinations (`chapters`, `chapters-alpha`, `startAppendix`, `maxHeading`, five `section` shapes, six label styles, four numbers) with `order.chapter` unset: 0 differ (320 combinations raise the same error on both sides in the stub harness, and 1,600 return equal values). A negative control that defaults `chapter` to `"9"` makes all 1,600 value cases differ, so the comparison can fail. With `order.chapter` set, the patched function returns `2.3` and `A.1`, and Q1 ignores it. The luaunit test (once the runner exists) replaces the script. Row 15 is Q1-safe and needs no allow-list entry.
- **Row 16 (margintable).** Analyzed: Q1 wraps a margin float itself only when the cell content is a bare `Table` (`columns.lua`, the `tbl-colwidths` case) and relies on the float to position itself otherwise, but the longtable fix-up in `floatreftarget.lua` returns before the generic wrapper, so a plain margin table gets no `margintable` (quarto-cli#15561). An unguarded wrap double-wraps the `tbl-colwidths` case and the document fails to compile. The guard must separate those two paths.
  margin table that the longtable fix-up handles. The fixture (a `column-margin` table in a code-cell float that triggers the fix-up) is rendered with and
  without the patch; byte-identical `.tex` lands the row, a double wrap or any difference stops it.
- **Row 17 (alt kept).** The luaunit test exercises `figure_renderer` through its three cases; the fixture is an implicit figure with `fig-alt` and an
  id-less image, rendered to LaTeX with and without the patch.
  **Evidence (2026-12-21; Q1 `fff52fa75`, `QUARTO_SHARE_PATH` copies with and without q2 `main`'s `pandoc3_figure.lua`; fixture `evidence/row17-alt.qmd.txt`, seven figures, `quarto render --to latex`): the patch is not Q1-safe.** Two `.tex` lines change. (1) `![Caption C](fig.png){alt="Alt C"}`: Q1 drops the alt (Pandoc 3 turns the `alt` attribute into the image's inlines and the filter overwrites them with the caption), and the patch emits `\includegraphics[...,alt={Alt C}]`. That is an improvement and Q1's own Typst-branch rule. (2) `![Caption G](fig.png){alt="Alt G" fig-alt="Fig alt G"}`: Q1 emits `Fig alt G`, and the patch emits `Alt G`, a change of precedence. A variant that also requires `image.attributes[kFigAlt] == nil and figure.attributes[kFigAlt] == nil` removes difference (2) and keeps (1); it still serves q2, whose normalization leaves no `fig-alt` attribute. Cases with `fig-alt` and a caption, a caption only, an empty caption with `alt`, and `alt` equal to the caption are byte-identical. Needs the user's ruling: guard (2) and allow-list (1), or allow-list both.
  **Option (c), tested 2026-12-22 (worktree `.worktrees/fig-alt-encode`, branch `exp/fig-alt-encode`, uncommitted):** `encode_standalone_image_alt` also moves the alt inlines of an image inside a `Figure` into `fig-alt` when they differ from the figure's caption (`ImageContext.figure_alt` in `image_walk.rs`), and `layout/pandoc3_figure.lua` is Quarto 1's original. Rendering the seven-case fixture to LaTeX, Typst, docx and HTML gives the same alt text as q2 with the row 17 patch. A control with neither the encoder change nor the patch loses the LaTeX alt on the captioned figures. `cargo nextest run -p quarto-core --no-fail-fast`: 9,745 of 9,746 pass; the one failure, `pandoc_request_prepare::golden_file_is_structurally_current`, hashes the vendored filter tree and needs its golden regenerated. The change reverses the existing test `inline_and_figure_images_keep_their_alt_inlines` (now `inline_images_keep_their_alt_inlines_and_figure_images_move_theirs`), which pinned the earlier decision to leave figure images alone. (c) is adopted for the TeX family only, as quarto-dev/q2#1680: a gfm render of the version above showed `![Alt B](fig.png)` becoming `<img src="fig.png" data-fig-alt="Alt B" />` for a captioned figure, so the move is restricted and gfm, pptx and the other targets keep the earlier behavior (epub gains alt text only in the all-format version, so that improvement is left out). Row 17 leaves the catalog and the filter stays byte-identical to Quarto 1's.
- **Row 18 (callout titles).** First grep Q1\'s `src/resources/language` files for any `crossref-<callout-type>-title` term (the patch comment says none exists; verify).
  The default-box half is Q1-neutral when none exists. The simple-box fallback changes Q1\'s output for any `lang` whose `callout-<type>-title` differs from the
  English category prefix; the fixture is a non-English `lang` document with a numbered simple-appearance callout rendered to LaTeX.
- **Row 19 (typst CSS).** The fixture is a table whose foot cells and intermediate body-head cells carry CSS styles, rendered to Typst with and without the patch.
- **Row 20 (hypersetup).** Render a string `author` and a list `author` to latex and to beamer in Q1 with and without the patch; the two `.tex` outputs must be byte-identical. The repo\'s
  `latex-template.sha256` and `beamer-template.sha256` carry the patched hashes, so plan 01b\'s manifest and verify steps treat them as patched.
  **Evidence (2026-12-22; Q1 `fff52fa75`, `QUARTO_SHARE_PATH` copies with and without q2 `main`'s two `hypersetup.latex` files; `quarto render --to latex` and `--to beamer`, `keep-tex: true`):** the patch is Q1-safe. The `.tex` is byte-identical for a string `author`, a list `author`, a list of maps with affiliations, no author, and `author-meta: Custom Name` (latex and beamer, 10 pairs); `pdfauthor` reads `Alice Smith`, `Alice Smith; Bob Jones` and `Custom Name`. Pandoc's LaTeX writer computes `author-meta` as one `; `-joined string, so the `$for(author-meta)$` loop runs once. A list-valued `author-meta` cannot reach the template: Quarto 1's schema rejects it (`The value must instead be a string`). A control template that prefixes `pdfauthor` with `CTL-` changed the output, so the swap takes effect. Row 20 needs no allow-list entry.
- **Row 21 (KOMA guard).** It is byte-identical in Q1\'s head, so the refresh drops it. A fixture with `pdfstandard` set (plan 07.2) confirms that the pulled tree renders the same in Q1.

When a fixture shows a difference, the worker stops and asks the user with the three options for the row; it never adds an allow-list entry.

## Test specification (first)

- [x] **Neutral for Q1.** For each patch moved into a seam, Q1\'s default list and its luaunit tests
  give identical results before and after, and the list resolved without a profile equals Q1\'s
  (plan 03a identity test); the output side is proved in plan 07.2.
- [x] **Parity for q2.** q2\'s output for the docx, pptx, epub, typst, gfm, odt and TeX (latex and beamer, decision 165) corpora is
  unchanged by each move, by the replay oracle in identity mode (plan 04a), and every golden passes. Separately,
  `pandoc-request.golden.json` regenerates in plans 03b and 08a to 08c, in that order, because every filter byte change moves
  `share_tree_version`; each of these plans regenerates it in its own commit. (Plan 05 changes only the shared repo and makes
  no q2 commit.) (The
  recorded-request test for row 14 needs care; that text is in plan 08c.)
- [x] **Each parameter has a luaunit test** showing it is a no-op or Q1\'s behavior when unset (row 8; rows 1 to 3
  are in plan 08b).
- [x] **A repo CI test that Q1\'s default list never references a q2-only name** (the grep from the
  Q1-safe check, made permanent).
- [x] **Fix-class commits** (the epub fix once it lands; row 11 has no `expected-diffs.toml` entry, because it is already in the recorded tree) each carry a test that flips when
  they land, and an entry in plan 04a's `expected-diffs.toml` (decision 142). (No `expected-diffs.toml` entry: q2's recordings already held each fix, so replay is unchanged. The tests that flip are the Quarto 1 differential's fixtures.)

Per row, the seam (plan 03a\'s contract) and the test that fails before the move:

| Row | Seam | Fails first |
|---|---|---|
| 4, 8, 10 | none (plain fixes) | a luaunit test per fix |
| 11 | none (fix class) | the test pinning the new `.typ` text |
| 15 | none (plain commit) | the luaunit test of `formatNumberOption` with and without `order.chapter` |
| 16 | settled: guarded fix; plain case allow-listed, `tbl-colwidths` case identical (decision 130) | the plain and `tbl-colwidths` margin-table fixtures, each compiled |
| 17 | none; user ruling if the fixture differs | the luaunit test and the implicit-figure fixture |
| 18 | settled: declared change, allow-listed (decision 130) | the non-English numbered simple-callout fixture |
| 19 | settled: declared change, allow-listed (decision 130) | the styled foot and body-head table fixture |
| 20 | none (plain commit) | the string-author and list-author render in latex and beamer |
| 21 | drops at plan 00 | the `pdfstandard` fixture |

The rows of plans 08b and 08c are in their own tables.

## Checklist

- [x] **Row 22** (added 2026-12-23): land the docx internal-metadata drop with a luaunit test and an allow-list entry for each docx fixture\'s `docProps/custom.xml`.
- [x] **Golden and pull (decisions 82 and 83).** This plan starts after 03b, so it pulls like 03b: for each row, land the repo commit, then pull the subtree into q2 (rebase `q2-carry` onto the repo `main` with the row's carry commit dropped, then `cargo xtask pull-pandoc-resources pull --from ~/src/quarto-pandoc-resources --ref <carry tip>`, decision 128) and regenerate `pandoc-request.golden.json` in that q2 commit, last in the row, after its final Lua change. Report the count and one line on each regenerated golden.
- [x] Re-verify the catalog against the tree after plan 00 (rows 13 and 21 gone; check the other rows against
  Q1\'s head). The pin (decision 169) changes `quarto-post/docx.lua`
  (row 13\'s file: callout cell paragraph handling) and `formats/typst/pandoc/quarto/definitions.typ` (row 14\'s file: `callout()` gains `kind` and `appearance`
  arguments and may have no title), so rows 13 and 14 must be re-checked against whichever head plan 00 records.
- [x] **Completeness check of the vendored README** (`resources/pandoc-filters/README.md`, "Ours vs. pinned"): the README must list every patched file of this catalog:
  `crossref/format.lua` (two patches), `layout/pandoc3_figure.lua`, `quarto-post/latex.lua`, `quarto-post/typst-css-property-processing.lua`, `latex-template/hypersetup.latex`,
  `beamer-template/hypersetup.latex`, `latex-template/template.tex` (row 21, noted as dropping at the refresh) and the shim. Run the tree diff the README gives
  (`git archive <pin> src/resources/filters | tar -x -C <tmp>; diff -rq <tmp>/src/resources/filters resources/pandoc-filters/filters`) and the same diff for the two template directories against
  `src/resources/formats/{pdf,beamer}/pandoc`. (Plan 02a replaced that README with the subtree and the pins file, so this was done as the tree diff against the pin; see the record.)
- [x] Rows 4 and 10: write the upstream fix and a luaunit test. Row 8: the parameter test.
- [x] **Row 15**: land the commit with its luaunit test (analysis above); keep row 4\'s guard in its own commit.
- [x] **Row 16**: write two fixtures, a knitr `kable` cell with `#| column: margin` and the same cell with `#| tbl-colwidths: [60,40]`, and run them with and without the patch through `scripts/q1-differential`, compiling each `.tex` with a TeX engine. Find the exact condition that separates the two paths (in the `tbl-colwidths` case `columns.lua` wraps a bare `Table` itself) and guard the wrap on it. Done when the plain case gains exactly one `margintable` (add the allow-list entry with the reason "declared fix, quarto-cli#15561"), the `tbl-colwidths` case is byte-identical to Q1 and compiles, and q2\'s own output is unchanged. If no guard keeps the `tbl-colwidths` case identical, STOP and ask the user.
- [x] **Row 17 (dropped, decision 168)**: the q2-side encoder change, TeX family only, lands on `main` first (quarto-dev/q2#1680, branch `bugfix/fig-alt-encode`); then `layout/pandoc3_figure.lua` is Q1's original in the carried tree, and the differential for this row is the byte-equality of that file with Q1's.
- [x] **Row 18**: the first item is the differential fixture (a non-English `lang` document with a numbered simple-appearance callout, rendered to LaTeX), plus the grep for any Q1 `crossref-<callout-type>-title` term. The fixture shows Q1\'s output change, because Q1 supplies `callout-*` terms through `languageFilterParams`. The user ruled that this lands unguarded as a declared Q1 bug fix (quarto-cli#15557; related #8281 and #14466): add the allow-list entry for the fixture\'s `.tex` with the reason "declared fix, quarto-cli#15557", and record the before and after lines. Also settle which key a numbered callout honors, `crossref-<type>-title` (q2\'s patch) or Q1\'s documented `crossref-<type>-prefix`, and record the result. The default-box `crossref-<type>-title` half lands as a plain commit once the grep finds no Q1 term. (Done: Quarto 1 has no `crossref-<type>-title` term for a callout type. The fixture's `.tex` changes from `Note \ref*{nte-a}: Titel` to `Hinweis \ref*{nte-a}: Titel`.)
- [x] **Row 19**: write the styled foot and body-head table fixture (a table read from HTML with a `<tfoot>` and styled cells; the footer case is reproduced, the body-head case is read from the code and still unrendered) and run the Typst differential. The difference is expected and ruled: add the allow-list entry with the reason "declared fix, quarto-cli#15560" and record the before and after lines. (Done: `table.footer(table.cell(align: right)[f1], [f2],)` gains the bold text and the `#ddd` fill.)
- [x] **Row 20**: Q1-safe (evidence above); land the commit with both `.sha256` manifests regenerated.
- [x] **Row 21**: note it in the README entry as dropping at the refresh; confirm with the `pdfstandard` fixture after plan 00.
- [x] Row 11: land the patch unguarded as a fix-class commit and add one entry to `scripts/q1-differential-allowlist.txt` (plan 07.1 creates it; the differential script exits non-zero for any difference not listed there). The entry is `<fixture-path>`, a tab, `*.typ`, a tab and the reason, where `<fixture-path>` is the typst margin-citation-with-citeproc document in the differential harness\'s fixture list (`scripts/q1-differential-fixtures.txt`, paths relative to the repo root; plan 07.1 defines it); if the document is not there, commit it under `scripts/ci/fixtures/` and list it in the same commit. The patch is already in the vendored tree, so a test of the patched text passes today; the test that fails first uses Q1\'s original `typst.lua` as the mutation. The harness is plan 04b\'s margin-citation-with-citeproc Typst fixture (luaunit cannot render Typst) or a repo-side golden of the `.typ` text. The row changes no Rust file, so no snapshot report applies, and q2\'s output is unchanged by definition; the Typst replay in identity mode is the q2 evidence.
- [x] **Per-row gate for the rows of this plan.** Every row that edits Lua runs the WASM gate (`cd hub-client && npm run build:wasm && npm run test:wasm`) after its q2 pull, because the Lua is embedded in the WASM build through the `quarto-resources` crate (decision 133; embedding is decision 166), and runs `cargo fmt --all -- --check`, and regenerates `pandoc-request.golden.json` in its own commit (`TINYTEX_DIR=/nonexistent Q2_REGENERATE_GOLDEN=1 cargo nextest run -p quarto-core golden_file`) (each Lua byte change moves `share_tree_version`) and runs its luaunit tests the way plan 01b\'s luaunit item does (`pandoc lua` with `LUA_PATH='tests/unit-lua/?.lua;filters/modules/?.lua;filters/?.lua;;'`; a fresh worker has no Q1 `quarto`; rows 4, 8 and 10). Each row lands on the repo\'s `main`; then `q2-carry` is rebased onto `main` with that row dropped (plan 01a; decision 93), this plan owning any conflict the rebase meets and resolving it as plan 05 does, by re-expressing the carried patch (decision 128), the identity oracle (plan 04a) runs on the carry tip (in q2, after the pull below, because the shim and the profile live in q2 from plan 03b on), q2 pulls with `--from <clone> --ref <carry tip>` (decision 128), and the golden is regenerated last. Render the edited notes with `q2 render --strict` after each tick, and write the row\'s repo `main` SHA and q2 SHA beside its tick, so a stopped session names its last green commit (decision 133). The `TINYTEX_DIR=/nonexistent` prefix keeps the machine\'s own TinyTeX path out of the golden. Row 11 carries no `QUARTO-PATCH` marker; step 0 is the diff against `git archive <pin> src/resources/filters` (the README gives the command). (Each row ran the narrow q2 test set, with the replay, and the WASM gate; the full `quarto-core` and `xtask` run was at the end. Notes were rendered at the end of each session, not after each tick.)
- [x] Record this plan\'s end state: the repo tip SHA and the q2 SHA on which the identity oracle ran green (the
  evidence that plan 08b\'s start condition holds).

## Evidence that each Q1-neutral refactor is neutral

- **Luaunit gives almost no evidence** (verified): `tests/unit-lua` has four files (`path`,
  `mediabag`, `quarto-version-repr`, `typst-css`); none touches `main.lua`, shortcodes, book
  numbering or crossref. Run each as `LUA_PATH="tests/unit-lua/?.lua;src/resources/filters/modules/?.lua;;"
  quarto run tests/unit-lua/<f>.test.lua`.
- **Smoke documents** (heuristic count, not run through Deno; at v1.11.6; at Q1\'s head a different heuristic counted 1,614 `.qmd`
  files, 1,266 without an engine marker): about 1126 of 1487 `smoke-all` documents carry no engine marker (`{r}`, `{python}`,
  `{julia}`, `engine:`). By declared format: typst 304, docx 22, pptx 6, epub 2, latex 64, pdf 87, beamer 6, gfm 13, revealjs 110.
  Many need extensions or brand files.
- **Environment recipe that works** (verified; two variants, see plan 07.1\'s notes on the cache): Deno 2.9, typst 0.14.2 and a
  built Q1 in dev mode. `QUARTO_SHARE_PATH` works only when it points at `<root>/src/resources` (the dev configuration derives
  `<root>/src`; a first try failed reading `.../src/import_map.json`). Build fake roots `root-base/src` and `root-patched/src` of
  symlinks to every `src/*` except a copied `resources`. The dev build used here was a worktree at v1.11.6 minus 36 commits plus
  two Typst commits; its `src/resources/filters` differs from v1.11.6 in two files only (`leveloneanalysis.lua` and
  `dashboard.lua`). Plan 07.2 reuses this recipe. **Head variant** (verified; the dev tree above cannot test head\'s code by
  overlaying only `resources`): archive `src configuration version.txt` of the Q1 head commit into a fake root and wire the dev
  tree\'s wrapper, `deno_cache` and `tools` into it; the steps and environment variables are in plan 07.1, "What was verified
  about Q1\'s tool and the local proof".
- **Method for every seam:** a before/after differential render in Q1 (`SOURCE_DATE_EPOCH` for docx
  and pptx; byte-compare `.typ`, `.tex` and zips; normalize epub). Docx and pptx also leak the absolute share
  root: callout icons put `<root>/src/resources/formats/docx/note.png` into `pic:cNvPr descr` (verified in real Q1
  renders and in q2 recordings), so give both roots the same path (swap directories in place) or normalize the
  root path before comparing; a replay under a different recording name differs for the same reason. Lazy shortcode filter: shortcode
  documents in every format including a `foldcode` document. Accessor and service seams: Typst documents
  with raw HTML tables (the `juice` path), book documents and crossref documents. Mode derivation:
  `enable-crossref` set and unset, asserting `assign_crossref_numbers()` equals the old gate.
- **Row 11 experiment (run).** Base was a copy of the dev build\'s `src/resources`; patched was the same plus q2\'s
  `quarto-post/typst.lua`. Inputs: 20 flat `.qmd` files from `tests/docs/smoke-all/typst/` (`margin-layout/citation-*.qmd`,
  `typst-citeproc.qmd`, `typst-no-citeproc.qmd`, `suppress-bibliography.qmd`, `typst-bibliography-leading-dot.qmd`) with their
  `.bib` files. Command per document and variant: `QUARTO_SHARE_PATH=<root-v>/src/resources quarto render <f>.qmd --to typst -M
  keep-typ:true --no-clean` (about 45 seconds per variant, all exit code 0). The base is deterministic on rerun (`cmp` equal), and
  the diffs appear only in the patched run, so the override took effect. **Result: 16 identical, 4 different**
  (`citation-margin-citeproc`, `-elaborate-citeproc`, `-locator-citeproc`, `-prefix-suffix-citeproc`), and the only difference is
  `native system \(Borges 1941)#note(...` in the base against `native system (Borges 1941)#note(...` in the patched output. I
  re-ran the comparison of the saved outputs (4 differ, 16 same, and the first diff shows exactly that). The agent reports that
  `pdftotext` of both PDFs is identical for all four (not re-checked) and that the smoke regexes still match. Cause (inferred): Q1
  runs citeproc on the main document after the filters, so the base keeps a `Cite` node whose parenthesis pandoc escapes, while
  the patch inserts already-rendered inlines. **Verdict: not byte-neutral in Q1, PDF-text neutral on this corpus.**
- The row 12 epub repro (run) is in [plan 08c](08c-q2-rust-rows.md).

## Open design questions

Row 10 is settled above (the shared fix). Row 17 waits on a fixture result (rows 16, 18 and 19 are ruled); if one shows a Q1 output change, the user rules between a declared
change, a seam and dropping the change from the shared file. Rows 18 and 19 are already ruled: declared changes on the allow-list (decision 130).

## Record (2026-12-23)

Each row's shared-repo `main` commit, the `q2-carry` tip that q2 pulled, and the
q2 commit on which that row's gates ran (decision 133):

| Row | Repo `main` | Carry tip | q2 |
|---|---|---|---|
| 4 | `c0526d8b` | `55c68754` | `33cef95c7` |
| 8 | `b85b77da` | `94c0fc1e` | `71a944b5e` |
| 10 | `075ae911` | `cd5c1701` | `8469db2f2` |
| 15 | `2e0086c2` | `b9f0de41` | `00e8938e6` |
| 11 | `a14707a2` | `0574f821` | `797b0e3ec` |
| 18 | `a85f149e` | `f3851789` | `4662c392e` |
| 19 | `9a3e0597` | `bf32e2e9` | `7726ed0b6` |
| 20 | `b77e66e5` | `39212ee3` | `26a39405b` |
| 16 | `5a07690d` | `c72a6732` | `cef20eb34` |
| 22 | `a1b664b5` | `85be977c` | `5eb201d29` |

**End state (plan 08b and plan 9 rely on this):** repo `main`
`a1b664b594b680954f3578be6f63dff278c17ca0`, carry
`85be977c13739b708b68203b3d7c79b3e773bcf6` (rows 6, 12 and 14 only), q2
`5eb201d29`. The identity replay ran 101 of 101 recordings, stderr included.
Plan [08c](08c-q2-rust-rows.md) has moved both branches further since.

### Results

- **Gates on `5eb201d29`:** `cargo fmt --check`, clippy on `quarto-core` and
  `xtask`, `cargo nextest run -p quarto-core -p xtask` (10,286 passed, 36
  skipped), `cargo xtask lint`. WASM gate per row (615 of 615). Repo: luaunit,
  144 unit tests, the identity job for four formats.
- **Quarto 1 differential** at `a1b664b5`: 50 comparisons, 39 identical, 12
  allow-listed differences, none unlisted.
- **Golden:** regenerated in nine of the ten q2 commits, one line each
  (`share_tree_version` and `job_id`). Row 20 changes only templates and left
  it alone. No snapshot files changed.
- **q2 tests:** the patch-marker inventory became
  `test_no_vendored_file_carries_a_patch_marker`, since row 4 removed the last
  markers.
- **End to end** with the built `q2`, on a `lang: de` document with a numbered
  simple callout, a margin `kable` float, and front-matter keys `labels` and
  `mine`. `q2 render doc.qmd --to latex` gives `Hinweis \ref*{nte-a}: Titel`
  and `\begin{margintable}` around the `longtable`. `--to docx` gives a
  `docProps/custom.xml` whose only property is `mine`. Both outputs inspected.
- **Catalog re-verified** against the pin `4550edb47`: `pandoc3_figure.lua` (row
  17), `docx.lua` (row 13) and `latex-template/template.tex` (row 21) are
  identical to Quarto 1's, and each other difference belongs to a catalog row or
  to the profile mechanism.
- **Not refreshed:** `q2 preview` and `q2 mcp` embeds.
- **Not pushed:** the shared repo's `main`; plan [9](09-gates-and-first-push.md)
  pushes it.

### Rulings (the user, 2026-12-23)

- **Docx internal metadata** (row 22): lands in the shared repo as a declared
  Quarto 1 change, after an explanation of what changes.
- **Harness:** `scripts/q1-differential` ignores the line number in `.lua:N)`
  locations of status lines.
- **Sequencing:** 8a waited for plan [08b](08b-seam-consumers.md) to land before
  pulling into q2.

### Choices the plan left open

- Row 16's condition is that the content already holds a `margintable`
  (`columns.lua` adds one for a pipe table with `tbl-colwidths`); unguarded,
  that case fails with "Not in outer par mode". The helper is
  `latexHasEnvironment` in `layout/latex.lua`, and the renderer hunk adds the
  same number of lines as the carried patch did, so the recorded warning
  locations did not move.
- A numbered callout title honors `crossref-<type>-title`, as figure and table
  captions do; `crossref-<type>-prefix` stays the reference prefix.

### Findings for later plans

- Row 19: Quarto 1 produces no body-head row from raw HTML, so only the footer
  half changes its output.
- Row 15: the custom list style of `formatNumberOption` already errors on
  pandoc 3.13 in Quarto 1 ("Inline expected, got Inlines"), so no test covers
  the chapter prefix there.
- Row 20: the shared repo holds no `.sha256` template manifests.
