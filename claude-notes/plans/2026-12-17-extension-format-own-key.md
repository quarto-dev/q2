---
title: 'Options under an extension format''s own key'
date: 2026-12-17
description: 'Flatten a metadata layer on an extension format''s full key (foo-typst) when the layer declares it, as Quarto 1 does.'
status: done
---

Strand: `bd-qifze766`. Issue: <https://github.com/quarto-dev/q2/issues/1630>.

## Overview

Rendering an extension format such as `foo-typst`, q2 flattened every metadata layer on the
base key (`format: typst:`), so options under `format: foo-typst:` were ignored, the
reverse of Quarto 1. `format_key_for_layer` in
`crates/quarto-core/src/stage/stages/metadata_merge.rs` used the full key only for variant
and modifier names (`latex+without`) because of an `extension_name.is_none()` guard.

Now the rule lives in `crate::format::format_key_for_layer` and also covers extension
formats: when a layer declares `format.<full-name>`, that entry is the one flattened, and
the base entry does not apply; otherwise the base entry applies as before.
`EarlyMetadata::get` (`crates/quarto-core/src/early/mod.rs`) calls the same helper, so it
now also falls back to the base key when a layer has no entry under the full name.

## Work items

- [x] Unit tests for `doc.qmd` (own key applies) and `doc-typst-key.qmd` (base key ignored
  once the full key is declared), in the merge stage and in the early lookup
- [x] Move the key rule to `format.rs` and drop the `extension_name.is_none()` guard
- [x] Use it in `EarlyMetadata::get`
- [x] End-to-end: the issue's repro keeps `doc.typ` and deletes `doc-typst-key.typ`
