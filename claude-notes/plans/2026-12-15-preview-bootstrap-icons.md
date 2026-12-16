---
title: 'Load Bootstrap Icons in the q2 preview iframe'
date: 2026-12-15
description: 'Fixes GitHub issue 1592: navbar and other bi-* icons render in q2 render but are blank in q2 preview.'
status: done
braid:
  strand: bd-tkafw8dj
---

## Overview

Issue: [#1592](https://github.com/quarto-dev/q2/issues/1592). Strand: `bd-tkafw8dj` (same root cause as `bd-oq6tbfr3`).

A navbar dropdown entry with `icon: bug-fill` renders as
`<i class="bi bi-bug-fill"></i>` in both `q2 render` and `q2 preview`,
but only the render shows the glyph. Native renders ship
`bootstrap-icons.css` as a `css:` artifact
(`crates/quarto-core/src/transforms/website_bootstrap_icons.rs`), which
`ApplyTemplateStage` turns into a `<link>`. The preview drops that stage,
and its iframe (`ts-packages/preview-renderer/src/q2-preview/entry.tsx`)
receives only the compiled theme CSS, so no `bi-*` icon has a font.

Fix: import the vendored `resources/bootstrap-icons/bootstrap-icons.css`
in the iframe entry, the same way it imports `katex.min.css` and injects
the vendored Bootstrap JS. Vite bundles the CSS and its woff. Quarto 1
ships the icons with every Bootstrap page, so loading them unconditionally
in the preview matches that.

## Work items

- [x] Integration test: the iframe entry loads the Bootstrap Icons CSS (fails before the fix)
- [x] Import the CSS in `entry.tsx`
- [x] Verify the bundled SPA: `q2 preview` on the issue's project shows the icon
- [x] Checks: vitest, tsc, ESLint, `cargo xtask lint`, strict notes render, `npm run build:all`

## Verification

On the issue's project, `q2 preview` built with the old bundle showed the
dropdown entry's `<i class="bi bi-bug-fill">` with no `::before` glyph,
and the iframe had no Bootstrap Icons stylesheet. After
`cargo xtask build-q2-preview-spa` and `cargo build --bin q2`, the iframe
loads the `bootstrap-icons` font (`document.fonts` status `loaded`), the
icon is 17px wide, and a screenshot of the opened menu shows the bug icon
beside "Report a Bug".
