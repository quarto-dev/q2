---
title: 'Accept an extension that contributes only revealjs-plugins'
date: 2026-12-26
description: 'A manifest whose only contribution is `revealjs-plugins` loads, so an extension that embeds one loads too.'
status: done
braid:
  strand: bd-y210cwow
---

## Overview

Issue: <https://github.com/quarto-dev/q2/issues/1715>

`parse_contributes` (`crates/quarto-core/src/extension/read.rs`) refuses an
`_extension.yml` that contributes only `revealjs-plugins`. When such an
extension is embedded and the outer extension's `revealjs` format names it,
`expand_embedded_names` can't find it, and the whole outer extension fails to
load (Q-16-1, then Q-16-14).

New behaviour: `revealjs-plugins` counts as a contribution. The outer extension
loads, its other formats render, and its `revealjs` format gives the existing
Q-16-18 warning. Applying plugins stays out of scope (#1614).

Side effect: a top-level plugin-only extension also loads, where it used to be
reported as Q-16-1.

## Work items

- [x] Tests in `crates/quarto-core/tests/integration/extension_embedded.rs`
- [x] `Contributes::revealjs_plugins` and its parsing and validation
- [x] Render the issue's example with `q2`
