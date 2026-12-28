---
title: 'pandoc.path.join restarts at an absolute part (bd-g1nkvkg4)'
date: 2026-12-25
description: 'A later absolute part now discards the parts before it, as in Pandoc.'
status: done
braid:
  strand: bd-g1nkvkg4
---

Issue: <https://github.com/quarto-dev/q2/issues/1719>

## Overview

`pandoc.path.join({'/a', '/b/c'})` returned `/a/b/c`. Pandoc returns `/b/c`,
and filters rely on that to join a base directory with a path that may already
be absolute.

The `join` closure in `crates/pampa/src/lua/path.rs` stripped the leading
separators of every part after the first. Without the strip, `PathBuf::push`
gives Pandoc's result. Empty parts are still skipped, because pushing one adds a
trailing separator, while Pandoc gives `a` for `{'a', ''}`.

The expected values in the tests come from running `pandoc lua` (3.13).

## Work items

- [x] Give the leading-slash and empty-part tests exact expected values, and
  see the leading-slash test fail
- [x] Remove the strip in `join`
- [x] Check the issue's example with `q2 render`
