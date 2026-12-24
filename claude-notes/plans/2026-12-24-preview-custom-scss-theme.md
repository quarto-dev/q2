---
title: 'q2 preview: project-level custom SCSS theme fails with Q-14-4 (bd-cmefgkq8)'
date: 2026-12-24
description: 'Project SCSS themes already work in q2 preview since PR #1159; two neighbouring gaps are filed separately.'
status: draft  # Investigation — close recommended, pending the user's agreement
braid:
  strand: bd-cmefgkq8
---

**Branch:** `braid/bd-cmefgkq8-q2-preview-project-level` (main checkout, based on `main` @ `b43f1f130`)

## Triage verdict

**Already fixed; recommend close.** PR #1159 (commit `997ad463a`, merged
2026-11-12) fixed the bug without referencing this strand.

## Issue context

Bug, P2, filed 2026-09-15. `q2 preview` of a website with
`theme: [theme.scss]` failed with Q-14-4 because the file never reached the
WASM VFS. `q2 render` worked. The strand left the cause open and suspected an
extension allowlist.

## Dependency graph

- **discovered-from** bd-m3hga05o (closed, PR #682): the sass cache ignored
  edits to imported partials. Its browser check could not run because of this
  bug. The check below now covers that: editing `_colors.scss` updates the
  open page.
- Nothing is blocked by this strand.

## What the code looks like today

The allowlist guess was right, but the list was in hub discovery.

- Sync: `classify()` files `.scss` as text source
  (`crates/quarto-project-files/src/discovery.rs:344`; the code moved there
  from `quarto-hub` after the fix).
- Watch: `is_preview_relevant()` accepts `.scss`
  (`crates/quarto-hub/src/watch.rs:343`).
- Unit tests cover both: `test_discover_scss_files` and the watch filter
  tests. No browser test in the repo covers a custom theme in `q2 preview`.

### Browser check at HEAD

`preview-custom-scss-theme-investigation/check-preview-theme.mjs`, with `q2`,
the WASM and the preview bundle all built from HEAD. `q2 render` succeeded in
every case.

| Case | Theme applied | Live edit |
| --- | --- | --- |
| Website, `theme.scss` importing `_colors.scss` (this strand) | yes | yes, editing the partial |
| Website, document two directories down | yes | yes |
| Default project | yes | yes |
| Single file, no `_quarto.yml` | **no**, Q-14-4 | not reached |
| Website, partial in `.sass` syntax | **no**, Q-14-6 | not reached |

### Remaining gaps, filed separately

- **bd-3zm8g9ep** (P2): single-file preview does no directory walk.
  `resolve_single_file_deps` (`crates/quarto-preview/src/config.rs:596`)
  collects includes, images, `resources:` and `render-components:`, but not
  theme files or their partials.
- **bd-ni13fxtq** (P3): `.sass` is missing from both extension lists.

## Proposed phases (draft)

None for this strand.

## Open design questions for the user

1. **Close.** OK to close bd-cmefgkq8 as fixed by PR #1159?
2. **Next.** Should bd-3zm8g9ep be picked up now? It gives the same error as this
   strand, for a standalone document.

## Risks / tradeoffs (draft)

Only the Rust unit tests guard the fix. A break further along, in the SPA or
the WASM render, would not fail them.
