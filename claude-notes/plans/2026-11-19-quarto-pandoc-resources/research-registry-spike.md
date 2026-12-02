---
title: 'Research: the filter-registry spike'
date: 2026-12-02
description: 'Records what the throwaway spike branch spike/filter-registry proved about a registry plus an assembly list reproducing Quarto 1''s filter list, with the checks and dates.'
status: draft  # History only; the registry and loader specification is plan 03a.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Specification:** [03a](03a-seam-shared-repo.md)

## What the spike proved (branch `spike/filter-registry`, commit `58f53899e`)

Throwaway and local. Two files: `main.lua` (+62, -1) and `q2-assembly.lua` (+109), no tests, no
comparison output. It published every entry of the eight group tables in
`_quarto.filter_registry[name]` (failing on a duplicate), and, under an environment variable,
replaced `quarto_filter_list` with the list resolved from `q2-assembly.lua` (92 names: 36 before the
crossref group, 6 in it, 50 after; the crossref group stays conditional on `assign_crossref_numbers`).
The spike omits `post-render-docx-fixups`: the carried tree\'s default list has **93** entries, and the
spike\'s assertion fails with "length differs: 92 vs 93" until the entry is added (verified 2026-11-24).
`QUARTO2_SPIKE_ASSERT_IDENTICAL=1` checks the length and the per-entry table identity against Q1\'s
own list. The commit message says "intended to be behaviour-identical".

What was established on 2026-11-20: **list identity**, shown by rerunning pandoc 3.13 with and without
the spike variables on one param set (both dumped the same 92 names and the assertion passed; both then
failed identically at `main.lua:832` because the hand-made params were too sparse). **Output identity
was shown on 2026-11-24:** with `post-render-docx-fixups` added to the spike\'s list (93 entries), all
24 recordings replay byte-equal (epub equal under `quarto-output-extract compare`) with
`QUARTO2_SPIKE_ASSEMBLY=1` and `QUARTO2_SPIKE_ASSERT_IDENTICAL=1` (table identities asserted). A
separate scratch prototype of the explicit-path loader, with the shim loaded by `dofile` from a stub
profile, was byte-identical on all 18 docx, pptx and typst recordings natively and under pandoc.wasm
3.13 (the first `assign_crossref_numbers()` call comes after "profile loaded"; epub and TeX are not in
that comparison). The 241-of-243 test result in the earlier plan was an observation on 2026-10-05 against
tag v1.11.3 and was not rerun. The duplicate `"manuscript filtering"` was renamed to
`"... (unroll)"` (`main.lua:646` in the spike), so its name list is not byte-identical to Q1\'s. The
survey\'s 92-name list predates `post-render-docx-fixups` (added 2026-10-21, `08a1d37da`) and
the entries Q1 added since (plan 00). Q1\'s own `main.lua` at the base builds 94 top-level entries for each of
typst, html, docx and latex (verified 2026-12-01, spike item 7, by dumping the list), against 90 at v1.11.6.
