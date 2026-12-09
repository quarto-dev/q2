---
title: 'CI: cache the hub-client WASM `pkg/` keyed on its inputs (bd-q3t4uecw)'
date: 2026-12-09
description: 'Restores the built hub-client WASM from the Actions cache when its inputs are unchanged, so CI jobs stop rebuilding it cold.'
status: approved  # step 1 of bd-q3t4uecw; building it once per workflow comes later
braid:
  strand: bd-q3t4uecw
  priority: P1
  labels: [ci]
---

Strand: bd-q3t4uecw (epic bd-ijnnztu0). Research: `claude-notes/research/2026-12-09-ci-speed.md`.

## Overview

`npm run build:wasm` (`hub-client/scripts/build-wasm.js`) builds `crates/wasm-quarto-hub-client`, a separate cargo workspace with its own `Cargo.lock` and `target/`. No `Swatinem/rust-cache` step lists that workspace, so every CI build of the WASM is cold: 382 crates, then `wasm-opt -Oz`. On PR run 48297074627 (hub-client-e2e, chromium) the step took 7 min 10 s: cargo 4 min 55 s, wasm-opt about 2 min 13 s.

A PR that touches `quarto-core` builds the same WASM in up to 8 jobs: hub-client-e2e (2), ts-test-suite (2, through `build:all`), q2-preview-spa-e2e (3), build-local-editor (1).

This plan caches the finished output, `crates/wasm-quarto-hub-client/pkg/`, under a key that hashes every input. A job whose key is already cached restores `pkg/` in seconds and skips the build. A job that misses builds as today and saves the result.

Expected effect, measured on the last 100 merged PRs: 16 change none of the hashed paths and would reuse `main`'s entry. Later pushes of a PR that leave Rust alone (TypeScript or test fixes during review) reuse the entry the PR itself saved.

### Approaches considered

- **Simple key (chosen).** Hash `crates/**`, `resources/**`, the root `Cargo.toml` and `Cargo.lock`, `rust-toolchain*`, `.cargo/**`, `build-wasm.js`, plus the pinned binaryen version. It cannot serve a stale WASM, because any change to the content or path of a tracked input misses (the hash is taken over `git ls-files -s`, which lists mode, blob id and path; `hashFiles` hashes contents only, so a rename could keep the key).
- **Precise key.** Hash only the 43 local crates in the WASM's dependency closure (`cargo metadata`). 29 of 100 PRs would hit instead of 16, but a crate that embeds a file from outside its folder (`include_str!`, `include_dir!`) would not change the key: a stale WASM under test. More code, worse failure mode. Revisit only with a guard against that.
- **Warm the WASM target directory instead.** Rejected: the WASM release profile is `lto = true`, `codegen-units = 1`, so the final crate dominates. The local seed build measured a seeded `build:wasm` as slow as a cold one (comment on `BUILD_TREES` in `crates/xtask/src/seed_target.rs`), and wasm-opt would still run.

### Non-goals

- Building the WASM once per workflow and sharing it between legs (the second step of bd-q3t4uecw).
- A cheaper WASM build for PR legs (bd-zcftjvhh).
- `release-pipeline.yml`: releases keep building from source. It must never see `Q2_WASM_PREBUILT`.
- A cache-warming workflow: `main` pushes already run these workflows and save the entry.

### Anti-goal

Testing a stale WASM. Every input of the build must change the key; when in doubt, add the path to the key.

## Checklist

- [x] Task 1: `build-wasm.js` honours `Q2_WASM_PREBUILT`, plus the hub-client changelog entry
- [x] Task 2: composite actions `hub-client-wasm/restore` and `hub-client-wasm/save`
- [x] Task 3: wire hub-client-e2e and ts-test-suite
- [x] Task 4: wire q2-preview-spa-e2e, build-local-editor and vscode-extension-e2e
- [x] Task 5: document it in `dev-docs/wasm.md`; `cargo xtask lint`; render this plan
- [ ] Task 6 (after push, by whoever pushes): verify hit, miss and save in CI logs; record the numbers here; set `status: done`

## Global constraints

- Env var name: `Q2_WASM_PREBUILT`, value `1`. The restore and save actions set it, and `hub-client/scripts/build-wasm.js` consumes it.
- Cache path, exactly: `crates/wasm-quarto-hub-client/pkg` (relative, so a Linux entry has a chance to restore on macOS).
- Key, exactly: `hub-client-wasm-v2-binaryen<version>-<hash>` where `<hash>` is the sha256 of `git ls-files -s -- crates resources Cargo.toml Cargo.lock 'rust-toolchain*' .cargo .gitattributes hub-client/scripts/build-wasm.js`, computed by a `shell: bash` step in the restore action (`sha256sum`, or `shasum -a 256` on macOS; the step fails rather than export an empty hash). A new input outside these paths must be added to that command. No `restore-keys`: a partial match would be a stale WASM.
- The key leaves out the clang version on purpose: CI installs `latest` clang, an unpinned tool treated as equivalent. Pinned inputs (Rust toolchain via `rust-toolchain.toml`, wasm-bindgen via `Cargo.lock`, binaryen) are in the key.
- The restore step runs right after checkout, before any step writes under `crates/` or `resources/`, so the key reflects the committed tree only.
- Both `main` and PR runs save. Do not add `save-if`/ref conditions: entries are tens of MB, and PR entries serve that PR's later pushes.
- Action versions: `actions/cache/restore@v6`, `actions/cache/save@v6` (as in `test-suite.yml`).
- binaryen stays `132.0.0`. Move the existing literal in each touched workflow into a job- or workflow-level `env: BINARYEN_VERSION: 132.0.0`, used by both the install step and the restore action, so the two cannot drift.
- Comments in YAML: one or two lines, pointing at `dev-docs/wasm.md` for the rationale.
- PR #1530 (open) rewrites the wasm-bindgen-cli install steps in these same workflows. Keep the edits to those steps to an added `if:` line, so whichever PR lands second rebases with a trivial conflict.

## Review focus

1. `Q2_WASM_PREBUILT=1` set but `pkg/` missing or incomplete (a broken restore): the build must fail loudly, not build silently, and not continue with a missing WASM. Task 1, check (c).
2. A miss followed by a later step that reruns `build:wasm` (the preview embed through `cargo xtask build-hub-client-embed`, `build-hub-client-profiles.mjs`, `build:all`): after the save action sets the env var, the rerun must skip instead of rerunning wasm-bindgen and wasm-opt. Task 3/4 CI check.
3. Two legs of one workflow miss together and both save: the second save must log a warning and the job stays green. Task 6.
4. A Linux-saved entry and the macOS ts-test-suite leg: either it restores and the macOS tests pass on the Linux-built WASM, or it misses and macOS saves its own. Both are acceptable; record which happens. Task 6.
5. `release-pipeline.yml` and local `npm run build:wasm` without the env var behave exactly as before. Task 1, check (a), and `git diff --stat` shows no change to `release-pipeline.yml`.

## Tasks

### Task 1: `build-wasm.js` skips when the WASM was restored

**Files:**

- Modify: `hub-client/scripts/build-wasm.js` (`buildWasm()`, before `checkWasmBindgenVersion()`)
- Modify: `hub-client/changelog.md` (second commit)

**Interfaces:**

- Produces: environment contract `Q2_WASM_PREBUILT=1` means "`pkg/` is already built for this tree; do not rebuild".

- [x] **Step 1: add the early exit.** At the top of `buildWasm()`, before `checkWasmBindgenVersion()` (a restored job has no wasm-bindgen CLI): when `process.env.Q2_WASM_PREBUILT === '1'`, check that both `pkg/wasm_quarto_hub_client_bg.wasm` and `pkg/wasm_quarto_hub_client.js` exist. If they do, print `Q2_WASM_PREBUILT=1: using the prebuilt crates/wasm-quarto-hub-client/pkg/, skipping the build` and return. If either is missing, throw an `Error` naming the missing file and saying the restore step must have failed. Any other value of the variable, or none, keeps today's behaviour. Two-line comment pointing at `dev-docs/wasm.md`.
- [x] **Step 2: check the three cases by hand** (no new test file: the script runs `buildWasm()` at import, and this is a new switch rather than a bug fix). From the repo root, with a `pkg/` from a previous build present, or two empty placeholder files created for the check and deleted afterwards:
  - (a) `node hub-client/scripts/build-wasm.js` with the variable unset starts the normal build (the `Building wasm-quarto-hub-client...` line appears; you may interrupt it once cargo starts).
  - (b) `Q2_WASM_PREBUILT=1 node hub-client/scripts/build-wasm.js` prints the skip line and exits 0, and `pkg/` is untouched (same mtimes).
  - (c) With `pkg/wasm_quarto_hub_client_bg.wasm` absent, the same command prints `Build failed:` plus the missing-file message and exits 1.
- [x] **Step 3: commit** `hub-client/scripts/build-wasm.js` with message `hub-client: skip build:wasm when CI restored the WASM (bd-q3t4uecw)`.
- [x] **Step 4: changelog commit.** Add an entry under today's date in `hub-client/changelog.md` with the short hash of step 3, format per `AGENTS.md` § hub-client Commit Instructions, e.g. ``- [`abc1234`](https://github.com/quarto-dev/q2/commits/abc1234): `build:wasm` skips the build when CI restored the WASM from cache``. Commit it alone.

### Task 2: composite actions

**Files:**

- Create: `.github/actions/hub-client-wasm/restore/action.yml`
- Create: `.github/actions/hub-client-wasm/save/action.yml`

**Interfaces:**

- `restore`: input `binaryen-version` (required). Outputs `cache-hit` (`'true'` on an exact hit, else `''`/`'false'`) and `key` (the full key). On a hit it also appends `Q2_WASM_PREBUILT=1` to `$GITHUB_ENV`.
- `save`: input `key` (required). Saves `crates/wasm-quarto-hub-client/pkg` under that key with `actions/cache/save@v6`, then appends `Q2_WASM_PREBUILT=1` to `$GITHUB_ENV` so later reruns of `build:wasm` in the same job skip.

- [x] **Step 1: write `restore/action.yml`.** One `actions/cache/restore@v6` step (`id: cache`) with the path and key from Global constraints; map its `cache-hit` and the key to the outputs; a `shell: bash` step with `if: steps.cache.outputs.cache-hit == 'true'` that writes the env var. `description:` says what it restores, that it must run right after checkout, and points at `dev-docs/wasm.md` (style of `.github/actions/setup-tex/action.yml`).
- [x] **Step 2: write `save/action.yml`** as specified above. A save that fails to reserve the key (another leg saved first) only warns; do not add `continue-on-error`.
- [x] **Step 3: commit** both files: `ci: composite actions to restore and save the hub-client WASM (bd-q3t4uecw)`.

### Task 3: wire hub-client-e2e and ts-test-suite

**Files:**

- Modify: `.github/workflows/hub-client-e2e.yml` (job `e2e-tests`)
- Modify: `.github/workflows/ts-test-suite.yml` (the first job, the one with `Build WASM module`)

**Interfaces:**

- Consumes: Task 2's `restore` (step `id: wasm`) and `save`.

- [x] **Step 1: hub-client-e2e.** Add `BINARYEN_VERSION: 132.0.0` to the job `env:`. Directly after `Checkout Repo`, add `- name: Restore hub-client WASM` / `id: wasm` / `uses: ./.github/actions/hub-client-wasm/restore` with `binaryen-version: ${{ env.BINARYEN_VERSION }}`. Add `if: steps.wasm.outputs.cache-hit != 'true'` to `Install wasm-bindgen-cli`, `Install binaryen (wasm-opt)` (which now installs `binaryen@${{ env.BINARYEN_VERSION }}`) and `Build WASM`. Directly after `Build WASM`, add `- name: Save hub-client WASM` with the same `if:`, using `./.github/actions/hub-client-wasm/save` with `key: ${{ steps.wasm.outputs.key }}`.
- [x] **Step 2: ts-test-suite.** Same pattern, with two differences: `Build WASM module` runs `npm run build:all`, which builds more than the WASM, so it keeps running on a hit (no `if:`; the env var makes its `build:wasm` skip). The `Save hub-client WASM` step goes right after it, with the miss `if:`. Gate `Install wasm-bindgen-cli` and `Install binaryen (wasm-opt)` on the miss. Leave the clang/LLVM, Rust and `Install wasm-pack` steps alone: other steps use them.
- [x] **Step 3: check the YAML parses**: `npx --yes js-yaml .github/workflows/hub-client-e2e.yml > /dev/null` and the same for `ts-test-suite.yml` exit 0. If `actionlint` is installed, run it on both files and fix what it reports for the new lines.
- [x] **Step 4: commit** both workflows: `ci: reuse the cached hub-client WASM in hub-client-e2e and ts-test-suite (bd-q3t4uecw)`.

### Task 4: wire q2-preview-spa-e2e, build-local-editor, vscode-extension-e2e

**Files:**

- Modify: `.github/workflows/q2-preview-spa-e2e.yml` (job `e2e`)
- Modify: `.github/workflows/build-local-editor.yml` (job `build`)
- Modify: `.github/workflows/vscode-extension-e2e.yml` (job `vscode-e2e`)

**Interfaces:**

- Consumes: Task 2's actions, exactly as in Task 3.

- [x] **Step 1: q2-preview-spa-e2e and vscode-extension-e2e.** Same as hub-client-e2e: restore after checkout; gate `Install wasm-bindgen-cli`, `Install binaryen (wasm-opt)` and `Build WASM`; save right after `Build WASM`. `Build the hub-client preview embed` keeps running and skips its internal `build:wasm` through the env var.
- [x] **Step 2: build-local-editor.** Restore after `Checkout`; gate `Install wasm-bindgen-cli` and `Install binaryen`. `Build editor profiles and check static artifacts` keeps running (it also builds the sandbox and the vite profiles); add the save step right after it, with the miss `if:`. Leave the Rust, clang and tree-sitter steps alone in this PR.
- [x] **Step 3: check the YAML parses**, as in Task 3 step 3, for all three files.
- [x] **Step 4: commit** the three workflows: `ci: reuse the cached hub-client WASM in the preview, local-editor and VS Code workflows (bd-q3t4uecw)`.

### Task 5: documentation and local checks

**Files:**

- Modify: `dev-docs/wasm.md` (new section after `## Build`'s subsections, before `### C stdlib shims`, or as its own `## CI cache` section at the end of the build part)
- Modify: this plan (check off tasks 1-5)

- [x] **Step 1: write the section.** About 10-15 lines, user-of-the-repo voice, current state only: what is cached (`pkg/`), the key and why it has no `restore-keys`, the `Q2_WASM_PREBUILT` contract (set only by the two actions; set but missing files fails the build), which workflows use it, that `release-pipeline.yml` deliberately does not, and the rule: **a new input to the WASM build outside the hashed paths must be added to the key in `.github/actions/hub-client-wasm/restore/action.yml`.**
- [x] **Step 2: run** `cargo xtask lint` (expect no new violations) and `q2 render --strict claude-notes/plans/2026-12-09-hub-client-wasm-cache.md` (expect no warnings).
- [x] **Step 3: commit** `dev-docs/wasm.md` and the plan: `docs: document the hub-client WASM cache (bd-q3t4uecw)`.
- [x] **Step 4: stop.** Report the commit list (`git log --oneline origin/main..HEAD`) and `git diff --stat origin/main`. Do not push and do not open a PR.

### Task 6: verify in CI (after the push is approved)

- [ ] First PR run: every WASM job logs `Cache not found` for `hub-client-wasm-v2-...`, builds, and the save step reports a saved entry (or a reserve warning from the second leg). Jobs green.
- [ ] Rerun hub-client-e2e (`gh run rerun <id>`): the restore step hits, `Build WASM` and the two installs are skipped, tests green. Record the job's wall time before and after here.
- [ ] Preview-spa or VS Code job on a miss: the `Build the hub-client preview embed` log shows the skip line, not a second wasm-opt run.
- [ ] ts-test-suite macOS leg: record whether it restored the Linux entry.
- [ ] `gh cache list --key hub-client-wasm` shows entry sizes; record one.
- [ ] Set `status: done` in this plan in the PR's final commit.

## Dev workflow

- Branch `braid/bd-q3t4uecw-ci-build-hub-client` (off `origin/main`, made with `cargo xtask switch-task`).
- Push only after approval: `git push -u origin braid/bd-q3t4uecw-ci-build-hub-client:feature/bd-q3t4uecw-ci-build-hub-client`, then `git ls-remote origin feature/bd-q3t4uecw-ci-build-hub-client` must print `git rev-parse HEAD`.
- PR title `ci: cache the hub-client WASM keyed on its inputs (bd-q3t4uecw)`; body opens `Part of bd-q3t4uecw.` (step 2, building once per workflow, keeps the strand open), then `Plan: claude-notes/plans/2026-12-09-hub-client-wasm-cache.md`, `## Problem` / `## Fix`.
- Test-suite runs are blocked until #1511 (TeX mirror) lands; the WASM workflows here do not need TeX, except q2-preview-spa-e2e (`Set up TeX`).
