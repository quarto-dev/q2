---
title: 'Lua warn() messages that start with a newline'
date: 2026-12-07
description: 'Keep the message of a Lua warn() call whose text starts with a newline, instead of showing an empty Q-11-1 warning.'
status: done
braid:
  strand: bd-0yeuo63t
---

Strand bd-0yeuo63t. Issue: https://github.com/quarto-dev/q2/issues/1465

## Overview

`pandoc_warning_texts(stderr, false)` in `crates/quarto-core/src/pandoc_filters/diagnostics.rs` keeps only the header line of a warning. A Lua `warn("\nmsg")` leaves a header with no text, so `Q-11-1` showed an empty message. Now an empty header folds the following non-empty lines into the entry.

## Work items

- [x] Unit test with the stderr shape from the issue
- [x] Fold continuation lines when the header is empty
