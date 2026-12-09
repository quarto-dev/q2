---
title: "lua: add_html_dependency keeps script and stylesheet attribs"
date: 2026-12-08
description: "Carry the attribs sub-field of add_html_dependency entries (e.g. type=module) onto the emitted script and link tags (GH #1507)."
status: done
---

- **Strand:** bd-u7yxqm2b
- **Issue:** <https://github.com/quarto-dev/q2/issues/1507>

## Overview

Before: `quarto.doc.add_html_dependency` read only `path` and `name` from a
`{path, ...}` table entry. The `attribs` sub-field (Quarto 1 writes it on the
tag, e.g. `type="module"`) was dropped with no warning, so module scripts were
loaded as classic scripts and failed in the browser.

After: `attribs` is kept on `DependencyFile` (`crates/pampa/src/lua/quarto_doc.rs`),
sorted by name, with attribute names validated at registration. It round-trips
through the Lua-side registry and through serde (an optional `attribs` map, so
stored engine captures keep deserializing). `store_html_dependencies`
(`crates/quarto-core/src/dependency.rs`) attaches it to script and stylesheet
artifacts via `Artifact::with_link_attribs`, which the built-in templates
already render. Resources get no tag, so their `attribs` are unused.

## Work items

- [x] `DependencyFile.attribs`, `with_attribs`, serde repr, name validation
- [x] Parse in `normalize_dep_file`; round-trip in `dep_file_to_lua` / `dep_file_from_lua`
- [x] Attach to artifacts in `store_html_dependencies`
- [x] Unit tests (Lua registration, validation, serde, artifact attribs)
- [x] End-to-end render of the issue's repro
