---
title: 'Typst: pass language strings to template partials unescaped'
date: 2026-12-26
description: 'Typst template partials get the quarto.language strings as written, as in Quarto 1, instead of escaped by the Typst writer.'
status: done
braid:
  strand: bd-yn0j94ix
---

## Overview

Issue: <https://github.com/quarto-dev/q2/issues/1718>

`LanguageResolveStage` puts the language table in the metadata at
`quarto.language`. Pandoc runs metadata strings through the Typst writer before
it fills the template, so `$quarto.language.<key>$` in a partial printed a
no-break space as `~` and a curly apostrophe as a straight one. Quarto 1 passes
the strings as template variables, which Pandoc inserts as written.

Now the Typst target replaces each `quarto.language` string with a raw Typst
inline in the JSON that Pandoc reads (`raw_language_strings` in
`crates/quarto-core/src/pandoc_target/typst.rs`), through the existing
`hide_for_wire` / `restore_after_wire` hooks. q2's own metadata keeps the plain
strings.

A `variables:` entry in a `--defaults` file would also work, but a `quarto`
variable hides the user's other `quarto.*` metadata.

Two consequences:

- A Lua filter that Pandoc runs for Typst sees these values as `RawInline`.
- Typst markup characters in a term take effect where a template inserts the
  term into content, as in Quarto 1.

## Work items

- [x] Request test and end-to-end partial test, failing first
- [x] Raw Typst strings in the Pandoc input
- [x] Re-record the book request golden (only `quarto.language` changes, same text)
- [x] Verify with the issue's extension through `q2 render`
