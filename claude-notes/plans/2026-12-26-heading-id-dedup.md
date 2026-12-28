---
title: 'Repeated headings can get duplicate ids (GH #1765)'
date: 2026-12-26
description: 'Give the qmd reader pandoc''s rule for repeated headings: a set of every id in use, instead of a counter per base id.'
status: done
braid:
  strand: bd-cjf31ps7
  priority: P2
---

**Strand:** bd-cjf31ps7. **Issue:** <https://github.com/quarto-dev/q2/issues/1765>

## Overview

The reader's header filter
(`crates/pampa/src/pandoc/treesitter_utils/postprocess.rs`) counted repeats per
base id. It recorded neither explicit ids nor the suffixed ids it generated, so
two headings could share an id:

| Headings | Before (HTML) | Now, as in pandoc |
|---|---|---|
| `# Intro {#setup}`, `# Setup`, `# Setup` | `setup`, `setup`, `setup-1` | `setup`, `setup-1`, `setup-2` |
| `# Step`, `# Step`, `# Step 1` | `step`, `step-2`, `step-1` | `step`, `step-1`, `step-1-1` |

The filter now keeps a set of all heading ids in use and takes the first free
`base`, `base-1`, `base-2`, and so on. The probe is `claim_unique_id` in
`crates/pampa/src/utils/autoid.rs`, shared with `dedup_scoped_heading_ids`,
which already worked this way.

Ids are assigned in one pass in document order. `# Setup` followed later by
`# Intro {#setup}` therefore still gives `setup` twice, as it does in pandoc,
because an explicit id is never renamed. Nothing warns about it yet; bd-8wf5brc8
tracks the related warning for two equal explicit ids.

## Work items

- [x] Failing reader tests in `test_heading_auto_id.rs`, with expected values
      checked against pandoc 3.13
- [x] Failing HTML pipeline test in `heading_id_after_expansion.rs`
- [x] Shared probe, and the reader switched to it
- [x] Snapshots: none changed in the workspace test run
- [x] End-to-end check with the `q2` binary, HTML and typst
