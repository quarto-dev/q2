---
title: 'Single-file q2 preview: custom SCSS theme fails with Q-14-4 (bd-3zm8g9ep)'
date: 2026-12-24
description: 'Single-file preview now syncs and watches a document''s custom theme files and their partials.'
status: in-progress
braid:
  strand: bd-3zm8g9ep
---

**Branch:** `braid/bd-3zm8g9ep-single-file-preview-scss-theme`, on top of the
bd-cmefgkq8 investigation commit.

## Problem

`q2 preview doc.qmd`, with no `_quarto.yml` and `theme: theme.scss` in the
document, fails with Q-14-4. `q2 render doc.qmd` works. Single-file preview does
not walk the directory (bd-tnm3k), so each file the document needs must be found
by `resolve_single_file_deps` (`crates/quarto-preview/src/config.rs`). That
function did not look at `theme:`.

## Approach

Run the renderer's own metadata merge and theme compile natively, through a
runtime that records file reads (`crates/quarto-preview/src/read_recorder.rs`).
The style files that were read are the dependencies. This follows bd-m3hga05o:
record what the compiler loads instead of writing a second import resolver.

- It covers nested partials, light/dark pairs and reveal decks.
- If the compile fails, the files read up to the failure still count.
- A document without a theme file skips the compile. With one, startup takes
  about 75 ms longer (debug build).
- `q2 preview --static` uses the same function for its watch list, so it now
  follows theme edits for a single document too (not checked separately).

## Work items

- [x] Failing unit tests for the closure: nested partials, light/dark, reveal,
      broken theme. The outside-the-directory guard is pinned as well.
- [x] `ReadRecorder` and `theme_files_read`
- [x] Browser spec `q2-preview-spa/e2e/custom-scss-theme.spec.ts`, for project
      and single-file mode, including an edit to the partial
- [x] `check-preview-theme.mjs`: the single-file case passes
- [ ] Merge

## Limits

- Dependencies are resolved once, when the preview starts, as for includes and
  images. A theme file or `@import` added later needs a restart.
- Theme files outside the document's directory (`theme: ../shared.scss`) are
  still not synced, the same rule as for includes and images.
- Partials in `.sass` syntax are synced here but edits to them are not watched
  (bd-ni13fxtq).
