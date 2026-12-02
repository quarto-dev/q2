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
same changes, squashed, with the subtree re-added at the tag. Plan 09 has already pushed the repo and tagged `v0.1.0` (decision 138), so the re-add runs once, from the tag, under the release policy of plan 02a (decision 140). The steps keep the numbers the epic\'s decisions cite
("Landing step 4").

## Landing

1. **Development.** The subtree is scaffolding. The repo clone holds the work; q2 pulls it with
   `git subtree pull --squash` from the local path, committed with a marker message, and never edits
   the prefix (a hash manifest and a lint guard it). Each step runs the gates and the identity
   oracle, and the results go in the plan notes.
2. **Final assembly.** Snapshot the development branch (`/git-revise` does this to `history/...`). Every gate
   has recorded the commit it ran on (decision 61).
   Run `git fetch origin`, then `/git-revise squash` with `BASE=<OLD-BASE>` given explicitly (it must equal `git merge-base HEAD origin/main`; never let the skill default to the local `main`, which can lag `origin/main` by many commits) and the subtree commits dropped, then re-add the subtree at the tip with the xtask, as the user usually does, from the published repo at the tag (`cargo xtask pull-pandoc-resources re-add --from <the repo's URL> --ref v0.1.0`; a `v*` tag selects the release policy, so the xtask fetches the release's `manifest.json` and stops unless `v0.1.0^{tree}` equals its `root_tree`; decisions 138 and 140). The squashed q2 commits need not build individually. Then check, with `DEV=<the history/... snapshot name>`, `OLD=<OLD-BASE from plan 00>` and `NEW=$(git merge-base <assembled> origin/main)`, that `comm -13 <(git diff --name-only $OLD $NEW | sort) <(git diff --name-only $DEV <assembled> -- . ':!resources/pandoc-resources' | sort)` prints nothing or only the two allow-listed files of decision 61, `dev-docs/pandoc-resources-pins.toml` and the `resources/vendored.toml` version (run it before writing any step-2 result into a plan or evidence file, or exclude `claude-notes/plans/2026-11-19-quarto-pandoc-resources/`), and re-run the replay oracle and `cargo
   xtask verify` (with the WASM leg) on the assembled branch. The commit `v0.1.0` points at must equal the SHA of Gates 2 and 4 (plan 09 row 5 checks it before tagging); if it does not, stop and ask the user, because the tag is public and cannot move (decision 138).
3. **Rebases of the assembled branch.** The development branch is not rebased after plan 02a; the assembled
   branch follows `main` until the PR merges. A rebase breaks a subtree (verified: files move to the repo root),
   so before each rebase drop the tip subtree merge, rebase, then re-add it; the xtask has a mode that
   re-adds the subtree at the current tip. The subtree merge commit is the one accepted exception to the
   user\'s linear-history preference (ruled 2026-11-24; the julia-engine subtrees are the precedent).
4. **Order of pushes.** The repo push, the ruleset and the `v0.1.0` tag are plan 09's permissions 3 to 5 and are done before this plan starts; step 2 re-adds from that tag. What remains here: confirm that `git ls-remote origin
   'refs/tags/split/v0.1.0/*'` (run in the repo) still lists six tags whose ids equal the six split ids plan [07a-1](07a1-q1-proof-of-concept.md) pulled locally and the `manifest.json` release asset records (decision 72); check that `git rev-parse HEAD:resources/pandoc-resources` equals the step 2 value and `git -C <repo> rev-parse 'v0.1.0^{tree}'`; then push the assembled q2 branch (permission 6) and open the q2 PR as a merge. Once the PR is open, dispatch the Windows suite on it (`gh workflow run test-suite.yml --ref <branch> -f runners='["windows-latest"]'`) and record the result (decision 68). Nothing goes to
   quarto-cli. Between the epic's close and the q2 PR, the reachability-gap fixes continue on the same branch
   (decision 49), each with its declared output diff; where they sit relative to the final squash is settled when
   the epic closes. Each outward push in this step is one of the numbered permissions of plan [09](09-gates-and-first-push.md).

## Resuming after a pause

Each outward push is a stopping point, and `main` in q2 may move while the user is away (decision 144). On resuming: `git fetch origin`, then compare `git rev-parse origin/main` with the `NEW` recorded in the test specification. If they are equal, nothing below is stale. If `main` moved, redo step 3 (drop the tip subtree merge, rebase, re-add), re-run the `comm -13` check with the new `NEW`, re-run the replay oracle and `cargo xtask verify` (with the WASM leg), and treat the previous rows' evidence as stale: the permission 6 push becomes a force-push when the branch is already on origin, so it is a new permission asked for again, and the permission 7 Windows run repeats at the new tip. Regenerated artifacts (`pandoc-request.golden.json`, the recordings, the TeX snapshots and the `.sha256` files) can conflict when `main` re-records them (it did once, in #1388): resolve each by regenerating it from the rebased tree, not by picking a side. Plan 09's rows before the push keep their evidence unless a repo commit landed after Gate 2 (decision 61); the org-policy and secret-scanning reads of plan 09 expire and re-run before any further public push.

## Test specification (first)

- [ ] Before the squash, record `DEV` (the snapshot name) and the three values `OLD`, `NEW` and the commit `v0.1.0` points at in this plan; the `comm -13` check above is the test, and it must print nothing or only the two files of decision 61. After every rebase of step 3, `git fetch origin` and re-run it with the new `NEW`; the last run before the PR is the one that counts (decision 61).
- [ ] Mutation check: touch a file outside the prefix that `git diff --name-only $OLD $NEW` does not list (a file `main` also changed would pass the subset test); the `comm -13` check must print it.

## Checklist

- [ ] Step 1 is development, tracked in plans 02a to 08c; this plan starts after plan 09.
- [ ] Step 2: snapshot to `history/...`, `/git-revise squash` with the subtree commits dropped, re-add the subtree from the `v0.1.0` tag (release policy), run the `comm -13` check, and re-run the replay oracle and `cargo xtask verify` (with the WASM leg) on the assembled branch; record the SHAs.
- [ ] Step 3: before each rebase onto `main`, drop the tip subtree merge, rebase, re-add (the xtask mode that re-adds at the current tip); never rebase with the merge in place.
- [ ] Step 4: plan 09\'s permissions 3 to 5 (push `main`, apply the ruleset, tag `v0.1.0`) and the publish job are done before this plan; re-check six split tags and the six split ids against the `manifest.json` asset; check the tree equality; open the q2 PR as a merge.
- [ ] Write the "Resuming after a pause" procedure above into the plan notes as it is used, and record `NEW` after every rebase.
- [ ] **Permission 6** (the user\'s own yes): push the assembled q2 branch with `git push origin HEAD:feature/quarto-pandoc-resources` (the refspec, per `.claude/rules/worktrees.md`; the remote branch name is `feature/quarto-pandoc-resources` unless the user names another); the remote tip must equal the assembled tip, so check that `git ls-remote origin <branch>` equals `git rev-parse HEAD`; then open the q2 PR as a merge.
- [ ] **Permission 7** (the user\'s own yes; decision 68): after the PR opens, dispatch the Windows suite with `gh workflow run test-suite.yml --ref <branch> -f runners='["windows-latest"]'` at the assembled tip (the command prints nothing useful; find the run with `gh run list --workflow=test-suite.yml --branch <branch> --json databaseId,conclusion,headSha --limit 5` and check that `headSha` equals the assembled tip) and record the run URL and conclusion; when the result is red, record the name of every failing step and ask the user to rule on it, since the knitr and Jupyter steps can fail for reasons unrelated to this epic. The branch must already be on origin, and the `runners` input exists only on `main`, so the assembled branch must be rebased onto `main` first (step 3). The dispatch follows the first push, so it cannot gate that push. The Windows dispatch (rebase review, 2026-12-01) also takes a `filter` input (a nextest `-E` expression, for example `-f filter='package(quarto-core)'`), provisions pandoc, typst, tree-sitter, rig/R and a uv-locked Jupyter, runs with `--no-fail-fast` and ends with the knitr and Jupyter smoke renders, so a red result may come from those steps and not from the pandoc-resources changes. `red-main.yml` files issues only for failures on `main` (currently in dry-run), so it neither gates the first push nor sees this dispatch; the strict `claude-notes` render and `check-noop-rebuild` steps in `test-suite.yml` do gate the PR, and the new `crates/quarto-core/build.rs` must pass the second (use `quarto_build_support::watch_dir`).
- [ ] **Docs decision (decision 99).** For each row that changes output relative to current q2 (row 11 Typst citation `\(`, row 12 epub `epub:type="appendix"`, row 14 the `editorial-marks` variable) (rows 7 and 9 are already in current q2\'s tree, so they change nothing against it; decision 114) and each entry moved from the Lua list to Rust (decision 30) that changes ordering against a user filter at `pre-ast` or `pre-quarto`, either add a usage-level line to `docs/` (which Quarto steps run before `at: pre-ast` filters; `migrating-markdown.qmd` only if q2 knowingly diverges from Q1) or record `no docs change, because ...` here. The docs stay usage-only: no mention of the repo, the subtree or the registry. A custom `--share-dir` and the stale-embed trap get one line if the docs mention that option.
- [ ] Record where the reachability-gap fixes (decision 49) sit relative to the final squash when the epic closes.
- [ ] Reconcile this plan\'s checklist with reality and commit the updated plan files before handing off to `finishing-a-development-branch`.
