---
title: 'LaTeX test audit epic: plans'
date: 2026-12-04
description: 'The individual plans of the LaTeX test audit epic, by block, with their status and dependencies.'
status: done  # all 9 plans done; the fix plans are written (2026-12-05-latex-fix-plans-overview.md)
---

The plans of the [LaTeX test audit epic](../2026-12-04-latex-test-audit-epic.md). Each plan holds its own checklist, scope and acceptance. Every dependency is a whole plan; plans marked done record finished work with the commands that reproduce it.

## Block 1: Audit (done)

| Plan | Title | Status | Size | Depends on |
|---|---|---|---|---|
| [1.4](01.4-latex-test-audit.md) | LaTeX test audit (reproducible) | done | L | nothing |

## Block 3: Tests, runs and fix plans

| Plan | Title | Status | Size | Depends on |
|---|---|---|---|---|
| [3.1](03.1-verify-audit-verdicts.md) | Verify the audit verdicts | done | S | [1.4](01.4-latex-test-audit.md) |
| [3.2](03.2-split-bundled-expect-fail-documents.md) | Split bundled expected-failure documents | done | M | [1.4](01.4-latex-test-audit.md) |
| [3.3](03.3-port-q1-gap-tests.md) | Port Quarto 1 tests for the gaps | done | L | [3.1](03.1-verify-audit-verdicts.md), [3.2](03.2-split-bundled-expect-fail-documents.md) |
| [3.4](03.4-new-smoke-tests.md) | New smoke tests for untested features | done | L | [3.1](03.1-verify-audit-verdicts.md), [3.2](03.2-split-bundled-expect-fail-documents.md) |
| [3.5](03.5-confirm-and-run.md) | Confirm on Quarto 1 and run on q2 | done | M | [3.2](03.2-split-bundled-expect-fail-documents.md), [3.3](03.3-port-q1-gap-tests.md), [3.4](03.4-new-smoke-tests.md), [3.7](03.7-pdf-level-tests.md), [3.8](03.8-book-projects.md) |
| [3.6](03.6-fix-plans.md) | Fix plans for the defects the tests expose | done | M | [3.5](03.5-confirm-and-run.md) |
| [3.7](03.7-pdf-level-tests.md) | PDF-level tests for features judged on the produced PDF | done | XL | [3.1](03.1-verify-audit-verdicts.md), [3.2](03.2-split-bundled-expect-fail-documents.md) |
| [3.8](03.8-book-projects.md) | Book projects with a TeX-family format | done | S | [3.2](03.2-split-bundled-expect-fail-documents.md) |

## Running the plans in separate sessions

- **Branch.** `latex-test-audit`, cut from `feature/tex-output` (tip `9e7e711c7` when cut), in workspace-3. Give each plan its own branch (`plan/latex-audit-<id>`) cut from it and merge back with `git merge --no-ff`. Do not push: Gordon pushes. Workspace-2 holds `feature/tex-output`; nobody edits there.
- **Warm build and TinyTeX.** Every test plan runs the tex tier (`SMOKE_FILTER=tex/ cargo nextest run -p quarto -E 'binary(integration) & test(smoke_all::)' --no-capture`, about 194 seconds once built, with `$HOME/Library/TinyTeX/bin/universal-darwin` on PATH).
- **Hot files; run in order.** `crates/quarto/tests/smoke-all/tex/*/manifest.toml` (plans 3.2, 3.3, 3.4, 3.7), `claude-notes/research/2026-12-04-latex-test-audit/data/*.json` (3.1, 3.5).
- **Models.** Sonnet for the review agents; the briefs are in `claude-notes/research/2026-12-04-latex-test-audit/data/`.
- **Rules from the repo.** TDD; `cargo nextest run`, never piped through `tail`; `.claude/rules/integration-tests.md` for test layout; American spelling; no braid strands for work in these plans; no fixes here (plan 3.6 writes plans only).

## Order

1.4 is done. Then 3.1 (verify the verdicts); 3.2 (split the bundled expected failures); then 3.3 (port), 3.4 (new tests, all untested and weak features) and 3.7 (PDF-level tests) in that order or in parallel sessions if their `manifest.toml` edits are kept apart; then 3.5 (confirm on Quarto 1 and run on q2); then 3.6 (fix plans).


## Result of plan 3.6

The fix plans are in [the overview](../2026-12-05-latex-fix-plans-overview.md): nine fix plans and one follow-up plan, owning all 61 expected-failure documents.
