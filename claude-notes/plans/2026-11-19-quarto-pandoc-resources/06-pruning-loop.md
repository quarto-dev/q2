---
title: '06 - Evidence-gated pruning loop (stub)'
date: 2026-11-19
date-modified: 2026-11-20
description: 'Stub: an iterative, unattended spike that shrinks the list in q2''s host profile one entry or member at a time, recording each verdict and its evidence in a resumable ledger, and never accepting a behavior change on its own.'
status: draft  # Stub from the 2026-10-05 and 2026-11-19 discussions; depends on plans 04, 05 and 03 and on the user's Tier 2 and interference rulings; does not gate the repo's first push.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 only for the verdicts (they edit q2\'s profile, not the shared repo); the shared
repo only if a removal needs a split that plan 05 did not provide. Throwaway branch; durable pieces
re-landed.
**Depends on:** plans [04](04-replay-oracle.md), [05](05-bundle-splitting.md),
[03](03-registry-and-assembly.md)
**Runs:** after plan 03; it edits only q2\'s profile, so it can run before or after the repo\'s first push

## Goal

Find a near-minimum list of Q1\'s Lua filters for q2\'s profile such that q2\'s tests still run for
all non-HTML formats (pandoc HTML output is excluded: q2 generates HTML itself and the
compatibility mode is not exposed), and Q1\'s own tests still run on Q1\'s default list. It does not
need to be a clean job; it is a spike. Its output is the outline of what q2 needs.

Because the list lives in q2\'s profile, pruning changes no shared file. That is one of the design\'s
benefits: the shared repo is not edited for q2\'s sake, and Q1 is untouched by construction.

## Rules for unattended running (from the 2026-10-05 discussion)

- Never edit Rust or Q1\'s default list; never push. Commit per accepted batch on the spike branch.
- The default verdict for an entry or member is **keep**. A removal needs a recorded identical-output
  verdict.
- Each stage has a budget and a stop rule (for example, a full pass finds no new removals). Long
  runs write to a log.
- Tell any forked agent not to spawn sub-agents.
- If more trace data is needed, stop and land it as a separate foundational commit (epic rule).
- Every removal gets one of three verdicts: **removed** (output identical across the corpus and q2
  tests pass), **kept** (the removal breaks something), or **review queue** (tests pass but output
  differs; the filter stays and the diff goes to a file for a human). The loop never decides alone
  to accept a behavior change.

## Stages sketched in the 2026-10-05 session

1. Corpus and identity oracle (plan 04).
2. Census over the corpus (plan 04).
3. Registry granularity (plan 05).
4. Oracle calibration by mutation check (plan 04).
5. Leave-one-out with a ledger, starting with census no-ops, then the audit\'s inert list, then the
   rest. Ledger fields: `entry`, `tier`, `reason`, `evidence`, `needs_rust`, `run_id`, `verdict`,
   plus `formats` (a removal is "keep for typst, epub and tex", valid per format only if the trace
   shows the entry self-gated, since about 16 `post-render-*` constructors return `{}` on a mismatch)
   and `side` (`rust`, `lua`, `undecided`, from plan 04\'s interference screen; the user decides it).
6. Combine all removals together (interactions are possible); bisect with delta debugging if the
   combination fails; then the full gate (per-crate clippy and nextest, then the workspace run).
7. One union list first; per-format lists only if they pay (the profile\'s assembly already branches
   on format, so this is largely settled).
8. Q1 parity and write-up: show Q1\'s tests or differential results unchanged and write the
   keep-reasons from the ledger.

## What a removal is

(Plan 03 and 05 facts.)

- Dropping a name from the list is not dropping the filter: construction side effects (the
  load-time `filter = x()` calls), marker entries that carry behavior (`post-quarto` is a marker
  and `file_metadata()`), and the unguarded `param("quarto-filters").entryPoints` loop all survive a
  list edit. Decide whether a removal is from the list, from the registry, or both; with the
  profile it is the list.
- State-only entries (`flags`, the init entries) change nothing by themselves. Dropping `flags`
  silently disables the 18 gate definitions in `main.lua` (verified count; the earlier figure of 19
  was wrong), so such a removal is explicit and tested in combination.
- **At least nine** gate parameters are never set by Rust. The 2026-11-20 re-check (grep of the
  `insert` and `json!` sites in `pandoc_filters/`, `pandoc_target/` and `pandoc_write.rs`, zero hits
  each) found none emitted for `keep-hidden`, `remove-hidden`, `clear-hidden-classes`,
  `is-shiny-python`, `llms-txt`, `manuscript-url`, `notebook-links`, `clear-cell-options`,
  `custom-writer`, `has-bootstrap`, `drafts` and `html-table-processing`, so "nine" is a subset.
  A literal-key grep also finds keys the filters read but Rust does not emit: `adaptive-text-highlighting`,
  `cites-index-file`, `refs-target-identifier`, `code-fold`, `code-summary`, `crossref-input-type`,
  `crossref-resolve-refs`, `draft-mode`, `fig-responsive`, `has-resource-path`, `html-math-method`,
  `ipynb-title-block`, `lua-profiler-output`, `notebook-context`, `ojs`, `output-location`,
  `produce-source-notebook`, `shiny-python-exec`, `shortcodes` and `toc-title-document` (`listings`
  reaches pandoc as `--listings` through `format_defaults.rs:418`, not as a filter parameter; a grep
  for literal keys does not cover `param(kFoo)` constant reads; `normalize/draft.lua` reads
  `meta.draft` and `meta["draft-mode"]` from the document, and the `drafts` parameter is only the
  project-level list). These entries are inert by design today. A front-end change that starts
  setting a parameter silently activates them, so the ledger records the parameter beside the entry,
  and each `inert` entry carries a q2 test that the gate key is absent (plan 03, "Excluded entries").

## Ledger pin classes

A "keep, needed by X" class, because inertness on the corpus is not the same as safe to remove:

- **Subfloat compatibility.** `crossref-preprocess-floats` is the only writer of `parent_id` and
  `has_subfloats` (`bd-plcqhfcn`); the group does not run for external-numbering formats, so a
  corpus without a subfloat fixture ranks it inert ([note](research-subfloat-numbering-gap.md)).
- **TeX marker pairs.** The entries that emit the `tex_fixup` markers (six pairs in plan 03\'s table;
  20 Rust slots in all), plus the crossref group, `post-render-latex-fixups`,
  `layout-meta-inject-latex-packages` and `post-render_extended_nodes`. This class reads from plan
  03\'s q2-owned slot-to-entry mapping file, so the link is machine-checkable.
- **Parameters the TeX family reads** (`pdf-engine`, `reference-location`, `citation-location`,
  `text-highlighting`, `cite-method`, `number-sections`, `number-depth`).

## Oracles

The gate set includes the replay identity mode and recordings (plan 04) and the TeX oracle:
`tex_goldens/*` (15 modules plus `mod.rs`, 53 snapshots) and the 51-document Q1 LaTeX smoke tier, run by
the `crates/quarto/tests/integration/tex_*` tests, both refreshed at Q1\'s head by plan 00. Any Lua byte
change, pruning or list change shows up there.

## Tiers (concept, not decisions)

The user asked for two tiers: filters that should obviously be excluded, and filters that should
arguably be excluded.

- **Tier 1, obviously excluded:** machine-checkable. Entries that never change the document on any
  corpus fixture and are provably gated off by parameters q2 does not set; entries whose work Rust
  verifiably already does (removing them leaves output identical, or fixes a double-wrap); the
  shortcode, include, conditional-content, and profile filters, which have Rust equivalents.
- **Tier 2, arguably excluded:** needs a human decision. Front-end features q2 has not built yet
  (excluding them deliberately regresses q2 output until Rust catches up, a roadmap decision, not a
  pruning one); filters where Q1 and Q2 interfere (the golden is itself wrong); bundled entries
  where excluding the front-end half needs the bundle split.

The user\'s stated principle (2026-10-05), confirmed 2026-11-20: format-agnostic, front-end features that
exist in Q1 but not in q2 are **missing q2 features**, and should leave q2\'s list *because* q2 needs to
implement them. Until Rust has them, option 1 (keep the Q1 Lua running in pandoc) carries them; the
destinations are option 2 (a Rust transform) or option 4 (drop deliberately). A pampa-hosted Lua stage
(option 3) is out of scope. Filters that are writer-side (raw HTML table conversion, `code_filename`,
the late `fig-alt` consumers, the non-HTML layout panels) stay in pandoc until a writer replaces them.
On 2026-11-19 the user chose to leave all per-filter decisions to separate sessions. So this plan
specifies the loop and its evidence format only. Tier-2 entries start in an `excluded-pending` ledger
state and stay in q2\'s list until a human rules on them
([Tier-2 note](research-tier2-front-end-features.md)).

## What this stub is missing before it is a real plan

- A per-format comparison rule from plan 04, which does not exist yet (the definition of "removed" is
  settled above).
- A corpus broad enough that "inert" means something (plan 04 gaps: subfloats, raw HTML tables,
  doubled-brace text, epub drafts, docx).
- A ledger format with a location, a per-stage budget and the gate set.
- Granularity: leave-one-out over about 93 entries is feasible; over bundle members it needs plan 05.
- Throwaway-branch layout for the combined run and the bisect.

## Open design questions

- Interference filters are identified by plan 04\'s three-signal screen (a recommendation); the user
  rules on each flagged entry.
- What does the combined-run gate include, given the Julia-engine and other environment-dependent
  failures in the workspace run on the reference machine?
- Where do the ledger and run logs live so a later session can resume (a file in the plan
  subdirectory, or in the spike worktree)?
- How is the ledger consumed afterward: does it become the profile\'s `excluded` table directly?
- A budget for wall-clock time and agent usage per stage.
