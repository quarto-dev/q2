---
title: "Top-level environment title filter params"
date: 2026-12-07
status: done
description: "Pass environment-proof/remark/solution-title as top-level filter params so proofs honor lang (GH 1472)."
---

Strand: bd-1wo4ozcl. Issue: https://github.com/quarto-dev/q2/issues/1472

## Overview

`envTitle()` in `resources/pandoc-filters/filters/crossref/format.lua` reads
`param("environment-<type>-title", default)`. `insert_language` in
`crates/quarto-core/src/pandoc_filters/params.rs` only nested the terms under
`language`, so docx proofs stayed "Proof." under `lang: nl`. It now also copies
the three `environment-*-title` terms to the top level of the params blob.

## Work items

- [x] Unit test on the params blob with `lang: nl`
- [x] Emit the three top-level params
- [x] Update the key-set snapshot
