---
title: 'The language file of an extension format is not found (bd-5n6h9umh)'
date: 2026-12-25
description: 'The language stage no longer resolves an already-rebased extension path a second time.'
status: done
braid:
  strand: bd-5n6h9umh
---

Issue: <https://github.com/quarto-dev/q2/issues/1716>

## Overview

An extension format can ship its strings with `language: _language.yml`. The
metadata merge marks that value as a `Path` and rebases it to its
project-root form, `_extensions/demo/_language.yml` (`FORMAT_ASSET_PATTERNS` in
`crates/quarto-core/src/extension/paths.rs`).

- **Before:** `load_language_file`
  (`crates/quarto-core/src/stage/stages/language_resolve.rs`) received the value
  as a plain string, which lost the mark. `resolve_config_path_str` then
  resolved it again from the directory of `_extension.yml`. The render reported
  a missing file and used the built-in strings.
- **After:** `load_language_file` receives the `ConfigValue` and calls
  `resolve_config_path`, which resolves a marked path against the project root.
  Unmarked values resolve as before.

Merging `language` across layers (GH #1568) is separate and out of scope.

## Work items

- [x] Failing test in `config_path_consumers.rs`: an extension format that ships
      `_language.yml`, used by a document in a subdirectory
- [x] Pass the value to `load_language_file`
- [x] Run the issue's example through `q2 render`
