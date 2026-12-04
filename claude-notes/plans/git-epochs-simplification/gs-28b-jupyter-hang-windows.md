---
title: 'GS-28b: Windows nextest hangs in the Jupyter tests'
date: 2026-12-04
description: Analyzes why the full Test Suite on windows-latest never finishes (Jupyter tests still running after 3000 s) and fixes the hang or makes the tests fail fast. Not epic code; it blocks only the epic's request for a full Windows baseline.
status: todo
depends-on: [gs-28]
lane: C
size: 2
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-28b"
files: ["claude-notes/instructions/windows-dev.md", ".github/workflows/test-suite.yml"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-28](gs-28-windows-run-d.md) (its notes, Windows run 1,
list the tests) · **Branch:** `plan/gs-gs-28b`.

## Goal

On Windows run 1 the full nextest run reached 156 failures and then hung in `execute_env_cli_e2e::jupyter_cells_see_their_own_document`,
`jupyter_markdown_goldens::*` and `smoke_all` (the log has `Engine 'jupyter' is registered but its runtime is not available`). A test that
runs for 3000 s or more is waiting on something, not running slowly: find what it waits on (a child process that never exits, a pipe
nobody drains, a handle held open) before changing any timeout. This plan is not about git epochs; it is here because a hang stops the
full Windows suite from giving the baseline GS-28 lacks.

## Work

- [ ] Reproduce with a filter (`runners='["windows-latest"]'`, `filter='test(jupyter)'`) and capture the process tree and each test's last output.
- [ ] State the cause from evidence. If it is a missing Jupyter runtime, the test should skip or fail within seconds with that message.
- [ ] Fix, or mark the tests with a runtime check; update `windows-dev.md`.
