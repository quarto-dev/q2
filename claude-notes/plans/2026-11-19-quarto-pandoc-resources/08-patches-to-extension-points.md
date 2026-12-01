---
title: '08 - Turn q2''s patches into extension points'
date: 2026-11-20
date-modified: 2026-11-24
description: 'Catalogs every q2 change to the Quarto 1 Lua filters and template partials, checks each against Quarto 1, and assigns the seam it needs: plain commits, the host profile''s assembly, a mode, a service, a declared Q1 change, or a revert. The shared repo leaves the points open and q2 fills them in.'
status: draft  # Rewritten 2026-11-20 with the settled dispositions: row 11 unguarded, row 12 reverts with a Rust stopgap, row 13 gone at Q1's head, row 14 a shared partial with a conditional include.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** `quarto-pandoc-resources` (the seams and the safe fixes), q2 (the profile and `filter-host`)
**Runs:** after plan 03, which defines the profile, modes and services this plan uses

## Overview

The user\'s direction (2026-11-20): every q2 patch should become something that works unchanged in
Quarto 1 and Quarto 2. The seams land in the shared repo and Q1 takes them (epic decision 11), so a
patch can land there only if it is safe for Q1 as written, or it is a declared, allow-listed Q1 change
(plan 07). The shared repo defines open points; q2 fills them in through its profile. This is dependency
inversion: the shared code depends on an interface it owns, and each host supplies the implementation.

Evidence is marked: verified means a reviewer read the diff against Q1 (`git archive` or a real Q1
dev build) and the cited code; inferred means deduced. The catalog is against v1.11.6; plan 00 refreshes
the tree to Q1\'s head and re-checks it.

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
| 2 | `customnodes/floatreftarget.lua` (4 sites), `modules/callouts.lua`, `layout/ipynb.lua` (comment only) | 16, 10, 5 | Call `crossref_present()` in place of `param("enable-crossref", true)`. | Yes | Read the mode through the one accessor |
| 3 | `main.lua`: crossref group gate and fail-fast | part of 56 | Gate the group on `assign_crossref_numbers()`; fail fast when `external` meets LaTeX or Typst. | Yes (`enable-crossref` equals the old gate; the fail-fast needs `external`) | The shared default assembly keeps the gate (no-profile list equals Q1\'s); q2\'s profile omits the group for external numbering; guard becomes an assertion in the profile |
| 4 | `crossref/format.lua`, `modules/callouts.lua` (nil guard) | 4, part of 10 | Guard `crossref.startAppendix == nil` and a missing `callout.order`. | Yes: only changes values that crashed before | Plain upstream fix |
| 5 | `main.lua`, `crossref/crossref.lua`: shortcode flag | part of 56, 4 | `flags = { "has_shortcodes" }` becomes `{ "q2_lua_shortcodes_disabled" }`, a flag nothing sets; `shortcodes_filter()` still called. | **No:** Q1\'s shortcode filter would never run | Make `process_shortcodes` lazy; the profile omits `pre-shortcodes-filter`; revert both patches |
| 6 | `main.lua`: shim import and splice; `quarto2-shim.lua`, `quarto2-shim-probe.lua` | part of 56; 755, 23 | Imports the shim and splices `quarto_pandoc_shim_filters` between init and normalize. | **No:** imports a file not in the repo | `filter-host`; the profile registers the shim and places it |
| 7 | `normalize/astpipeline.lua` | 58 | Replaces Q1\'s `juice` call (`quarto run juice.ts`) with `quarto.config.cli_path()` and `call inline-css`. | **No:** `quarto call inline-css` does not exist in Q1; the `pcall` logs an error and returns the HTML unprocessed, so Q1 typst loses its `juice` step | `inline_css` service with `juice` as the default |
| 8 | `modules/mediabag.lua`, `quarto-finalize/mediabag.lua`, `quarto-post/typst-brand-yaml.lua` (one hunk) | 21, 2, part of 8 | `typst_root_relative()`: rebase mediabag paths against param `typst-root-dir`; no-op when absent. | Yes | Plain upstream, with a luaunit test; stays an ordinary parameter |
| 9 | `quarto-init/resourcerefs.lua` | 6 | Skip image re-anchoring when param `single-file-book` is set. | **No:** `single-file-book` is a Q1 parameter (`quarto-post/book.lua:27`, `quarto-finalize/book-cleanup.lua:6`, `quarto-pre/book-links.lua:5,25`) | `resourceRefs()` is split into `resource_refs_image` and `resource_refs_raw` (plan 05, decision 37); the profile omits `resource_refs_image` when `single-file-book` is set and lists `resource_refs_raw`; revert the patch |
| 10 | `quarto-post/typst-brand-yaml.lua` (other hunk) | part of 8 | Accept a `brand` metadata value that is a plain string as well as Inlines (q2 serializes MetaString). | Yes: adds a case | Plain upstream fix in the shared filter (settled below) |
| 11 | `quarto-post/typst.lua` | 47 | Per-occurrence citeproc replacements, so a `Cite` keeps its locator, prefix and suffix. | **No, at the byte level** (verified by experiment, see "Evidence"): 4 of 20 Q1 Typst documents differ, only in `\(` versus `(`; the PDF text is identical | **Lands unguarded.** The `.typ` text difference goes on plan 07\'s allow-list; no mode |
| 12 | `quarto-pre/book-numbering.lua` | 109 | Reads the `quarto-book-item-*` Pandoc attributes instead of `currentFileMetadataState().file`; about 100 of the 109 lines are re-indentation. | **No** as written: Q1 never stamps those attributes | **Revert**, with a Rust epub appendix stamp as a stopgap (design 5); no seam |
| 13 | `main.lua`, `quarto-post/docx.lua`: `post-render-docx-fixups` | 23, part of 56 | Backport of PR 15077. | Yes: upstream code. Verified: v1.11.7\'s `render_docx_fixups()` is byte-identical to the backport (only the `QUARTO-PATCH` comment lines differ) | **Gone at Q1\'s head** (plan 00 drops it) |
| 14 | `formats/typst/pandoc/quarto/editorial-marks.typ` (new, 71 lines), `definitions.typ` (3 lines, `QUARTO2-PATCH (GH #1102)`) | new file, 3 | Appends a `$editorial-marks.typ()$` partial call to `definitions.typ`. Found 2026-11-20; the earlier catalog counted only `filters/`. | **No:** Q1 has neither the partial nor the call, and a missing partial is a hard pandoc error (exit code 97, verified) | **Shared partial plus a conditional include** (design 7) |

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
  `currentFileMetadataState()` cannot be populated in q2; it can (design 5).

## The designs

Seven kinds of patch, five mechanisms. The profile and its fields are in
[plan 03](03-registry-and-assembly.md).

1. **Plain commits (rows 4, 8, 10).** No mechanism. Upstream as ordinary fixes with a luaunit
   test for each parameter: row 8 is behind a parameter Q1 never sets (`typst-root-dir`) and returns
   the path unchanged when it is absent. Row 10 is the shared fix, which only adds a case Q1\'s reader
   never produces (inferred) and so is Q1-safe. Keep the carried guard, `pandoc.utils.type(meta.brand) == 'string'`,
   with a luaunit case. The earlier idea of writing "not a table" is wrong: `pandoc.utils.type(meta.brand)` is
   `Inlines`, `string`, `table` (a Map), `List`, `Blocks` or `boolean` (for `brand: true`), verified 2026-11-30,
   and "not a table" would also accept `brand: true`, which Q1 rejects today. The root cause is
   general: q2\'s JSON writer emits a YAML string scalar as `MetaString` (`pampa/src/writers/json.rs:1682`)
   where Q1\'s pandoc YAML reader yields `MetaInlines`, and 29 sites in the filters test `== 'Inlines'`;
   only `brand` has been seen to bite. Record that difference in `CONTRACT.md` under "what the host
   supplies", so the next key that bites has a documented home (a shim `Meta` handler for that key; the
   shim has no `Meta` handler today). A global Rust-side normalization is rejected: it changes the
   recorded request JSON and the four recorded-request goldens.
2. **The `crossref_numbering` mode (rows 1, 2, 3).** One tri-state, `internal` (Q1\'s default,
   derived from `enable-crossref`), `external`, `off`. The predicates are derived views:
   `assign_crossref_numbers()` is `internal`, `crossref_present()` is anything but `off`. The shared
   renderers (`floatreftarget.lua`, `callouts.lua`) read one accessor instead of a parameter. q2\'s
   profile derives the mode from the q2-private `crossref-numbering` parameter that Rust already
   emits and includes or excludes the crossref group in its assembly. The fail-fast guard leaves
   `main.lua`; Q1 users never see `crossref-numbering: external`, so the closed PR\'s schema entry
   and its eight "sanctioned" globals (`subrefNumber`, `refPrefix`, `refDelim`, `refHyperlink`,
   `refNumberOption`, `crossrefOption`, `renderEquation`, `nbspString`) become q2-private profile
   details, listed in the contract (plan 03). Only seven of the eight have guarded arities
   (`pandoc_shim.rs:2348-2356`); `renderEquation` (arity 4, `quarto2-shim.lua:613`) is unguarded, a gap
   the contract work closes. A mode is data, not a function: the shared code owns the meaning, the loader
   validates it, and it can be recorded in the trace. If mixed numbering per kind is ever needed
   (subfloats), the mode can hold a table keyed by kind without becoming a service (inferred).
3. **Composition through the assembly (rows 5, 6, 9).** Whole-step skips are the profile\'s
   assembly: omit `pre-shortcodes-filter`, register and place the shim, omit the `resource_refs_image` member when `ctx.param("single-file-book")` is set, as the patch does (not the whole `resource_refs` member: that would also drop raw-HTML re-anchoring, decision 37). Row 5 first needs a Q1-neutral refactor: `process_shortcodes` builds the filter lazily
   (`_shortcodes_filter = _shortcodes_filter or shortcodes_filter()`), so an entry can be absent
   without breaking `foldcode.lua` (inferred neutral; spike item). At the carried baseline the entry can
   never run, because its flag is never set, so plan 04 records `reach: none` for it and checks it with a
   luaunit test; after this row the profile simply omits it. Row 9 needs plan 05\'s declarative bundles.
4. **A service (row 7).** `inline_css`: the shared filter calls an operation the host implements.
   The shared repo ships `juice` as the default; q2\'s profile supplies the `call inline-css`
   implementation. The host-specific part is only the command line. Once it is a service, the
   `quarto-cli-path` parameter has no other filter consumer (verified: only `astpipeline.lua:53-58`),
   so the shared filter stops reading it. q2\'s `inline_css` implementation in the profile still needs the q2
   binary\'s path, which only Rust knows, so Rust keeps emitting `quarto-cli-path` and the profile reads it
   (`params.rs:407`; the tests at `pandoc_request_typst.rs:233` and `pandoc_request_prepare.rs:357` that assert the
   key stay as they are).
5. **Row 12: revert, no seam.** The options were an accessor `book_item_info(header)`, a member
   replacement, or shim translation. The deciding fact: q2 **can** populate
   `currentFileMetadataState()` (verified). `crates/quarto-core/src/project/book/merge.rs:115`
   (`marker_blocks`, called from about lines 105-110) already emits Q1\'s exact comment markers;
   `file_metadata()` is member 1 of the same `pre-combined-figures-theorems-etc` bundle as
   `book_numbering` (`main.lua:406,408`); and q2 already relies on it (`resolve_book_file_targets` runs
   with `single-file-book`, and `links.rs` tracks the file positionally from the markers). The attribute
   route was chosen to avoid "scanning backward through preceding markers" (`merge.rs:138-141`) and
   because the Lua tests used no markers. The only real difference is the epub appendix mark: q2 types
   appendix chapters "chapter" and the divider "appendix" (`merge.rs:32-37`), and Q1\'s epub rule never
   fires. **That is a wrong-table bug in Q1** (verified 2026-11-20 with a real Q1 build): Q1 keeps a
   positional flag, `fileMetadataState.appendix`, which `common/filemetadata.lua` sets when it parses the
   item typed `"appendix"`, but the rule reads `file.appendix` (the per-item JSON) instead of
   `currentFileMetadataState().appendix`. A one-line Lua change fixes it with no TypeScript change: 0
   `epub:type="appendix"` marks before, exactly one after, on a minimal book. It is filed as
   [quarto-cli#15408](https://github.com/quarto-dev/quarto-cli/issues/15408); see the epic\'s Q1 bug
   ledger. **Two stages:** (1) now, revert the patch and have the Rust merge stamp
   `epub:type="appendix"` on appendix-chapter H1s for epub targets, so q2\'s epub output is unchanged;
   (2) when the one-line fix lands in the repo (a fix-class commit after the identity gate, on plan 07\'s
   allow-list), q2 gets the mark from the shared Lua, because q2\'s merge already emits the divider typed
   `"appendix"` and the positional flag flips on it (inferred; needs the book fixture), and the Rust stamp
   is dropped. Stage 1 needs a q2 book fixture (typst and epub) with the Lua reverted; expect Typst
   and epub unchanged (not run).
6. **Row 11: unguarded.** The difference is cosmetic: Typst renders `\(` as a plain `(`, and the
   `pdftotext` output of the four differing documents is identical (reported by the experiment\'s agent,
   not re-checked). So the patch lands in the shared file as it is, with no mode, as a fix-class commit
   with a test that pins the new `.typ` text, and Q1\'s Typst `.typ` text changes only for documents with
   margin citations under citeproc: the patched code runs only when `marginCitations()` and
   `cite_method() == 'citeproc'` (`typst.lua:47`); a `citeproc: true` document without
   `citation-location: margin` rendered identically, and with margin citations only `\(` became `(`
   (verified 2026-11-30). Plan 07\'s allow-list carries it ("margin citations with citeproc, Typst: `\(` becomes
   `(` in `.typ` text; PDF unchanged"). The candidate mode `citation_rendering` is dropped.
7. **Row 14 (the Typst editorial marks): a shared partial with a conditional include.** Facts
   (verified 2026-11-20): `editorial-marks.typ` defines eight Typst functions (`quarto-insert`,
   `-delete`, `-highlight`, `-edit-comment` and their `-block` variants). Only q2\'s Rust
   `EditorialMarksTypstTransform` calls them, for q2-only `[++ ]`, `[-- ]`, `[!! ]` and `[>> ]` syntax
   (GH #1102, commit `bab2b1bc1`, by Carlos Scheidegger), so nothing in Q1 emits a call. An
   unconditional include is behavior-inert for Q1 but **not byte-neutral**: pandoc inlines the partial
   into every Typst document, so every Q1 `.typ` output would gain 71 lines. Verified with pandoc 3.13: a
   partial named in a false `$if(var)$` branch is still resolved at template-compile time (a missing file
   is an error even when the branch is not taken), but with the file present and the variable unset the
   output contains no trace of it. So the repo ships the partial and `definitions.typ` carries
   `$if(editorial-marks)$$editorial-marks.typ()$$endif$`, **glued to the last directive of the file**
   (`...$endif$$if(editorial-marks)$$editorial-marks.typ()$$endif$` and then the final newline). On its own lines
   the guard adds a blank line at the end of `definitions.typ` and another further down in every Q1 `.typ` output
   (verified in round 4: all 10 Typst renders of the differential changed); glued, Q1\'s Typst output is
   byte-identical (verified, 10 of 10). q2 sets the variable on every Typst render
   through a metadata hook (the mechanism `pandoc_target/tex.rs` already uses for `pdfstandard`, and
   `hooks.rs` for `css`; verified present, not yet written). The name is `editorial-marks`, not
   `quarto-editorial-marks`: templates here do not prefix variables, and the name is unlikely to
   collide. Always-on keeps q2\'s output unchanged; setting it only when the transform emitted a mark
   would shrink most Typst outputs by 71 lines but change the Typst snapshots that embed the template
   (for example `book_refactor_guard`), so that is separate work. Q1 never sets the variable, so its
   output is unchanged given the Q1 change below. The partial does not ship "unused" in an unpatched Q1: Q1 stages
   only the seven partials in `format-typst.ts:134-142`, and the `definitions.typ` reference makes pandoc look for
   an eighth at parse time (verified 2026-11-30 with pandoc 3.13: exit 97, "Could not find data file
   'templates/editorial-marks.typ'", with the variable unset). **Ruled 2026-11-30 (option B):** the Q1 adoption
   change (07b) adds `"editorial-marks.typ"` to that list. The alternative, inlining the 71-line body into
   `definitions.typ` behind `$if(editorial-marks)$` (verified byte-identical for Q1 and q2 when the closing
   `$endif$` follows the last `}` on the same line), was declined, to keep the partial separate. Round 4 answered
   the two checks this row carried: the glued guard emits zero bytes for Q1, and `typst-gather.toml` discovery and
   `tools/copy-typst-partials.ts` tolerate the extra partial, so the `format-typst.ts` list is the only Q1 change
   (plan 07a, step 7). One check remains: q2\'s Typst output with `editorial-marks` set must equal today\'s carried
   form, which puts `$editorial-marks.typ()$` on its own line (`definitions.typ:259-260`); compare q2\'s Typst recordings and snapshots after the change (not run). The replay oracle runs it: with the
   guarded template swapped in and `--metadata editorial-marks=true` added (plan 04), the 6 Typst recordings must
   replay byte-identical to `reference/`; without the flag they lose the 71 lines, which is the check\'s negative
   control. This
   makes `editorial-marks.typ` one of the repo-only files inside a mirrored tree (epic decision 2, amended
   2026-11-24 to a list).

Image anchoring is not a mode: with declarative bundles the profile omits the member, and q2\'s
profile may read Q1\'s `single-file-book` freely because Q1 never runs q2\'s profile.

## Test specification (first)

- [ ] **Neutral for Q1.** For each patch moved into a seam, Q1\'s default list and its luaunit tests
  give identical results before and after, and the list resolved without a profile equals Q1\'s
  (plan 03 identity test); the output side is proved in plan 07a.
- [ ] **Parity for q2.** q2\'s output for the docx, pptx, epub, typst, gfm, odt and TeX corpora is
  unchanged by each move, by the replay oracle in identity mode (plan 04), and every golden passes. The
  recorded-request tests need care (round-2 review, verified by reading; the test names and lines are to be
  re-checked): row 14 rewrites a line of `definitions.typ`, and the typst recorded-request test
  (`typst_request_matches_the_recorded_native_run`, `pandoc_request_prepare.rs`) compares the live staged
  template bytes with the recording\'s `pandoc-typst-template/`, so it would fail. At that step the test
  swaps the compared template directory, the way plan 04\'s replay swaps the share tree with `--share-dir`;
  recapturing the recording would break the baseline freeze (decision 16). Separately,
  `pandoc-request.golden.json` regenerates in plans 05, 03 and 08, because every filter byte change moves
  `share_tree_version`; only plan 00 lists that, so each of these steps regenerates it in its own commit.
- [ ] **Each parameter and mode has a luaunit test** showing it is a no-op or Q1\'s behavior when
  unset (rows 8, 1 to 3).
- [ ] **Each service has a default and a test** that the default runs without a profile (row 7).
- [ ] **A repo CI test that Q1\'s default list never references a q2-only name** (the grep from the
  Q1-safe check, made permanent).
- [ ] **Fix-class commits** (row 11, and the epub fix once it lands) each carry a test that flips when
  they land, and an expected-diff entry for the oracle.

Per row, the seam (plan 03\'s contract) and the test that fails before the move:

| Row | Seam | Fails first |
|---|---|---|
| 1 to 3 | `crossref_numbering` mode; q2\'s assembly omits the group | luaunit no-op-when-unset test; plan 03\'s profile-assertion test |
| 4, 8, 10 | none (plain fixes) | a luaunit test per fix |
| 5 | assembly omission after the lazy refactor | the loader test that omits `pre-shortcodes-filter` and calls `process_shortcodes` |
| 6 | `shim` segment through `register` (plan 03 does the move) | plan 03\'s shim-placement and q2 identity tests |
| 7 | `inline_css` service | the default-runs-without-profile test |
| 9 | member omission (plan 05\'s split) | plan 04\'s single-file-book fixture |
| 11 | none (fix class) | the test pinning the new `.typ` text |
| 12 | none (revert plus a Rust stamp) | the `merge.rs` unit test and the book fixture |
| 14 | shared partial plus a host-set variable (`CONTRACT.md`, decision 52) | the Typst replay with and without `editorial-marks` |

## Checklist

- [ ] Re-verify the catalog against the tree after plan 00 (row 13 gone; check the other rows against
  Q1\'s head).
- [ ] Rows 4 and 10: write the upstream fix and a luaunit test. Row 8: the parameter test.
- [ ] Row 5: write the lazy `process_shortcodes` refactor in `customnodes/shortcodes.lua` (the file-local `_shortcodes_filter` at lines 203-206, set at line 380) with a Q1 test, then revert both patches (the second is the `crossref/crossref.lua:169-172` chunk; grep first that q2 never reaches it). The row cannot start before plan 03\'s loader lands: the test uses its loader harness. The test that
  fails first: a loader test whose profile list omits `pre-shortcodes-filter` and runs a `foldcode.lua` path that
  calls `process_shortcodes` (today `_shortcodes_filter` is nil there, `shortcodes.lua:204, 380`).
- [ ] Rows 1 to 3 (plan 03 already defines `modes.crossref_numbering` and the `_quarto.host.mode(name)` accessor; this item changes only the callers): `modules/crossref_numbering.lua` reads `_quarto.host.mode("crossref_numbering")` instead of `param("enable-crossref")` in `crossref_present()` and `assign_crossref_numbers()`; the four `floatreftarget.lua` sites and `callouts.lua:28` already call `crossref_present()` and need no change; the `main.lua` gate (about line 234) and the fail-fast hunks (about lines 749 and 765) revert, and a profile assertion replaces the guard. The test that fails first sets `enable-crossref` true with the mode `off` and asserts `crossref_present()` is false (a no-op-when-unset test passes today, because the patches are already in the tree); then the truth table of mode (off, external, internal) by `enable-crossref` (set, unset), and plan 03\'s profile-assertion test.
- [ ] Row 6: plan 03 moves the shim (its checklist, "Write q2\'s profile and move the shim"); here only confirm that
  plan 03\'s shim-placement and q2 identity tests pass.
- [ ] Row 9, in one commit after plans 05 and 03, in two steps: (i) revert the guard in `filters/quarto-init/resourcerefs.lua` (`if param("single-file-book", false) then return el end` in the Image handler, which plan 05 turns into the member `resource_refs_image`); plan 04\'s single-file-book fixture then shows double anchoring (red; with the guard present it cannot fail); (ii) add the conditional `resource_refs_image` omission to q2\'s profile in `filter-host` (green).
- [ ] Rows 5 and 9: append their ledger rows (`crates/quarto-core/filter-host/ledger.jsonl`) for the names q2\'s profile omits (row
  9\'s with `when = { param = "single-file-book" }`, decision 65), regenerate `excluded` and run the drift and classification tests.
- [ ] Row 7: write the service with the `juice` default, then q2\'s implementation, which reads `quarto.config.cli_path()` (as `astpipeline.lua` does today; `init.lua` fills it from the same `quarto-cli-path` blob key, so one accessor, not two); Rust keeps emitting the key. The default-runs-without-profile test can only assert a stubbed `pandoc.pipe` / `io` call path (the shared repo\'s CI has no `quarto` binary to run `juice.ts`); the real evidence is the 07a differential with raw-HTML Typst documents.
- [ ] Row 12: revert the patch and add the epub appendix stamp in the Rust merge, with a unit test in
  `project/book/merge.rs`; verify with plan 04\'s book fixture (typst and epub). Drop the stamp when the fix for quarto-cli#15408 reaches the repo.
- [ ] Row 11: land the patch unguarded as a fix-class commit and add the allow-list entry to plan 07. The patch is already in the vendored tree, so a test of the patched text passes today; the test that fails first uses Q1\'s original `typst.lua` as the mutation. The harness is plan 04\'s margin-citation-with-citeproc Typst fixture (luaunit cannot render Typst) or a repo-side golden of the `.typ` text. The row changes no Rust file, so no snapshot report applies, and q2\'s output is unchanged by definition; the Typst replay in identity mode is the q2 evidence.
- [ ] Row 14: add the shared partial and the conditional include, the q2 metadata hook (in `crates/quarto-core/src/pandoc_target/typst.rs`, setting `editorial-marks: true`; the recorded Typst request in `pandoc_request_prepare.rs` moves as well as the template bytes, so regenerate its golden), and the byte-diff
  check of Q1 Typst output with the one-line `format-typst.ts` partial-list addition applied (plus a negative
  control: without it the Q1 Typst render must fail, so the check cannot pass vacuously).
- [ ] **Per-row gate.** Every row that edits Lua regenerates `pandoc-request.golden.json` in its own commit (each Lua byte change moves `share_tree_version`) and runs its luaunit tests (`LUA_PATH=... quarto run tests/unit-lua/<file>.test.lua`; rows 4, 8 and 10). Rows that touch Rust (12 and 14) run `cargo clippy -p quarto-core -p xtask --all-targets -- -D warnings`, `cargo nextest run -p quarto-core -E 'binary(integration) & test(<module>::)'` (new tests go in `tests/integration/<name>.rs`, registered alphabetized in `main.rs`; `.claude/rules/integration-tests.md`) and the Windows cross-check `cargo clippy -p quarto-core -p xtask --all-targets --target x86_64-pc-windows-msvc -- -D warnings`, and report the count and list of changed snapshots with one line on each (AGENTS.md). Row 14 also runs its `(not run)` blank-line check on the glued `$endif$$if(editorial-marks)$` form first, before claiming the Typst replay is identical. Rows 12 and 14 are user-visible, so each records an end-to-end `cargo run --bin q2 -- render` with the exact invocation, a snippet and a note that the output was inspected (row 12: a book `--to epub`, then `unzip -p <epub>` piped to `grep 'epub:type="appendix"'`; row 14: a `.qmd` with a `[++ x ++]` mark `--to typst`, grep the `.typ` for the mark\'s markup). Render the edited notes with `q2 render --strict` after each tick. Rows 7, 9 and 11 carry no `QUARTO-PATCH` marker; step 0 of each is the diff against `git archive <pin> src/resources/filters` (the README gives the command).
- [ ] **Gate 5 (decision 61).** After the last item of this plan, run `cargo xtask verify` (with the WASM leg) on the
  development branch and record `git rev-parse HEAD` (q2) and the repo tip SHA in this plan. Gate 5 is in no other
  plan\'s checklist, and plan 07a follows it.
- [ ] **Q1 differential (ruled 2026-11-30, decision 40).** When this plan is done, re-run the 07a-0 differential
  (`scripts/q1-differential`: a real Q1 dev tree, before and after, typst, docx, latex, html, epub, pptx and gfm
  plus a book), widened to revealjs, JATS and one extension, and record the result in this plan; every
  difference is on the allow-list. About a minute per tree. It is the only check that can see construction-order
  and key-order dependence, which the replay corpus cannot.
- [ ] Reconcile PR 14913: record that Q1 gets the seams through plan 07; any upstream PR is the user\'s
  to open from the finished design.

## Evidence that each Q1-neutral refactor is neutral

- **Luaunit gives almost no evidence** (verified): `tests/unit-lua` has four files (`path`,
  `mediabag`, `quarto-version-repr`, `typst-css`); none touches `main.lua`, shortcodes, book
  numbering or crossref. Run each as `LUA_PATH="tests/unit-lua/?.lua;src/resources/filters/modules/?.lua;;"
  quarto run tests/unit-lua/<f>.test.lua`.
- **Smoke documents** (heuristic count, not run through Deno; at v1.11.6; at Q1\'s head round 4 counted 1,614
  `.qmd` files, 1,266 without an engine marker, by a different heuristic): about 1126 of 1487 `smoke-all` documents
  carry no engine marker (`{r}`, `{python}`, `{julia}`, `engine:`). By declared format: typst 304,
  docx 22, pptx 6, epub 2, latex 64, pdf 87, beamer 6, gfm 13, revealjs 110. Many need extensions or
  brand files.
- **Environment recipe that works** (verified; two variants, see plan 07\'s notes on the cache): Deno 2.9, typst 0.14.2 and a built Q1 in dev mode.
  `QUARTO_SHARE_PATH` works only when it points at `<root>/src/resources` (the dev configuration
  derives `<root>/src`; a first try failed reading `.../src/import_map.json`). Build fake roots
  `root-base/src` and `root-patched/src` of symlinks to every `src/*` except a copied `resources`.
  The dev build used here was a worktree at v1.11.6 minus 36 commits plus two Typst commits; its
  `src/resources/filters` differs from v1.11.6 in two files only (`leveloneanalysis.lua` and
  `dashboard.lua`). Plan 07a reuses this recipe. **Head variant** (verified 2026-11-24; the dev tree
  above cannot test head\'s code by overlaying only `resources`): archive `src configuration
  version.txt` of the Q1 head commit into a fake root and wire the dev tree\'s wrapper, `deno_cache` and
  `tools` into it; the steps and environment variables are in plan 07, "What the 2026-11-24 review
  verified".
- **Method for every seam:** a before/after differential render in Q1 (`SOURCE_DATE_EPOCH` for docx
  and pptx; byte-compare `.typ`, `.tex` and zips; normalize epub). Docx and pptx also leak the absolute share
  root: callout icons put `<root>/src/resources/formats/docx/note.png` into `pic:cNvPr descr` (verified in real Q1
  renders and in q2 recordings), so give both roots the same path (swap directories in place) or normalize the
  root path before comparing; a replay under a different recording name differs for the same reason. Lazy shortcode filter: shortcode
  documents in every format including a `foldcode` document. Accessor and service seams: Typst documents
  with raw HTML tables (the `juice` path), book documents and crossref documents. Mode derivation:
  `enable-crossref` set and unset, asserting `assign_crossref_numbers()` equals the old gate.
- **Row 11 experiment (run, 2026-11-20).** Base was a copy of the dev build\'s `src/resources`;
  patched was the same plus q2\'s `quarto-post/typst.lua`. Inputs: 20 flat `.qmd` files from
  `tests/docs/smoke-all/typst/` (`margin-layout/citation-*.qmd`, `typst-citeproc.qmd`,
  `typst-no-citeproc.qmd`, `suppress-bibliography.qmd`, `typst-bibliography-leading-dot.qmd`) with
  their `.bib` files. Command per document and variant: `QUARTO_SHARE_PATH=<root-v>/src/resources
  quarto render <f>.qmd --to typst -M keep-typ:true --no-clean` (about 45 seconds per variant, all
  exit code 0). The base is deterministic on rerun (`cmp` equal), and the diffs appear only in the
  patched run, so the override took effect. **Result: 16 identical, 4 different**
  (`citation-margin-citeproc`, `-elaborate-citeproc`, `-locator-citeproc`, `-prefix-suffix-citeproc`),
  and the only difference is `native system \(Borges 1941)#note(...` in the base against
  `native system (Borges 1941)#note(...` in the patched output. I re-ran the comparison of the saved
  outputs (4 differ, 16 same, and the first diff shows exactly that). The agent reports that `pdftotext`
  of both PDFs is identical for all four (not re-checked) and that the smoke regexes still match. Cause
  (inferred): Q1 runs citeproc on the main document after the filters, so the base keeps a `Cite`
  node whose parenthesis pandoc escapes, while the patch inserts already-rendered inlines.
  **Verdict: not byte-neutral in Q1, PDF-text neutral on this corpus.**
- **Row 12 and the epub repro (run, 2026-11-20).** A minimal book (`index.qmd`, `intro.qmd`,
  `appendix-a.qmd`) rendered to epub with the same recipe: 0 `epub:type="appendix"` marks as shipped;
  with line 111 of `quarto-pre/book-numbering.lua` changed to read
  `currentFileMetadataState().appendix`, exactly one, on `<section id="extra-material" ...>`.

## Open design questions

None. Row 10 is settled above (the shared fix).
