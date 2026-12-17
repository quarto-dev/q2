---
title: "Red-main flakes, late November"
date: 2026-12-01
description: "Root-cause and deterministically fix four intermittent test failures that went red on main between Nov 25 and Nov 30."
---

Branch: `chore/red-main-flakes`, off `origin/main` at `edc603eff`.

## Overview

Four tests failed intermittently on `main` after unrelated PRs merged. Each
section records the root-cause hypothesis with its evidence from the CI log
and the code, the fix and why it is deterministic, and the test that forces
the bad interleaving. The goal is to remove the nondeterminism, not to retry
or raise a timeout.

The CI logs came from `gh api repos/quarto-dev/q2/actions/jobs/<job>/logs`:
`gh run view --log-failed` returns nothing for these runs.

## Checklist

- [x] Flake 1: `live_reexecute::the_cache_does_not_answer_a_re_execute_under_engine_only_sources`
- [x] Flake 2: `jupyter_kernel_cleanup_e2e::render_leaves_no_kernel_behind`
- [x] Flake 3: `jupyter_markdown_goldens::legacy_capture_payload_is_byte_identical_after_flip`
- [x] Flake 4: `book_downloads::the_active_chapters_editor_text_is_what_is_rendered`
- [x] Convert the 13 other quarto-preview `pick_free_port` helpers (bd-2i4en5kh)
- [x] Braid: comment on the existing strands, open strands for flakes 1 and 4
- [x] Braid: name each strand's commit in a comment
- [x] `q2 render --strict` on this plan

Commits, in order: `7f13f2e7d` (flake 1), `3d4b73a84` (flake 2), `ba08b8eba`
(flake 3), `2d0b47559` (flake 4), `036482394` (port pickers), `300892d99`
(flake 4 evidence tests).

Strands: bd-kl34kq0e (flake 1, new), bd-wgk39nz9 (flake 2), bd-yojz4ao9
(flake 3), bd-1r28ia4e (flake 4, new), and bd-2i4en5kh (the 13 other
quarto-preview `pick_free_port` helpers, converted on this branch). Comments
also went on bd-2tlkw26c and bd-fbewkklf. The strands stay open until the PR
merges.

## Flake 1: the cache does not answer a re-execute under engine-only sources

Failures: run 45686288407 (macOS, Nov 25), run 45855748492 (Ubuntu, Nov 26).
Both panic at `live_reexecute.rs:171` after 20 s:
`timed out after 20s: the re-execute of the reverted text to run the engine
and rewrite the copy`. The engine never ran a third time.

Work items:

- [x] Confirm the main cause is already fixed on `main` (#1340, PR #1424)
- [x] Failing unit test for the residual lost update in `recompute_staleness`
- [x] Add an atomic `update_capture` to the hub index
- [x] Make the staleness write a compare-and-set
- [x] Gates: clippy and nextest for `quarto-hub` and `quarto-preview`
- [x] One bounded stress run of the unfixed write under CPU load

### Main cause: the lost revert, already fixed

The test waits for `runs == 2` and a `.quarto` copy holding `two`, then
saves `one` and recomputes staleness. The worker writes the copy inside the
engine stage, *before* it stores the capture and updates the sidecar. So the
wait can end mid-run, while the sidecar still names run 1's capture (the
`one` text). The revert then compares equal to that capture, reads fresh, and
queues nothing. The worker finishes and marks the document fresh over a file
it never ran.

That is GH #1340 (bd-2tlkw26c), with cderv's local evidence: 10 of 40 stress
iterations failed, exactly the ones that logged `is_stale=false` while the
state was `Running`. The fix, an end-of-run staleness re-check after every
successful run, merged on Nov 30 in PR #1424 (`271e7f243`). Both CI failures
predate it (Nov 25 at `ef5cf25b5`, Nov 26). The GH #1341 teardown fix on
`bugfix/issue-1341` is the other commit of that PR. It changes how the worker
runs, not the sidecar writes, so nothing here duplicates it.

### Residual: a staleness write that undoes a newer capture

With the re-check in place, one interleaving still loses the revert:

1. The test's `recompute_staleness` reads the sidecar entry: run 1's capture,
   stale, running.
2. It awaits the capture-doc read and a pipeline run over the file.
3. Meanwhile the worker stores run 2's capture with `set_capture`.
4. The test's call writes back a whole `CaptureRef` built from step 1: run 1's
   capture id, fresh. This is a blind overwrite.
5. The worker's end-of-run re-check reads run 1's capture again, compares the
   `one` file against it, finds it fresh, and run 3 never happens.

Step 4 is a product bug, not a test artifact. Any staleness check that
overlaps the end of a re-execute can put an outdated capture back into the
sidecar, so the preview serves the older outputs. The same overwrite can also
reset a `Running` state to `Idle`.

### Fix

- `IndexDocument::update_capture` (quarto-hub) reads and writes one capture
  entry inside a single `with_document` call, so no other writer can land
  between the read and the write. `set_capture` and `update_capture` share
  one `put_capture_entry` helper.
- `capture_driver::apply_staleness` (quarto-preview) uses it as a
  compare-and-set. It changes only the staleness flag, and only while the
  entry still names the capture that was compared. A newer capture is left
  alone, and the run that stored it re-checks the file against it.

This is deterministic because the outcome no longer depends on the order of
the two writes. If the check's write lands first, the worker's write replaces
it and the worker's re-check compares against run 2. If the worker's write
lands first, the check declines to write. Either way, the re-check sees
`one` against run 2's capture, finds it stale, and runs it.

### Tests

- `capture_driver::tests::a_staleness_write_does_not_replace_a_capture_stored_meanwhile`
  forces the interleaving. It stores capture A, then stores B as the worker
  would, then applies a verdict computed against A. RED before the fix (the
  call wrote and the sidecar named A again), GREEN after.
- `capture_driver::tests::a_staleness_write_keeps_the_current_state`: RED
  before (a `Running` entry went back to `Idle`), GREEN after.
- `index::tests::test_update_capture_sees_the_current_entry_and_may_decline`
  covers the new index primitive.
- Repro attempts against the unfixed write (`capture_driver.rs` from
  `7f13f2e7d~1`, restored afterward): 150 stress iterations of the CI test
  passed on an idle machine. A second, bounded run used
  `cargo nextest run --stress-count 300` with twelve `yes` processes loading
  all twelve cores, and all 300 iterations passed in 65 s. After the fix: 30
  of 30 stress iterations passed.
- Evidence level: the main cause (#1340) explains both CI failures and has
  its own stress evidence. The residual is a code-reading finding. The unit
  tests force it, but it never reproduced through the CI test, and nothing
  ties it to either CI run.
- Gates: clippy `-D warnings` on both crates; `quarto-hub` 501 passed;
  `quarto-preview` 389 passed, 1 skipped.

Direct dependents of `quarto-hub` (see the summary): a wider run is
recommended, not required.

## Flake 2: render leaves no kernel behind

Failures, both Ubuntu, in two different modes:

- Run 45686183867 (Nov 25, at `ef5cf25b5`): `q2 render` failed with
  `failed to create shell socket: Connect timed out after 30s`.
- Run 46428406501 (Nov 30, at `39a7aecec`): the render succeeded, but the
  test observed three `kernel-*.json` files for two documents (line 207).
  bd-wgk39nz9 records a third occurrence on PR #1390.

Work items:

- [x] Attribute the 30 s connect timeout (already handled by #1426)
- [x] Failing test that forces a port-conflict retry through the real binary
- [x] Check what the count was standing in for (no shared kernel) directly
- [x] Gates: clippy and nextest for `quarto`

### Mode 1: a kernel slower than zeromq's connect window

zeromq gives up on a connect after a fixed 30 s. A kernel that is alive but
hasn't bound its shell port by then failed the render. `cff771e8b`
(bd-v0ddo4o4, PR #1426, Nov 30) keeps waiting while the kernel process is
alive, up to 120 s, and adds a nextest retry for real-kernel tests. That is
a longer wait plus a retry, not a removed race, but it is merged and owned by
bd-v0ddo4o4. It is not redone here.

### Mode 2: the test counts a retried start as a kernel

The daemon peeks five ports (bind port 0, then release) and the kernel binds
them later. Another socket can take one in between: bd-e87d5tmn, the
peek_ports TOCTOU. The kernel then exits with `Address already in use`, and
since PR #1190 the daemon retries on fresh ports. The failed attempt has
already written its connection file, so the watcher records three files for
two documents. The product behaved correctly: the render succeeded, each
document ran on its own kernel, and every kernel was shut down.

The count of connection files stood in for "the two documents don't share a
kernel" (bd-i7yz08uh). The fix checks that directly. Each document prints its
kernel's PID, and the two PIDs must differ. Every observed kernel, including
a failed attempt, must still be dead with its file removed. The watcher must
have seen at least two files.

This is deterministic because the PID check doesn't depend on how many
starts the daemon needed. The TOCTOU itself remains. The kernel must bind its
own ports, so the daemon can't hold them across the spawn, as the comment on
`start_kernel` says. The retry is the product's answer to that race, and the
test no longer misreads it.

### Tests

- `a_kernel_start_retried_after_a_port_conflict_leaves_no_kernel_behind`
  shadows the `python3` kernelspec through `JUPYTER_PATH` with a wrapper. Its
  first launch prints ipykernel's `Address already in use` error and exits;
  later launches run the real ipykernel. That forces exactly one retry. With
  the old count assertion it failed on every try with the CI message
  (`left: 3, right: 2`); with the PID check it passes.
- `render_leaves_no_kernel_behind` uses the same shared driver and passes.
- Gates, run with a scratch venv (jupyter and ipykernel) first on `PATH` so
  the Jupyter tests run: clippy `-D warnings` clean; `quarto` 957 of 960
  passed. The three failures are local environment: five `smoke_all`
  documents need `great_tables`, which the venv lacks, and two Julia tests
  fail inside the local `QuartoNotebookRunner`
  (`` `startpath` must be non-empty ``). The change is confined to this one
  test file.

## Flake 3: the legacy capture payload is byte-identical after the flip

Failure: run 45656090719 (macOS, Nov 25), plus six earlier failures between
Oct 24 and Nov 23. The golden `twenty-cells.preview.md` mismatched. Diffing
the expected and actual text from the log shows one difference: cell 19's
stdout came back as two `.cell-output-stdout` outputs, `cell 19` and then an
empty one, instead of one. Carlos recorded the same shape on Linux in
bd-yojz4ao9 (run 45691440365).

Work items:

- [x] Diff the golden against the CI output
- [x] Failing fake-kernel test that sends one stdout as two messages
- [x] Coalesce consecutive stream messages of the same name
- [x] Gates: clippy and nextest for `quarto-core` (8898 passed, 36 skipped)

### Root cause

ipykernel flushes a stream on a timer, so one `print("cell 19")` can reach
iopub as two `stream` messages, `"cell 19"` and `"\n"`, depending on when the
flush fires. `JupyterSession::collect_outputs` (`engine/jupyter/execute.rs`)
pushed every stream message as its own `CellOutput::Stream`. The split
therefore reached the page as two output divs. Jupyter's own clients append
a stream message to the previous output when the stream name matches, so in
Jupyter the chunking never shows.

This is a product bug, not only a test one. Any Jupyter render could show a
stray empty output block on a busy machine.

### Fix

`collect_outputs` appends a stream message to the previous output when that
output is the same stream (`stdout` after `stdout`). A change of stream,
or any other output in between, still starts a new output, so the
interleaving of stdout, stderr, and results is kept. This is deterministic
because the result no longer depends on where the kernel split the stream.

### Tests

- `fake_kernel::tests::test_split_stream_messages_are_one_output` scripts
  the fake kernel to send `"cell 19"`, `"\n"`, stderr, stdout, a result, then
  stdout. RED before the fix with exactly the CI split
  (`("stdout", "cell 19"), ("stdout", "\n")`), GREEN after: one `cell 19\n`
  output, with the stderr, result, and later stdout outputs kept separate.
  It needed a `FakeOutput::Stderr` variant.

## Flake 4: the active chapter's editor text is what is rendered

Failure: run 45842993557 (Ubuntu, Nov 26), after 0.064 s:
`assertion left == right failed: Path 'ch1.qmd' is not in the project index`
(400, expected 200).

Work items:

- [x] Rule out the network (bd-qr8ryv79 was a typst CDN DNS error)
- [x] Failing test: `on_ready` fires before the listener is bound
- [x] Fire `on_ready` after the bind; report the bound address
- [x] Bind port 0 in the route-test boot helper
- [x] Gates: clippy and nextest for `quarto-hub` and `quarto-preview`
- [x] Deterministic tests for each half of the diagnosis

### Root cause

The test uses no network: format `typst` with no PDF compile, and a 400 that
came back in 64 ms. Two races in the test's setup combine:

1. `render_routes_support::boot` picks a port with `pick_free_port`, which
   binds port 0, reads the port, and releases it. Another nextest process can
   be handed the same port and bind it first.
2. `boot` returns when `on_ready` fires, and the hub fired `on_ready` before
   `TcpListener::bind` (`run_server_with`). So the test's first request can
   go out before its own server holds the port.

Our own server can't answer "not in the project index" for `ch1.qmd`. Its
`on_ready` fires only after the initial sync has indexed every file. A 400
with that message therefore came from another test process's preview server,
which had bound the port first and whose project has no `ch1.qmd`. Our server
would then fail to bind, unnoticed, because the reply had already arrived.

### Fix

- Product (quarto-hub): `run_server_with` fires `on_ready` after the
  listener is bound and before it serves. A connection made from `on_ready`
  waits in the listen backlog until `axum::serve` starts. So the editor-boot
  guarantee in quarto-preview (no client fetches config before `on_ready`
  ran) still holds. `HubContext::local_addr` reports the bound TCP address,
  which is how a caller that asked for port 0 learns the port.
- Test helper (quarto-preview): `render_routes_support::boot` asks for port 0
  and reads the port from `ctx.local_addr()`. No port is ever picked and then
  released, so no other process can take it.

This is deterministic because the test only learns the port once its own
server holds it. No other process can bind that port in between, and the
listener exists before the first request.

The other 13 integration-test files in quarto-preview carried their own
`pick_free_port`. With the product change alone, a collision there makes the
boot fail loudly (the bind fails before `on_ready`) instead of talking to
another server, but the TOCTOU remained. They are converted below.

### Tests

- `server::tests::on_ready_fires_with_the_listener_bound` (quarto-hub) boots
  the hub on port 0 and, from inside `on_ready`, reads `local_addr` and
  connects to it. RED before the move (no bound address when `on_ready`
  fired), GREEN after.
- `server::tests::on_ready_does_not_fire_when_the_port_is_taken`
  (quarto-hub) holds a port with another socket and boots the hub on it. The
  boot must fail without firing `on_ready`. RED against the old ordering
  (the boot failed, but `on_ready` had already fired), GREEN after.
- `book_downloads::another_projects_server_answers_the_chapter_render_with_the_ci_400`
  (quarto-preview) boots a preview server for a project without `ch1.qmd`
  and sends it the flaky test's exact request. The reply is the CI's exact
  status and body: 400, `Path 'ch1.qmd' is not in the project index`.
- Evidence level: each half of the diagnosis has a deterministic test. The
  old hub reported ready on a port another socket held, and another
  project's server answers this request with exactly the CI 400. That another
  test process held the port in run 45842993557 is inferred: no log line
  records it, and no local run reproduced the collision. After the fix: 20 of
  20 stress iterations of the CI test passed.
- Gates: clippy `-D warnings` on `quarto-hub`, `quarto-preview` and `quarto`;
  `quarto-hub` 502 passed; `quarto-preview` 389 passed, 1 skipped (pandoc and
  typst installed, so `book_downloads` ran); `quarto` preview tests 129
  passed. With the evidence tests: `quarto-hub` 503 passed; `quarto-preview`
  390 passed, 1 skipped.

## Port pickers: the other 13 quarto-preview test files (bd-2i4en5kh)

Thirteen integration-test files in `crates/quarto-preview/tests/integration/`
each picked a port with their own `pick_free_port` and released it before
the server bound it. Each is now booted on port 0, and the test reads the
bound port from `HubContext::local_addr()` once `on_ready` fires.

Work items:

- [x] Read each helper and decide how its port reaches the test
- [x] In-process `run_with_on_ready` helpers: `diagnostics_capture_failure`,
  `diagnostics_endpoint`, `eager_capture`, `import_route`, `config_endpoint`,
  `live_reexecute`, `render_flags`, `staleness`
- [x] `quarto_preview::run` plus a `/health` poll: `boot`,
  `render_scripts_boot`, `editor_ui`, `join_tunnel`, `join_frontend`, through
  a new shared `boot_support::boot_preview`
- [x] Remove every `pick_free_port`, `wait_for_health`, and unused import
- [x] Gates: clippy `-D warnings` and nextest for `quarto-preview`
- [x] Commit (`036482394`) and comment on the strand

All 13 boot the server in process. None runs the `q2` CLI as a subprocess,
and no port belongs to anything other than a preview server: the join
frontend, the tunnel, and the test shims already bound port 0. So no product
change was needed. Four files never used the port after boot and now just
pass `port: 0`. `config_endpoint::config_omits_assets_under_spa_dir_override`
polled the picked port until it answered; it now waits for `on_ready`
instead.

Gates: clippy `-D warnings` clean; `quarto-preview` 389 passed, 1 skipped,
the same counts as before the conversion. No `pick_free_port` remains in the
crate.
