---
title: 'Lua: add quarto.utils.resolve_path_relative_to_document (#1698)'
date: 2026-12-23
description: 'Adds the Quarto 1 helper that finds a file next to the input document, which was missing from the Lua API.'
status: done
---

Strand: bd-n1yaph19. Issue: [#1698](https://github.com/quarto-dev/q2/issues/1698).

## Overview

`quarto.utils.resolve_path_relative_to_document` was `nil`, so a Quarto 1 filter that calls it stopped with "attempt to call a nil value". Quarto 1 defines it in `init.lua` as `resolvePath`: a relative reference is joined onto the working directory, which is the document's directory when Pandoc runs. Rooted paths, `scheme://` URLs, `data:` URIs and `#` references come back unchanged.

## Design

- It is registered in `crates/pampa/src/lua/host_context.rs`, because the document's path comes from `HostContext::input_file`. Filters and shortcodes both register that context.
- The base is the document's directory, not the process's working directory, which q2 does not move per document.
- The result has forward slashes and collapsed `.` and `..`, like `quarto.utils.resolve_path`.
- Without a host there is no document, so a relative path stays relative, as `resolve_path` does without a script.

## Work items

- [x] Failing unit tests in `host_context.rs` and a failing CLI test with the document in a subdirectory
- [x] Register the function
- [x] Document it in `docs/guides/authoring/lua-filters.qmd`
