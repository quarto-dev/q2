---
title: 'Jupyter tests hang on Windows CI: zeromq FairQueue spin (bd-teame0rv)'
date: 2026-12-08
description: 'Jupyter-engine tests hang forever on Windows CI; the leading explanation is zeromq 0.6 spinning in FairQueue once the coop budget is spent. A failing test reproduces the spin locally, and moving from the runtimed fork to jupyter-zmq-client 3 (zeromq 0.7) fixes it.'
status: done  # fix merged in #1498; the Windows CI recurrence check is open (see the checklist)
braid:
  strand: bd-teame0rv  # dependency move tracked in bd-g2ha0uee (discovered-from)
  priority: P1
  labels: [windows]
---

**Branch:** `braid/bd-teame0rv-jupyter-hang-windows`, based on `main`.
**Strands:** bd-teame0rv (the hang), bd-g2ha0uee (the dependency move). Out of
scope: the session-layer findings in bd-j6fm89sc.

## Overview

On `windows-latest`, a few Jupyter-engine integration tests never return. The
first Windows run (run 46406124684) finished 20510 of 20513 tests, then sat on
three Jupyter tests until GitHub cancelled the job at the 6 h limit. Later runs
narrowed it down: a kernel test passes alone in about 3.5 s, the hang shows only
with several kernel tests in flight, and the hung test differs from run to run.

The leading explanation is zeromq 0.6's `FairQueue` spin: the regression test
reproduces it locally, but no CI trace yet shows where the hung thread was
stuck. The Windows CI check below tests for recurrence after the upgrade; since
the upgrade also moves tokio, a clean run supports this explanation without
proving it. The spin was reported upstream as
[zeromq/zmq.rs#248](https://github.com/zeromq/zmq.rs/issues/248) and fixed by
[zeromq/zmq.rs#249](https://github.com/zeromq/zmq.rs/pull/249) (merged
2026-05-05, one day after 0.6.0; first released in 0.7.0 on 2026-10-27). q2 got
zeromq 0.6 through a fork of runtimelib that pinned it. The fix drops the fork
and moves to upstream `jupyter-zmq-client` 3, the renamed runtimelib, which is
the only line on zeromq 0.7.

## Checklist

- [x] Mechanism from source, reproduced locally; the CI traces are consistent
  with it but do not show where the hung thread was stuck (see Details).
- [x] Failing test that pins the spin:
  `iopub_reads_under_the_engine_runtime_survive_an_exhausted_coop_budget` in
  `crates/quarto-core/src/engine/jupyter/daemon.rs`, committed before the
  upgrade. It fails 5 of 5 runs on zeromq 0.6 at its 30 s deadline.
- [x] Dependency move (bd-g2ha0uee): drop the runtimed fork
  from the root `[patch.crates-io]`; quarto-core moves to `jupyter-zmq-client` 3,
  `zeromq` 0.7 and `jupyter-protocol` ^2.0.3; rename `runtimelib::` to
  `jupyter_zmq_client::`.
- [x] The failing test passes, 3 of 3 runs, about 3.1 s each.
- [x] `cargo nextest run -p quarto-core -E "test(jupyter)"` on Windows: 318 of
  324 pass in 128 s, no hang. The 6 failures fail the same way on the
  pre-upgrade commit with zeromq 0.6, and are tracked: bd-leshm0xt (localized `WSAEADDRINUSE` text)
  and bd-umkxc8xb / bd-my69x16m (CRLF goldens).
- [x] `cargo clippy -p quarto-core --all-targets -- -D warnings` is clean.
- [ ] Windows CI `workflow_dispatch` on main (run 48269008480; the first dispatch,
  48099822352, failed in Set up TeX before nextest), runners
  `["windows-latest"]`, filter
  `test(jupyter) | test(smoke_all) | test(parity_error_output)` (the last is one
  of the three tests the first run hung on, and has no `jupyter` in its name):
  every test finishes without timing out. nextest retries tests whose name matches
  `jupyter` twice in `quarto` and `quarto-core` only (`.config/nextest.toml`; a
  `quarto-publish` test such as `source_manifest_for_jupyter_has_python_sections`
  gets none); `smoke_all` and
  `parity_error_output` get no nextest retries (`smoke_all` retries a single
  failed document itself), so check every attempt of each retried or failed test: the
  tracked baseline failures above are expected, and only a timeout or a stuck
  attempt counts as the hang recurring.
  This checks that the hang does not recur after the upgrade (zeromq and
  tokio both move); the CI attribution stays provisional unless a trace shows
  the stalled code.
- [x] Set `status: done`.

## Details

### Mechanism

`FairQueue::poll_next` loops over its streams and re-queues a stream whose poll
returns `Pending`. Once tokio's coop budget (128 operations) is spent, a socket
read returns `Pending` and registers its wake through `context::defer`. With no
scheduler context on the thread, `defer` wakes at once, so the stream re-queues
itself synchronously and `poll_next` never returns.

The engine runs its futures under `engine_runtime().block_on`
(`text_execute.rs`), and the `block_on` thread has no scheduler context. Because
`tokio::time::timeout` polls the inner future before its timer, neither the
100 ms read timeout in `session.rs` nor the 300 s `DEFAULT_EXECUTE_TIMEOUT`
(`engine/mod.rs`) can fire. The process sits at 100% of one core with no
progress, which matches the CI symptom: the tests never fail, they never return.

The mechanism is not Windows-specific. Why only `windows-latest` shows it is
unverified; the likely factor is timing, with a larger iopub backlog under load.

### Evidence that ruled out the other suspects

Trace runs with `QUARTO_JUPYTER_TRACE` (runs 47607878666 and 47621454080):

- No hung test printed an `execute ... timed out` line, consistent with a timeout
  that cannot fire. One froze right after `kernel_info_request sent`, inside a
  100 ms timeout.
- `py-spy` on the hung kernel showed every thread idle, so the kernel is not
  stalled.
- Pinning ipykernel to 6.30.1 kept the hang, which rules out ipykernel 7
  (ipython/ipykernel#1529).
- A port clash fails at startup with `EADDRINUSE` and is retried; it does not
  hang. bd-leshm0xt is a real but separate bug.

The diagnostics behind these runs, and the notes from that lane, live on
`origin/feature/git-epochs` in
`claude-notes/plans/git-epochs-simplification/gs-28b-jupyter-hang-windows.md`.

### The failing test

A burst of iopub messages reproduced the hang only 4 of 8 runs. The committed
test spends the coop budget directly with `tokio::task::consume_budget` before
each read, then reads iopub under `engine_runtime().block_on` with a 100 ms
per-read timeout. The reads run on a spawned thread and the test thread waits
30 s for them, so on zeromq 0.6 the test fails instead of hanging.

### Why there was a fork, and why it can go

The fork (`cscheid/runtimed` at `fc58eb48`) was one commit adding venv-aware
kernelspec discovery (`list_kernelspecs_with_jupyter_paths`,
`find_kernelspec_with_jupyter_paths`) and `searched_paths` on
`RuntimeError::KernelNotFound`; see
[the kernelspec discovery plan](2026-05-04-jupyter-kernelspec-discovery-and-errors.md).
It was merged upstream as
[runtimed/runtimed#305](https://github.com/runtimed/runtimed/pull/305) and
shipped in `jupyter-zmq-client` 1.0.0. Upstream then renamed runtimelib to
`jupyter-zmq-client`; runtimelib 3 to 5 are deprecated re-export shims. Only
`jupyter-zmq-client` 3.x depends on zeromq 0.7, so a 1.x or 2.x bump would keep
the hang.

Every API q2 uses exists under the new name, and the code compiled with no
change beyond the rename. The rename is preferred over the runtimelib 5.0.0
shim, which is deprecated and would need replacing later.

### Side effects

- `jupyter-zmq-client` 3 requires tokio ^1.54.1, so tokio moves from 1.53.1 to
  1.54.1 for the whole workspace.
- `jupyter-protocol` goes to 2.0.4; `win_uds` and `shellexpand` drop out of the
  lockfile.
- `crates/wasm-quarto-hub-client/Cargo.lock` is re-resolved to the same
  versions. That crate has its own workspace, so the root patch never applied
  there and it resolved crates.io runtimelib 2.0.0 through quarto-core.
- zeromq 0.7's MSRV is 1.89; the pinned toolchain is `nightly-2026-04-28`
  (rustc 1.97).

### Follow-ups outside this plan

- bd-j6fm89sc: session-layer findings. `wait_for_ready` never waits for
  `kernel_info_reply`, and shell replies are never read. The comment in
  `session.rs` claiming the shell connection "only has send()" is wrong for
  `jupyter-zmq-client` 3: `ClientShellConnection` is a
  `Connection<DealerSocket>`, which has `read()`.
- Partial per-test time limit on Windows: `.config/nextest.toml` on `main` kills
  tests matching `jupyter|knitr_corpus_control` after 4 minutes, but not
  `parity_error_output` or `smoke_all`. If a hang comes back in one of those, it
  still runs to the 6 h job limit.
