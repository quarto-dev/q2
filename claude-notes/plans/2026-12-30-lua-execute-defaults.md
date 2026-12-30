---
title: 'Lua filters: resolved execute options in `doc.meta.execute`'
date: 2026-12-30
description: 'Execute options nobody set now have their default value in the metadata that Lua filters read.'
status: done
braid:
  strand: bd-08qpa4yc
---

## Overview

GitHub issue: <https://github.com/quarto-dev/q2/issues/1742>

`doc.meta.execute` held only the options someone set, so a filter could not
tell what an unset option resolves to without repeating q2's rules.

`UserFiltersStage::pre` (`crates/quarto-core/src/stage/stages/user_filters.rs`)
now fills the unset options before it runs any filter. The engines have already
run, so nothing they see changes. Filters after `quarto` read the same metadata.

The values are the ones the engines use: the per-format table
(`format_execute_defaults`), then the shared defaults. The shared defaults were
in native-only code and moved to `crates/quarto-core/src/engine/execute_defaults.rs`,
which also builds for WASM. knitr's `ExecuteConfig` and `QUARTO_EXECUTE_INFO`
use the same constants.

## Decisions

- Options without a fixed default (`cache`, `freeze`, `fig-asp`, `enabled`)
  stay absent, as @cscheid decided on the issue.
- The defaults are filled only when the document has a filter to read them. Pandoc's
  docx writer turns metadata keys into custom document properties, so filling them
  always would add an `execute` property to every Word file.
- Author values win. A filter can no longer use `execute.echo == nil` to detect
  that the author left `echo` unset.
- `execute: false` reads as `{enabled: false}` plus the defaults, as in Quarto 1's
  `metadataAsFormat`.

## Work items

- [x] End-to-end tests with a real filter, seen failing first
- [x] Shared defaults module, used by the native code and the filter stage
- [x] Document `meta.execute` in the Lua filters guide
- [x] Check the output of the real binary
