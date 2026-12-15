---
title: "q2 docs llms: resolve a bare error code, rank the exact page first"
date: 2026-12-02
status: done  # verified 2026-12-15 against main 8a1eeafc2: merged in PR #1456 (630fb671b); DocsEmbed::resolve in crates/quarto/src/commands/docs_llms.rs
description: "A bare query such as Q-2-38 resolves to the one page with that stem, and lookup-miss suggestions list exact stem matches first."
---

Strand: bd-3i8mkg3z. Issue: <https://github.com/quarto-dev/q2/issues/1446>.

## Overview

**Before.** `q2 docs llms Q-2-38` missed: `DocsEmbed::resolve` in
`crates/quarto/src/commands/docs_llms.rs` only tried `Q-2-38.md` and
`Q-2-38/index.md` at the top level. The miss suggestions were sorted
alphabetically, so the prefix match `errors/markdown/Q-2-3.md` came
before the exact page `errors/markdown/Q-2-38.md`.

**After.** A query that has no `/` and doesn't name a top-level page
falls back to the one page whose stem equals the query (with any
`.md`/`.qmd`/`.html` stripped). If several pages share the stem, the
query still misses and the suggestions list all of them.
`DocsEmbed::suggestions` puts exact stem matches (case-insensitive)
first and keeps the alphabetical order within each group.

## Work items

- [x] Unit tests on a synthetic error-page embed: bare stem resolves,
      shared stem misses, a query with a path doesn't fall back, exact
      stem ranks first.
- [x] `resolve` bare-stem fallback (plus a `strip_page_ext` helper).
- [x] `suggestions` ranks exact stem matches first.
- [x] Verification (nextest, clippy, Windows cross clippy, xtask lint,
      note render).
