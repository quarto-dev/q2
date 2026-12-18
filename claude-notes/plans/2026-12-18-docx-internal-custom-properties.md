---
title: "docx: keep Quarto-internal metadata out of custom document properties"
date: 2026-12-18
description: "Drop the metadata keys q2 and the vendored filters set for their own use before Pandoc's docx writer turns them into custom document properties."
status: done
---

Strand: `bd-xhf16265`. Issue: <https://github.com/quarto-dev/q2/issues/1650>.

## Overview

Pandoc's docx writer writes every metadata key it doesn't map to a core
property into `docProps/custom.xml`. Every docx q2 wrote carried eleven
internal keys there (`biblio-config`, `format`, `header-includes`,
`include-after`, `include-before`, `labels`, `listing-item`, `pagetitle`,
`quarto`, `quarto-template-params`, `rendered`). Some are set by q2 before
the Pandoc cut, others by the vendored filters themselves, so the removal has
to happen after the filters run.

The fix is a `QUARTO2-PATCH` in `resources/pandoc-filters/filters/main.lua`:
the `post-finalize` entry point's own (previously empty) filter gets a
docx-only `Meta` handler that removes those keys. User filters injected at
`post-finalize` run before it. User keys such as `source-commit` stay.

Doing it in `main.lua` rather than as a generated entry-point filter from
`PandocWriteStage` keeps the filter params and request files unchanged, so
the recorded native runs under `tests/fixtures/pandoc-recordings/` stay
valid; only the share-tree hash in the request golden changes.

## Work items

- [x] Integration test `crates/quarto-core/tests/integration/docx_custom_properties.rs` (fails before the fix)
- [x] Patch `main.lua`'s `post-finalize` filter
- [x] Record the patch in `resources/pandoc-filters/README.md` ("Ours vs. pinned")
- [x] Exclude the new marker from the shim marker-count test in `pandoc_filters.rs`
- [x] Regenerate `crates/quarto-core/schemas/pandoc-request.golden.json`
