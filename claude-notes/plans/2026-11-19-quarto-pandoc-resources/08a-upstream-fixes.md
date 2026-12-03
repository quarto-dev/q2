---
title: '08a - Patch catalog and the upstream-fix rows (4, 8, 10, 11)'
date: 2026-12-01
description: 'Holds the catalog of every q2 change to the Quarto 1 Lua filters and template partials, checks each against Quarto 1, and lands the four rows that need no seam: three plain upstream fixes and one declared, allow-listed Q1 change.'
status: draft
id: "8a"
depends-on: ["1c", "3b", "4a", "4b"]
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** `quarto-pandoc-resources` (plain fixes) and q2 (the subtree pull and the regenerated `pandoc-request.golden.json`, decisions 82 and 83)
**Starts when done:** [01c identity job](01c-identity-job.md), [03b registry and profile seam, q2 side](03b-seam-q2-side.md), [04a replay mode](04a-replay-mode.md), [04b corpus](04b-corpus.md)
**Blocks:** [08b](08b-seam-consumers.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

## Depends on

- [1c](01c-identity-job.md): the repo identity job.
- [3b](03b-seam-q2-side.md): the q2-side registry and profile seam.
- [4a](04a-replay-mode.md): replay mode for the identity oracle.
- [4b](04b-corpus.md): the corpus the oracle runs over.

## Done when

the catalog is re-verified against the tree at Q1\'s head (plan 00), rows 4, 8, 10 and 11 are landed in the
shared repo as commits with their tests, `pandoc-request.golden.json` is regenerated in each commit that moved
`share_tree_version`, row 11 is added to `scripts/q1-differential-allowlist.txt` (plan 07.1 creates it empty), and the identity oracle (plan 04a, replay in
identity mode) is green. Evidence to record: the repo tip SHA and the q2 SHA the oracle ran on.

Dependents rely on: plan [8b](08b-seam-consumers.md), the upstream fixes already landed in the shared repo; plan [9](09-gates-and-first-push.md), the upstream fixes and their recorded SHAs.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 11: Seams land in the shared repo; every change there is Q1-safe or allow-listed.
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
dev build) and the cited code; inferred means deduced. The catalog is against v1.11.6; plan 00 refreshes
the tree to Q1\'s head and re-checks it. This plan\'s Done-when needs plan 04a\'s identity oracle (replay in identity mode) and plan 04b\'s margin-citation fixture for row 11, so both are listed under Starts when done.

This plan holds the catalog for all 14 rows. Plans [08b](08b-seam-consumers.md) (rows 1 to 3, 5, 6, 7, 9) and
[08c](08c-q2-rust-rows.md) (rows 12 and 14, and the row 13 note) carry the design and test text for their own rows.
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
noted. The last column is the settled disposition.

| # | Patch | Lines | What it does | Q1-safe as written? | Disposition |
|---|---|---|---|---|---|
| 1 | `modules/crossref_numbering.lua` (new), `modules/import_all.lua` | 32, 3 | Two predicates: `crossref_present()` and `assign_crossref_numbers()`. | Yes: equal to Q1\'s check while `crossref-numbering` is unset | Stays in the shared repo; recast as the `crossref_numbering` mode |
| 2 | `customnodes/floatreftarget.lua` (4 sites), `modules/callouts.lua`, `layout/ipynb.lua` (q2 changed only a comment there, but lines 126 and 131 are live `param("enable-crossref", true)` reads that the accessor must also cover) | 16, 10, 5 | Call `crossref_present()` in place of `param("enable-crossref", true)`. | Yes | Read the mode through the one accessor |
| 3 | `main.lua`: crossref group gate and fail-fast | part of 56 | Gate the group on `assign_crossref_numbers()`; fail fast when `external` meets LaTeX or Typst. | Yes (`enable-crossref` equals the old gate; the fail-fast needs `external`) | The shared default assembly keeps the gate (no-profile list equals Q1\'s); q2\'s profile omits the group for external numbering; guard becomes an assertion in the profile |
| 4 | `crossref/format.lua`, `modules/callouts.lua` (nil guard) | 4, part of 10 | Guard `crossref.startAppendix == nil` and a missing `callout.order`. | Yes: only changes values that crashed before | Plain upstream fix |
| 5 | `main.lua`, `crossref/crossref.lua`: shortcode flag | part of 56, 4 | `flags = { "has_shortcodes" }` becomes `{ "q2_lua_shortcodes_disabled" }`, a flag nothing sets; `shortcodes_filter()` still called. | **No:** Q1\'s shortcode filter would never run | Make `process_shortcodes` lazy; the profile omits `pre-shortcodes-filter`; revert both patches |
| 6 | `main.lua`: shim import and splice; `quarto2-shim.lua`, `quarto2-shim-probe.lua` | part of 56; 755, 23 | Imports the shim and splices `quarto_pandoc_shim_filters` between init and normalize. | **No:** imports a file not in the repo | `filter-host`; the profile registers the shim and places it |
| 7 | `normalize/astpipeline.lua` | 58 | Replaces Q1\'s `juice` call (`quarto run juice.ts`) with `quarto.config.cli_path()` and `call inline-css`. | **No:** `quarto call inline-css` does not exist in Q1; the `pcall` logs an error and returns the HTML unprocessed, so Q1 typst loses its `juice` step | `inline_css` service with `juice` as the default |
| 8 | `modules/mediabag.lua`, `quarto-finalize/mediabag.lua`, `quarto-post/typst-brand-yaml.lua` (one hunk) | 21, 2, part of 8 | `typst_root_relative()`: rebase mediabag paths against param `typst-root-dir`; no-op when absent. | Yes | Plain upstream, with a luaunit test; stays an ordinary parameter |
| 9 | `quarto-init/resourcerefs.lua` | 6 | Skip image re-anchoring when param `single-file-book` is set. | **No:** `single-file-book` is a Q1 parameter (`quarto-post/book.lua:27`, `quarto-finalize/book-cleanup.lua:6`, `quarto-pre/book-links.lua:5,25`) | `resourceRefs()` is split into `resource_refs_image` and `resource_refs_raw` (plan 05, decision 37); the profile omits `resource_refs_image` when `single-file-book` is set and lists `resource_refs_raw`; revert the patch |
| 10 | `quarto-post/typst-brand-yaml.lua` (other hunk) | part of 8 | Accept a `brand` metadata value that is a plain string as well as Inlines (q2 serializes MetaString). | Yes: adds a case | Plain upstream fix in the shared filter (settled below) |
| 11 | `quarto-post/typst.lua` | 47 | Per-occurrence citeproc replacements, so a `Cite` keeps its locator, prefix and suffix. | **No, at the byte level** (verified by experiment, see "Evidence"): 4 of 20 Q1 Typst documents differ, only in `\(` versus `(`; the PDF text is identical | **Lands unguarded.** The `.typ` text difference goes on plan 07.2\'s allow-list; no mode |
| 12 | `quarto-pre/book-numbering.lua` | 109 | Reads the `quarto-book-item-*` Pandoc attributes instead of `currentFileMetadataState().file`; about 100 of the 109 lines are re-indentation. | **No** as written: Q1 never stamps those attributes | **Revert**, with a Rust epub appendix stamp as a stopgap (design 5, plan 08c); no seam |
| 13 | `main.lua`, `quarto-post/docx.lua`: `post-render-docx-fixups` | 23, part of 56 | Backport of PR 15077. | Yes: upstream code. Verified: v1.11.7\'s `render_docx_fixups()` is byte-identical to the backport (only the `QUARTO-PATCH` comment lines differ) | **Gone at Q1\'s head** (plan 00 drops it) |
| 14 | `formats/typst/pandoc/quarto/editorial-marks.typ` (new, 71 lines), `definitions.typ` (3 lines, `QUARTO2-PATCH (GH #1102)`) | new file, 3 | Appends a `$editorial-marks.typ()$` partial call to `definitions.typ`. | **No:** Q1 has neither the partial nor the call, and a missing partial is a hard pandoc error (exit code 97, verified) | **Shared partial plus a conditional include** (design 7, plan 08c) |

**Result:** six rows are plain commits (1, 2, 3, 4, 8, 10); four need a seam (5, 6, 7, 9); row 11
lands unguarded as a declared change; row 12 reverts; row 13 is gone at Q1\'s head; row 14 is a shared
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
   `MetaInlines`, and 29 sites in the filters test `== 'Inlines'`; only `brand` has been seen to bite. Record that difference in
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

## Test specification (first)

- [ ] **Neutral for Q1.** For each patch moved into a seam, Q1\'s default list and its luaunit tests
  give identical results before and after, and the list resolved without a profile equals Q1\'s
  (plan 03a identity test); the output side is proved in plan 07.2.
- [ ] **Parity for q2.** q2\'s output for the docx, pptx, epub, typst, gfm, odt and TeX corpora is
  unchanged by each move, by the replay oracle in identity mode (plan 04a), and every golden passes. Separately,
  `pandoc-request.golden.json` regenerates in plans 03b and 08a to 08c, in that order, because every filter byte change moves
  `share_tree_version`; each of these plans regenerates it in its own commit. (Plan 05 changes only the shared repo and makes
  no q2 commit.) (The
  recorded-request test for row 14 needs care; that text is in plan 08c.)
- [ ] **Each parameter has a luaunit test** showing it is a no-op or Q1\'s behavior when unset (row 8; rows 1 to 3
  are in plan 08b).
- [ ] **A repo CI test that Q1\'s default list never references a q2-only name** (the grep from the
  Q1-safe check, made permanent).
- [ ] **Fix-class commits** (the epub fix once it lands; row 11 has no `expected-diffs.toml` entry, because it is already in the recorded tree) each carry a test that flips when
  they land, and an entry in plan 04a's `expected-diffs.toml` (decision 142).

Per row, the seam (plan 03a\'s contract) and the test that fails before the move:

| Row | Seam | Fails first |
|---|---|---|
| 4, 8, 10 | none (plain fixes) | a luaunit test per fix |
| 11 | none (fix class) | the test pinning the new `.typ` text |

The rows of plans 08b and 08c are in their own tables.

## Checklist

- [ ] **Golden and pull (decisions 82 and 83).** This plan starts after 03b, so it pulls like 03b: for each row, land the repo commit, then pull the subtree into q2 (rebase `q2-carry` onto the repo `main` with the row's carry commit dropped, then `cargo xtask pull-pandoc-resources pull --from ~/src/quarto-pandoc-resources --ref <carry tip>`, decision 128) and regenerate `pandoc-request.golden.json` in that q2 commit, last in the row, after its final Lua change. Report the count and one line on each regenerated golden.
- [ ] Re-verify the catalog against the tree after plan 00 (row 13 gone; check the other rows against
  Q1\'s head).
- [ ] Rows 4 and 10: write the upstream fix and a luaunit test. Row 8: the parameter test.
- [ ] Row 11: land the patch unguarded as a fix-class commit and add one entry to `scripts/q1-differential-allowlist.txt` (plan 07.1 creates it; the differential script exits non-zero for any difference not listed there). The entry is `<fixture-path>`, a tab, `*.typ`, a tab and the reason, where `<fixture-path>` is the typst margin-citation-with-citeproc document in the differential harness\'s fixture list (`scripts/q1-differential-fixtures.txt`, paths relative to the repo root; plan 07.1 defines it); if the document is not there, commit it under `scripts/ci/fixtures/` and list it in the same commit. The patch is already in the vendored tree, so a test of the patched text passes today; the test that fails first uses Q1\'s original `typst.lua` as the mutation. The harness is plan 04b\'s margin-citation-with-citeproc Typst fixture (luaunit cannot render Typst) or a repo-side golden of the `.typ` text. The row changes no Rust file, so no snapshot report applies, and q2\'s output is unchanged by definition; the Typst replay in identity mode is the q2 evidence.
- [ ] **Per-row gate for the rows of this plan.** Every row that edits Lua runs the WASM gate (`cd hub-client && npm run build:wasm && npm run test:wasm`) after its q2 pull, because the Lua is embedded in the WASM build (decision 133), and regenerates `pandoc-request.golden.json` in its own commit (`Q2_REGENERATE_GOLDEN=1 cargo nextest run -p quarto-core golden_file`) (each Lua byte change moves `share_tree_version`) and runs its luaunit tests the way plan 01b\'s luaunit item does (`pandoc lua` with `LUA_PATH='tests/unit-lua/?.lua;filters/modules/?.lua;filters/?.lua;;'`; a fresh worker has no Q1 `quarto`; rows 4, 8 and 10). Each row lands on the repo\'s `main`; then `q2-carry` is rebased onto `main` with that row dropped (plan 01a; decision 93), this plan owning any conflict the rebase meets and resolving it as plan 05 does, by re-expressing the carried patch (decision 128), the identity oracle (plan 04a) runs on the carry tip (in q2, after the pull below, because the shim and the profile live in q2 from plan 03b on), q2 pulls with `--from <clone> --ref <carry tip>` (decision 128), and the golden is regenerated last. Render the edited notes with `q2 render --strict` after each tick, and write the row\'s repo `main` SHA and q2 SHA beside its tick, so a stopped session names its last green commit (decision 133). Row 11 carries no `QUARTO-PATCH` marker; step 0 is the diff against `git archive <pin> src/resources/filters` (the README gives the command).
- [ ] Record this plan\'s end state: the repo tip SHA and the q2 SHA on which the identity oracle ran green (the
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

None. Row 10 is settled above (the shared fix).
