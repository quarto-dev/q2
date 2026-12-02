---
title: '10 - Final assembly and landing'
date: 2026-12-01
description: 'Turns the development branch into the assembled q2 branch: development with the subtree as scaffolding, the snapshot and squash, the subtree re-add from the tagged repo, rebases of the assembled branch, and the q2 PR.'
status: draft  # Written 2026-12-01 from the epic\'s "Landing" (steps 1 to 4, unchanged in number) and decisions 36, 61 and 68.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 (the assembled branch, the PR)
**Starts when done:** [09](09-gates-and-first-push.md)
**Blocks:** the q2 PR (the epic's last item), [06a](06a-census.md)
**Done when:** the q2 PR is open as a merge from the assembled branch, `git rev-parse HEAD:resources/pandoc-resources` equals the step 2 value and `git -C <repo> rev-parse 'v0.1.0^{tree}'`, the replay oracle and `cargo xtask verify` (with the WASM leg) pass on the assembled tip, and the Windows result is recorded.

## Overview

The development branch carries the work and every step\'s proof. The assembled branch is what the q2 PR merges: the
same changes, squashed, with the subtree re-added at the tag. The steps keep the numbers the epic\'s decisions cite
("Landing step 4").

## Landing

1. **Development.** The subtree is scaffolding. The repo clone holds the work; q2 pulls it with
   `git subtree pull --squash` from the local path, committed with a marker message, and never edits
   the prefix (a hash manifest and a lint guard it). Each step runs the gates and the identity
   oracle, and the results go in the plan notes.
2. **Final assembly.** Snapshot the development branch (`/git-revise` does this to `history/...`). Every gate
   has recorded the commit it ran on (decision 61).
   Run `git fetch origin`, then `/git-revise squash` with `BASE=<OLD-BASE>` given explicitly (it must equal `git merge-base HEAD origin/main`; never let the skill default to the local `main`, which can lag `origin/main` by many commits) and the subtree commits dropped, then re-add the subtree at the tip with the xtask, as the user usually does, from the local clone at the Gate SHA (the repo tip recorded in `09-evidence/gate5.md`; `cargo xtask pull-pandoc-resources re-add --from ~/src/quarto-pandoc-resources --ref <gate-sha>`; `v0.1.0` does not exist until step 4). The squashed q2 commits need not build individually. Then check, with `DEV=<the history/... snapshot name>`, `OLD=<OLD-BASE from plan 00>` and `NEW=$(git merge-base <assembled> origin/main)`, that `comm -13 <(git diff --name-only $OLD $NEW | sort) <(git diff --name-only $DEV <assembled> -- . ':!resources/pandoc-resources' | sort)` prints nothing or only the two allow-listed files of decision 61 (run it before writing any step-2 result into a plan or evidence file, or exclude `claude-notes/plans/2026-11-19-quarto-pandoc-resources/`), and re-run the replay oracle and `cargo
   xtask verify` (with the WASM leg) on the assembled branch; the repo tip being pushed must equal the SHA of Gates
   2 and 4, or they re-run (decision 61).
3. **Rebases of the assembled branch.** The development branch is not rebased after plan 02a; the assembled
   branch follows `main` until the PR merges. A rebase breaks a subtree (verified: files move to the repo root),
   so before each rebase drop the tip subtree merge, rebase, then re-add it; the xtask has a mode that
   re-adds the subtree at the current tip. The subtree merge commit is the one accepted exception to the
   user\'s linear-history preference (ruled 2026-11-24; the julia-engine subtrees are the precedent).
4. **Order of pushes.** The repo first (the user\'s permission, then verify with `git ls-remote`), once the
   public CI is green on `main`, tag `v0.1.0`, wait for the publish job, and check that `git ls-remote origin
   'refs/tags/split/v0.1.0/*'` lists six tags and that the six split ids equal the ones plan [07a-1](07a1-q1-proof-of-concept.md) pulled locally (the same
   commits split by the same pinned `git-filter-repo`; the `manifest.json` release asset of decision 72 records them). Then the final subtree re-add from `v0.1.0`, then check that `git rev-parse HEAD:resources/pandoc-resources` equals the step 2 value and `git -C <repo> rev-parse 'v0.1.0^{tree}'`, then the q2 PR as a merge. Once the PR is open, dispatch the Windows suite on it (`gh workflow run test-suite.yml --ref <branch> -f runners='["windows-latest"]'`) and record the result (decision 68). Nothing goes to
   quarto-cli. Between the epic\'s close and the q2 PR, the reachability-gap fixes continue on the same branch
   (decision 49), each with its declared output diff; where they sit relative to the final squash is settled when
   the epic closes. Each outward push in this step is one of the numbered permissions of plan [09](09-gates-and-first-push.md).

## Test specification (first)

- [ ] Before the squash, record `DEV` (the snapshot name) and the three bases `OLD`, `NEW` and the Gate SHA in this plan; the `comm -13` check above is the test, and it must print nothing or only the two files of decision 61. After every rebase of step 3, `git fetch origin` and re-run it with the new `NEW`; the last run before the PR is the one that counts (decision 61).
- [ ] Mutation check: touch a file outside the prefix that `git diff --name-only $OLD $NEW` does not list (a file `main` also changed would pass the subset test); the `comm -13` check must print it.

## Checklist

- [ ] Step 1 is development, tracked in plans 02a to 08c; this plan starts after plan 09.
- [ ] Step 2: snapshot to `history/...`, `/git-revise squash` with the subtree commits dropped, re-add the subtree from the local clone at the Gate SHA, run the `comm -13` check, and re-run the replay oracle and `cargo xtask verify` (with the WASM leg) on the assembled branch; record the SHAs.
- [ ] Step 3: before each rebase onto `main`, drop the tip subtree merge, rebase, re-add (the xtask mode that re-adds at the current tip); never rebase with the merge in place.
- [ ] Step 4: after plan 09\'s permissions 3 to 5 (push `main`, apply the ruleset, tag `v0.1.0`) and the publish job, check six split tags and the six split ids against the `manifest.json` asset; re-add the subtree from `v0.1.0`; check the tree equality; open the q2 PR as a merge.
- [ ] **Permission 6** (the user\'s own yes): push the assembled q2 branch with `git push origin HEAD:<remote branch>` (the refspec, per `.claude/rules/worktrees.md`); the remote tip must equal the assembled tip, so check that `git ls-remote origin <branch>` equals `git rev-parse HEAD`; then open the q2 PR as a merge.
- [ ] **Permission 7** (the user\'s own yes; decision 68): after the PR opens, dispatch the Windows suite with `gh workflow run test-suite.yml --ref <branch> -f runners='["windows-latest"]'` at the assembled tip and record the run URL and conclusion. The branch must already be on origin, and the `runners` input exists only on `main`, so the assembled branch must be rebased onto `main` first (step 3). The dispatch follows the first push, so it cannot gate that push. The Windows dispatch (rebase review, 2026-12-01) also takes a `filter` input (a nextest `-E` expression, for example `-f filter='package(quarto-core)'`), provisions pandoc, typst, tree-sitter, rig/R and a uv-locked Jupyter, runs with `--no-fail-fast` and ends with the knitr and Jupyter smoke renders, so a red result may come from those steps and not from the pandoc-resources changes. `red-main.yml` files issues only for failures on `main` (currently in dry-run), so it neither gates the first push nor sees this dispatch; the strict `claude-notes` render and `check-noop-rebuild` steps in `test-suite.yml` do gate the PR, and the new `crates/quarto-core/build.rs` must pass the second (use `quarto_build_support::watch_dir`).
- [ ] **Docs decision (decision 99).** For each row that changes output relative to current q2 (row 11 Typst citation `\(`, row 12 epub `epub:type="appendix"`, row 14 the `editorial-marks` variable) (rows 7 and 9 are already in current q2\'s tree, so they change nothing against it; decision 114) and each entry moved from the Lua list to Rust (decision 30) that changes ordering against a user filter at `pre-ast` or `pre-quarto`, either add a usage-level line to `docs/` (which Quarto steps run before `at: pre-ast` filters; `migrating-markdown.qmd` only if q2 knowingly diverges from Q1) or record `no docs change, because ...` here. The docs stay usage-only: no mention of the repo, the subtree or the registry. A custom `--share-dir` and the stale-embed trap get one line if the docs mention that option.
- [ ] Record where the reachability-gap fixes (decision 49) sit relative to the final squash when the epic closes.
- [ ] Reconcile this plan\'s checklist with reality and commit the updated plan files before handing off to `finishing-a-development-branch`.
