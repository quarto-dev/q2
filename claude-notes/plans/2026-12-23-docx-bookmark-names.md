---
title: 'docx: readable bookmark names (#1649)'
date: 2026-12-23
description: 'Names a docx bookmark after the id it marks (`_fig_plot`) instead of a hash, with a Lua filter q2 can drop once Pandoc does the same.'
status: done
---

## Overview

Since 3.12, Pandoc's docx writer replaces an id with a hash unless it has only letters, digits and `_`. Every Quarto cross-reference id contains `-`, so every target in a docx got a hashed bookmark name ([#1649](https://github.com/quarto-dev/q2/issues/1649)). This is the q2 stopgap; the lasting fix belongs in Pandoc.

## Design

The filter `resources/pandoc-filters/filters/quarto-finalize/docx-bookmarks.lua` is the last one before Pandoc's docx writer. It rewrites each id, and each link to it, to a name Pandoc keeps.

| Id | Bookmark |
|---|---|
| `fig-plot` | `_fig_plot` |
| `fig_plot` | `_fig_plot`, as before |
| `fig-plot`, when `fig_plot` also exists | hash |
| `fig-A` and `fig-a` in one document | hash for both, since Word ignores case |
| longer than 39 characters | hash |

- **Fallback:** the filter leaves the id alone, so Pandoc hashes it. The result does not depend on the order of the ids, so moving a figure does not rename its bookmark. Adding a colliding id does.
- **Last in the chain:** the vendored filters and user filters need the original ids (`fig-` prefixes).
- **The vault:** the filter engine removes its own vault Div by id after the last filter, so the filter must leave that id alone. Renaming it leaked the Div into the docx.
- **Still hidden:** Pandoc puts `_` before every name on purpose, so that screen readers skip bookmarks (jgm/pandoc#11845). In Word they appear under *Hidden bookmarks*.
- **Links from outside:** `report.docx#_fig_plot` is the anchor now, not `#fig-plot`.
- **Round trip ([#1651](https://github.com/quarto-dev/q2/discussions/1651)):** the names help to match targets, but the mapping is not reversible (`fig-a-b` and `fig-a_b` give the same name). An importer should compute the names of the source ids and compare, or read the ids from the annotations planned there.

## Upstream

In Pandoc the same rule would go in `toBookmarkName`. Only the replacement is local to that function; finding collisions needs the ids of the whole document, for example collected into the writer state before writing. Once `PANDOC_PIN` has such a version, remove the filter and keep the tests.

## Work items

- [x] Integration tests `crates/quarto-core/tests/integration/docx_bookmark_names.rs`, failing before the fix
- [x] The filter, and its entry in `main.lua`
- [x] `resources/pandoc-filters/README.md` ("Ours vs. pinned") and the import and marker counts in `pandoc_filters.rs`
- [x] Regenerate `crates/quarto-core/schemas/pandoc-request.golden.json` (new share-tree hash)
- [x] Render a document with `q2` and inspect the bookmarks
