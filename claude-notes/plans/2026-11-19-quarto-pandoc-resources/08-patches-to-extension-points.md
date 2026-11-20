---
title: '08 - Turn q2''s patches into extension points'
date: 2026-11-20
description: 'Catalogs every q2 change to the Quarto 1 Lua filters, sorts them by the kind of seam each needs, and proposes a small set of extension points that the shared repo leaves open and q2 fills in.'
status: draft  # Catalog verified 2026-11-20; the mechanism choices are open for the user.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** `quarto-pandoc-resources` (the seams), q2 (the implementations), possibly
`quarto-dev/quarto-cli` (upstreamable pieces)

## Overview

The user\'s direction (2026-11-20): every q2 patch should become something that works unchanged in
Quarto 1 and Quarto 2. The shared repo defines the open points; q2 supplies the implementation. The
design vocabulary is standard: this is dependency inversion (the shared code depends on an
interface it owns, and each host supplies the implementation), expressed as seams in Michael
Feathers\'s sense, plus feature toggles and adapters. The question this plan answers is which of the
patches needs which kind of seam, so that the repo grows as few extension points as possible.

Evidence is marked: verified means a reviewer read the diff against Q1 v1.11.6 (`git archive`) and
the cited code; inferred means deduced.

## Correction: PR 14913 is closed, not merged

The patch inventory called several patches "upstream backports". **PR
[quarto-dev/quarto-cli#14913](https://github.com/quarto-dev/quarto-cli/pull/14913)
(`crossref.numbering: external`) is closed, not merged** (verified with `gh pr view`: closed
2026-10-07, merge commit null). Its author closed it with the comment that "this is going to need a
more comprehensive approach, since q2 needs a few things to work differently, and it only needs to
run part of the Lua filter pipeline". That is this epic. So the eight patches labeled
`QUARTO-PATCH(upstream PR ...#14913)` are q2-carried, not upstream, and they are the first design
target here.

**PR [#15077](https://github.com/quarto-dev/quarto-cli/pull/15077) (docx `fig-alt`) is merged**
(commit `c1800b927`, 2026-10-19) and is in the tags v1.11.7 and later (verified with
`git tag --contains`). That patch disappears when the base moves to any such tag.

## The catalog

Line counts are changed lines against v1.11.6 (verified). Files are under
`resources/pandoc-filters/filters/`.

| # | Patch | Lines | What it does | Kind |
|---|---|---|---|---|
| 1 | `modules/crossref_numbering.lua` (new), `modules/import_all.lua` | 32, 3 | Two predicates: `crossref_present()` (decorate captions with numbers, possibly supplied externally) and `assign_crossref_numbers()` (should Quarto number). | Capability predicate |
| 2 | `customnodes/floatreftarget.lua` (4 sites), `modules/callouts.lua`, `layout/ipynb.lua` (comment only) | 16, 10, 5 | Call `crossref_present()` in place of `param("enable-crossref", true)`. | Capability predicate |
| 3 | `main.lua`: crossref group gate and fail-fast | part of 56 | Gate the group on `assign_crossref_numbers()`; fail fast when external numbering meets a LaTeX or Typst target. | Composition |
| 4 | `crossref/format.lua`, `modules/callouts.lua` (nil guard) | 4, part of 10 | Guard `crossref.startAppendix == nil` and a missing `callout.order`. | Robustness fix |
| 5 | `main.lua` and `crossref/crossref.lua`: shortcode gate | part of 56, 4 | `flags = { "has_shortcodes" }` becomes `{ "q2_lua_shortcodes_disabled" }`, a flag nothing sets; `shortcodes_filter()` still must be called. | Composition plus a hidden side effect |
| 6 | `main.lua`: shim import and splice; `quarto2-shim.lua`, `quarto2-shim-probe.lua` | part of 56; 755, 23 | Imports the wire-format shim and splices `quarto_pandoc_shim_filters` between init and normalize. | Composition |
| 7 | `normalize/astpipeline.lua` | 58 | Replaces Q1\'s `juice` call (`quarto run juice.ts`) with `quarto.config.cli_path()` and `call inline-css`. | Host service |
| 8 | `modules/mediabag.lua`, `quarto-finalize/mediabag.lua`, `quarto-post/typst-brand-yaml.lua` (one hunk) | 21, 2, part of 8 | `typst_root_relative()`: rebase mediabag paths against param `typst-root-dir`; no-op when the param is absent. | Param-gated behavior |
| 9 | `quarto-init/resourcerefs.lua` | 6 | Skip image re-anchoring when param `single-file-book` is set. **`single-file-book` is a parameter Q1 already sets** (read by `quarto-post/book.lua:27`, `quarto-finalize/book-cleanup.lua:6`, `quarto-pre/book-links.lua:5,25`), so this is not neutral for Q1. | Param-gated, but on a Q1 param: Q1-unsafe |
| 10 | `quarto-post/typst-brand-yaml.lua` (other hunk) | part of 8 | Accept a `brand` metadata value that is a plain string as well as Inlines (Q2 serializes it as MetaString). | Robustness fix |
| 11 | `quarto-post/typst.lua` | 47 | Per-occurrence citeproc replacements, so a `Cite` keeps its locator, prefix and suffix. | Behavior change (see below) |
| 12 | `quarto-pre/book-numbering.lua` | 109 | Reads the `quarto-book-item-*` Pandoc attributes instead of `currentFileMetadataState().file`. About 100 of the 109 lines are re-indentation. | Input adapter |
| 13 | `main.lua`, `quarto-post/docx.lua`: `post-render-docx-fixups` | 23, part of 56 | Backport of PR 15077. | Carried backport |

Verified details worth keeping:

- Row 1 and the predicates in row 2 answer one question that Q1 conflated under `enable-crossref`:
  should captions still show numbers, versus should Quarto compute them. The first `QUARTO-PATCH`
  comment in each file says the same.
- Row 5\'s comment says `shortcodes_filter()` must still be called "because it assigns
  `_shortcodes_filter`, which `process_shortcodes()` walks with"
  (`quarto-post/foldcode.lua`). A constructor with a hidden global side effect is why the entry
  cannot simply be left out of a list.
- Row 8\'s helper returns the path unchanged when `typst-root-dir` is absent, so Q1 behavior is
  unchanged by construction.
- Row 11 populates `citeprocInstances` from Pass 0\'s citeproc-processed copy and uses it when
  `use_citeproc` is true. Whether that changes Q1\'s output is not established: Q1 runs citeproc on
  the main document, so the replacements may be identical there, but nobody has shown it.
- Row 12: the comment says q2 still emits the comment markers Q1\'s own channel reads (the
  unpatched `orange-book` Typst extension reads them through `quarto.doc.file_metadata()`), and
  that Q1\'s `file.appendix` field was never set, so Q1\'s appendix branch was dead too. The patch
  does not say why `currentFileMetadataState()` cannot be populated in q2.

## Mechanisms: what each kind needs

1. **Robustness fixes (rows 4, 10).** No mechanism. Upstream them as ordinary fixes; they do not
   change Q1 behavior on valid input. The brand-string case (row 10) has an alternative: normalize
   `brand` to Inlines in the q2 shim, which moves it out of the shared file entirely.
2. **Param-gated additive behavior (row 8; row 9 only with a new parameter).** The pattern is right
   when the parameter is one Q1 never sets, so Q1 is unchanged. Row 8 qualifies. Row 9 does not as
   written: it reuses `single-file-book`, which Q1 sets, so it needs its own q2-only parameter (for
   example one saying that images are already anchored). Upstream with a luaunit test for each
   parameter. These are the cheapest rows. The cost is a growing list of q2-only parameters in the
   shared filters, so the repo README should list every parameter that exists for external hosts
   (a documented contract, see question 3).
3. **Capability predicate (rows 1, 2).** One accessor module, `crossref_numbering`, with Q1\'s
   default meaning. This is the feature-toggle pattern with a single semantic name instead of raw
   parameter reads scattered over the renderers. It already exists and is behavior-neutral for Q1.
   Open: whether the accessor stays a parameter read (`crossref-numbering: external`) or becomes a
   service the host profile registers (below). The PR 14913 text in Q1 is the closest thing to a
   reviewed spec, and the user closed it for being too narrow.
4. **Composition (rows 3, 5, 6).** Which filters run, and where. This is the seam from plan 03:
   the assembly module, selected by `quarto-assembly`. With it, the crossref group gate, the
   fail-fast for TeX, the shortcode exclusion and the shim splice all become lines in q2\'s
   assembly and leave `main.lua`. Two prerequisites in the shared repo: remove the construction
   side effect behind row 5 (make `process_shortcodes()` initialize its walker lazily, so that an
   entry can be absent from the list without breaking `foldcode.lua`), and let the seam reach
   `crossref/crossref.lua`, which builds its own filter list and has its own copy of the row 5
   patch (question 4 of the earlier review).
5. **Host service (row 7).** The shared filter calls an operation the host implements: inline CSS
   into HTML. Q1 implements it by running `juice.ts` through the Quarto CLI; q2 pipes through
   `call inline-css`. The standard form is a small service registry, `_quarto.host`, with a default
   implementation for each service shipped in the shared repo and an override hook for the host.
   The `quarto.config.cli_path()` call in q2\'s version shows the host-specific part is only the
   command line. Open: is one service enough to justify a registry, or does this stay a parameter
   naming the command? The mediabag typst-root rebase (row 8) is also host knowledge, but a
   parameter already carries it.
6. **Input adapter (row 12).** The filter wants "book item type, depth, number, appendix" and
   Q1 supplies it through file metadata. Make the filter read it through one accessor,
   `book_item_info(header)`, whose Q1 implementation is today\'s code and whose q2 implementation
   reads the attributes. That is the adapter pattern; the accessor is the seam. Cheaper
   alternative: have the q2 shim translate the attributes into the file-metadata state the filter
   already reads, which would remove the 109-line patch from the shared file if the state can be
   populated at that point.
7. **Carried backport (row 13).** No design work: it disappears with the base bump.
8. **Behavior change (row 11).** Needs Q1 evidence before it can be upstreamed. If the replacement
   is identical to Q1\'s output on the Q1 typst smoke tests, upstream it. If not, it needs a
   parameter or it belongs in the q2 assembly as an alternative entry.

## The open points the shared repo would expose

Reduced to the minimum, three kinds:

- **Composition:** the assembly module (plan 03, decided design).
- **Services:** an optional `_quarto.host.<name>` registry for operations a host implements, with
  Q1 defaults. Possibly just one service today.
- **Configuration:** documented parameters that default to Q1 behavior.

One further simplification worth considering: let one **host profile** module carry the first two.
`param("quarto-profile")` names a module that returns `{assembly = ..., services = {...}}`; the
loader requires it once, before building the list. That gives the shared repo a single named
extension point for hosts, which is easier to document, version and test than three. This is a
proposal for the user; it extends the "Decided design" in plan 03, which names only the assembly
module.

## Test specification (first)

- [ ] **Neutral for Q1.** For each patch moved into a seam, Q1\'s default assembly and its luaunit
  tests give identical results before and after, and the list resolved from the default assembly
  equals Q1\'s (plan 03 identity test).
- [ ] **Parity for q2.** q2\'s rendered output for the docx, typst, pptx and TeX corpora, and every
  golden and recording, is unchanged by moving a patch into q2\'s overlay (plans 02 and 04 gates).
- [ ] **Each gated parameter has a luaunit test** in the shared repo showing it is a no-op when
  unset (rows 8 and 9).
- [ ] **Each service has a default and a test** that the default runs without a host profile.

## Checklist

- [ ] Verify the catalog still matches the tree after the rebase onto `feature/tex-output` and any
  base-tag decision (the base tag decides whether row 13 exists).
- [ ] For rows 4 and 10 write the upstream fix and a luaunit test; for rows 8 and 9 write the
  parameter tests.
- [ ] Settle questions 1 through 5 below with the user.
- [ ] Implement the seams in the shared repo behind the plan 03 spike; move rows 3, 5 and 6 into
  q2\'s assembly and overlay.
- [ ] Decide rows 7, 11 and 12 once their questions are answered.
- [ ] Reconcile the PR 14913 text: either reopen a replacement upstream PR from the finished design
  or record that Q1 adopts the seams through plan 07.

## Open design questions

1. **Resolved 2026-11-20: one host profile.** A single `quarto-profile` module carries the assembly
   and the services.
2. **Does the `crossref_numbering` accessor stay a parameter read or become a service?** It is the
   one predicate read from many renderers; a service call would make the host the owner of the
   "numbers come from outside" decision.
3. **A documented contract for external hosts.** The list of parameters, services and the assembly
   API version, with a test in q2 that no filter reads an undocumented key. PR 14913 sanctioned
   eight Lua functions (`subrefNumber`, `refPrefix`, `refDelim`, `refHyperlink`,
   `refNumberOption`, `crossrefOption`, `renderEquation`, `nbspString`) that the shim calls as
   globals; they belong in that contract, since q2 depends on them and Q1 may rename them.
4. **Does the seam reach `crossref/crossref.lua`?** It builds a separate chunk and has its own list
   and a copy of the shortcode patch. Standalone consumers (the editor and RStudio) call it with no
   assembly parameter, which must keep working.
5. **Why can the q2 front end not populate the file-metadata state for row 12?** If it can, the
   patch collapses into the shim. If it cannot, record why, because the answer decides adapter
   versus shim.
6. **Row 11 evidence.** Does the per-occurrence citeproc replacement change Q1 typst output?
7. **TeX needs the crossref group, so a per-format assembly may be needed.** The TeX family never
   gets `crossref-numbering: external`, so the whole crossref group runs for latex, pdf and beamer,
   while docx, pptx, odt and gfm skip it (`params.rs:339-353`, `main.lua:749-765`). A single union
   list would not do unless the assembly function itself branches on format, as the crossref gate
   does today. This revisits the earlier "one union list" note.
8. **Resolved 2026-11-20: land the seams in the shared repo and let Q1 adopt them** (plan 07). So
   every patch that lands there must be Q1-safe, which is what the check below enforces.

## Q1-safe check (2026-11-20)

The repo\'s own CI must run Q1\'s default assembly and pass, because the repo is the source for
both hosts (decided: land here, Q1 adopts). That makes "is this patch safe for Q1 as written" the
admission test for every row. Evidence: verified by reading the diffs and grepping the tree for
every reference from shared files to q2-only files, names and parameters. Q1 was not run.

**The answer to the CI question.** The repo\'s CI can run Q1\'s default assembly without any q2
module, with two exceptions. `modules/crossref_numbering.lua` is **not** q2-only: its predicates
equal Q1\'s old `enable-crossref` check when `crossref-numbering` is unset, which Q1 never sets, so
it ships in the repo as a shared module. The only references from shared files to q2-only files are
the shim import (`main.lua:211`) and the shim splice (`main.lua:743`), both replaced by the seam,
and the flag `q2_lua_shortcodes_disabled` (`main.lua:327`, `crossref/crossref.lua:173`).

| Row | Q1-safe as written? | Why |
|---|---|---|
| 1, 2 crossref predicates and call sites | Yes | Equal to Q1\'s check while `crossref-numbering` is unset |
| 3 crossref gate and fail-fast | Yes | `assign_crossref_numbers()` equals `enable-crossref` for Q1; the fail-fast needs `external` |
| 4 nil guards | Yes | Only change behavior when the value was nil, which crashed before |
| 5 shortcode flag | **No** | Renames `has_shortcodes` to a flag nothing sets, so Q1\'s shortcode filter never runs |
| 6 shim import and splice | **No** | `main.lua:211` imports a file that is not in the repo |
| 7 `inline-css` | **No** | `quarto call inline-css` does not exist in Q1; the `pcall` logs an error and returns the HTML unprocessed, so Q1 typst loses its `juice` step |
| 8 mediabag typst root | Yes | Returns the path unchanged when `typst-root-dir` is absent |
| 9 `resourcerefs` | **No** | Keys on `single-file-book`, which Q1 sets |
| 10 brand string | Yes | Adds a case; the Inlines case is unchanged |
| 11 per-occurrence citeproc | Unknown | Needs Q1 typst evidence |
| 12 `book-numbering` | **No** | Replaces the file-metadata read with `quarto-book-item-*` attributes that Q1 never stamps, so part, appendix and unnumbered-chapter handling stop working in Q1 |
| 13 docx fixups | Yes | Upstream code (PR 15077, in v1.11.7 and later) |

**Consequence for the design.** Five rows need a seam (rows 5, 6, 7, 9 and 12) and one (row 11)
needs evidence first. The seams differ: the shim (row 6) and the shortcode exclusion (row 5) need
the assembly; `inline-css` (row 7) needs
a host service with the `juice` default kept; `resourcerefs` (row 9) needs a new q2-only parameter;
`book-numbering` (row 12) needs the accessor, with Q1\'s file-metadata read as the default and a
q2 implementation of the attributes; row 11 needs evidence. Seven rows need no mechanism and go in
as plain commits. That is the full list of extension points the repo must define: the profile
module (assembly plus services), one service (`inline-css`), one accessor (`book_item_info`), and
one parameter.
