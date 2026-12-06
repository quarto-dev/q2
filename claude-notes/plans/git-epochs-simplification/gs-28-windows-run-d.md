---
title: 'GS-28: Windows run D, in CI: the invalidated items and the new ones'
date: 2026-12-01
description: Runs the items the epic invalidated (runs A, B, and C and H2e) and the new tests that need Windows (the write-intent record write and its rename, the kill-and-restart tests, the identity comparison, the buffer rules) on windows-latest runners, by dispatching main's workflows with the runners input from the pushed epic branch.
status: done
depends-on: [gs-27]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-28"
files: ["claude-notes/instructions/windows-dev.md", ".github/workflows/test-suite.yml", ".github/workflows/ts-test-suite.yml", ".github/workflows/hub-client-e2e.yml", ".github/workflows/q2-preview-spa-e2e.yml", ".github/workflows/vscode-extension-e2e.yml", "vscode-sync-experiment/e2e/tests/cross-client/hub-demo.e2e.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-27](gs-27-verification.md) (`depends-on: [gs-27]`) ·
**Branch:** the epic branch itself, pushed with Gordon's agreement (the earlier runs used a temporary tooling branch and
Gordon's machine, [GE-15](../git-epochs/ge-15-windows-run-a.md); `main` now has an opt-in Windows axis, so no machine
is needed).

## Goal

Windows is not in the automatic CI matrix, but `main` lets a manual run add it: `test-suite.yml`, `ts-test-suite.yml`,
`hub-client-e2e.yml`, and `q2-preview-spa-e2e.yml` take a `runners` input, and each job's `run:` steps run under Git
Bash (`claude-notes/instructions/windows-dev.md`, section CI). The epic changed code that the three earlier Windows
runs covered ([epic, Windows](../2026-11-30-git-epochs-simplification.md#windows)). Rerun the affected items on
`windows-latest`, and run the new ones.

## Checklist

- [x] **Prerequisites.** The epic branch is squashed and rebased onto `origin/main` (a dispatched run uses the workflow
  files on the ref; the `runners` input of the four main workflows is already on the branch, so the rebase is for a
  clean pull request, not for the input; keep the branch's own additions to `ts-test-suite.yml`, the git-epochs,
  share-url, and VS Code extension test steps). Gordon agrees to push the branch.
  Never push silently, and check the remote tip afterward (`git ls-remote origin <branch>` prints your `HEAD`).
  - [x] Squash done 2026-12-03: 85 commits after the first epic became 9 (`git log --oneline 0defbb16b..feature/git-epochs`);
    the pre-squash history is `history/plan/gs-gs-28` (`29ef3d6cf`).
  - [x] Rebase onto `origin/main` (see "Rebase handoff" below). Done 2026-12-03 onto `b15f18b37`: no conflicts; the build, lint, clippy, and 691 nextest tests are green.
  - [x] Push: Gordon agreed; forced push (with lease) done 2026-12-03, remote tip `30016f03d` verified with `git ls-remote`.
- [x] **A `runners` input for the VS Code extension job.** `vscode-extension-e2e.yml` exists only on this branch and
  is Linux-only. Add the same `runners` input the other workflows have (default `["ubuntu-latest"]`), and make its
  Linux-only steps conditional on `runner.os`: the virtual display, the apt installs, the `tree-sitter-linux-x86`
  download and `sudo mv` step (near lines 56 to 61), the `grep -oP` version read, and `xvfb-run` in both run steps
  (near lines 124 and 127; the file also hard-codes `runs-on: ubuntu-latest`, near line 24, and has no `inputs` or
  `strategy.matrix`; copy the `runners` input at lines 14 to 18 and the matrix and shell pattern at lines 51 to 63 of
  `q2-preview-spa-e2e.yml`), so the real-VS-Code tests, which are the only automated check of the keystroke splice
  and of `hub-demo.e2e.ts` H2e, can run on Windows. **Port the Windows tree-sitter install too:** the Linux step
  downloads `tree-sitter-linux-x86.gz` and `sudo mv`s it, which cannot run on Windows, so add the `Set up tree-sitter
  CLI (Windows)` step from `q2-preview-spa-e2e.yml` (near lines 104 to 110: it downloads
  `tree-sitter-windows-x64.gz`, unpacks it into `$RUNNER_TEMP/tree-sitter`, and appends that directory to
  `GITHUB_PATH`) and make each of the two steps conditional on `runner.os`. It has not been tried on Windows: expect to
  fix the first run.
- [x] **Run A items** (the hub gate and checkpoint integration tests, the autocrlf item, GS-6b-2's autocrlf test (its
  recipe is `git checkout-index -f` under `core.autocrlf=true`, F-88, not a stash), its absent-disk test and its
  sparse-checkout round trip, the `git check-attr` probe, the fake-filter test of GS-19a (it needs `sh`), the persisted
  record write):
  `gh workflow run test-suite.yml --ref <branch> -f runners='["windows-latest"]'`. A whole-suite run is the real
  check; a `filter` (for example `package(quarto-git-epochs) | package(quarto-hub)`) is a faster first pass. **Closed as the filtered run, partial:** `quarto-git-epochs` 89 of 89, `preview_git_cli` and `git_status` pass; the full run hung in Jupyter (GS-28b), so the Run A items outside `quarto-git-epochs` were not each confirmed (see Carried forward).
- [ ] **The write intent and its rename (decision AW).** Every document-to-disk write now persists the record twice
  (`pending` before the write, the baseline after) through GS-12a's serialized queue, and GS-12d's tests kill the
  peer between the intent and the write and between the write and the commit, then restart. On Windows check three
  things, and record each in "Notes from the run": (1) the record file is replaced by a temp-file write and rename, and
  the temp file is closed before the rename (a handle held open on the temp file or on the record fails the rename with
  `EPERM` or `EBUSY`, which passes on macOS and Linux); (2) **no handle is held into a directory across a rename of
  that directory** (`.claude/rules/cross-platform.md`, File handles and directory rename), so nothing in the record
  write, the pending resolution, or `kill()` keeps a descriptor on `.quarto-hub/` while another step renames it, and a
  failed rename is treated as a skip signal and not retried; (3) the `kill()` test seam (GS-12a) leaves no open handle
  that blocks the test's own `rm` of the temp folder. Also record the record-write time at 1,000 and 15,000 files that
  GS-12c measured, on the Windows runner (antivirus and a slower filesystem can change the answer that decided
  against a journal).
- [x] **Run B items** (the TypeScript suites against real repositories, the scenario runners, the baseline round trip
  with a CRLF disk, GS-16's version 2 record read after a restart, GS-12d's kill and restart cases, and GS-20a's
  fake-filter test, which sets `filter.fake.clean cat` and needs a `cat` on `PATH`; Git Bash provides it, so expect it to
  pass and record that it did):
  `gh workflow run ts-test-suite.yml --ref <branch> -f runners='["windows-latest"]'`. **Closed:** run 3 passed everything except seed 18 (GS-28a).
- [ ] **Run C items** (the scripted scenario and the Playwright subset, with H5 and S10 changed; GS-25c's real-hub
  scene; the GS-21 identity comparison with case, backslashes, and 8.3 names; `hub-demo.e2e.ts` H2e; the keystroke
  splice):
  `gh workflow run hub-client-e2e.yml --ref <branch> -f runners='["windows-latest"]'`,
  `gh workflow run q2-preview-spa-e2e.yml --ref <branch> -f runners='["windows-latest"]'`, and
  `gh workflow run vscode-extension-e2e.yml --ref <branch> -f runners='["windows-latest"]'` (after the item above).
- [x] A Windows clippy cross-check (`.claude/rules/cross-platform.md`) for GS-5, GS-7, GS-8, and GS-10 as well; the
  compile-only `windows-clippy` job of `test-suite.yml` already runs on every pull request, so a pull request also
  gives this. **Closed:** Windows clippy succeeded in run 1.
- [x] The JSON scenarios run on Windows unchanged: confirm that the hub and clone runners pass in the runs above. **Closed:** the clone runners pass on Windows except seed 18 (GS-28a); the hub runner is covered by the filtered Test Suite only.
- [ ] Repeat on Linux and Windows the two facts that [spike 3](../2026-12-01-git-epochs-spike-3.md) measured on macOS
  only: a dirty buffer is kept and its save is refused with the "content of the file is newer" error when git rewrites
  the file (a manual check in VS Code on each platform, or the extension job once it has `runners`), and a JavaScript
  peer or a browser with the document open receives the hub's discard marker as a change (GS-25a's and GS-25c's real-hub scenes), and that File > Revert File clears the refused save (checked on macOS only on 2026-12-01). If a
  platform differs, GS-28 cannot change the contract before GS-13c-2a, GS-13c-2b, GS-13c-2c (the buffer rules) and GS-15 ship, because GS-28
  runs near the end of the epic: insert a fix plan after this one, as the epic's plan for a run-D defect says, and
  record the difference in the contract's step 5 for that platform.
  Also check on each platform whether VS Code's own git extension rewrites `.git/index` when it runs `status` (it would close
  the gate on every refresh); the review could not verify it.
- [x] **The order of the save event and the file watcher in real VS Code.** The clone peer's bound-file backstop
  (GS-13b) and its `pairBound` step depend on whether VS Code fires `onDidSaveTextDocument` before or after the file
  watcher reports the written file; the fake host (`FakeBufferHost.save`) takes the order as a parameter and defaults to
  one of the two, and the contract's buffer rule states that default. In a real VS Code window on each platform, type
  in a bound file, save it, and log the two events with their timestamps (a throwaway `console.log` in the extension
  host, not committed), for a clean save and for a save right after a git rewrite; repeat ten times. Record the
  observed order and the gap in "Notes from the run". If the order differs from the fake's default, record the real
  order in the contract's buffer rule and change the default of `FakeBufferHost.save` (an inserted fix plan after this
  one, like any run-D defect, because GS-28 runs near the end). **Closed:** measured on macOS and Windows, save event first 20 of 20 on both; the default change is GS-28c.
- [ ] **Conditional follow-up: a bind-time buffer-equals-disk guard for the hot-exit revert notice.** After a hot-exit
  restart (VS Code restores a dirty buffer for a file whose disk Quarto rewrote), measure on each platform whether
  `NOTICE_REVERT_BUFFER` shows although the restored buffer already equals the disk (a spurious notice). Add the guard
  only if it does: at bind time, a buffer whose text equals the disk text is not marked stale and gets no notice. If the
  notice is not spurious, change no code and record the measurement in "Notes from the run". If the guard is needed, it
  belongs in an inserted fix plan after this one, like any run-D defect.
- [x] Record each result in "Notes from the run": the run id (`gh run list --branch <branch>`), the conclusion, and
  every failing test with its cause. Say what the runners cannot show (a human's feel of the keystroke splice on a
  Windows desktop, Dev Drive and antivirus timing). A defect found gets its own fix plan, inserted after this one, as
  GE-16a was, and GS-29 then waits for that plan too.

## Carried forward (not done in GS-28)

Gordon agreed to close GS-28 with these open. They need a person, a rerun after a push, or a plan.

- [ ] The write-intent checks on Windows (record rename, no handle across a directory rename, `kill()` leaves no handle) and the record-write time
  at 1,000 and 15,000 files: not recorded. The kill-and-restart tests passed in the extension suite on Windows (run 3); the timings were not taken.
- [ ] Run C's remaining parts: the cross-client step of `vscode-extension-e2e.yml` (it never ran: the job stops at the first failing step) after
  the test fix is pushed and the workflow is rerun; the GS-25c real-hub scene and GS-21 identity comparison on Windows. The Hub-Client E2E failures are not epic code and are untriaged.
- [ ] Spike 3's two facts on Linux and Windows, and VS Code's git extension rewriting `.git/index` on `status`: a manual check in VS Code.
- [ ] The hot-exit revert notice: Gordon runs `vscode-sync-experiment/e2e/tests/cross-client/hot-exit-manual.e2e.ts` on each platform and pastes the `RESULT`
  lines; a guard plan follows only if the notice is spurious.
- [ ] Plans: [GS-28a](gs-28a-seed-18-lost-update.md) (seed 18), [GS-28b](gs-28b-jupyter-hang-windows.md) (Jupyter hang),
  [GS-28c](gs-28c-save-event-first.md) (save order). GS-29 waits on all three.

## Out of scope

Fixing what the run finds: that is the inserted fix plan.

## Notes from the run

Prepared by the agent (2026-12-03), no run yet: `vscode-extension-e2e.yml` now has the `runners` input, an `os` matrix, Git Bash on
Windows, `runner.os`-conditional Linux-only steps (apt libraries, `xvfb-run` split into Linux and non-Linux steps, the Linux tree-sitter
install) and the Windows tree-sitter step ported from `q2-preview-spa-e2e.yml`. Decided: the `grep -oP` version read became a portable
`sed -nE` (checked locally against the `?? 'x.y.z'` pattern); the results artifact name carries `matrix.os` so two legs do not collide.
The workflow YAML parses; the Windows leg is untried, so expect to fix the first run.

### Windows run 1 (dispatched 2026-12-03 from `30016f03d`, `runners='["windows-latest"]'`)

Not dispatchable: `vscode-extension-e2e.yml` (HTTP 404, "workflow not found on the default branch"). It needs to land on main, or a temporary
trigger needs a push with Gordon's agreement. Gordon decides.

- **q2-preview-spa E2E, run 47244362559: success.**
- **TS Test Suite, run 47244354658: failure.** `quarto-git-epochs` 472 passed, 2 failed, both vitest's 5000 ms default:
  `probe.test.ts:270` (restore, `checkout --`, stash pop, sparse-checkout set) took 5039 ms, and `probe.test.ts:365` (600 files, two
  chunks) took 5985 ms. Analysis, not a larger limit:
  - `:270` is a test-design floor. `changes()` sleeps 1100 ms four times, so the test sleeps 4.4 s by design; it takes 4667 ms on a Mac. The
    5 s default never fit it on any platform. It now carries its own 20 s limit, with the reason in a comment.
  - `:365` is unexplained: 513 ms on a Mac against 5985 ms on Windows, 12x, with no git call near the probe's 15 s timeout. It is not
    called slow. Candidates are the 600 loose-object writes in `git add -A` (the Mac measures 277 ms of the 513) and the 599-file rewrite in
    `sparse-checkout set`; a deadlock fits the evidence worse, because `probe.ts` drains stdout and stderr, ends stdin, and bounds every call at
    15 s. The test now logs the elapsed time of each step to stderr, and every `git()` helper call has a 60 s stuck limit (ETIMEDOUT) so a stuck
    child fails by name. The next Windows run says which step; if it is a stuck call, look for an undrained pipe, a child waiting on stdin, or
    a held index lock.
  `test:wasm` failures (smoke-all, 14 ms each) fail instantly and are not epic code (CRLF and path); unconfirmed, no baseline.
- **Hub-Client E2E, run 47244358949: failure.** Firefox: 3 hard failures (`q2-preview-locked-hover`, `q2-preview-render-components-kanban`,
  `search.spec`) and 42 flaky, all hub-client or q2-preview editor specs, none touching git-epochs. Chromium: the WebKit pandoc-harness step lost its
  web server (`read ECONNRESET`), so 65 tests failed with `page.goto: Could not connect to server` (WebKit on Windows). Not triaged further.
- **Test Suite, run 47244350341: cancelled by the agent after about 2.6 h.** The Windows nextest step reached 21011 of 21014 tests by 04:07
  and then hung: `quarto::integration execute_env_cli_e2e::jupyter_cells_see_their_own_document`, `quarto-core::integration
  jupyter_markdown_goldens::{legacy_capture_payload_is_byte_identical_after_flip, jupyter_markdown_matches_goldens}`, and `smoke_all`
  were still running at 3000 s or more (the log has `Error: Engine 'jupyter' is registered but its runtime is not available`). Jupyter,
  not git-epochs. Clippy (Windows) and WASM Tests: success. 156 nextest failures, by crate: `quarto-core` 104, `quarto` 16, `quarto-math` 7,
  `quarto-project-create` 6, `quarto-lsp-project` 5, `xtask` 4, `quarto-build-support` 3, `quarto-system-runtime` 3, `quarto-hub` 2,
  `quarto-preview` 2, `pampa` 2, `quarto-lsp-core` 1. Causes seen: CRLF in goldens and script output (`"one\r\ntwo\r\n"`), `\\?\`
  verbatim paths, and a non-file `textDocument.uri` in `lsp_preview`.
  **Epic code:** `quarto-git-epochs` 89 passed, 0 failed; `preview_git_cli` 2 and `git_status` 5 passed. `quarto-hub`
  `storage::tests::test_storage_manager_{,standalone_}prevents_double_lock` fail (`storage.rs` is unchanged by the epic: not ours, a file-lock
  semantics difference). `quarto-preview` `render_scripts_boot` is CRLF, and `book_downloads::a_chapters_recorded_plot_reaches_the_book` is
  unexamined; neither touches epic code. No Windows full-suite baseline exists (Windows is not in CI), so "not ours" rests on file ownership,
  not on a comparison.

### Windows run 2 (dispatched 2026-12-04 from `0a5133efa`)

- **TS Test Suite, run 47269531725: failure.** `quarto-git-epochs` passed (both probe tests, no timeout). The per-step line for the 600-file test:
  `initRepo=105; write 600 files=205; git add -A=8875; git commit=67; skipWorktree([])=1; sparse-checkout set=104; skipWorktree(600 paths)=67` (ms).
  Every step that exercises the probe is fast. The time is `git add -A` of 600 loose objects in the test's own setup: 8.9 s against 0.28 s on a Mac,
  about 15 ms an object, which fits a per-object fsync or antivirus scan on the runner. It is not a hang (the step finishes and nothing is near a
  timeout) and it is not probe code. The cause on the runner is not yet confirmed.
- **VS Code extension step (`vscode-sync-experiment`, vitest): 3 failures, not all Windows.**
  - `keystrokes-during-pause.test.ts` (2 failures): **fixed, test-side, root cause found.** Both also failed on a Mac, deterministically, so
    they were never Windows effects. The startup arrival of `a.qmd` is the first decision and sets `lastRows['a.qmd']`, so the tests' wait
    `settle(() => 'a.qmd' in lastRows)` was already true when called. `settle` advances the fake clock through the 1 s quiet window only
    while its condition is false, so the decision for the test's `git checkout`/`git switch` never ran, and the document never took `A side`
    (a 15 s wait in the first test; `bufferStale` false in the second). They passed for the author only when the startup arrival was slow
    enough that `lastRows` was still empty. Fix: both wait for a decision count above the count taken before the git action
    (`decisionCount`), and `openBound` waits for the attachment. 11 of 11 pass, three runs in a row; the whole `src/core/clone` directory passes
    otherwise. The rebase did not cause these.
  - `generated.test.ts` seed 18: **not Windows-specific and not fixed.** It reproduces on a Mac under CPU load (one busy loop per core: it
    failed every run, at 165 to 172 s; it passes alone, and failed in one of two full-directory runs) with the same violation as on Windows
    (`token T7 was lost`, then `f1.qmd` document tokens differ, at step 26; the scenario ends `docEdit f1.qmd T7`, `bufferOpen f1.qmd`, `sync`).
    Ruled out: a late edit that `quiesce`'s three equal snapshots (75 ms) miss. A `quiesce` that waits up to 8 s of real time for the
    model's settled state, tried and reverted, failed identically. An earlier one-off run that added 3 s of real time and 9 s of fake time
    after each `quiesce` passed under heavier load; that is unexplained and may be luck. What is left: a lost-update race when a buffer
    opens (`bufferOpen`) while a collaborator's edit is arriving, which would be an epic defect (data loss), or an ordering that only a
    slow machine produces. It needs its own fix plan and Gordon's attention before GS-29.
  - Noise, not failures: `AttachConsole failed` from `node-pty` (test teardown) and `ELOOP`/`ENOENT` from automerge storage during teardown.
- **hub-client `test:wasm`: 7 failures** (smoke-all and capture fixtures, 13 to 3728 ms), the same family as run 1; not triaged.
- **Filtered Test Suite, run 47269527813: failure, no hang.** 313 s, 1243 tests run: 1232 passed (3 slow, 1 leaky), 11 failed, every one in run 1's
  list and none in epic code: `quarto-hub` `storage::tests::test_storage_manager_{,standalone_}prevents_double_lock` (`storage.rs` untouched by
  the epic); `quarto-preview` `book_downloads::a_chapters_recorded_plot_reaches_the_book` and `render_scripts_boot::pre_render_scripts_run_once_at_boot`
  (CRLF); `quarto` `commands::preview_static::tests::a_session_reports_ready_and_render_events_and_stops` (a `\\?\` verbatim path against a plain one),
  `lsp_preview` (4, `missing or non-file textDocument.uri`) and `preview_static_e2e` (2). **`quarto-git-epochs`: 89 passed, 0 failed.** The leaky
  test is `quarto-preview` `import_route::tests::a_wall_clock_timeout_kills_pandoc_and_is_reported`, a test of killing a child.
  **The epic's `large_tree` tests are slow, not wrong:** `the_generated_tree_has_the_expected_size_and_two_branches` 161 s,
  `preparing_a_shared_repo_for_a_read_only_check_takes_no_lock` 159 s, `the_gate_closes_for_real_markers_during_a_switch_and_releases_after`
  177 s (4000 files and 1200 differing: about 30 ms per object written). Same slow git object write as the 600-file probe test (about 15 ms).
  Two independent measurements, one mechanism not yet identified. The TS probe test now also times `git add -A` of 600 files with
  `core.fsync=none` and logs the git version and the fsync settings; the next TS run says whether fsync is the cost. Nothing is changed
  in the fixtures until that is known.

### Windows run 3 (dispatched 2026-12-04 from `7f645779e`)

- **TS Test Suite, run 47365057011, job "Workspace TS suites": failure, one test.** Everything else passed: `quarto-git-epochs`, all other workspace
  suites, and in the extension step 766 of 768 tests (1 todo). The two `keystrokes-during-pause` tests that failed in run 2 now pass on
  Windows (11 of 11 in the file, 36 s), so the `decisionCount` fix holds there. The hub-client `test:wasm` step did not run, because the job
  stops at the first failing step.
- **`git add -A` is not an fsync problem.** The 600-file test printed `git add -A (600 loose objects)=3955` ms and, in a twin repo with
  `core.fsync=none`, 3412 ms. Git 2.56.1.windows.1 has no fsync settings in the runner's config. Turning fsync off saves 14%, so the run 2
  guess (per-object fsync) is refuted. The remaining cost, about 6 ms an object, is per-file filesystem work (likely Defender or NTFS
  metadata); run 2's 8875 ms on the same step shows how much the runner varies. No test fixture changes: `core.fsync=none` in fixtures
  would buy 14% and is not worth the divergence from real use. The probe's own steps stayed fast (`sparse-checkout set`=80,
  `skipWorktree` of 600 paths=62).
- **`generated.test.ts` seed 18 fails again on Windows, same violation as run 2** (103 s, step 26): `f1.qmd: model document tokens [T2,T4,T5,T7],
  extension document tokens [T2,T4,T5]`. Shrunk scenario: write `f0.qmd` T6, fs change event, `git commit -- f0.qmd f1.qmd`, `docEdit f1.qmd`
  T7, `bufferOpen f1.qmd`, `sync`. This is not slowness: it is deterministic on Windows (twice in two runs) and reproduces on a Mac under CPU
  load, and the 103 s is the shrinker re-running the scenario. Token T7 is lost when a buffer opens while a collaborator's edit is arriving. That is
  a possible lost-update race in epic code, not a test artifact, so it needs a fix plan after gs-28 (decision for Gordon, see handoff). No
  timeout was changed.

### Manual VS Code items, automated where VS Code allows

- **Save event versus file watcher: automated** (`vscode-sync-experiment/e2e/tests/event-order.e2e.ts`, with a test-only logging extension in
  `e2e/fixtures/event-trace`, loaded beside the extension under test; no production code changes). It types in a file, saves it, and records
  which event VS Code fires first, ten times clean and ten times right after a `git checkout --` of the file. **macOS, VS Code 1.101.2
  (2026-12-04): the save event fires first in 10 of 10 clean saves and 10 of 10 saves after a git rewrite; the watcher follows 86 to 146 ms
  later.** `FakeBufferHost.save` defaults to `watcher-first`, so on macOS the default differs from the real order. Windows is not measured:
  the test is in the plain e2e set, so `vscode-extension-e2e.yml` runs it once that workflow can be dispatched. Whether to change the
  contract's buffer rule and the fake's default is Gordon's decision (it touches the epic's contract), so no fix plan is inserted yet.
  **Windows, VS Code 1.101.2 (2026-12-04, VS Code Extension E2E run 47417052554, `windows-latest`): the save event fires first in 10 of 10 clean
  saves and 10 of 10 saves after a git rewrite; the watcher follows by 60 to 187 ms (median 131 clean, 174 after a rewrite).** Both platforms
  agree, so the evidence favors save-event-first as the fake's default, with the other order kept as an explicit option. Still Gordon's decision.
- **VS Code Extension E2E, run 47417052554 (Windows): the "Run the extension flows" step failed on one test of 20; the cross-client step did not
  run** (the job stops at the first failing step; not yet measured on Windows). The failure, `clone-mode.e2e.ts:116` ("a dirty file detaches,
  Adopt asks first"), is a stale test, not a product bug and not Windows: the toast showed `FILES_DETACHED_ONE` ("1 file is detached ... Your edits
  to it ..."), and the test expected `formatNotice(FILES_DETACHED, { n: 1 })`, the plural text. The product has a singular template for one file.
  Fixed in the test (it now expects `FILES_DETACHED_ONE`); the test passes on macOS. The other 19 e2e tests passed on Windows, including
  the event-order test.
- **Hot-exit revert notice: not automated yet.** A test that types into a bound file, quits, rewrites the disk, relaunches on the same user-data
  dir and reads the toast needs VS Code to write a hot-exit backup. Under Playwright it writes none: `Backups/` stays empty with
  `files.hotExit` `onExit` and `app.close()`, and with `onExitAndWindowClose` and VS Code's own "Close Window" command (the window closes).
  Not diagnosed further; the draft test is not committed. Separately, the existing `N5` scene's soft check shows `NOTICE_REVERT_BUFFER` did not
  show for a dirty buffer on macOS (recorded in its comment, 2026-12-03).

Not shown by the runners: a person's feel of the keystroke splice, and Dev Drive and antivirus timing.


## Rebase handoff

State on 2026-12-03: `feature/git-epochs` (workspace-6) is at `e63f70033`, the squashed epic. Branch `plan/gs-gs-28`
(workspace-9, checked out) is three commits above it: the gs-28 workflow commit, a hub-client changelog fix, and this note. Both
branches are based on `d6cd30750` (main on Dec 1). `origin/main` is 9 commits ahead (`b15f18b37`); the branch and main
both changed `Cargo.lock`, `crates/quarto-preview/src/lib.rs`, `crates/quarto/src/main.rs`, and
`crates/quarto/tests/integration/main.rs`. No workflow file changed on main.

Evaluation: a trial `git rebase origin/main` of all 22 commits (the first epic's 11 plus these) ran clean in a
throwaway worktree, with no conflicts, and `git merge-tree` of the branch with main is clean. Expect no conflict, but
the build is untested on the rebased tree.

Steps for the rebase agent (work in workspace-9 on `plan/gs-gs-28`; no pushes, no stash):

1. `git status` is clean and `git log --oneline -3` shows the note, the changelog fix, and the gs-28 workflow commit. Snapshot first:
   `git branch history/plan/gs-gs-28-pre-rebase`.
2. `git rebase origin/main`. A conflict is unexpected: resolve it by keeping both sides, and
   after `Cargo.lock` run `cargo metadata --locked >/dev/null` (or `cargo update -w` only if it refuses).
3. Verify the changelog entry in `hub-client/changelog.md` still names the rebased hash of the commit
   "Hold each file's attachment in the extension and the hub, and add scenario interpreters" (the squash fix pointed it
   at `596be5e2a`, and a rebase changes every hash). Update it in the last commit, and the first epic's entries too if
   they name rebased hashes (`git log --oneline origin/main..HEAD` shows the new ones).
4. Gate on the rebased tree: `cargo xtask lint`, `cargo build --workspace`, then
   `cargo clippy -p quarto-git-epochs -p quarto-hub -p quarto-preview -p quarto --all-targets -- -D warnings` and
   `cargo nextest run -p quarto-git-epochs -p quarto-hub`. Recommend `cargo xtask verify --skip-hub-build` to Gordon.
5. Move the integration branch to the rebased squash: in workspace-6 (clean) run
   `git reset --hard <rebased tip of the "E2E suites, demo, and docs" commit>`, which is `HEAD~3` on `plan/gs-gs-28`.
   Gordon authorized this kind of reset on 2026-12-03; confirm again for a new one.
6. Re-render `q2 render --strict` on any notes you changed. Do not push.

Restarting the plan: the plan branch is `plan/gs-gs-28` (the helper doubled the prefix), so `epic next` in
workspace-9 prints `RESUME gs-28`. A worker in any other worktree runs `epic claim gs-28 --resume`
once the branch is not checked out in workspace-9. The remaining checklist is the push (Gordon's decision) and the
Windows runs; this plan stays `status: todo` until they finish.

**Closeout reconciliation (GS-29).** The unchecked boxes are owner steps or measurements that did not run, and they appear in the GS-29 handoff. They cover the write-intent checks on Windows with the record-write timings, Run C's remaining parts, the two spike 3 facts on Linux and Windows, the hot-exit revert notice, and the plan pointers.

## Clears

[GS-28a](gs-28a-seed-18-lost-update.md), [GS-28b](gs-28b-jupyter-hang-windows.md), and [GS-28c](gs-28c-save-event-first.md) can start (the fix plans this run inserted). GS-29 waits for all three (`depends-on` of GS-29 is every plan).
