---
title: 'Format extensions: resolve, apply, validate and preview (extensions epic, Phase 5a)'
date: 2026-06-22
date-modified: 2026-12-22
description: 'Makes format extensions, which layer a bundle from an extension''s `contributes.formats` onto a known base format such as `pdf` or `typst`, work the way Quarto 1 does from resolution through preview and download.'
status: done  # All 33 plans landed on feature/format-extensions; closed by plan 9.2 on 2026-12-22. The recorded browser check of the live Typst preview (plans 6.3, 6.4) is the owner's and was not done; the epic is done only if Gordon accepts that.
---

**Part of:** the extensions epic (`claude-notes/plans/2026-03-16-extensions-grand-plan.md`,
Phase 5a).
**Distinct from:** Phase 5 (custom writers), see "Not custom writers" below.
**Plans:** [2026-12-21-format-extensions-epic/](2026-12-21-format-extensions-epic/index.md)
(33 plans in 9 blocks, with their dependencies and the order in which plans that share
files should land).
**Integration branch:** `feature/format-extensions`, which already contains PR #1591
(`typst-ext-preview-main`, by `112345brian`): the epic owns that stack, and #1591 is dealt
with when the epic merges (see plan 9.2).
**Related strands:** `bd-zgj7nfuv` (early resolution ignores extension settings),
`bd-ptb0v2lk` (`format-resources` is inert), `bd-mamqirfz` (the singular
`contributes.format` alias), `bd-pdskhcnk` (`quarto.doc.cite_method`) and `bd-3z5bubrf`
(`quarto-required`) are closed. `bd-w1leh7ox` (download extension formats from the menu,
q2-only) stays open, out of this epic.
**Follow-on:** reveal.js plugins from extensions, in
[2026-12-22-revealjs-extension-plugins.md](2026-12-22-revealjs-extension-plugins.md) (Phase 6 of
the extensions grand plan).

This document is the **outline**. Until 2026-12-21 it was a single 1,949-line plan that
held the Quarto 1 reference, the gap analysis, every phase checklist and the record of seven
reviews. The detail is now in the plans, each of which is self-contained (its Q1 evidence,
file and line citations, decision labels and tests). The last full version of this document
is in git: `git show d57d4483e:claude-notes/plans/2026-06-22-format-extensions.md`, or find
the commit with `git log -- claude-notes/plans/2026-06-22-format-extensions.md`.

## Overview

A **format extension** is the most common Quarto 1 extension type: the
`_extension.yml` `contributes: formats:` mechanism, keyed by a **known base
format** (`html`, `pdf`, `typst`, `revealjs`, and so on). It layers
configuration onto that base: metadata defaults, per-format filters,
shortcodes, `template-partials`, `format-resources`, and SCSS or theme. The
canonical examples are journal templates (ACM, AGU, JSS, Elsevier) and
presentation themes.

It does **not** define a new Pandoc output target. `acm-pdf` still renders as
`pdf`; the `acm` extension layers its bundle over the `pdf` base.

This feature was never completed, but most of it works, because the format
string parses to a known base plus an extension name and the extension's
bundle arrives as one metadata layer. The epic collects the places that look
at the format outside that merge and still ignore the extension, and closes
them one by one.

### Not custom writers

A **custom writer** (grand-plan Phase 5) is a Pandoc `.lua` writer that
*defines a new output target*, detected by the format key ending in `.lua`.
It is a separate, rarer mechanism, and the two are orthogonal: a format
extension may also carry a custom writer (Q1 puts `writer: publish.lua` under a
format key), and that path routes to Phase 5. This epic defines the seam, a clear
error (plan 3.4), and defers the implementation (strand `bd-q6g3xnxk`).

## How Quarto 1 does it (the model)

Facts below were read from `external-sources/quarto-cli` (checkout at `356c17c1b`) and
checked line by line on 2026-12-18; each plan carries the citations it needs.

1. **Parse the format string** (`pandoc-formats.ts`): the extension name is everything
   before the last `-`-separated built-in format (it may contain dashes, `acm-2023-pdf`);
   the base format splits into Pandoc `variants` (`-smart`) and `modifiers` (`+draft`).
2. **Look up the bundle** (`render-contexts.ts`): exactly one of `formats[base+modifiers]` or
   `formats[base]`; never merged, and the key with the extension prefix is never read.
3. **At read time** (`extension.ts`): `contributes.formats || contributes.format` (plural
   wins); `default` becomes `{}`; `common` is merged into every format; `format-resources`
   globs expand; embedded extensions expand in `filters`, `shortcodes` and `revealjs-plugins`;
   paths rebase to the input directory.
4. **Merge** order: writer defaults, then the bundle, then the user's merged format.
5. **Apply:** filters keep their `at` entry point; `format-resources` are copied beside the
   source (never removed); `template-partials` resolve against the document.
6. **Errors:** an extension that is not installed fails the render; one that lacks the
   format key is silent.
7. **Preview** shows one format per session (`--to`, else the first declared).
8. **Live reload:** a change to any `_extension.yml` rebuilds the project context.
9. **Other consumers** (`add`/`install`, `list`, `create extension`, schema validation) are
   mostly outside this epic (strands `bd-ytsxwdk7`, `bd-gzqm8l49`).

## What q2 had before this epic

Parsing and layers (`parse_format_descriptor`, `Format::from_format_string`,
`extension_format_layer`); the apply side (extensions epic Phases 1 to 4, merged: metadata
merge, filters, shortcodes, `template` and `template-partials`); path rebasing for theme and
css (`bd-of20unsb`); reveal.js extension formats (GH #1034); Typst books resolving to the
bundled `orange-book`; one layer collector shared by the merge stage and the resolver
(format-resolution epic FR14), with the resolver never discovering extensions (FR5).

## Gaps and the plans that close them

| # | Gap | Plan |
|---|-----|------|
| G1 | No diagnostic when the named extension is not installed (an error), or is installed without the format (a warning, a deliberate departure from Q1's silence). | 2.4 (codes in 1.1) |
| G2 | Early resolution does not see extension settings (`output-ext`, `pdf-engine`, `latex-auto-mk`); extensions are discovered after it, and twice in a project render. | 3.1a, 3.1b, 3.2 |
| G3 | `format-resources` is read and never applied; also stops the preview compiling `elsevier` and `jss`. | 5.1 |
| G4 | The singular `contributes.format` is rejected, which blocks `acm` and `jss`. | 1.2 |
| G5 | The live preview rendered the bare format for `<ext>-typst` and `<ext>-pdf`. | landed (Phase C) |
| G6 | Whole-book downloads use the bare `typst`. | 7.3 |
| G7 | Files a Typst partial reads by relative path are not copied (preview and `q2 render`). | 6.2 (browser: 6.2, 6.4) |
| G8 | The "Download as" menu cannot offer a non-first extension format. | out of the epic (`bd-w1leh7ox`) |
| G9 | No end-to-end test against a real journal template. | 8.1 to 8.6 |
| G10 | Lookup differs from Q1 (q2 merges `formats[base]` and `formats[<ext>-<base>]`). | 2.1 |
| G11 | `Format::extension_name` exists but has no consumers; pinned by a test. | 3.3 |
| G12 | The non-static preview watcher drops `_extension.yml` and the files under `_extensions/`. | 7.1 |
| G13 | `format-resources` globs and the missing-file error. | 1.2 (globs), 5.1 (error) |
| G14 | `default` as a format value should be `{}` and still receive `common`. | 1.2 |
| G15 | The upstream `template.qmd` of `elsevier` and `acm` fails q2's qmd parser; trimmed documents are used. | 8.4, 8.5 (not a feature) |
| G16 | Embedded extensions (`_extensions/` inside a format extension) do not work. | 1.3 (authoring: 4.1) |
| G17 | `quarto.doc.cite_method()` and other `quarto.doc` members are missing. | 5.2, 5.3, 5.4 |
| G18 | `--to` as a list, `all` or `default`. | out of the epic (`bd-mfwe9mp4`) |
| G19 | A document's own `acme-pdf:` key is ignored (partly fixed by #1644, GH #1630). | 2.1 |
| G20 | `csl` and sibling path keys are not rebased; a one-file `bibliography:` is a scalar to Lua filters. | 1.4 (paths), 2.2 (lists) |
| G21 | q2 never stages an extension's own Typst packages. | 6.1 (native), 6.4 (browser) |

Not in the numbered table: `quarto-required` enforcement (1.2); theme arrays and the
named-key merge rule (2.3); the `writer: x.lua` and `revealjs-plugins` seams (3.4;
`revealjs-plugins` name errors in 1.3); `<ext>-latex` showing no PDF (7.2); the browser live
preview of extension Typst formats (6.3, 6.4); the user guide (9.1); the Typst CI gate (8.1).

### Landed before the split (Phase C)

PR #1591 and the review commits on it: `<ext>-typst` resolves to the `typst-pdf` artifact on a
native host (`329a5ecf9`); only the first format may claim `typst-pdf` (`f94f7ed13`); the native
PDF routes honor the session's `--to` (`41ec4af44`); extension TeX formats resolve to
`latex-pdf` and render as themselves (`266933dbe`). Also on `main`, after the plan was written:
PR #1644 (GH #1630), which made `format_key_for_layer` read a derived target's own key when the
layer declares it.

## The blocks

| Block | Plans | Theme |
|---|---|---|
| 1 Read the extension | 1.1 to 1.4 | The catalog entries; singular `format`, `default`, globs, `quarto-required`; embedded extensions; path key tables. |
| 2 Lookup and merge | 2.1 to 2.4 | One format-key rule; eight scalar keys as lists; theme layering; the missing-extension error and warning. |
| 3 Early resolution and seams | 3.1a to 3.4 | Discover once per document; early fields read the bundle; helpers replaced; custom-writer and plugin diagnostics. |
| 4 Authoring | 4.1 | `q2 add --embed`. |
| 5 TeX and Lua filters | 5.1 to 5.4 | `format-resources` on the TeX route; cite method; the `quarto.doc` members. |
| 6 Typst | 6.1 to 6.4 | Package staging; the `format-resources` copy; the browser's format and packages. |
| 7 Preview and downloads | 7.1 to 7.3 | The watcher; no PDF for `latex`; whole-book downloads. |
| 8 Fixtures and end-to-end tests | 8.1 to 8.6 | The Typst gate; extracted-facts plumbing; `ieee`, `elsevier`, `acm`; route and install tests. |
| 9 Documentation and closeout | 9.1, 9.2 | The user guide; the closeout. |

## Decisions (settled; each plan names the ones it uses)

The questions were numbered in three schemes in the old document (the six at the head of
"Review results", 1 to 8 from the fourth review, 9 to 18 from the fifth to the seventh), so
each plan names its section ("Open questions, fifth review, question 12"). The decisions, by
subject:

- **G1:** a name with no installed extension is an error; an installed extension without the
  format is a warning and the bare format renders; no exemption for names that start with a
  built-in format; a load failure is named as such (plan 2.4).
- **Discovery:** per document at the entry points, shared with the pipeline, not through
  `ProjectContext.extensions` (3.1a, 3.1b).
- **Lookup:** the extension's bundle by `formats[base+modifiers]` else `formats[base]`; a document,
  project or directory layer reads the exact target key only, for every target, with no base
  fallback; this is a behavior change for q2 users who relied on the fallback (2.1).
- **Scalars and lists:** eight keys become one-element lists per layer before the merge (2.2);
  `theme` gets Q1's join rule through a named-key function; no other key does (2.3).
- **Paths:** key tables extended to the whole inventory, not Q1's rebase-by-value (1.4).
- **`quarto-required`:** enforced at extension load, prerelease-inclusive (a deliberate divergence
  from Q1), extension-level key only (1.2).
- **`format-resources`:** TeX main route through an uncapped, extension-sourced field after the host
  policy cap, no copy; the Pandoc-built TeX route and non-TeX formats other than Typst warn; Typst
  copies beside the `.typ`, removes the copies, never overwrites; a document's own list is never
  copied; a missing file is an error for every format (5.1, 6.2).
- **`<ext>-latex` and bare `latex`:** no PDF in the preview (7.2).
- **cite method:** one Q1-faithful function, staged (5.2, 5.3).
- **Typst packages:** do everything Q1 does natively (6.1); the browser sends only the owning
  extension's packages (6.4); the browser live preview of extension Typst formats is in scope (6.3).
- **Fixtures:** extracted-facts files, never committed HTML; third-party class and style files
  committed unmodified; `acmart.cls` and `jss` stay out (8.2 to 8.5).
- **Out of the epic:** G8 and G18 (strands), schema validation of `_extension.yml` (`bd-gzqm8l49`),
  the Q1 extension commands q2 lacks (`bd-ytsxwdk7`), `QUARTO_PDF_STANDARD` on the Typst route
  (`bd-05nthbt9`), custom writers (`bd-q6g3xnxk`).

## What needs the owner

- Pushing the branch (never an agent).
- The recorded browser check of the live Typst preview, and the hub-client changelog hashes after
  rebases (plans 6.3 and 6.4).
- The one-time Quarto 1 capture of the facts files if the workers' machines lack Quarto 1 (8.3 to 8.5).
- Rebasing the branch onto `origin/main` before the push. It was cut from `origin/main` at
  `95756c63c` (2026-12-21) and `origin/main` has moved on (12 commits to `71504271a`, Release 2.0.55
  on 2026-12-22). A dry-run merge conflicts in one file, `crates/quarto-core/tests/integration/main.rs`
  (both sides register new test modules; keep both, alphabetized). Rebasing rewrites every commit
  hash, so re-derive the block-end commits (plan 9.2, Details) and regenerate the commit hashes in
  `hub-client/changelog.md` afterwards, then rerun `cargo xtask verify`.
- Slicing the finished branch into a stack with `gh stack`, and dealing with PR #1591 at merge (9.2).

## Evidence

Each plan recorded its own end-to-end run in its checklist as it landed. Plan 9.2 repeated the
main ones on 2026-12-22 against the integration branch (`target/debug/q2`, version 2.0.54, built
by `cargo xtask verify`), on scratch copies of the fixtures under the session scratch directory.
Every output below was inspected.

**`cargo xtask verify`, in full** (not `--skip-hub-build`): exit 0. Step 5 ran
`22715 tests run: 22715 passed (6 slow), 202 skipped` in 1180 s; the strict render of
`claude-notes`, the no-op rebuild check, the WASM and hub-client builds, the hub-client tests (294,
522 and 655 passed) and the shared package tests all passed.

**`q2 render` of the three fixtures** (`crates/quarto-core/tests/fixtures/extensions/<ext>`):

- `q2 render doc.qmd --to ieee-typst` in `ieee/`: wrote `doc.pdf` (52,083 bytes). `pdftotext`
  begins "A typesetting system to untangle the scientific writing process", "Martin Haug",
  "Laurenz Mädje", "Co-Founder", "Typst GmbH", the lines in `ieee-typst.q1.facts`. Only the
  "unknown font family: tex gyre" warnings, which the plan records as expected.
- `q2 render doc.qmd --to elsevier-html` in `elsevier/`: `doc.html` has
  `<div class="quarto-title">`, `<title>Short Paper`. `--to elsevier-pdf`: `doc.tex` starts
  `\documentclass[ authoryear, preprint]{elsarticle}`, and `doc.pdf`'s text begins "Short Paper",
  "A Short Subtitle", "Alice Anonymousa,1,∗, Bob Securityb,2".
- `q2 render doc.qmd --to acm-html` and `--to acm-pdf` in `acm/`: `doc.html`; `doc.tex` starts
  `\documentclass[manuscript,screen]{acmart}`, and `doc.pdf`'s text begins "The Name of the Title
  Is Hope", "BEN TROVATO and G.K.M. TOBIN, Institute for Clarity in Documentation, USA". The render
  prints one warning, Q-1-20, for the upstream value `conference-acronym: "Conference acronym 'XX"`
  (an unclosed single quote; the parser difference of G15).

**`q2 preview --to` over HTTP, an extension Typst format:** `q2 preview doc.qmd --to ieee-typst
--no-browser --port 4399` in `ieee/` served the viewer (HTTP 200). `POST /api/preview/pdf` with
`{"path":"doc.qmd"}` returned HTTP 200, `content-type: application/pdf`, a `%PDF-1.7` body of 52,083
bytes, the same size as the render, with the text "A typesetting system to untangle the scientific
writing process / Martin Haug". The `x-q2-diagnostics` header carried the typst font warnings from
`@preview/charged-ieee:0.1.4`, so the extension's own package was staged. The session's `--to` chose
the format: the request named none.

**The hub download path, without a browser (plan 7.3):** a book project with `format: acme-typst` and
an `_extensions/acme` Typst partial (`#show: doc => [ACME-PARTIAL-VISIBLE #doc]`).
`q2 preview . --no-browser --port 4398`, then `POST /api/preview/render` with
`{"path":"one.qmd","format":"typst-pdf","metadata":{"book-scope":"book"}}`: HTTP 200, `%PDF-1.7`, text
beginning "ACME-PARTIAL-VISIBLE / Home / Home text. / One", so the whole-book PDF used the extension's
format.

**Not exercised:** a browser session. The live Typst preview of an extension format in the browser,
and the **Download** button, belong to the owner (plans 6.3 and 6.4, "Deferred to the owner"); the
browser PDF compile is covered only by the unit and integration tests of those plans. The Windows
runtime is not exercised, and four of the five crates could not be type-checked for Windows (see
plan 9.2).

## References

- Grand plan: `claude-notes/plans/2026-03-16-extensions-grand-plan.md` (Phases 5a, 5 and 6).
- Format resolution epic: `claude-notes/plans/2026-10-15-format-resolution-epic.md` (FR5, FR8, FR14).
- Reveal.js extension formats: `claude-notes/plans/2026-11-03-revealjs-extension-format-target.md`.
- Theme rebasing: `claude-notes/plans/2026-08-08-format-ext-theme-rebase.md`.
- Path model: `claude-notes/designs/path-resolution-model.md`.
- Q1: `src/core/pandoc/pandoc-formats.ts`, `src/command/render/render-contexts.ts`,
  `src/command/preview/preview.ts`, `src/extension/extension.ts`,
  `src/resources/schema/extension.yml`.
- q2: `crates/quarto-core/src/{format.rs,metadata_layers.rs,early/mod.rs}`,
  `crates/quarto-core/src/extension/{types.rs,discover.rs,read.rs,paths.rs}`,
  `crates/quarto-core/src/pandoc_request/formats.rs`,
  `crates/quarto-preview/src/{render_helper.rs,pdf_preview.rs}`.
