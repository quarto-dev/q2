---
title: '02b - Staleness alarm and the scheduled pull check'
date: 2026-12-01
description: 'Lands on q2''s main, before the first public push, the scheduled workflow whose alarm part warns when q2''s pinned Quarto 1 commit is too far behind Quarto 1''s main or the repo''s own import workflow has gone quiet (Gate 6), and specifies the pull-and-test part that follows once the repo is public.'
status: done
id: "2b"
depends-on: ["0"]
files:
  # in q2; pull_pandoc_resources.rs and pandoc_resources_lag.rs are new, named from the commands
  - .github/workflows/pandoc-resources-pull-check.yml
  - crates/xtask/src/pandoc_resources_lag.rs
  - crates/xtask/src/main.rs
  - crates/xtask/src/lint/pandoc_pin.rs
  - AGENTS.md
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 (a scheduled workflow, one PR on `main`)
**Starts when done:** [00](00-absorb-q1-head.md)
**Blocks:** [02a](02a-q2-consumes-repo.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

## Depends on

- [0](00-absorb-q1-head.md): the rebased branch and the Q1 pin recorded in the README pins.

## Done when

the alarm workflow is on q2\'s `main` (its own PR, with the user\'s push permission), has run once successfully (`gh run list --workflow=pandoc-resources-pull-check.yml --branch main` shows the run, recorded in this plan under `## Recorded values` as run id and `main` SHA), and its file is byte-identical to the development branch\'s copy at the moment the alarm PR lands (decision 120). The pull-and-test part and the `import-dry-run` check follow once the repo is public; they are listed below under "After the first push" and are **not** part of Done when.

Dependents rely on: plan [2a](02a-q2-consumes-repo.md), the alarm workflow merged to `main`, which this plan branches from; plan [9](09-gates-and-first-push.md), the staleness alarm run recorded on `main`.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 39: q2\'s staleness alarm is a gate before the first public push, and it lands early on q2\'s `main`.
- 92: The staleness alarm\'s logic is an xtask subcommand.
- 104: Plan 02b merges to `main` before plan 02a starts.
- 120: Plan 02b\'s workflow file is byte-identical to the development branch\'s copy only when the alarm PR lands.
- 122: `pull`, `re-add` and `pull-check` have three source policies, selected by the form of `--ref`.
- 136: Process gaps in plans 01b, 02a, 02b and 03a.

## Overview

A staleness alarm is a gate before the first public push (Gate 6, written up in plan 09; decision 39): the repo\'s own weekly
import workflow goes quiet after 60 days without activity, and a quiet workflow must not leave q2 silently behind Quarto 1. The
alarm compares a Q1 commit with Q1\'s `main`, so it needs no public repo. Before the subtree lands that commit is the frozen base;
once plan 02a lands the subtree it is the commit recorded in `PINS.toml`. The pull-and-test part of the same workflow (below)
follows once the repo is public.

## Scheduled pull check (the staleness alarm lands before the first public push)

The alarm part of this workflow (the staleness warning described after step 3) is a gate before the first public push (decision
39); the pull-and-test part follows once the repo is public.

A scheduled q2 workflow (alongside the release nightly at 03:00 ET, the `test-suite.yml` scheduled run at 09:30 UTC and the hub-client e2e nightly at 07:00
UTC) that watches the repo\'s `main`:

1. `git ls-remote` the repo\'s `main` and compare it with the last `main` commit this workflow tested, kept in an
   `actions/cache` entry. If they are equal, stop (most nights cost one `ls-remote`). The integrity manifest is
   not the comparison: it records the release-tag commit q2 pulled, and `main` is usually ahead of the last
   release, so that comparison would almost never stop.
2. Otherwise run the xtask\'s pull-check on a throwaway branch, passing the branch name `main` as the ref and recording the SHA it resolved to (pull-check\'s own source policy takes any ref and skips the manifest check, decision 122; the release policy would reject a non-tag), and, on Linux only, the narrow tests:
   `pandoc_filters`, the `pandoc_shim*` modules (`pandoc_shim`, `pandoc_shim_goldens`, `pandoc_shim_latex_crossref`, `pandoc_shim_typst_crossref`), `pandoc_goldens`, plan 04a\'s replay oracle (its corpus includes latex and beamer, decision 165) and the TeX goldens, selected by the `cargo nextest` expression in plan 02a\'s pull-day runbook. The TeX goldens need the TeX toolchain and the network gate: the job installs TeX through the shared `.github/actions/setup-tex` action (four inputs: `tinytex-version`, `tinytex-repository`, `tinytex-fallback-repository`, `tectonic-version`, passed from this workflow\'s own env copies of the pins), sets `NETWORK_TESTS=1`, selects the golden corpus with the `tex_goldens::corpus::` test filter that `NETWORK_FILTER` in `test-suite.yml` uses, sets `QUARTO_SKIP_LEDGER` and ends with `cargo xtask check-skip-ledger`, so a skipped TeX test fails the run instead of passing silently. **Ruled 2026-12-22: the nightly keeps the TeX goldens through `setup-tex`.** The workflow is non-gating, so a TeX install failure turns the nightly red and blocks nothing; the skip-ledger check stops a silent skip.
3. A failure fails the workflow run; nothing is pushed or merged.

It uses `rust-cache` like the existing workflows. A cold narrow build is probably 10 to 25 minutes (inferred); measure it from job
durations before citing a figure. The workflow installs pandoc, and `pandoc_pin.rs:28-31` hard-lists two workflow files
(`WORKFLOW_RELS`), so add the new workflow (or a shared source) there, and, if it runs the TeX goldens, `tex_pin.rs` too (rule `tinytex-pin-agreement`; it has
the single constants `WORKFLOW_REL` and `E2E_WORKFLOW_REL`, not a list: convert it to a slice or add a constant so that the new workflow\'s `TINYTEX_VERSION`, `TINYTEX_REPOSITORY`, `TINYTEX_FALLBACK_REPOSITORY` and `TECTONIC_VERSION` must equal `test-suite.yml`\'s, and update its
unit tests). Its test filters use the single `integration` binary (`binary(integration) & test(<module>::)`). It is non-gating, so
it sits outside the "keep `verify` and CI in sync" rule like the release pipeline; say so in AGENTS.md. The wasm probe does not
run in this workflow unless it is added (`build:wasm`, minutes); the first signal for a wasm break would then be the pull PR. The
repo does not trigger q2 CI (no cross-repo token). Real pulls follow release tags, as Q1\'s do, from release tags
`vMAJOR.MINOR.PATCH` (the per-tree `split/<release>/<tree>` tags of plan 01b are for Q1); the nightly checks `main` so a breaking
change is seen before the next release. The nightly also warns when q2\'s recorded Q1 commit (`PINS.toml`) is more than 10
six-path Q1 commits behind Q1\'s `main` (the frozen base\'s commit date is not a trigger, so the alarm stays silent while no
six-path commit has landed; decision 39); that staleness alarm also covers the repo\'s own scheduled import workflow being
disabled after 60 days without activity (plan 01b). It also warns when the repo\'s `import-dry-run` workflow has not run for 10
days (`gh api repos/<owner>/quarto-pandoc-resources/actions/workflows/import-dry-run.yml/runs?per_page=1`), a direct check of the
pause. A warning opens or updates one labeled issue in q2 (`issues: write`, in a second job that only reads the first job\'s
report; the job that pulls and runs the tests holds `contents: read`) and does not fail the run. The workflow checks out with
`fetch-depth: 0` (as `nightly.yml` does), because `git subtree pull` needs the history and `subtree-split` version sources return
`None` on a shallow clone, and sets the committer to `github-actions[bot]` before the pull, which creates a merge commit. The
nightly runs the classification and replay tests, because the repo\'s CI cannot run q2\'s profile test, so an import PR can be
green in the repo and red in q2.

## Test specification (first)

- [x] **The lag arithmetic.** A unit-level check (a script test with a fixture clone) that the alarm counts the
  six-path Q1 commits between the recorded commit and Q1\'s `main` with the exact path list below, and exits
  with a warning above 10 commits, and stays silent at exactly 10 commits however old the frozen base\'s commit date is (a case with a base date older than 6 weeks and zero lag stays silent).
- [x] **A warning, not a failure.** With the threshold exceeded the run succeeds and opens or updates exactly
  one labeled q2 issue (`issues: write`; the job creates the label first if it is missing, because `gh issue create --label` fails otherwise); a second run updates that issue instead of opening another.
- [x] **The `import-dry-run` check skips cleanly before the repo is public** and does not fail the run.

## Checklist

- [x] **The alarm\'s logic is an xtask subcommand (decision 92).** `cargo xtask pandoc-resources-lag` holds the lag arithmetic, the warning-not-failure rule and the dry-run skip; its unit tests use a fixture clone and run under `cargo nextest run -p xtask`; the workflow only calls it. Gates: `cargo clippy -p xtask --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo nextest run -p xtask`, `cargo xtask lint`, and the Windows cross-check. Landing the PR is permission row 0 of plan 09.
- [x] Land the staleness alarm on q2\'s `main` early, in its own PR, before the first public push (Gates item 6, decision 39): until the subtree lands it compares Q1\'s `main` with the frozen base commit recorded in the workflow (`4550edb47`, plan
  00), not `QUARTO_CLI_PIN`, which is still `v1.11.6` on `main`; then it reads `PINS.toml` (plan 02a switches the source line when
  the subtree lands; this alarm is on `main` first). It skips the `import-dry-run` check until the repo is public; record one
  successful run (`gh run list --workflow=<name> --branch main`) in this plan. The lag is measured on a blobless clone, not with
  `git ls-remote`: `git clone --filter=blob:none --no-checkout https://github.com/quarto-dev/quarto-cli q1 && git -C q1 rev-list
  --count 4550edb47a9e666dfdb4cfa4e19ce96706a04899..origin/main -- src/resources/filters src/resources/pandoc/datadir
  src/resources/formats/typst/pandoc/quarto src/resources/formats/pdf/pandoc src/resources/formats/beamer/pandoc tests/unit-lua`
  (the full sha recorded in plan 00), and the threshold is more than 10 such commits. A
  schedule trigger fires only once the workflow is on `main`, so give it `on: workflow_dispatch` as well and run it once by hand
  to produce the evidence. The alarm PR lands on q2\'s `main` separately (it needs the user\'s push permission), and its file is
  byte-identical to the development branch\'s copy when it lands; afterward the file changes on one side only until the final PR
  carries the other side\'s edits (a `main`-side edit conflicts with the final PR; decision 120). The alarm PR comes from a topic
  branch off `main` that cherry-picks the 02b commit; when it merges, the development branch drops its own copy (a rebase skips an
  identical patch; otherwise drop it by hand), and the "After the first push" items wait until the final q2 PR has merged
  (decision 136). Add the rest of the workflow (above) once the repo is public.
- [x] Record the evidence for Gate 6 as plan 09 specifies: one successful run in
  `gh run list --workflow=pandoc-resources-pull-check.yml --branch main`, with the workflow file `.github/workflows/pandoc-resources-pull-check.yml` fixed here, the run id and the `main` SHA it ran on.
- [x] 02b lands on `main` before plan 02a starts (decision 104), so this plan owns the first edit of `pandoc_pin.rs`, `AGENTS.md` and the xtask registration; plan 02a rebases onto it. Register the new workflow in `pandoc_pin.rs` (`WORKFLOW_RELS`, `pandoc_pin.rs:28-31`) only if it carries a `PANDOC_VERSION: "..."` line, because the lint fails any listed workflow without one (the alarm-only part installs no pandoc, so register it with the "After the first push" part) and, if the
  workflow runs the TeX goldens, in `tex_pin.rs` (the `WORKFLOW_REL` and `E2E_WORKFLOW_REL` constants), and state in AGENTS.md that the workflow is non-gating
  and outside the "keep `verify` and CI in sync" rule.

## After the first push (not part of Done when)

These items need the public repo, so they wait for plan 09\'s first push; they extend the same workflow file.

- [ ] Add the rest of the workflow once the repo is public: the `ls-remote` comparison against the cached last
  tested `main`, the pull-check on a throwaway branch, the narrow Linux tests (`pandoc_filters`, `pandoc_shim`,
  `pandoc_goldens`, plan 04a\'s replay oracle with latex and beamer, the classification test and the TeX goldens with `setup-tex`, `NETWORK_TESTS=1` and the skip-ledger check as described above), `fetch-depth: 0`, the
  committer set to `github-actions[bot]`, and one labeled issue per warning.
- [ ] Enable the `import-dry-run` check: warn when the repo\'s `import-dry-run` workflow has not run for 10 days
  (`gh api repos/<owner>/quarto-pandoc-resources/actions/workflows/import-dry-run.yml/runs?per_page=1`).
- [ ] Measure the cold narrow build from job durations (the 10 to 25 minute figure is inferred) before citing a
  figure anywhere.

## Implementation record

Choices this plan left open:

- The subcommand has two actions, `check` and `file`, one per workflow job, so that only the filing job holds `issues: write`. The filing job builds the xtask before the step that receives the token.
- `check` clones blobless itself, and counts to `origin/HEAD` (Quarto 1\'s `main`). A recorded commit that the clone does not have fails the run.
- The label is `pandoc-resources-lag`. A later warning rewrites the open issue\'s body. Nothing closes the issue automatically.
- The recorded commit is `Q1_RECORDED_COMMIT` in the workflow file. Plan 02a switches it to `PINS.toml`.
- The schedule is `0 10 * * *`.
- The `import-dry-run` check only reports `skipped`; the check itself is under "After the first push".
- The new workflow carries no `PANDOC_VERSION` and installs no TeX, so it is not registered in `pandoc_pin.rs` or `tex_pin.rs`.

End-to-end evidence, from the real binary against quarto-cli\'s `main` at `37ceb0860` (output inspected):

```text
$ cargo xtask pandoc-resources-lag check --recorded 4550edb47a9e666dfdb4cfa4e19ce96706a04899 --report report.json
ok: 0 commit(s) on quarto-cli main touch the vendored paths since 4550edb4... (threshold: more than 10).
$ cargo xtask pandoc-resources-lag check --recorded 8680bd68d9083c8f2a575d68168d0e739a004061 --report report.json  # v1.11.6
WARNING: 20 commit(s) on quarto-cli main touch the vendored paths since 8680bd68... (threshold: more than 10).
```

Both runs exit 0. `xtask pandoc-resources-lag file` on the second report, with a stub `gh` on `PATH`, ran `label create --force`, `issue list`, then `issue create`. `actionlint` accepts the workflow. The first run on GitHub is under "Recorded values".

Gates: `fmt`, `clippy -p quarto-core -p xtask`, `nextest -p quarto-core -p xtask` (10200 passed, 36 skipped), `cargo xtask lint` and the Windows cross-check of `xtask` pass. The code commit applied to `origin/main` at `71504271a` passes `clippy -p xtask`, `fmt` and `nextest -p xtask` (370 passed).

## Recorded values

- Alarm PR: [quarto-dev/q2#1689](https://github.com/quarto-dev/q2/pull/1689), merged as `main` `3ebe61a4d7d74875d56d26cc72d6b2c1dfaf9fa8`.
- Successful run: id `51228310209`, on that SHA. The full record is in [Gate 6](09-evidence/gate6.md).
- The workflow file on the development branch is byte-identical to the one on `main`.
