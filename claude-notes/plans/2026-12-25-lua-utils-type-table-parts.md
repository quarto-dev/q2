---
title: 'pandoc.utils.type names for table parts and attributes (bd-k20bs85j)'
date: 2026-12-25
description: 'pandoc.utils.type returns Row, Cell, AttributeList and so on, instead of the names of the Rust wrappers.'
status: done
braid:
  strand: bd-k20bs85j
---

Issue: <https://github.com/quarto-dev/q2/issues/1723>

## Overview

`pandoc.utils.type` gets the name of a userdata from `userdata_type_name` in
`crates/pampa/src/lua/utils.rs`. Table parts and the attributes proxy had no
case there, so they fell back to the metatable's `__name`, which is the Rust
type name (`LuaRow`, `LuaAttributesProxy`).

Each of these types now has a case that returns pandoc's name: `TableHead`,
`TableBody`, `TableFoot`, `Row`, `Cell`, `Caption` and `AttributeList`.
`el.classes` already reports `List`, as in pandoc, so it needs no change.

## Work items

- [x] Failing test in `crates/pampa/tests/integration/test_lua_utils.rs`
- [x] Add the missing cases to `userdata_type_name`
- [x] Compare the issue's filter in `q2 render` with pandoc
