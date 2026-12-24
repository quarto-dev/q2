---
title: 'bd-cmefgkq8 investigation artifacts'
---

`check-preview-theme.mjs` previews five small projects with a real `q2 preview`
server and headless Chromium, and checks the page background set by a custom
theme. Run it from the repo root, with a current `q2` and preview bundle:

```bash
node claude-notes/plans/preview-custom-scss-theme-investigation/check-preview-theme.mjs target/debug/q2 [preview-dir]
```

`CHROMIUM=<path>` selects an already installed browser build. It takes about 25
seconds while cases fail (each failure waits 25 s), and the cases run together.
Results are in `../2026-12-24-preview-custom-scss-theme.md`.
