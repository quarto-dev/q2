---
title: 'Load per-language siblings of a language file'
date: 2026-12-14
description: 'Fixes GitHub issue 1567: a language file named by the language option now also loads its per-language sibling files.'
status: done
braid:
  strand: bd-z093yy6t
---

## Overview

Issue: <https://github.com/quarto-dev/q2/issues/1567>. Strand: `bd-z093yy6t`.

Current behaviour: only the project-root `_language.yml` gets the walk over
`_language-<prefix>.yml` siblings (`project_root_layer` in
`crates/quarto-core/src/stage/stages/language_resolve.rs`). A `language:`
value that names a file goes through `load_language_file`, which reads only
that file. So a format extension with `language: _language.yml` and a
`_language-fr.yml` beside it, or a document with `language: strings.yml` and
`strings-fr.yml`, never picks up the French terms.

New behaviour (matches Quarto 1.12): the sibling walk moves into a shared
helper, `add_sibling_sublayers`, which both loaders call. For a file
`<stem>.yml`, each `<stem>-<prefix>.yml` in the same directory along the
subtag walk of `lang` becomes a per-language sublayer.

## Work items

- [x] Regression test `language_file_loads_per_language_siblings` in
      `crates/quarto-core/tests/integration/language_pipeline.rs`
- [x] Extract the sibling walk into a shared helper and call it from
      `load_language_file`
- [x] End-to-end render of the issue's extension repro
