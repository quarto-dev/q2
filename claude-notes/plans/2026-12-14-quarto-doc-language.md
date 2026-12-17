---
title: 'Populate quarto.doc.language in the Lua API'
date: 2026-12-14
description: 'Fixes GitHub issue 1569: Lua filters and shortcodes see the resolved language terms as quarto.doc.language, as in Quarto 1.'
status: done  # verified 2026-12-15 against main 8a1eeafc2: merged in #1587 (quarto.doc.language set in crates/pampa/src/lua/quarto_doc.rs; test lua_doc_language.rs)
braid:
  strand: bd-1yal1irf
---

## Overview

Issue: [#1569](https://github.com/quarto-dev/q2/issues/1569). Strand: `bd-1yal1irf`.

Quarto 1 gives Lua filters the resolved language strings as `quarto.doc.language`.
q2 never set the field, so it was `nil`, and a filter indexing it failed with "attempt to index a nil value".
The bundled orange-book filter reads it for the appendices title.

q2 already resolves the terms in `LanguageResolveStage` and injects them at `meta.quarto.language` before user filters run.
The fix copies that table into `quarto.doc.language` as a plain table of strings.
`set_doc_language` in `crates/pampa/src/lua/quarto_doc.rs` does the copy, and `register_quarto_metadata` in `crates/pampa/src/lua/metadata.rs` calls it.
That one call site covers Lua filters, shortcode handlers, and lmd cells, which all register the metadata snapshot.
Without a resolved table (pampa on its own) the field is an empty table, like Quarto 1's `param("language", {})` default.

## Work items

- [x] pampa unit tests in `quarto_doc.rs` (terms present; empty table without them), seen failing
- [x] quarto-core render test `tests/integration/lua_doc_language.rs` (`lang: fr` gives "Table des matières"), seen failing
- [x] Implement `set_doc_language` and call it from `register_quarto_metadata`
- [x] Verify: nextest, clippy (host and Windows), `cargo xtask lint`, strict note render, end-to-end `q2 render`
