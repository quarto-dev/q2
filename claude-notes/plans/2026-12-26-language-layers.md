---
title: 'Combine the `language:` values of all metadata layers (#1568)'
date: 2026-12-26
description: 'A `language:` map in one metadata layer no longer discards the strings of a `language:` file set in a lower layer.'
status: done
braid:
  strand: bd-1ybrzjcm
  priority: P2
  labels: [localization]
---

## Overview

Issue: <https://github.com/quarto-dev/q2/issues/1568>. Strand: bd-1ybrzjcm.

`LanguageResolveStage` read the merged `language` value. A file path is a
scalar, so the metadata merge let a map in a higher layer (the document)
replace the path from a lower layer (an extension, the project, a
`_metadata.yml`) before the file was loaded, and every string of the file was
lost.

`MetadataMergeStage` now keeps the prepared `language` value of each layer in
`StageContext::language_layers`. `LanguageResolveStage` loads every file and
stacks files and maps in layer order (`user_language_layers`).

## Decisions

- Each file is a term layer of its own, so a plain key in the document also
  beats a per-language value of a lower file, including its
  `_language-fr.yml` sibling. Otherwise a document override that works today
  would stop working once the extension's file is loaded.
- Adjacent maps still merge into one map before the per-language values apply,
  as before.
- `!prefer` and `language: null` still drop the lower layers.

## Work items

- [x] Tests in `config_path_consumers.rs`: extension file and document map,
  project file and document map, project map and document file, two maps,
  `!prefer`, `null`. The first three failed before the fix.
- [x] Keep the per-layer values in the merge stage and stack them in the
  language stage.
- [x] Document the behaviour in `docs/guides/authoring/document-language.qmd`.
