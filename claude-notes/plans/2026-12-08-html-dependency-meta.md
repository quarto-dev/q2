---
title: "lua: add_html_dependency writes meta entries as meta tags"
date: 2026-12-08
description: "Issue 1506: quarto.doc.add_html_dependency ignored its meta field. Each entry now becomes a meta tag in the document head, as in Quarto 1."
status: done
---

**Strand:** bd-zc0r0jf5 ·
**Issue:** <https://github.com/quarto-dev/q2/issues/1506>

## Overview

Current behaviour: `quarto.doc.add_html_dependency({ ..., meta = {...} })`
lists `meta` in `UNSUPPORTED_FIELDS` (`crates/pampa/src/lua/quarto_doc.rs`),
so it warns Q-11-1 and writes nothing. Quarto 1 writes one
`<meta name="..." content="...">` tag per entry into `<head>`, and the
`shinylive` extension relies on that tag to find its service worker.

New behaviour: `meta` is a supported field. After the dedup early-return
(so once per distinct dependency), `add_html_dependency` appends one
HTML-escaped `<meta name content>` tag per entry to
`quarto.doc._text_includes` at `in-header`, the same channel
`quarto.doc.include_text("in-header", ...)` uses. Keys are sorted, because
Lua table iteration order is not stable.

## Work items

- [x] Move `meta` from `UNSUPPORTED_FIELDS` to `SUPPORTED_FIELDS`; add
      `dep_meta_tags` and `escape_html_attr` helpers; emit the tags.
- [x] Unit test `test_add_html_dependency_meta_becomes_header_meta_tags`
      (sorting, escaping, dedup, no warning). Retarget the two existing
      unsupported-field tests from `meta` to `links`.
- [x] Smoke-all fixture `crates/quarto/tests/smoke-all/filters/html-dependency-meta.qmd`,
      which checks the tag appears before `</head>` with no warnings. It
      fails on `main`.
