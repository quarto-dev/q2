---
title: 'Lua quarto.doc.attach_to_dependency'
date: 2026-12-08
description: 'Add quarto.doc.attach_to_dependency and its attachToDependency alias, so filters such as shinylive can add files to an HTML dependency after registering it.'
status: done
braid:
  strand: bd-vnj5bsgl
---

Strand bd-vnj5bsgl. Issue: https://github.com/quarto-dev/q2/issues/1504

## Overview

In Quarto 1 a filter can call `quarto.doc.attach_to_dependency(name, file)` to add a file to a dependency it registered with `add_html_dependency`. In q2 the function was `nil`, so the call failed the render. The `shinylive` extension relies on it.

Now `crates/pampa/src/lua/quarto_doc.rs` defines `attach_to_dependency` and the `attachToDependency` alias. The file is a path or a `{path, name}` table, resolved like `add_html_dependency` entries (`normalize_dep_file`). Each call is recorded in `quarto.doc._attachments`. `extract_html_dependencies` appends the attachments to the `resources` of the dependency with that name, skipping files it already has. Matching happens when the filter finishes, as in Quarto 1, so an attachment may come before the dependency is registered. An attachment whose dependency the filter never registers is dropped.

## Work items

- [x] Unit tests next to the `add_html_dependency` tests
- [x] `attach_to_dependency` / `attachToDependency` and the merge in `extract_html_dependencies`
