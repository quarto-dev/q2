---
title: '06 - Evidence-gated pruning loop (stub)'
date: 2026-11-19
description: 'Stub: an iterative, unattended spike that shrinks q2''s filter assembly one entry at a time, recording each verdict and its evidence in a resumable ledger, and never accepting a behavior change on its own.'
status: draft  # Stub from the 2026-10-05 and 2026-11-19 discussions; depends on plans 03, 04, and 05.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 and `quarto-pandoc-resources`, on a throwaway branch; durable pieces re-landed
**Depends on:** plans [03](03-registry-and-assembly.md), [04](04-replay-oracle.md),
[05](05-bundle-splitting.md)

## Goal

Find a near-minimum assembly of Q1's Lua filters such that q2's tests still run for all non-HTML
formats (pandoc HTML output is excluded: q2 generates HTML itself and the compatibility mode is
not exposed), and Q1's own tests still run on Q1's default assembly. It does not need to be a clean
job; it is a spike. Its output is the outline of how to break up and register the filters so q2
gets only what it needs.

## Rules for unattended running (from the 2026-10-05 discussion)

- Never edit Rust or Q1's default list; never push. Commit per accepted batch on the spike branch.
- The default verdict for an entry is **keep**. A removal needs a recorded identical-output verdict.
- Each stage has a budget and a stop rule (for example, stop when a full pass finds no new
  removals). Long runs write to a log.
- Tell any forked agent not to spawn sub-agents.
- If more trace data is needed, stop and land it as a separate foundational commit (epic rule).
- Every removal gets one of three verdicts: **removed** (output identical across the corpus and q2
  tests pass), **kept** (the removal breaks something), or **review queue** (tests pass but output
  differs; the filter stays and the diff goes to a file for a human). The loop never decides alone
  to accept a behavior change.

## Stages sketched in the 2026-10-05 session

1. Corpus capture and Q1-test feasibility (plan 04).
2. Census over the corpus (plan 04).
3. Registry granularity (plan 05).
4. Oracle calibration by mutation check (plan 04).
5. Leave-one-out with a ledger, starting with census no-ops, then the audit's inert list, then the
   rest. Ledger fields: `entry`, `tier`, `reason`, `evidence`, `needs_rust`, `run_id`, `verdict`.
6. Combine all removals together (interactions are possible); bisect with delta debugging if the
   combination fails; then the full gate (per-crate clippy and nextest, then the workspace run).
7. One union list first; per-format lists only if they pay.
8. Q1 parity and write-up: make Q1's default list a generated, asserted assembly, show Q1's tests
   or differential results unchanged, and write the keep-reasons from the ledger.

## Tiers (concept, not decisions)

The user asked for two tiers: filters that should obviously be excluded, and filters that should
arguably be excluded. In the session's reading:

- **Tier 1, obviously excluded:** machine-checkable. Entries that never change the document on any
  corpus fixture and are provably gated off by parameters q2 does not set; entries whose work Rust
  verifiably already does (removing them leaves output identical, or fixes a double-wrap); the
  shortcode, include, conditional-content, and profile filters, which have Rust equivalents already
  in the pipeline.
- **Tier 2, arguably excluded:** needs a human decision. Front-end features q2 has not built yet
  (excluding them deliberately regresses q2 output until Rust catches up, a roadmap decision, not a
  pruning one); filters where Q1 and Q2 interfere (the golden is itself wrong); bundled entries
  where excluding the front-end half needs the bundle split first.

The user's stated principle (2026-10-05): front-end, non-format-specific features that exist in Q1
but not in q2 should be excluded from q2's assembly *because* q2 needs to implement them. On
2026-11-19 the user chose to leave all per-filter decisions to later review sessions. So this plan
specifies the loop and its evidence format only. Tier-2 entries start in an `excluded-pending`
ledger state and stay in q2's assembly until a human rules on them. See the
[Tier-2 stub](research-tier2-front-end-features.md).

## Open design questions

- How are "interference" filters identified so that goldens are trustworthy (see plan 04)?
- What does the combined-run gate include, given Julia-engine and other environment-dependent
  failures in the workspace run on this machine?
- Where do the ledger and run logs live so a later session can resume (a file in the plan
  subdirectory, or in the spike worktree)?
- How is the ledger consumed afterward: does it become the `excluded` table of plan 03 directly?
- A budget for wall-clock time and agent usage per stage.

## Review findings (2026-11-20)

Evidence is marked: verified means a reviewer read the code; inferred means deduced.

Leave-one-out over the registry entries is feasible. Over bundle members it depends on plan 05.
What the stub is missing before it can become a real plan:

- **A definition of "removed."** Dropping a name from the list is not dropping the filter:
  construction side effects (load-time `filter = x()` calls), marker entries that carry behavior
  (`post-quarto` is both a marker and `file_metadata()`), and the unguarded
  `param("quarto-filters").entryPoints` loop all survive a list edit (plan 03 findings). Decide
  whether a removal is from the list, from the registry, or both.
- **A removal test.** Output equality needs plan 04\'s per-format comparison rules, which do not
  exist yet, and a corpus broad enough that an inert verdict means something. Known blind spots:
  subfloats (the draft plan\'s corpus is the first one to cover them), raw HTML tables,
  doubled-brace text, epub drafts and docx. A filter ranked inert by an incomplete corpus is the
  failure the mutation check exists to catch.
- **State-only entries.** `flags` and the init entries change nothing by themselves. Dropping
  `flags` silently disables the 18 gate definitions in `main.lua` (verified count; the earlier
  "19" was wrong), so such a removal must be explicit and tested in combination.
- **A ledger format** with a location, a per-stage budget and the gate set. The Julia-engine
  failures are already an open question there.
- **Throwaway-branch layout** for the combined run and the bisect.
- **Pins for filters that compatibility needs.** The ledger needs a "keep, needed by X" reason
  class: `crossref-preprocess-floats` for `bd-plcqhfcn`, and the filters whose Lua markers pair
  with `tex_fixup`.
- **Inert today means inert for q2 params, not for q2 inputs.** Nine gate parameters are never set
  by Rust (hidden, shiny, llms, manuscript, `clear-cell-options`, `custom-writer`, `has-bootstrap`,
  `drafts`, `html-table-processing`; verified). Those entries are inert by design today, but a
  front-end change that starts setting a parameter silently activates them. The ledger should
  record the parameter.

### TeX pass (2026-11-20)

The oracle for TeX output already exists in the TeX branch and the plan should name it:
`tex_goldens/*` (16 modules, 53 snapshots under `crates/quarto-core/tests/integration/snapshots/tex_*`)
render real `.tex` through the full Q1 chain, and the 51-document Q1 LaTeX smoke tier lives at
`crates/quarto/tests/smoke-all/tex/q1/` (manifest `manifest.toml`; copy under
`claude-notes/research/2026-11-22-q1-latex-smoke-corpus/corpus/`). Both run against `crates/quarto/tests/integration/{tex_q1_ported,tex_smoke_layout,tex_engines,tex_failures,tex_output_opt_ins,tex_pdf_render,tex_success_warnings}.rs`.
Any Lua byte change, pruning or assembly change shows up there. Add them to the gate set and the
corpus (plan 04). The six marker-pair entries and the crossref group are pin-class ledger entries
for the TeX family (plan 03).
