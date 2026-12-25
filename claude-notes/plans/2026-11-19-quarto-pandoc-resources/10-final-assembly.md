---
title: '10 - Final assembly and landing'
date: 2026-12-01
description: 'Turns the development branch into the assembled q2 branch: development with the subtree as scaffolding, the snapshot and squash, the subtree re-add from the tagged repo, rebases of the assembled branch, and the q2 PR.'
status: done
id: "10"
depends-on: ["9"]
files: ["resources/src/lib.rs", "resources/build.rs", "crates/quarto-core/build.rs", "dev-docs/pandoc-resources-pins.toml", "resources/vendored.toml", "claude-notes/instructions/writing-notes.md", "crates/quarto-core/schemas/pandoc-request.golden.json", ".github/workflows/red-main.yml", ".github/workflows/test-suite.yml", "docs/guides/authoring/migrating-markdown.qmd"]
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 (the assembled branch, the PR)
**Starts when done:** [09](09-gates-and-first-push.md)
**Blocks:** the q2 PR (the epic's last item), [06a](06a-census.md)
**Done when:** see [Done when](#done-when).

## Depends on

- [9](09-gates-and-first-push.md): the public push, tag and gate evidence directory.

## Done when

the q2 PR is open as a merge from the assembled branch, `git rev-parse HEAD:resources/pandoc-resources` equals the step 2 value and `git -C <repo> rev-parse 'v0.1.0^{tree}'`, the replay oracle and `cargo xtask verify` (with the WASM leg) pass on the assembled tip, and the Windows result is recorded.

Dependents rely on: plan [6a](06a-census.md), the final assembly landed first, since pruning starts after it (decision 94).

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 30: Tier 2 and interference rulings so far.
- 36: The subtree merge commit is the one accepted exception to the linear-history preference.
- 45: Where the Tier 2 Lua is unreachable is q2\'s responsibility, and the plans keep the Lua for now.
- 61: Gate evidence is bound to commits.
- 68: Windows and second-machine checks.
- 72: The release manifest is a `manifest.json` asset.
- 99: Plan 10 records a docs decision.
- 114: Rows 7 and 9 are outside decision 99.
- 122: `pull`, `re-add` and `pull-check` have three source policies, selected by the form of `--ref`.
- 138: The repo is pushed and tagged before the final assembly.
- 144: Plan 10 has a "Resuming after a pause" procedure.
- 153: Plan 10 step 3 re-adds with `--from <the repo\'s URL> --ref <the v* tag of the dropped subtree merge>`.
- 164: Everything that landed on q2 `main` goes into the shared repo; none of it is assumed Q1-safe.
- 165: The TeX family joins the oracle (the replay corpus, the census, the leave-one-out corpus, the Q1 differentials).
- 166: Embedding goes through the `quarto-resources` crate: items in `resources/src/lib.rs`, a `resources/build.rs` that watches the resources trees, and an in-package `filter-host/filters` root in `quarto-core` extending the existing `crates/quarto-core/build.rs`.

## Overview

The development branch carries the work and every step\'s proof. The assembled branch is what the q2 PR merges: the
same changes, squashed, with the subtree re-added at the tag. Plan 09 has already pushed the repo and tagged `v0.1.0` (decision 138), so the re-add runs once, from the tag, under the release policy of plan 02a (decision 122). The steps keep the numbers the epic\'s decisions cite
("Landing step 4").

## Landing

1. **Development.** The subtree is scaffolding. The repo clone holds the work; q2 pulls it with
   `git subtree pull --squash` from the local path, committed with a marker message, and never edits
   the prefix (a hash manifest and a lint guard it). Each step runs the gates and the identity
   oracle, and the results go in the plan notes.
2. **Final assembly.** Snapshot the development branch (`/git-revise` does this to `history/...`). Every gate has recorded the
   commit it ran on (decision 61). Run `git fetch origin`, then `/git-revise squash` with `BASE=<OLD-BASE>` given explicitly (it
   must equal `git merge-base HEAD origin/main`; never let the skill default to the local `main`, which can lag `origin/main` by
   many commits) and the subtree commits dropped, then re-add the subtree at the tip with the xtask, as the user usually does,
   from the published repo at the tag (`cargo xtask pull-pandoc-resources re-add --from <the repo's URL> --ref v0.1.0`; a `v*` tag
   selects the release policy, so the xtask fetches the release's `manifest.json` and stops unless `v0.1.0^{tree}` equals its
   `root_tree`; decisions 138 and 122). The squashed q2 commits need not build individually. Then check, with `DEV=<the
   history/... snapshot name>`, `OLD=<OLD-BASE from plan 00>` and `NEW=$(git merge-base <assembled> origin/main)`, that `comm -13
   <(git diff --no-renames --name-only $OLD $NEW | sort) <(git diff --no-renames --name-only $DEV <assembled> -- .
   ':!resources/pandoc-resources' | sort)` prints exactly `dev-docs/pandoc-resources-pins.toml`, plus `resources/vendored.toml`
   when `main` did not change it (the two allow-listed files of decision 61), and that for each file both `main` and the
   development branch changed (`comm` cannot test those) `diff <(git diff --no-renames -U0 $OLD $DEV -- <file> | grep -E '^[+-]' |
   grep -vE '^(\+\+\+|---) ') <(git diff --no-renames -U0 $NEW <assembled> -- <file> | grep -E '^[+-]' | grep -vE '^(\+\+\+|---)
   ')` prints nothing, or only lines that a conflict resolved against `main`'s change legitimately alters, which the worker reads
   by hand (decision 61; run the checks before writing any step-2 result into a plan or evidence file, or exclude
   `claude-notes/plans/2026-11-19-quarto-pandoc-resources/`), and check the embedding (decision 166): the subtree prefix lies inside the `quarto-resources` package (its root is `resources/`), so `resources/src/lib.rs` must have the `include_dir!` items for the `resources/pandoc-resources` trees, `resources/build.rs` must call `quarto_build_support::watch_dir` on them, and `resources/vendored.toml` must claim the prefix; then run `cargo xtask lint` (its `vendored-registry` rule fails on an unclaimed file under `resources/`) and `cargo fmt --all -- --check`; and re-run the replay oracle and `cargo xtask verify` (with the WASM
   leg) on the assembled branch. The commit `v0.1.0` points at must equal the SHA of Gates 2 and 4 (plan 09 row 5 checks it before
   tagging); if it does not, stop and ask the user, because the tag is public and cannot move (decision 138).
3. **Rebases of the assembled branch.** The development branch is not rebased after plan 02a; the assembled branch follows `main`
   until the PR merges. A rebase breaks a subtree (verified: files move to the repo root), so before each rebase drop the tip
   subtree merge, rebase, then re-add it; the xtask re-adds the subtree with `re-add --from <the repo's URL> --ref <the v* tag of
   the dropped subtree merge>`, which is `v0.1.0` until a later pull lands (the same call as step 2; decisions 122 and 153). The
   subtree merge commit is the one accepted exception to the user\'s linear-history preference (decision 36; the julia-engine
   subtrees are the precedent).
4. **Order of pushes.** The repo push, the ruleset and the `v0.1.0` tag are plan 09's permissions 3 to 5 and are done before this plan starts; step 2 re-adds from that tag. What remains here: confirm that `git ls-remote origin
   'refs/tags/split/v0.1.0/*'` (run in the repo) still lists six tags whose ids equal the six split ids plan [07.2](07.2-q1-proof-of-concept.md) pulled locally and the `manifest.json` release asset records (decision 72); check that `git rev-parse HEAD:resources/pandoc-resources` equals the step 2 value and `git -C <repo> rev-parse 'v0.1.0^{tree}'`; then push the assembled q2 branch (permission 6) and open the q2 PR as a merge. Once the PR is open, dispatch the Windows suite on it (`gh workflow run test-suite.yml --ref <branch> -f runners='["windows-latest"]'`) and record the result (decision 68). Nothing goes to
   quarto-cli. Between the epic's close and the q2 PR, the reachability-gap fixes continue on the same branch
   (decision 45), each with its declared output diff; where they sit relative to the final squash is settled when
   the epic closes. Each outward push in this step is one of the numbered permissions of plan [09](09-gates-and-first-push.md).

## Resuming after a pause

Each outward push is a stopping point, and `main` in q2 may move while the user is away (decision 144). Work through these steps in
order and stop at the first one that applies.

1. **Find where the work stopped.** Read this plan\'s Recorded values table, then run `git status`, `git log --oneline -5`,
   `git branch --list 'history/*'` and, when permission 6 was used, `git ls-remote origin <branch>` against `git rev-parse HEAD`.
   The development branch also carries subtree merges from the pulls of plans 02a to 08c, so a subtree merge alone does not show
   that step 2 finished; use the table and the checks below.
2. **`DEV` is empty**: step 2 has not started. Start at step 2a; plan 09\'s resume note covers its rows 0 to 5.
3. **`DEV` is set and `ASSEMBLED` is empty, or `HEAD` equals `git rev-parse <DEV>`**: the squash has not happened. Resume at step 2a
   (the snapshot already exists; do not take another).
4. **`ASSEMBLED` is set, and `git log --merges --oneline <DEV>..<ASSEMBLED> -- resources/pandoc-resources` prints nothing**: the
   squash happened and the re-add did not (or stopped halfway). If the working tree is dirty or a rebase is in progress, abort it
   (`git rebase --abort` or `git reset --hard <the squash commit>`), then resume at step 2b.
5. **That command prints one merge**: the re-add finished. Resume at step 2c (record `NEW` and `TAG-SHA`, then run the checks), and
   continue with the first unchecked item of the checklist.
6. **Everything through 2d is checked**: `git fetch origin`, then compare `git rev-parse origin/main` with `NEW`. If they are
   equal, nothing is stale; go to the next unchecked item. If `main` moved, redo step 3 (drop the tip subtree merge, rebase,
   re-add), update `NEW`, re-run the `comm -13` check, the replay oracle and `cargo xtask verify` (with the WASM leg), and treat
   the previous rows\' evidence as stale. When the branch is already on origin, the permission 6 push is a force-push,
   `git push --force-with-lease origin HEAD:feature/quarto-pandoc-resources` (the same refspec as permission 6), and it needs the
   user\'s yes again. The permission 7 Windows run repeats at the new tip.
7. **Conflicts in regenerated artifacts** (`pandoc-request.golden.json`, the recordings, the TeX snapshots and the `.sha256`
   files) can occur when `main` re-records them (it did once, in #1388). Resolve each by regenerating it from the rebased tree, not
   by picking a side.

Plan 09\'s rows before the push keep their evidence unless a repo commit landed after Gate 2 (decision 61). The org-policy and
secret-scanning reads of plan 09 expire and re-run before any further public push.

## Rulings and findings during the assembly

- **`OLD` is `868062175`, not plan 00's `OLD-BASE`.** The integration branch was rebased onto `868062175` after plan 00
  recorded `41804b68f`, so `git merge-base HEAD origin/main` is `868062175`. The squash base and the `comm -13` check use it.
- **quarto-dev/q2#1649 landed on `main` after `v0.1.0`.** It patches the vendored tree this branch removes. The owner ruled
  (2026-12-23, decision 170) that it goes into the shared repo, with Quarto 1 getting the fix too (quarto-cli#15331), and
  is released as `v0.1.1`. The assembly still re-adds `v0.1.0`; the pull of `v0.1.1` follows the rebase onto `main`.
- **Squash grouping.** The owner chose six chronological commits by theme: plans and the Quarto 1 refresh; the replay oracle;
  consuming the shared repo; the corpus and mutation checks; the host profile and patch rows; gate fixes and records.

## Assembly results

`main` had moved 33 commits past the merge base. Beyond the textual conflicts, the rebase needed these:

- `main` itself did not compile the `quarto-core` lib tests (#1709 and #1710), fixed in its own commit.
- `main` now supplies `project-output-dir` (#1711), so it left the unsupplied-params list.
- The recordings were recorded again and share one new tree, `ecb557af6d8c315a`. The replay no longer adds
  `editorial-marks` or the appendix `epub:type`, and the control test for those additions is gone.
- References changed in eight docx files (bookmark names and anchors only) and in the citations docx and pptx custom
  property `bibliography`, which is now empty on `main` (bd-ad65trr8). The smart fixture gained a `beamer+without` key,
  because `main` now makes a modified format read only its own key.
- Verification at `1926e4409`: `cargo xtask verify` passed with the WASM leg, 22941 Rust tests passed and 202 skipped
  (Gate 5 ran 22635). `--e2e` did not run. A docx render wrote the bookmarks `_sec_intro` and `_eq_one`, and both links
  resolve.
- The six `split/v0.1.0/*` tags exist, and the step 2 tree `dd245753` equals `v0.1.0^{tree}`. The tip's tree
  `b23c5472` equals `v0.1.1^{tree}`.

## CI and Windows results

Both runs are at `1410d4c00`.

- **PR checks** ([run 51510139991](https://github.com/quarto-dev/q2/actions/runs/51510139991)): every job passed but
  the Ubuntu Rust tests. One test failed, `format_resources_tex::a_class_under_format_resources_compiles_to_pdf`,
  which also fails intermittently on `main` (bd-zcrh49hm). Fail-fast then stopped 6067 tests, and the steps after
  the tests did not run. macOS passed.
- **Windows** ([run 51510186426](https://github.com/quarto-dev/q2/actions/runs/51510186426)): the failing step is
  "Test Rust code", with 170 failures and 2 timeouts. `main` was already red on Windows (bd-23owal55, 204 failures
  in its first run). Two failures were this branch's: the recording manifest tests, because new `.latex`, `.lock` and
  other recording files had no line-ending rule. A `.gitattributes` commit pins them, checked with a simulated CRLF
  checkout, not yet on Windows. The others were attributed by reading the failures (path formats, CRLF in files the
  branch does not touch), not by a Windows run of `main`, and the older baseline logs have expired.

A second round ran at `d2c884362`, with the `.gitattributes` fix.

- **PR checks** ([run 51616856825](https://github.com/quarto-dev/q2/actions/runs/51616856825)): the test suite run passed,
  the Ubuntu Rust tests included.
- **Windows, branch** ([run 51616842940](https://github.com/quarto-dev/q2/actions/runs/51616842940)): 22728 tests run,
  168 failed, 2 timed out, 204 skipped. Both recording manifest tests passed.
- **Windows, `main`** ([run 51620741613](https://github.com/quarto-dev/q2/actions/runs/51620741613)): `main` at `1a8ad8043`
  does not compile the `quarto-core` lib tests, so [run 51616848746](https://github.com/quarto-dev/q2/actions/runs/51616848746)
  ran no test. This run adds only the one-line fix (`f1b952da4`, branch `ci/qpr10-windows-main-baseline`): 22626 tests
  run, 168 failed, 2 timed out, 204 skipped.
- **Comparison:** the 170 failing and timed-out test names are identical, so the branch adds no Windows failure. The
  panic messages of the 168 tests that have one match apart from temp names, ports, a line number in a changed test file
  and, in `pandoc_request_books`, the `editorial-marks` metadata that row 14 adds. The two timeouts are
  `knitr_corpus_control` tests in both runs.
- **Test count:** the branch runs 102 more tests (116 added, 14 removed). The removed ones tested the patched copy and
  the reverted book-numbering attribute reads (plan 08c).

## Recorded values

| Name | Value | Command that produced it | SHA it ran on |
|---|---|---|---|
| DEV | `history/feature/quarto-pandoc-resources-2026-12-23` (`bdd94cf25`) | the `history/...` snapshot name of step 2a | |
| ASSEMBLED | `assembled/quarto-pandoc-resources` | the assembled branch name | |
| OLD | `868062175` | OLD-BASE from plan 00 | |
| NEW | `1a8ad8043` | `git merge-base <assembled> origin/main`, updated after every rebase | |
| TAG-SHA | `7815b4dc` (`v0.1.0`); `a79d5c55` (`v0.1.1`) | `git rev-parse 'v0.1.0^{commit}'` | |

## Test specification (first)

- [x] Record the values in the `## Recorded values` table below as they arise, and run the `comm -13` check above as the test: it
  must print exactly the files decision 61 names. After every rebase of step 3, `git fetch origin`, update `NEW`, and re-run it;
  the last run before the PR is the one that counts (decision 61).
  The check printed exactly `dev-docs/pandoc-resources-pins.toml` and `resources/vendored.toml`, after the pull of `v0.1.1`.
- [x] Mutation check: touch a file outside the prefix that `git diff --name-only $OLD $NEW` does not list (a file `main` also
  changed would pass the subset test); the `comm -13` check must print it. Second mutation: in a file that `main` also changed,
  drop the development branch's edit from the assembled branch; the per-file patch comparison must print it (verified in a scratch
  repository).
  A line added to `README.md` was printed; restoring `main`'s `crates/quarto-core/Cargo.toml` showed the dropped edit.

## Checklist

- [x] Step 1 is development, tracked in plans 02a to 08c; this plan starts after plan 09.
- [x] Step 2a: snapshot the development branch to `history/...` and record it as `DEV`; then `/git-revise squash` with `BASE=<OLD-BASE>` and the subtree commits dropped, on the assembled branch (record its name as `ASSEMBLED`).
  The six commits were built with `git commit-tree` from the tree at each group boundary, without the prefix, because
  `git revise` cannot cross the 22 subtree merges.
- [x] Step 2b: re-add the subtree from the `v0.1.0` tag with the release policy (`cargo xtask pull-pandoc-resources re-add --from <the repo's URL> --ref v0.1.0`).
  Run as `pull-pandoc-resources add`, because `re-add` refuses a branch with no subtree commits.
- [x] Step 2c: record `NEW` (`git merge-base <assembled> origin/main`) and `TAG-SHA` (the commit `v0.1.0` points at), and run the `comm -13` check and the per-file patch comparison.
  The per-file differences are the files #1689 already put on `main`, the #1649 hunks now in the shared repo, and
  `main`'s removal of a tracked `.actual.txt`, which the replay had brought back and a commit removes.
- [x] Before step 2d: re-record the pandoc recordings, now that no patch is carried (`dev-docs/pandoc-resources-pull.md`, step 5).
  Done after the rebase. See [Assembly results](#assembly-results).
- [x] Step 2d: re-run the replay oracle and `cargo xtask verify` (with the WASM leg) on the assembled branch; record the SHAs.
  The replay oracle and `cargo xtask verify` passed at `1926e4409`.
- [x] Step 3: before each rebase onto `main`, drop the tip subtree merge, rebase, re-add (the xtask mode that re-adds at the current tip); never rebase with the merge in place.
- [x] Step 4: plan 09\'s permissions 3 to 5 (push `main`, apply the ruleset, tag `v0.1.0`) and the publish job are done before this plan; re-check six split tags and the six split ids against the `manifest.json` asset; check the tree equality; open the q2 PR as a merge.
  Done: [q2#1726](https://github.com/quarto-dev/q2/pull/1726), opened ready for review.
- [x] Update the Recorded values table after every rebase (`NEW`) and after each step of step 2 (`DEV`, `ASSEMBLED`, `TAG-SHA`).
- [x] **Permission 6** (the user\'s own yes): push the assembled q2 branch with `git push origin HEAD:feature/quarto-pandoc-resources` (the refspec, per `.claude/rules/worktrees.md`; the remote branch name is `feature/quarto-pandoc-resources` unless the user names another); the remote tip must equal the assembled tip, so check that `git ls-remote origin <branch>` equals `git rev-parse HEAD`; then open the q2 PR as a merge.
  The owner approved on 2026-12-23. Force push with lease over an older push of the planning commits (`bd88c5bc5`,
  no PR); the remote tip equaled the local tip `1410d4c00`.
- [x] **Permission 7** (the user\'s own yes; decision 68): after the PR opens, dispatch the Windows suite with `gh workflow run
  test-suite.yml --ref <branch> -f runners='["windows-latest"]'` at the assembled tip (the command prints nothing useful; find the
  run with `gh run list --workflow=test-suite.yml --branch <branch> --json databaseId,conclusion,headSha --limit 5` and check that
  `headSha` equals the assembled tip) and record the run URL and conclusion; when the result is red, record the name of every
  failing step and ask the user to rule on it, since the knitr and Jupyter steps can fail for reasons unrelated to this epic. The
  branch must already be on origin, and the `runners` input exists only on `main`, so the assembled branch must be rebased onto
  `main` first (step 3). The dispatch follows the first push, so it cannot gate that push. The Windows dispatch also takes a
  `filter` input (a nextest `-E` expression, for example `-f filter='package(quarto-core)'`), provisions pandoc, typst,
  tree-sitter, rig/R and a uv-locked Jupyter, runs with `--no-fail-fast` and ends with the knitr and Jupyter smoke renders, so a
  red result may come from those steps and not from the pandoc-resources changes. `red-main.yml` files issues only for failures on
  `main` (currently in dry-run), so it neither gates the first push nor sees this dispatch. The strict `claude-notes` render and
  `check-noop-rebuild` steps in `test-suite.yml` gate the PR, but they run only on the Linux leg, so the Windows dispatch does not run them. The `lint` job's Windows leg (clippy on all three operating systems) runs on every PR and is free Windows evidence. `check-noop-rebuild` must pass with the embedding of decision 166: the new `resources/build.rs` and the extension of the existing `crates/quarto-core/build.rs` (which today only copies two ts-packages bundles into `OUT_DIR`) both watch their roots through `quarto_build_support::watch_dir`.
  The owner approved on 2026-12-23. Red; see [CI and Windows results](#ci-and-windows-results).
- [x] **Docs decision (decision 99).** For each row that changes output relative to current q2 (row 11 Typst citation `\(`, row 12 epub `epub:type="appendix"`, row 14 the `editorial-marks` variable) (rows 7 and 9 are already in current q2\'s tree, so they change nothing against it; decision 114) and each entry moved from the Lua list to Rust (decision 30) that changes ordering against a user filter at `pre-ast` or `pre-quarto`, either add a usage-level line to `docs/` (which Quarto steps run before `at: pre-ast` filters; `migrating-markdown.qmd` only if q2 knowingly diverges from Q1) or record `no docs change, because ...` here. The docs stay usage-only: no mention of the repo, the subtree or the registry. A custom `--share-dir` and the stale-embed trap get one line if the docs mention that option.
  No docs change. Rows 11, 12 and 14 change a `.typ` escape, where an EPUB attribute is set and a template variable;
  none changes what a user writes or sees. The bookmark names match current q2. The two excluded entries
  (`pre-shortcodes-filter`, `resource_refs_image`) were already off on `main`, so no user filter sees a new order.
- [x] Record where the reachability-gap fixes (decision 45) sit relative to the final squash when the epic closes.
  The owner ruled on 2026-12-23 that the q2 PR opens now, ready for review. The gap fixes, and the pruning of plans 06a
  and 06b, follow as separate PRs after it. This replaces the "come before the q2 PR" sentence of decision 45.
  On 2026-12-24 the owner made 06a and 06b future experiments and filed the gap fixes under bd-w8byv1pj (decision 171).

## Merge

Decision 171: the PR lands by fast-forward. Steps 1 to 4 and permission 6 describe the branch up to this point.

- [x] Compare the Windows failures of the branch with those of `main` plus the one-line compile fix, and fix what the
  branch caused. Record it in [CI and Windows results](#ci-and-windows-results).
- [x] Set `status: done` in the epic.
- [x] Push the PR branch, with the owner's yes, and check that the PR checks pass at the tip.
  Every check passed at `72caba5de`.
- [x] Update the PR description, with the owner's yes: it lands by fast-forward, 06a and 06b are not part of it, and
  `.gitattributes` changed after the description was written.
- [x] Confirm that `git merge-base HEAD origin/main` equals `git rev-parse origin/main`. If not, refresh with
  `re-add` (step 3), repoint the hashes in `hub-client/changelog.md`, and repeat the checks.
- [x] With the owner's yes, run `git push origin HEAD:main`, never with `--force`. Check that `origin/main` equals the tip
  and that GitHub shows the PR as merged.
  The owner approved on 2026-12-24, and had this commit, which changes only this plan, go to `main` without a PR run.

## Deferred to the owner

Each removal needs the owner's yes, and all of them follow the merge.

- [ ] Delete the private staging repo, after confirming that the Gate 2 evidence is in `09-evidence/` (decision 71).
- [ ] Delete the local `backup/*-qpr9` branches in the shared repo's clone. They are never pushed.
- [x] Delete the temporary branch `ci/qpr10-windows-main-baseline` on origin.
- [ ] Retire the local integration branch and the `history/...` snapshots, and park workspace-2.
- [x] **Embedding check (decision 166).** In the assembled branch, confirm `resources/src/lib.rs` has the items for the `resources/pandoc-resources` trees, `resources/build.rs` watches them with `quarto_build_support::watch_dir`, `resources/vendored.toml` claims the prefix, `crates/quarto-core/build.rs` also watches `filter-host/filters`, and `cargo xtask lint`, `cargo fmt --all -- --check` and `cargo xtask check-noop-rebuild` pass.
  Confirmed at `1926e4409`; `verify` ran the lint, format check and `check-noop-rebuild`.
- [x] **Flip the plan status.** `AGENTS.md` and `claude-notes/instructions/writing-notes.md` require `status: done` in the PR that completes a plan. In the PR, set `status: done` in the front matter of the epic and of each of its plans (all say `draft` until then), then render them with `q2 render --strict`.
  Every finished plan already says `done`, and this plan now does too. The epic and plans 6a and 6b stay `draft`,
  because their work has not started or is still open.
- [x] Reconcile this plan\'s checklist with reality and commit the updated plan files before handing off to `finishing-a-development-branch`.
  Reconciled on 2026-12-24.
