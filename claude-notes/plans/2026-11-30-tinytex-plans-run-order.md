---
title: 'Run order for the two TeX auto-install plans'
date: 2026-11-30
description: 'One ordered list of steps that interleaves the testing plan and the robustness plan, so any session can find the next step without an orchestrator.'
status: active
---

The [testing plan](2026-11-24-tinytex-install-testing-gaps.md) and the [robustness plan](2026-11-24-tinytex-rs-robustness.md) depend on each other, so neither can run front to back. This file holds the one order to follow. It adds no work items. Each step points at items in the two plans, and those plans stay the place where items are ticked and results recorded.

## How to use this file

1. Find the first step below with an unticked box. That is the current step. Do the steps in order, because a later step may depend on an earlier one.
2. Read the plan items the step points at, then do them one at a time. Tick each item in its own plan as you finish it, and commit.
3. When every item of the step is done, tick the step here and add one line to the session log at the end of this file: the date, the step, the commit hashes, and anything the next session must know.
4. Stop at any item marked **needs yes** and ask for it, even if an earlier session got one for something similar.
5. If an item turns out to be blocked, write the reason next to the step, and go to the next step that does not depend on it.

## Rules that apply to every step

- Write the test first and watch it fail. Check each new gate or classifier with a mutant, restore it, and verify the restore with a saved copy or `git diff --stat`.
- Never touch the real TeX tree. Snapshot it before a session that runs anything near it (`find ~/Library/TinyTeX -type f -exec stat -f '%N %m %z' {} +`, `ls -l /usr/local/bin`, `ls -l /etc/paths.d`) and compare afterward. Point `TINYTEX_DIR` at a disposable copy from `cargo xtask tex-sandbox`.
- **Needs yes**, every time: a push (the crate or q2), a tag, the release, the pin bump, a PR edit, and any `tlmgr install`, remove, or update, even in a copy.
- Run `cargo nextest run` unpiped. Gate each task and each commit on `cargo clippy -p <crate> --all-targets -- -D warnings` plus `cargo nextest run -p <crate>`.
- Before a push that edits `claude-notes/`, run `q2 render --strict <file>` on each edited file. `Q-12-13` errors about other pages are fine if none names your file. Do not render the whole directory.
- Before the q2 push, run the covering tests plus clippy, and recommend a wider run (`cargo nextest run --workspace`, or the direct dependents, plus `cargo xtask verify --skip-hub-build`) for the user to decide.
- The pin at `Cargo.toml:105` stays at `tag = "v0.1.0"` until step 8.
- Use American spelling. Open a braid strand only for work outside every active plan.

## The steps

- [x] **Step 1: Testing Phase 6 without the `tex_failures.rs` item.** Items 1–7, 9, and 10 of Phase 6. None depends on the robustness plan. Item 7 and the CI part of item 3 edit workflow files that only CI can verify, so note in the plan that they are unverified until step 8.
- [ ] **Step 2: Robustness Phase 1** (the `info` contract and the locale). The prerequisite from the testing plan is met: `tests/integration/tlmgr_model.rs` has the `fixture()` loader and `Model::raw`.
- [ ] **Step 3: Robustness Phases 2 and 3** (the cause of every install failure; distinct search failures). Phase 2's first item fixes the shapes of the shared types, so do it before any test. It also covers the surfaced failure of an on-demand tool install (see the 2026-11-30 note under Phase 7 of the robustness plan: under the `v0.1.0` pin that failure is silent).
- [ ] **Step 4: Robustness Phases 4, 5, and 6** (detection and permissions; shared state and stale files; auxiliary tools and the `biber` diagnosis). Phase 4 changes `find` to `Result<Option>`, which breaks six q2 callers that step 5 updates, so a q2 build against the local override stays red between steps 4 and 5. Plan for that: build the crate on its own in steps 2–4 and use the override only from step 5 (the override is described under "How to run" in the robustness plan).
- [ ] **Step 5: Robustness Phase 7** (q2 diagnostics), built against the unreleased crate through the local override. This step ends with the end-to-end check in a disposable copy (**needs yes** for the installs).
- [ ] **Step 6: Testing Phase 6, the `tex_failures.rs` item.** Change the end-to-end checks to assert the cause text a user sees. It waits for step 5, because step 5 supplies that text.
- [ ] **Step 7: Testing Phase 7** (attribute the other failures: `smoke_all`, `julia_targets_cli`, and the `setup-tex` probes). It has no hard dependency, so it can move earlier if the other steps are blocked.
- [ ] **Step 8: Robustness Phase 8** (release and adopt). **Needs yes** at each of: merging the crate PRs (including the unpushed commits on the crate's `testing-phase-4` branch), the `v0.2.0` tag, the GitHub release, the pin bump, and the first q2 push. After the push, close the testing plan's real-CI checks: the TeX-tier legs ran the sandbox copy step and the `tex_mutates_tree` tests for real, and the ledger and mirror steps from step 1 work.
- [ ] **Step 9: The gates.** Testing Phase 8 and robustness Phase 9, then reconcile both checklists with what landed, and commit.

## Where things stood on 2026-12-01

Testing Phases 1–5 are done, and so is Phase 6 except its `tex_failures.rs` item (step 6). The crate branch `testing-phase-4` holds the unpushed commits for testing Phases 3–5 (the latest is `504e566`); nothing in the crate changed since. In q2, branch `feature/tex-output` holds the unpushed plan and code commits through `6b63870e0`, including the `pampa` fix for option lists (`de2edb126`, which closed `bd-hcyzeuc2`). Nothing is pushed. The sandbox copy was removed, so a later step that needs one makes a fresh copy.

The real `~/Library/TinyTeX` tree has been checked before and after every session step that ran near it. A full `quarto-core` or `quarto` nextest run against it (no `TINYTEX_DIR`) leaves every file and size unchanged but moves the mtime of the `texmf-var` directory. A step that must leave the tree untouched points `TINYTEX_DIR` at a `cargo xtask tex-sandbox` copy; the auto-mode classifier may block a real-TeX run, and an earlier "yes" to a full run does not carry over to a new session, so ask again.

## Session log

- 2026-11-30: Steps 1–9 written down. Testing Phase 5 closed; rows 10 and 27 narrowed (`tinytex-rs` `504e566`); the jupyter failure path recorded; the option-list fix landed and checked end to end; the silent on-demand install traced to the `v0.1.0` pin.
- 2026-11-30 and 2026-12-01: **Step 1 done.** All on `feature/tex-output`, all unpushed: `d937b7835` (the network gate probes the install host and fails under `QUARTO_REQUIRE_TEX=1`), `12c26c7ee` (`skip_tex`, `skip_allowed`), `0b786bbbb` (`cargo xtask check-skip-ledger`, the allowlist, the CI step, `matplotlib` in the jupyter venv), `2986ce15f` (25 TeX skip sites), `037bbb9b0` (26 knitr and jupyter sites), `28948d1c6` (the `unledgered-skip` lint and 32 more sites), `3e946077c` (Princeton Math pinned as the mirror, RIT as the fallback; the pin lint checks the host; `verify-packages.sh` proves the install before the cache save), plus the plan commits and the errata and 6.1 notes. **Unverified until step 8:** every workflow and action edit (the ledger step, the `matplotlib` venv, the pinned mirror, the package check), because only CI runs them; also latency from GitHub's runners to the pinned mirror. **Open for later steps:** knitr and jupyter skips in files outside the lint's scope (`engine_visibility`, `docs_examples`, `engine_error_policy`, `engine_output_parity`, `marimo_engine_e2e`, `plain_render_recorded_route_cli`; recorded in the testing plan's Phase 6, Step 5 note); `tinytex-rs`'s own `ci.yml` still uses the redirector (step 8). Known red tests, none caused by this work: `knitr_pdf` (the `v0.1.0` pin, step 8), the marimo record test (fixed on `main` by f1eb6991e; clears at the next rebase), `smoke_all`, and julia tests that failed once and then passed (step 7 attributes them). A full `quarto-core` run against the real `~/Library/TinyTeX` moves the mtime of its `texmf-var` directory and nothing else; a step that must leave the tree untouched needs `TINYTEX_DIR` at a `cargo xtask tex-sandbox` copy. Next: step 2 (Robustness Phase 1).
