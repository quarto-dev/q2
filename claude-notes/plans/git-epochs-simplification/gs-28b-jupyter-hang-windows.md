---
title: 'GS-28b: Windows nextest hangs in the Jupyter tests'
date: 2026-12-04
description: Analyzes why the full Test Suite on windows-latest never finishes (Jupyter tests still running after 3000 s) and fixes the hang or makes the tests fail fast. Not epic code; it blocks only the epic's request for a full Windows baseline.
status: done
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

- [x] Reproduce with a filter (`runners='["windows-latest"]'`, `filter='test(jupyter) | test(smoke_all)'`; run 47479504884 and later).
- [x] State what the hang is, from evidence. A kernel test starts a kernel, runs its setup cell, then the next cell reaches `status busy` and `execute_input` and nothing more arrives for 10 minutes. The test and its kernel are both alive, and in the one hung kernel py-spy captured, every thread was idle. See Notes from the runs.
- [x] Fail fast: `.config/nextest.toml` terminates the kernel tests on Windows after 10 minutes, so a hang is a failure and the run finishes (confirmed in four runs). `windows-dev.md` updated.
- [x] Fix a defect the investigation found: the daemon piped kernel stdout and stderr and never read them. A pipe holds 4 KiB on Windows, and ipykernel echoes its output there. `daemon.rs` now discards stdout and writes stderr to a file beside the connection file. The new test `test_kernel_that_writes_a_lot_to_its_terminal_still_serves` failed before the change and passes after.
- [x] Find the cause and fix the hang itself: **handed off** to strand `bd-teame0rv` (open, filed before this plan), because it is not epic code. This plan fails fast and records what it ruled out.

## Notes from the runs

All on `windows-latest`, dispatched from `feature/git-epochs` at `3f7704c2e`; a cold build takes 32 to 35 minutes.

- Run 47269527813 (an earlier filtered run): the Jupyter smoke render step passed in 2 s.
- Run 47470087203: cancelled by the agent while still compiling (the "Test Rust code" step includes the build); no evidence. The step start is not the test start.
- Run 47474011221, filter `test(jupyter_cells_see_their_own_document)`: **PASS in 3.522 s**.
- Run 47479504884, filter `test(jupyter) | test(smoke_all)`, 337 tests: `jupyter_cells_see_their_own_document`, `jupyter_inline_expressions::jupyter_inline_sees_state_from_earlier_cell`, `jupyter_markdown_goldens::jupyter_markdown_matches_goldens` and `smoke_all::smoke_all` were SLOW from the first minute and still running after 20 minutes (cancelled by the agent). Kernel tests that ran one at a time finished in 5 to 7 s. There were no `LEAK` lines. `retries = 2` applies to these tests (hence `TRY 3`).
- Unrelated failures seen in the same run: `smoke_all` reported 9 failing smoke-all cases (Typst regex mismatches, probably CRLF); `jupyter_kernel_cleanup_e2e::a_kernel_start_retried_after_a_port_conflict_leaves_no_kernel_behind` counted 2 kernel starts where 3 were expected; `jupyter_markdown_goldens::legacy_capture_payload_is_byte_identical_after_flip` failed in 12 s. None is explained; they are Windows baseline failures, not epic code.

### Runs on the plan branch, with a kernel trace and process snapshots

All used `test(jupyter) | test(smoke_all)` and the 10-minute cap. The trace was an environment-gated `eprintln!` of kernel spawn, connect, and every iopub message (commit `cf28861e8`). The snapshots listed processes and ran `py-spy dump` on each kernel every 2 minutes (commit `4a5b1e8d2`). Neither is on the landed branch; both stay in the branch's history.

- **Run 47534633381:** the cap works. `jupyter_inline_html_value` hung on try 1, was terminated at 10 minutes, and passed on try 2.
- **The orphan hypothesis is wrong.** During the hang the test process and its kernel (the venv `python.exe` launcher plus the real interpreter as its child) were both alive. Nothing was orphaned.
- **Runs 47548482878 and 47565222158:** in every hung test the trace shows the same thing. The setup cell works, then the next cell gets `status busy` and `execute_input`, then silence. The unread-pipe defect (above) was fixed between these runs, and the hang continued.
- **Run 47607878666:** the py-spy dump of the hung test's kernel shows every thread idle (`MainThread` in `IocpProactor`, `Shell channel` in `select`). The kernel was ipykernel 7.4.0, tornado 6.6.1, pyzmq 27.3.0, Python 3.12, on the Proactor event loop.
- **Run 47621454080:** the same filter with ipykernel 6.30.1 installed (the suspect was ipykernel 7.x dropping shell requests on Windows, [ipython/ipykernel#1529](https://github.com/ipython/ipykernel/pull/1529)). It **still hung**, with five tests killed by the cap, four of them within the same three seconds. So the hang is not specific to ipykernel 7. Four tests hanging at once points to a shared cause, not independent bad luck.
- The hung test differs from run to run and passes on retry, so nextest reports it as flaky. It is a real hang, not noise: each one costs up to 10 minutes per try.
- **Separate Windows failures, deterministic on all three tries** and not the hang: `presenter_goldens`, `stored_records_present_to_the_goldens`, `jupyter_markdown_matches_goldens`, `legacy_capture_payload_is_byte_identical_after_flip`, `record_splice_matches_legacy_splice_on_the_jupyter_fixtures`. `smoke_all` fails on every try after 250 to 380 s, and I did not separate its real failures from the hang.

## Handed off

The cause is not established. The findings are on strand `bd-teame0rv` (comment `c-fvo5oua4`, plus a final comment for the ipykernel 6.30.1 run). Leads for whoever continues: the simultaneous hangs (a shared resource such as ports chosen for several kernels started at once; compare `bd-leshm0xt`), and the kernel's silence after `execute_input` with idle threads.

To reproduce, dispatch `test-suite.yml` on `windows-latest` with `filter='test(jupyter) | test(smoke_all)'`. Expect about 35 minutes of build before the first test starts.

## Clears

[GS-29](gs-29-closeout.md) waits for this plan (its `depends-on` is every plan).
