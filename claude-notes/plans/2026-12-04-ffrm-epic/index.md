---
title: 'FFRM epic: plans'
date: 2026-12-04
description: 'The individual plans of the FFRM epic, by block, with their status and dependencies.'
status: open  # 4 plans done, 14 open
---

The plans of the [FFRM epic](../2026-12-04-ffrm-epic.md). Each plan holds its own checklist, scope and acceptance. Every dependency is a whole plan; plans marked done record finished work with the commands that reproduce it.

## Block 1: Foundations (done)

| Plan | Title | Status | Size | Depends on |
|---|---|---|---|---|
| [1.1](01.1-andrew-matrix-transcription.md) | Transcribe Andrew's matrix | done | S | nothing |
| [1.2](01.2-dry-run-pipeline.md) | Dry-run pipeline: probes, smoke inventory, scripted matrix | done | M | nothing |
| [1.3](01.3-matrix-page-project.md) | The matrix page project | done | M | [1.1](01.1-andrew-matrix-transcription.md), [1.2](01.2-dry-run-pipeline.md) |
| [1.5](01.5-andrew-guide-nuances.md) | Andrew's guide: what to adopt | done | S | [1.1](01.1-andrew-matrix-transcription.md) |

## Block 2: Evidence

| Plan | Title | Status | Size | Depends on |
|---|---|---|---|---|
| [2.1](02.1-per-document-smoke-results.md) | Per-document smoke results for every format | open | M | [1.2](01.2-dry-run-pipeline.md) |
| [2.2](02.2-rust-test-evidence.md) | Rust test-suite evidence | open | L | [1.2](01.2-dry-run-pipeline.md) |
| [2.3](02.3-calibrate-against-nov-10.md) | Calibrate against the November 10 chart | open | M | [1.2](01.2-dry-run-pipeline.md) |
| [2.4](02.4-differential-evidence.md) | Differential evidence: Quarto 1 versus q2 output | open | XL | [1.2](01.2-dry-run-pipeline.md), [1.5](01.5-andrew-guide-nuances.md) |

## Block 4: The feature hierarchy

| Plan | Title | Status | Size | Depends on |
|---|---|---|---|---|
| [4.1](04.1-complete-feature-pot.md) | Complete the feature pot | open | M | [1.2](01.2-dry-run-pipeline.md) |
| [4.2](04.2-opus-hierarchy-pass.md) | Opus hierarchy pass | open | L | [4.1](04.1-complete-feature-pot.md) |
| [4.3](04.3-rollup-and-parent-judgment.md) | Roll-up rule and parent judgment | open | M | [4.2](04.2-opus-hierarchy-pass.md) |
| [4.4](04.4-fill-cell-levels.md) | Fill cell levels by LLM audit, per feature and format | open | XL | [2.1](02.1-per-document-smoke-results.md), [2.2](02.2-rust-test-evidence.md), [2.3](02.3-calibrate-against-nov-10.md), [4.2](04.2-opus-hierarchy-pass.md), [4.3](04.3-rollup-and-parent-judgment.md), [2.4](02.4-differential-evidence.md) |

## Block 5: Methodology, skill and closeout

| Plan | Title | Status | Size | Depends on |
|---|---|---|---|---|
| [5.1](05.1-q1-matrix-testing-strategy.md) | Q1 matrix probes as per-format smoke tests | open | XL | [1.2](01.2-dry-run-pipeline.md), [2.1](02.1-per-document-smoke-results.md) |
| [5.2](05.2-ffrm-skill.md) | The FFRM skill | open | M | [4.2](04.2-opus-hierarchy-pass.md), [4.3](04.3-rollup-and-parent-judgment.md), [5.5](05.5-snapshots-log-export.md) |
| [5.3](05.3-page-polish.md) | Page polish and browser verification | open | S | [4.2](04.2-opus-hierarchy-pass.md) |
| [5.4](05.4-closeout.md) | Closeout | open | S | [4.4](04.4-fill-cell-levels.md), [5.1](05.1-q1-matrix-testing-strategy.md), [5.2](05.2-ffrm-skill.md), [5.3](05.3-page-polish.md), [2.4](02.4-differential-evidence.md), [5.5](05.5-snapshots-log-export.md), [5.6](05.6-ingest-latex-results.md) |
| [5.5](05.5-snapshots-log-export.md) | Snapshots, log and Andrew's one-page export | open | M | [4.3](04.3-rollup-and-parent-judgment.md), [1.5](01.5-andrew-guide-nuances.md) |
| [5.6](05.6-ingest-latex-results.md) | Ingest the LaTeX results once LaTeX is on main | open | S | [4.3](04.3-rollup-and-parent-judgment.md) |

## Moved to the LaTeX test audit epic

These plans keep their ids and live in `claude-notes/plans/2026-12-04-latex-test-audit-epic/` on the LaTeX branch: 1.4 (LaTeX test audit (reproducible)), 3.1 (Verify the audit verdicts), 3.2 (Split bundled expected-failure documents), 3.3 (Port Quarto 1 tests for the gaps), 3.4 (New smoke tests for untested features), 3.5 (Confirm on Quarto 1 and run on q2), 3.6 (Fix plans for the defects the tests expose), 3.7 (PDF-level tests for features judged on the produced PDF).

## Running the plans in separate sessions

- **Branch.** `feature/ffrm`, cut from latest `origin/main`, in its own worktree (`.worktrees/ffrm`). Give each plan its own branch (`plan/ffrm-<id>`) cut from it and merge back with `git merge --no-ff`. Do not push: Gordon pushes.
- **No LaTeX here.** This tree builds nothing on the LaTeX branch; LaTeX evidence enters through plan 5.6 after it merges to main.
- **Warm build.** Plans 2.1, 2.2 and 5.1 run `cargo nextest` and need a built workspace.
- **Hot files; do not edit in parallel.** `dev-docs/feature-format-matrix/features.json` (plans 4.2, 4.3, 4.4, 5.5, 5.6), `crates/quarto/tests/smoke-all/**/manifest.toml` (5.1), `dev-docs/feature-format-matrix/ffrm.py` (4.3, 5.3, 5.5). Run the plans of one hot file in the order of their numbers.
- **Models.** Sonnet for review and mapping agents, Opus for the hierarchy pass (4.2) and disputed cells (4.4).
- **Rules from the repo.** `cargo nextest run`, never piped through `tail`; American spelling; no braid strands for work in these plans; render notes with `q2 render --strict <files>` before any push.

## Lanes

| Lane | Plans | Needs |
|---|---|---|
| A. Evidence | 2.1, 2.2, 2.3, 2.4 | a warm build; 2.3 a second build at `929891fa5` (or Andrew's evidence files); 2.4 a browser and Quarto 1 |
| B. Tests | 5.1 after 2.1 | a warm build, a scratch Quarto 1 checkout |
| C. Hierarchy | 4.1, 4.2, 4.3, then 4.4; 5.2, 5.3, 5.5; 5.6 once LaTeX has merged | Opus for 4.2 |
| Close | 5.4 | everything else |
