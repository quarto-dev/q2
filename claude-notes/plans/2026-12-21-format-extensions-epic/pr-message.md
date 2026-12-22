---
title: 'Format extensions: draft PR title and message'
date: 2026-12-22
description: 'A first draft of the pull request title and message for the whole epic, for plan 9.2 to check against the final state and re-compose.'
status: draft
---

A first draft of the pull request for the [format extensions epic](../2026-06-22-format-extensions.md),
written for the finished epic. [Plan 9.2](09.2-closeout.md) checks it against what landed and
re-composes it with `/reader-expectations-prose`.

## Claims to verify

The draft was written on 2026-12-22, with the epic branch at `53533914d`, from the epic
outline, the plan index and status, the unfinished plans, the landed commit messages, and the
description of PR #1591. The behavior was not re-verified against the code.

These claims depended on plans that had not landed:

| Claim | Plan |
|---|---|
| Citation conflicts and the two TeX `cite-method` cases | 5.3 |
| Browser preview and browser packages | 6.3, 6.4 |
| The `elsevier` fixture | 8.4 |
| The user guide page | 9.1 |
| The two testing placeholders | 6.4 (the browser check is the owner's), 9.2 |

The owner merges with a merge commit: a squash or rebase merge breaks the commit hashes in
`hub-client/changelog.md`, and PR #1591 then stays open until it is closed by hand.

## Title

```text
Complete format extensions, from format resolution to preview and download
```

## Message

````markdown
Format extensions, such as journal templates, now work through `q2 render`, `q2 preview`, and downloads. A format like `acm-pdf` or `ieee-typst` layers an extension's settings, filters, templates, styles, and resource files onto a base format. q2 already merged most of that bundle, but several paths looked only at the format name and ignored the extension. This PR closes those gaps, following Quarto 1 except where noted below.

Fixes #1590. Includes and supersedes #1591 by `112345brian`.

## Behavior changes

Check these before upgrading an existing project:

- **Format keys match exactly.** A format with an extension name, variant, or modifier (`acm-html`, `html-smart`, `html+draft`) reads only its own key in document, project, and directory metadata. Settings under `html:` no longer apply to it.
- **Project settings override extension settings.**
- **A missing extension fails the render** (Q-16-14) instead of rendering the bare format. An installed extension that lacks the requested format warns (Q-16-15).
- **q2 enforces `quarto-required`** when it loads an extension, counting prereleases. It skips a refused extension with a warning.
- **Project and document values now combine** for `bibliography`, `css`, and the `include-*` keys. Lua filters see each of these as a list.
- **Theme values join.** A single theme beside a list of themes adds to the list, and duplicates drop.
- **Conflicting citation settings fail in every format**, not only in PDF. In TeX output, a bibliography with no `cite-method` now means `citeproc`, and `natbib` with no bibliography means none.

## What now works

**Reading an extension**

- The singular `contributes.format`, `default` format values, and globs in `format-resources`
- Extensions embedded inside a format extension, and `q2 add --embed` to install them
- Path values such as `csl`, `logo`, and `reference-doc`, resolved from the extension's directory
- Extension settings that take effect before rendering starts, such as `output-ext` and `pdf-engine`
- `metadata-files` includes

**PDF through TeX**

- The extension's class, style, and bibliography style files are on the TeX search path.
- Lua filters can call `quarto.doc.cite_method`, `pdf_engine`, `add_format_resource`, and `include_file`.

**Typst**

- The extension's own Typst packages, including `@local` packages
- `format-resources` files beside the `.typ` file during compilation
- Live PDF preview, both natively and in the browser. The browser receives only the packages of the extension that owns the format.

**Preview and downloads**

- The preview reloads when a file under `_extensions/` changes.
- The **PDF** download renders the document's own format: the first one declared, or the one given with `--to`.
- Whole-book PDF downloads use the book's extension format.
- `latex` and `<ext>-latex` show a notice instead of a PDF.

**Diagnostics and docs**

- Eight new error codes (Q-16-14 to Q-16-19, Q-21-7, and Q-21-8), each with a docs page
- A new user guide page, `docs/guides/authoring/format-extensions.qmd`

## Differences from Quarto 1

- A document's own `format-resources` list is never copied.
- Typst resource files go beside the `.typ` file, never overwrite an existing file, and are removed after compilation unless `keep-typ` keeps them.
- Only the TeX and Typst PDF routes apply `format-resources`. Other routes warn (Q-16-17).
- A broken extension is skipped with a warning instead of failing every render.
- The preview shows one format per session.
- In the browser, a package shipped by a different extension than the one that owns the format is not available.

## Not included

- Custom Lua writers: `writer: x.lua` now fails with a clear error (Q-16-19).
- reveal.js plugins from extensions: `revealjs-plugins` now warns (Q-16-18).
- Listing every declared format in the **Download as** menu, so a format that is not first cannot be downloaded from it
- Rendering several formats in one `--to` invocation
- Schema validation of `_extension.yml`

## Testing

Three Quarto journal templates (`ieee`, `acm`, and `elsevier`) are vendored as fixtures. Their tests compare q2's output with facts extracted from Quarto 1's output, so CI needs no Quarto 1. A new CI gate fails when Typst is missing instead of skipping the Typst tests.

- `cargo xtask verify`: <result, pass and skip counts, and delta against `main`>
- Browser preview of an extension Typst format: <what was inspected, and the date>

## Reviewing this PR

The history is linear, with each commit or short series covering one plan, so it reads best commit by commit. Much of the diff is vendored fixtures and planning notes under `claude-notes/`. The third-party TeX class and style files are unmodified and keep their own licenses.
````
