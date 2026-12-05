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

- [x] Reproduce with a filter (`runners='["windows-latest"]'`, `filter='test(jupyter)'`). Reproduced with `test(jupyter) | test(smoke_all)` (run 47479504884). The process tree was **not** captured: it needs a diagnostic step in the workflow, and a push.
- [ ] State the cause from evidence. Not done: the runtime is present (the test passes alone in 3.5 s), and the hang needs several kernel tests in flight. See Notes from the runs.
- [x] Fail fast: `.config/nextest.toml` terminates the kernel tests on Windows after 10 minutes; `windows-dev.md` updated. This is the safety net, not the fix.
- [ ] Find the cause and fix it (needs the process tree from a hung run; see Deferred to the owner).

## Notes from the runs

All on `windows-latest`, dispatched from `feature/git-epochs` at `3f7704c2e`; a cold build takes 32 to 35 minutes.

- Run 47269527813 (an earlier filtered run): the Jupyter smoke render step passed in 2 s.
- Run 47470087203: cancelled by the agent while still compiling (the "Test Rust code" step includes the build); no evidence. The step start is not the test start.
- Run 47474011221, filter `test(jupyter_cells_see_their_own_document)`: **PASS in 3.522 s**.
- Run 47479504884, filter `test(jupyter) | test(smoke_all)`, 337 tests: `jupyter_cells_see_their_own_document`, `jupyter_inline_expressions::jupyter_inline_sees_state_from_earlier_cell`, `jupyter_markdown_goldens::jupyter_markdown_matches_goldens` and `smoke_all::smoke_all` were SLOW from the first minute and still running after 20 minutes (cancelled by the agent). Kernel tests that ran one at a time finished in 5 to 7 s. There were no `LEAK` lines. `retries = 2` applies to these tests (hence `TRY 3`).
- Unrelated failures seen in the same run: `smoke_all` reported 9 failing smoke-all cases (Typst regex mismatches, probably CRLF); `jupyter_kernel_cleanup_e2e::a_kernel_start_retried_after_a_port_conflict_leaves_no_kernel_behind` counted 2 kernel starts where 3 were expected; `jupyter_markdown_goldens::legacy_capture_payload_is_byte_identical_after_flip` failed in 12 s. None is explained; they are Windows baseline failures, not epic code.

Candidate cause (not verified): the virtualenv `python.exe` launcher spawns the real interpreter, so killing it orphans the kernel with inherited pipes. Evidence needed: a process listing and handle owners while the run hangs.

## Deferred to the owner

- Push the plan branch, with the owner's agreement, so a Windows run can (1) confirm the 10-minute cap turns the hang into a failure, and (2) run a diagnostic step that lists processes while a `test(jupyter)` run hangs. Then fix the cause from that evidence.
