---
title: 'Template partials: call a listed partial by its full file name (GH #1713)'
date: 2026-12-25
description: 'Partials listed in template-partials now resolve by full file name as well as by stem, as in Quarto 1.'
status: done
braid:
  strand: bd-7suex80f
---

**Issue:** <https://github.com/quarto-dev/q2/issues/1713>

## Overview

`build_partial_resolver` (`crates/quarto-core/src/stage/stages/apply_template.rs`)
registered each `template-partials` entry under its file stem only. A partial or
template that called `$inner.html()$` failed with "Partial not found: inner.html",
although that is the only spelling Quarto 1 accepts.

Each listed partial is now registered under its stem and its full file name, as
`builtin_html_partials()` already does. Full names are added after all the stems,
so a full name wins over another partial's stem in any listing order.

Consequence: `$title-block.html()$` in a custom template now picks up a listed
`title-block.html` instead of the built-in one. This matches Quarto 1.

GH #1717, in the same stage, is a separate fix.

## Work items

- [x] Failing tests: both spellings from another partial, the built-in override,
      and full name against stem
- [x] Register the full file name in `build_partial_resolver`
- [x] Render the issue's example with the `q2` binary
