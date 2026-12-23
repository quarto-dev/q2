---
title: 'Format extensions: PR title and message'
date: 2026-12-22
description: 'The pull request title and message for the whole format-extensions epic, checked against the final state by plan 9.2 and composed with the reader-expectations method and the Google developer documentation style guide.'
status: done  # Composed by plan 9.2; the owner posts it after the rebase.
---

The pull request for the [format extensions epic](../2026-06-22-format-extensions.md), written for
the finished epic. [Plan 9.2](09.2-closeout.md) checked it against what landed and composed it
twice over: structure follows Gopen and Swan's reader-expectations principles (the skill
`/reader-expectations-prose`), and wording follows the Google developer documentation style guide.

## What plan 9.2 checked

Each claim below was checked on 2026-12-22 against the plans, the code and the real binaries
(the evidence is in the epic document). Corrections made to the earlier draft:

- "Project settings override extension settings" lacked context. In q2 before this epic the
  extension's format bundle won over a project's `_quarto.yml`; plan 2.1 moved it below, as in
  Quarto 1. The message now says so.
- "A broken extension is skipped with a warning instead of failing every render" was imprecise.
  An extension that fails to load is skipped with Q-16-1; the render fails only when the document
  names it (plan 2.4). The message now says so.
- The merge style (a merge commit) moved from this note into the message, because the person who
  merges needs it.
- The reveal.js plugins line now says what q2 does not do: apply the plugins an extension lists.
- `Fixes #1590` stands: the issue is open and is about the preview of extension Typst formats.
- The testing placeholders are filled, except the browser check, which belongs to the owner.

## Title

```text
Make format extensions work from resolution through TeX, Typst, preview, and download
```

## Message

````markdown
**Merge this PR with a merge commit.** The hub-client changelog embeds commit hashes that a squash
or rebase merge rewrites, and PR #1591 closes by itself only when its commits stay reachable.

Format extensions, such as journal templates, now work through `q2 render`, `q2 preview`, and
downloads. A format like `acm-pdf` or `ieee-typst` layers an extension's settings, filters,
templates, styles, and resource files onto a base format. q2 already merged most of that bundle,
but several paths looked only at the format name and ignored the extension. This PR closes those
gaps and follows Quarto 1 except where noted below.

Fixes #1590. Includes and supersedes #1591 by `112345brian`.

## Behavior changes

Check these before upgrading an existing project.

- **Format keys match exactly.** A format with an extension name, variant, or modifier (`acm-html`,
  `html-smart`, `html+draft`) reads only its own key in document, project, and directory metadata.
  Settings under `html:` no longer apply to it.
- **A project value overrides the extension's.** Quarto 1 layers the extension's format bundle
  below `_quarto.yml`. q2 layered it above, so the extension won. Now the project wins.
- **A missing extension fails the render** (Q-16-14) instead of rendering the bare format. An
  installed extension that lacks the requested format warns (Q-16-15).
- **q2 enforces `quarto-required`** when it loads an extension, and counts prereleases. It skips a
  refused extension with a warning (Q-16-1). The render fails only if the document names that
  extension.
- **Project and document values combine** for `bibliography`, `css`, and the `include-*` keys, and
  Lua filters see each of these as a list.
- **Theme values join.** A single theme beside a list of themes adds to the list, and duplicates
  drop.
- **Conflicting citation settings fail in every format**, not only in PDF. In TeX output, a
  bibliography with no `cite-method` now means `citeproc`, and `natbib` with no bibliography means
  none.

## What now works

**Reading an extension**

- The singular `contributes.format`, `default` format values, and globs in `format-resources`
- Extensions embedded inside a format extension, and `q2 add --embed` to install them
- Path values such as `csl`, `logo`, and `reference-doc`, resolved from the extension's directory
- Extension settings that take effect before rendering starts, such as `output-ext` and
  `pdf-engine`
- `metadata-files` includes

**PDF through TeX**

- The extension's class, style, and bibliography style files are on the TeX search path.
- Lua filters can call `quarto.doc.cite_method`, `pdf_engine`, `add_format_resource`, and
  `include_file`.

**Typst**

- The extension's own Typst packages, including `@local` packages
- `format-resources` files beside the `.typ` file during compilation
- Live PDF preview, both natively and in the browser. The browser receives only the packages of
  the extension that owns the format.

**Preview and downloads**

- The preview reloads when a file under `_extensions/` changes.
- The **PDF** download renders the document's own format: the first one declared, or the one
  given with `--to`.
- Whole-book PDF downloads use the book's extension format.
- `latex` and `<ext>-latex` show a notice instead of a PDF.

**Diagnostics and docs**

- Eight new error codes (Q-16-14 to Q-16-19, Q-21-7, and Q-21-8), each with a docs page
- A user guide, `docs/guides/authoring/format-extensions.qmd`

## Differences from Quarto 1

- A document's own `format-resources` list is never copied.
- Typst resource files go beside the `.typ` file, never overwrite an existing file, and are removed
  after compilation unless `keep-typ` keeps them.
- Only the TeX and Typst PDF routes apply `format-resources`. Other routes warn (Q-16-17).
- An extension that fails to load is skipped with a warning, and the render fails only when the
  document names it.
- The preview shows one format per session.
- In the browser, a Typst package that a different extension ships is not available to the format.

## Not included

- Custom Lua writers: `writer: x.lua` fails with a clear error (Q-16-19).
- Applying the reveal.js plugins that an extension lists in `revealjs-plugins`: q2 warns instead
  (Q-16-18). The plan for applying them is `claude-notes/plans/2026-12-22-revealjs-extension-plugins.md`.
- Listing every declared format in the **Download as** menu, so a format that is not first cannot
  be downloaded from it
- Rendering several formats in one `--to` invocation
- Schema validation of `_extension.yml`

## Testing

Three Quarto journal templates (`ieee`, `acm`, and `elsevier`) are vendored as fixtures. Their tests
compare q2's output with facts extracted from Quarto 1's output, so CI needs no Quarto 1. A new CI
gate fails when Typst is missing instead of skipping the Typst tests.

- `cargo xtask verify`, in full: passes. The workspace run is 22,715 tests, all passed, 202
  skipped. The count is +145 against `origin/main` (239 tests added by this PR, 94 that `origin/main` gained after this branch's base).
- Rendered through the binary: the three fixtures (`ieee-typst`, `elsevier-html` and
  `elsevier-pdf`, `acm-html` and `acm-pdf`), a preview PDF of an extension Typst format over HTTP,
  and a whole-book PDF download. The output was inspected in each case.
- Not done: a browser session for the live Typst preview of an extension format and the
  **Download** button. The author records that check before merging.

## Reviewing this PR

The history is linear, and each commit or short series covers one plan, so the PR reads best
commit by commit. About 60 of the 102 commits change only planning notes under `claude-notes/`,
and much of the rest of the diff is vendored fixtures. The third-party TeX class and style files
are unmodified and keep their own licenses.
````
