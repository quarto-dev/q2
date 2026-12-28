---
title: 'Attach files to a dependency another filter registered'
date: 2026-12-26
description: 'Match quarto.doc.attach_to_dependency files to dependencies once the whole filter list has run, so the two calls can come from different filters.'
status: done
braid:
  strand: bd-cnaro9lz
---

Strand bd-cnaro9lz. Issue: https://github.com/quarto-dev/q2/issues/1720

## Overview

Each Lua filter runs in its own Lua state, and `extract_html_dependencies` (`crates/pampa/src/lua/quarto_doc.rs`) matched attachments only to the dependencies of that state. A file attached to a dependency that another filter registered was dropped without a message.

Now each filter also returns its attachments (`FilterOutput::dependency_attachments`). `apply_lua_filters_with` and `apply_filters_with` merge them into the dependencies by name after the last filter, with `merge_dependency_attachments`. Files a dependency already has are skipped, so merging twice is harmless. The order of the filters doesn't matter, as in Quarto 1.

Not covered: filters on both sides of `quarto` in the `filters` list, and a shortcode paired with a filter. quarto-core runs and stores those separately (bd-mdc7bmwm).

## Work items

- [x] Render test with two filters, in both orders, and a pampa test for the merge
- [x] Return attachments from each filter and merge them after the list has run
- [x] File the follow-up for attachments across stages
