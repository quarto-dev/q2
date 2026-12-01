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

- [ ] Flake 1: `live_reexecute::the_cache_does_not_answer_a_re_execute_under_engine_only_sources`
- [ ] Flake 2: `jupyter_kernel_cleanup_e2e::render_leaves_no_kernel_behind`
- [ ] Flake 3: `jupyter_markdown_goldens::legacy_capture_payload_is_byte_identical_after_flip`
- [ ] Flake 4: `book_downloads::the_active_chapters_editor_text_is_what_is_rendered`
- [ ] Braid: comment on the existing strands, open strands for flakes 1 and 4
- [ ] `q2 render --strict` on this plan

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
- Repro attempt: 150 stress iterations of the CI test against the unfixed
  write all passed locally. The window, from the worker's `set_capture` to its
  re-check's `get_capture`, is too short to hit without CPU contention, so
  the unit test is the evidence. After the fix: 30 of 30 stress iterations
  passed.
- Gates: clippy `-D warnings` on both crates; `quarto-hub` 501 passed;
  `quarto-preview` 389 passed, 1 skipped.

Direct dependents of `quarto-hub` (see the summary): a wider run is
recommended, not required.
