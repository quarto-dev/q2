---
title: '09 - Gates and first push'
date: 2026-12-01
description: 'Holds the six gates that must pass before the shared repo is pushed publicly, the ordered list of the user''s permissions, the evidence each gate records, how the private staging rehearsal differs from the public repo, and the push and tag sequence.'
status: done
id: "9"
depends-on: ["0", "1a", "1b", "1c", "2a", "2b", "3a", "3b", "4a", "4b", "5", "7.1", "7.2", "7.3", "8a", "8b", "8c"]
files: ["dev-docs/pandoc-resources-pull.md", "dev-docs/filter-host.md"]
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** quarto-pandoc-resources (public push, tag), q2 (the evidence directory); no code
**Starts when done:** [00](00-absorb-q1-head.md), [01a](01a-repo-seed.md), [01b](01b-repo-machinery.md), [01c](01c-identity-job.md), [02a](02a-q2-consumes-repo.md), [02b](02b-staleness-alarm.md), [03a](03a-seam-shared-repo.md), [03b](03b-seam-q2-side.md), [04a](04a-replay-mode.md), [04b](04b-corpus.md), [05](05-bundle-splitting.md), [07.1](07.1-null-seam-rehearsal.md), [07.2](07.2-q1-proof-of-concept.md), [07.3](07.3-q1-revert-rehearsal.md), [08a](08a-upstream-fixes.md), [08b](08b-seam-consumers.md), [08c](08c-q2-rust-rows.md)
**Blocks:** [10](10-final-assembly.md)
**Done when:** see [Done when](#done-when).

## Depends on

- [0](00-absorb-q1-head.md): the baseline commit and recorded values.
- [1a](01a-repo-seed.md): the seeded history and its SHAs for the first push.
- [1b](01b-repo-machinery.md): the repo machinery and its recorded run ids.
- [1c](01c-identity-job.md): the identity job run, which Gate 2 needs.
- [2a](02a-q2-consumes-repo.md): the q2 subtree consumption and its recorded SHAs.
- [2b](02b-staleness-alarm.md): the staleness alarm run recorded on `main`.
- [3a](03a-seam-shared-repo.md): the shared-repo seam with its recorded tip SHA.
- [3b](03b-seam-q2-side.md): the q2 seam with its recorded SHAs.
- [4a](04a-replay-mode.md): replay mode and its recorded Linux recapture.
- [4b](04b-corpus.md): the corpus and its `corpus_id`.
- [5](05-bundle-splitting.md): the declarative bundles and recorded replay result.
- [7.1](07.1-null-seam-rehearsal.md): the null-seam rehearsal result and Q1 blobs.
- [7.3](07.3-q1-revert-rehearsal.md): the recorded revert rehearsal and the rollback commands in the runbook.
- [7.2](07.2-q1-proof-of-concept.md): the Q1 proof of concept and its recorded split ids (Gate 4).
- [8a](08a-upstream-fixes.md): the upstream fixes and their recorded SHAs.
- [8b](08b-seam-consumers.md): the seam consumers and their recorded SHAs.
- [8c](08c-q2-rust-rows.md): the q2 Rust rows and the end-state SHAs for Gate 5.

## Done when

every gate below has its evidence recorded under `09-evidence/` with the commit it ran on, the user has given permissions 0 to 5 in the order below (with the sub-rows 2b and 3a), and the repo is public with `v0.1.0` tagged and six split tags published. Permissions 1 to 5 gate the push; permissions 6 and 7 (the q2 push and the Windows dispatch) follow in plan [10](10-final-assembly.md).

Dependents rely on: plan [10](10-final-assembly.md), the public push, tag and gate evidence directory.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 39: q2\'s staleness alarm is a gate before the first public push, and it lands early on q2\'s `main`.
- 61: Gate evidence is bound to commits.
- 68: Windows and second-machine checks.
- 71: Staging stays until the q2 PR merges, and its evidence is exported.
- 80: `RELEASING.md` carries the ruleset and settings payload.
- 103: Permission rows 0 to 2b are given in the plans that produce them; plan 09 records them.
- 132: The pre-push check runs gitleaks at the Gate 2 SHA.
- 138: The repo is pushed and tagged before the final assembly.
- 145: The documents the epic leaves behind stand without the epic.
- 150: Gate 5 checks that the carry is gone and that the trees agree.
- 164: Everything that landed on q2 `main` before the epic lands goes into the shared repo; none of it is assumed Q1-safe, and each q2-originated patch row (plan 08a, rows 15 to 21) has its Q1-safety evidence or a declared change.
- 165: The TeX family (latex, beamer) is in the oracle: replay corpus, census, leave-one-out corpus and Q1 differentials.

## Overview

Nothing in this plan changes code. It is the one place that says what "ready to push" means. Each gate here names the
plan that produces the evidence, the command that records it, the file where it is recorded and the commit it must equal
(decision 61), so that someone who was not in the sessions can reproduce it. Permissions 1 to 5 gate the push; permissions
6 and 7 follow in plan [10](10-final-assembly.md).

## Where the evidence lives

All evidence is recorded in the directory `claude-notes/plans/2026-11-19-quarto-pandoc-resources/09-evidence/`, which plan [00](00-absorb-q1-head.md) creates (an empty `.gitkeep`) and into which plans
[01b](01b-repo-machinery.md), [01c](01c-identity-job.md) and [07.1](07.1-null-seam-rehearsal.md) also write:

| File | What it holds | Written by |
|---|---|---|
| `gate2-runs.json` | the output of `gh run list -R <owner>/quarto-pandoc-resources --json databaseId,headSha,conclusion,workflowName`, for the staging repo, with the repo SHA | the Gate 2 run (01b and 01c write `gate2-runs-<plan>-<sha>.json` instead, so no dump overwrites another) |
| `gate2-logs.txt` | the exported logs (`gh run view -R <owner>/quarto-pandoc-resources --log`) of those runs | the Gate 2 run |
| `pre-push.md` | the pre-push irreversibles check below | the Gate 2 run |
| `gitleaks-<staging-sha>.txt` | the gitleaks output over the staged history | 01a |
| `permissions.md` | one `## Row <#>` section per permission row 1 to 5 (row 0 is `gate6.md`): the command, its output, the SHA the row required and the SHA observed; the sections of rows 2 and 2b say "see `gate2-runs.json`" and add the push or administration commands run | the plan that runs the row (01a for row 1; 01b, 07.1 and 01c for row 2, and 01b for row 2b, each for its own pushes; 09 for rows 3a to 5) |
| `gate1.md`, `gate3.md`, `gate4.md`, `gate5.md`, `gate6.md` | one note per gate: the command, its output, and the SHA it ran on | the plan that produces the evidence, as named in each gate below |

## The gates

All of these hold, and the user gives permission.

1. Plan [00](00-absorb-q1-head.md)\'s baseline is recorded and the Q1 pin is frozen.
2. Every plan the header lists is done, except 07.2 (Gate 4) and 02b (Gate 6), each step\'s identity-oracle result is in its plan
   note, and the repo\'s CI is green **in the private staging repo** (Actions cannot run on an unpushed repo, so the repo is first
   created private, with the same name, on the user\'s personal GitHub account and receives the real history and all workflows;
   plan [01a](01a-repo-seed.md) creates it and [01b](01b-repo-machinery.md) rehearses in it). `scripts/check-history` passes there
   too. Evidence (decision 71): `gh run list -R <owner>/quarto-pandoc-resources --json databaseId,headSha,conclusion,workflowName` and the exported logs (`gh run
   view -R <owner>/quarto-pandoc-resources --log`), saved as `09-evidence/gate2-runs.json` and `09-evidence/gate2-logs.txt`, with the repo SHA. The log loop: `gh run
   list -R <owner>/quarto-pandoc-resources --json databaseId --jq '.[].databaseId' | xargs -I{} gh run view {} -R <owner>/quarto-pandoc-resources --log >> 09-evidence/gate2-logs.txt`.
3. `CONTRACT.md`, its schema and its lock file exist and the contract tests pass in the repo\'s CI and in q2\'s local `cargo nextest run -p quarto-core`, because q2 has no CI run of its own before permission 6 (plans [03a](03a-seam-shared-repo.md), [03b](03b-seam-q2-side.md)).
4. Plan [07.2](07.2-q1-proof-of-concept.md)\'s local quarto-cli branch is green: byte-identical subtree adds at a seam-free repo
   commit, then the seams-only diff, luaunit, the bundle build with the 200-local check, and a smoke subset that
   includes html, revealjs, dashboard, JATS, asciidoc, latex and beamer samples, with every Q1 output difference on the allow-list. Gate 4 also holds the Q1-safety evidence for every q2-originated patch row (plan [08a](08a-upstream-fixes.md) rows 15 to 21, decision 164): a luaunit test or a differential fixture showing Q1 output byte-identical, or an explicitly declared change. If the analysis of any row other than rows 16, 18 and 19 shows a Q1 output change, stop and ask the user: widening the allow-list is a new ruling. Rows 16 (the guarded `margintable` wrap), 18 (the callout-title fallback) and 19 (Typst foot-row CSS) are already ruled as a declared change on the allow-list (decision 130). The Q1 differential includes the latex and beamer samples (decision 165).
   Evidence (`09-evidence/gate4.md`): the report of `scripts/q1-differential`, whose first lines print the Deno, pandoc and
   Q1 commit ids; the repo SHA 07.2 ran on and the six split ids are recorded by hand, as plan 07.2\'s Done-when says. `gate4.md` has these fields: the Q1 commit, the Deno, pandoc and `git-filter-repo` build ids, the repo SHA and the six split ids.
5. The notices and line-ending checks pass, `cargo fmt --all -- --check` passes, and `cargo xtask verify` (with the WASM leg, whose Step 2 is the fmt check) is green on the development
   branch. Evidence: `git rev-parse HEAD` (q2) and the repo tip SHA, recorded in `09-evidence/gate5.md` after the last item of plan
   [08c](08c-q2-rust-rows.md), together with `git rev-parse HEAD:resources/pandoc-resources` (the tree id), because plan 10 squashes the development branch's commits. Gate 5 also requires that the carry is gone (`git -C ~/src/quarto-pandoc-resources diff main q2-carry` prints nothing) and that the tree id equals the repo tip's tree (`git -C ~/src/quarto-pandoc-resources rev-parse '<repo tip>^{tree}'`); if either fails, stop and ask the user before row 3 (decision 150).
6. q2\'s staleness alarm exists and has run once (decision 39): the scheduled pull check of plan [02b](02b-staleness-alarm.md)
   warns when q2\'s pinned Q1 commit is too far behind, so the repo\'s own weekly import workflow going quiet after 60 days
   without activity is caught. It lands early on q2\'s `main`, comparing against the frozen base commit until the subtree lands
   (decision 39); the evidence is one successful run in `gh run list --workflow=pandoc-resources-pull-check.yml --branch
   main` (the file plan 02b creates). A quarterly manual `import-from-q1 --dry-run` is on the user\'s calendar, independent of
   repository activity.

The repo tip being pushed publicly must equal the SHA of Gates 2 and 4, or both re-run at the new tip (decision 61). The order is: 07.2, then Gate 5, then the re-push to staging, then Gate 2 green at that SHA, then the pre-push check, then permission 3. A repo commit after 07.2 re-runs 07.2 and Gates 2, 4 and 5.

## The user\'s permissions, in order

Per the user\'s standing rule, approval for one outward action does not carry to the next. Each line below needs its own yes. Rows 0 to 2b are asked for, and given, in the plans that produce what they push or administer (row 0 in plan 02b, row 1 in 01a, row 2 in 01b, 07.1 and 01c, row 2b in 01b), because those plans cannot finish without them; this plan records them and does not wait to ask (decision 103). Rows 3a to 5 are asked for here. Rows 1 to 5 gate the push; rows 6 and 7 are in plan [10](10-final-assembly.md).

| # | Action | Command shape | The SHA it must equal | Evidence to record (in `09-evidence/permissions.md` under `## Row <#>`, unless a file is named) |
|---|---|---|---|---|
| 0 | Open the staleness-alarm PR on q2 `main`, merge it (the user merges) and dispatch the workflow once; this is Gate 6 and is independent of the other rows | `git push origin <topic>:feature/pandoc-resources-staleness-alarm` (no strand exists for plan work, so the branch carries no id), `gh pr create`, `gh workflow run pandoc-resources-pull-check.yml` | the merged `main` SHA | `gh run list --workflow=pandoc-resources-pull-check.yml --branch main --json databaseId,headSha,conclusion --limit 5`, in `09-evidence/gate6.md`: a run whose `conclusion` is `success` and whose `headSha` equals `main` at the moment of the run (record `git rev-parse origin/main` before dispatching, and watch the run with `gh run watch <databaseId>`); no run, or a red one: stop and ask the user |
| 1 | Create the private staging repo and make the first push (at plan 01a time, before Gate 2) | `gh repo create <user>/quarto-pandoc-resources --private`, then `git push staging main:main refs/tags/q1/base` (the tag lets staging CI run `scripts/check-history`) | SEED-TIP for the tag and MAIN-TIP for `main` (later than SEED-TIP, because the repo-native files are committed after the base; both recorded in plan 01a) | `git ls-remote staging refs/heads/main refs/tags/q1/base` prints MAIN-TIP and SEED-TIP |
| 2 | Re-push to staging at Gate 2, and after any later repo commit (this also covers the pushes of 01b\'s workflows, 07.1\'s blobs and scripts, and 01c to staging before Gate 2) | `git push staging <branch>` | the Gate 2 SHA | `09-evidence/gate2-runs.json` |
| 2b | Administer the staging repo: push and delete a throwaway tag, apply the tag ruleset and settings, dispatch workflows | the payload from `RELEASING.md` (decision 80) applied to staging first, `git push staging <tag>`, `gh workflow run -R <owner>/quarto-pandoc-resources` | the Gate 2 SHA | the ruleset read back (see the ruleset check below), and the run ids in `gate2-runs.json` (collect them with `gh run list -R <owner>/quarto-pandoc-resources --limit 200 --json databaseId,headSha,conclusion`, since `gh run list` shows 20 runs by default) |
| 3a | Push the `q1/base` tag to the public repo before `main`, so the first public CI run of `scripts/check-history` finds it | `git push origin q1/base` | SEED-TIP (plan 01a) | `git ls-remote origin refs/tags/q1/base` equals SEED-TIP |
| 3 | Push `main` to the public repo (it already exists and is empty; the epic does not create it) (only `main`; the publish job creates the split branches). The staging CI must already be green at the same SHA | `git push origin <rehearsed local branch>:main` (the rehearsed branch\'s commit objects, decision 71, not a repeat of the filter-repo command) | the Gates 2 and 4 SHA | `git ls-remote origin main` |
| 4 | Apply the repo settings and the tag ruleset (after the push of `main`, before any tag) | `gh api` calls from `RELEASING.md` | n/a | the ruleset read back (see the ruleset check below), with the admin bypass for the releaser, and `gh api repos/quarto-dev/quarto-pandoc-resources --jq '{allow_squash_merge,has_issues}'` printing `false` and `true` (the aggregate required check is part of the `RELEASING.md` payload; read it back with the command that payload gives) |
| 5 | Push the tag `v0.1.0`, after the public CI is green on `main` | `git ls-remote origin main` must equal the Gate 2 SHA first (a stray push or the weekly import workflow may have moved `main`); then create the lightweight tag (like `q1/base`) with `git tag v0.1.0 <Gate 2 SHA>`, check that `git rev-parse 'v0.1.0^{commit}'` equals `headSha` in `09-evidence/gate2-runs.json`, and `git push origin v0.1.0` | the Gate 2 SHA (the public `main` tip) | the publish job\'s run, and `git ls-remote origin 'refs/tags/split/v0.1.0/*'` listing six tags |

Notes on the table:

- **What each row needs.** Check `gh auth status` and compare its scopes line with this list before each row. Rows 0, 2, 3a and 3 push commits (row 0 and row 2 push `.github/workflows` files), so an HTTPS token needs the `workflow` scope as well as `repo`. Rows 1 to 2b and 4 need admin on the repo they administer. The pre-push reads below need the `admin:org` scope and organization ownership.
- **The ruleset check (rows 2b and 4).** `gh api repos/<owner>/quarto-pandoc-resources/rulesets` lists rulesets without their rules, so read each one by id: `gh api repos/<owner>/quarto-pandoc-resources/rulesets/<id> --jq '{target, enforcement, refs: .conditions.ref_name.include, rules: [.rules[].type], bypass: .bypass_actors}'`. Expect `target` `tag`, `enforcement` `active`, `refs` containing the three patterns of the `RELEASING.md` payload (`refs/tags/v*`, `refs/tags/split/**` and `refs/tags/q1/**`, each with the `refs/tags/` prefix that GitHub stores for a tag ruleset), `rules` containing `deletion` and `update`, and the releaser's bypass actor. The ruleset's `refs/tags/q1/**` clause means the `q1/base` tag pushed in row 3a is unprotected until row 4 applies the ruleset.

- **Names the rows use.** Every `gh` command against the staging repo passes `-R <owner>/quarto-pandoc-resources` (the shared clone has two remotes, `origin` public and `staging`, so `gh` has no safe default there); commands run in the q2 checkout (rows 0, 6 and 7) need no `-R`. `<owner>` is the login that `gh api user --jq .login` prints (`gordonwoodhull` for the current user) for
  the staging repo and `quarto-dev` for the public repo; `<user>` is the first of those; `<branch>` is `main` (plan 01a pushes
  `main:main`, and the rehearsed branch of row 3 is the same branch); `staging` is the remote that plan 01a adds with `git remote
  add staging https://github.com/<user>/quarto-pandoc-resources.git`.
- **Row 2b refusals.** If the API refuses a ruleset on the private repo (a paid plan may be required), record that as a known difference and apply the ruleset on the public repo only (row 4).
- **Resuming after a pause.** Nothing in rows 1 to 5 depends on q2's `main`, because Gate 5 runs on the development branch, which is not rebased. What goes stale is row 0's evidence (its `headSha` no longer equals `main`; dispatch the workflow again if the workflow file changed), and, after a stop at row 3a or 3, the secret-scanning and organization-policy reads, which re-run before any further public push. A pause of more than 60 days risks GitHub disabling the repo's scheduled workflows. Plan [10](10-final-assembly.md) names what goes stale after row 5.
- The order is: push `q1/base` (3a), push `main` (3), apply the settings (4), wait for the public CI to be green, tag (5).
- The tag push is its own outward action and needs its own permission.
- The q2 push and the Windows dispatch (decision 68) are permissions 6 and 7 of plan [10](10-final-assembly.md); they
  follow the first push, so they cannot gate it.
- Gate 6\'s workflow file is `.github/workflows/pandoc-resources-pull-check.yml`, fixed in plan 02b.

## How the private rehearsal differs from the public repo (decision 71)

The staging repo cannot rehearse everything. These differences are known; the first four are inferred from GitHub
behavior and were not tested.

- **Organization policy.** The quarto-dev organization\'s default `GITHUB_TOKEN` permission and allowed-actions policy can
  cap the `contents: write` and `issues: write` the workflows declare, and a personal account does not mirror either.
  Check them before the first public run with `gh api orgs/quarto-dev/actions/permissions` and `gh api orgs/quarto-dev/actions/permissions/workflow` (needs organization admin and the `admin:org` token scope, added with `gh auth refresh -h github.com -s admin:org`; without it the call returns 403). The allowed-actions policy is the real risk; an explicit `permissions:` block in a workflow normally overrides the default token level (inferred, not tested).
- **Secret scanning and push protection** apply on a public push and may reject the seeded history; the staging repo may not have
  them on, and gitleaks covers only part of this. Read the public repo\'s settings before the push with `gh api
  repos/quarto-dev/quarto-pandoc-resources --jq .security_and_analysis`. At the last check both secret scanning and push
  protection were enabled, so row 3a (`q1/base`, which carries all 2,778 seeded commits) or row 3 can be rejected by push
  protection, which gitleaks does not predict.
- **Tag ruleset.** The ruleset forbids deleting `v*` and `split/**` tags, so a failed first publish on the public repo
  cannot be retried by deleting and re-tagging. Rehearse a throwaway tag in staging with the ruleset on (staging can delete
  it), and keep the admin bypass for the releaser in `RELEASING.md`.
- **Tag events on a repo with one `main` and a `workflow_call` CI.** The publish job\'s `needs` on the CI workflow and its
  `merge-base --is-ancestor` check run for the first time against real refs. Staging rehearses this only if it gets the
  same rulesets and required-check names (rulesets do not carry over to a new repo).
- **Same objects.** The public push sends the same commit objects Gates 2 and 4 ran on: push the rehearsed local branch to
  the second remote.

## Pre-push irreversibles check

Run just before permission 3a, the first public push (`q1/base`; permission 3 pushes `main` after it), each item a named command whose output is recorded in `09-evidence/pre-push.md`:

- the default branch is `main` (after creating the public repo, `gh api repos/quarto-dev/quarto-pandoc-resources --jq .default_branch`);
- the only tag before the first release is `q1/base` (`git for-each-ref refs/tags` in the shared clone: delete any other local tag first, such as a rehearsal tag, with `git tag -d`; and `git ls-remote --tags origin` on the empty public repo prints nothing), and it points at the seeded tip
  recorded in plan [01a](01a-repo-seed.md) (`git rev-parse q1/base` equals SEED-TIP, the seeded tip recorded in plan 01a; `main` may be later, at MAIN-TIP);
- the filter-repo command in the README equals the one run, and `git filter-repo --version` prints `a40bce548d2c` (the build id of the PyPI 2.47.0, plan 01b);
- `scripts/check-history` passes;
- gitleaks over the full history at the Gate 2 SHA reports clean, or the user rules each finding (plan 01a scanned only the seed; decision 132). A push-protection rejection stops the push, and the user chooses to bypass it or rewrite the history before any retry. State the cost of a rewrite first (decision 132): a rewrite changes every seeded commit id, so it invalidates Gates 2 and 4, the staging SHAs, the six split ids that plan [07.2](07.2-q1-proof-of-concept.md) pulled, plan 07.2's `Q1-DIFF.md` evidence, and the q2 pulls, and it re-runs plan 10; a bypass invalidates nothing. Neither is chosen without the user's own yes.

Then push `main` and verify with `git ls-remote` (permission 3). Apply the repository settings on the public repo before
the first tag (Issues on, squash merging off, the tag ruleset, the aggregate required check) and check them with `gh api`;
the private staging repo\'s settings do not carry over (permission 4). Once the public CI is green, tag `v0.1.0` and
follow `RELEASING.md` (permission 5); check that the six split ids equal the ones plan [07.2](07.2-q1-proof-of-concept.md)
pulled. Plan [10](10-final-assembly.md) starts after the tag exists: its step 2 re-adds the subtree from `v0.1.0` (decision 138). Keep the staging repo until the q2 PR merges (decision 71).

## Gate 2 inputs from other plans

- Plan [04a](04a-replay-mode.md)\'s Linux recapture result, run by plan [03a](03a-seam-shared-repo.md) and recorded in `09-evidence/linux-recapture.md` (decision 68: zero diff for the 18 strict files plus normalized epub) is recorded before Gate 2.
- Plans [01b](01b-repo-machinery.md) and [01c](01c-identity-job.md) both record their run ids in the evidence file.
- The WASM gate of plan [03b](03b-seam-q2-side.md) is a push gate (Gate 5\'s WASM leg).

## Test specification (first)

Each gate is a check that can fail, so state the check before recording the evidence:

- [x] For every gate, the evidence file lists the command and the SHA it ran on; the three SHAs (Gate 2, Gate 4 and the repo tip about to be pushed) are compared with `git rev-parse` and must be equal.
- [x] Mutation check by hand: add one empty commit to the repo after Gate 2; the comparison above must report a mismatch, and Gates 2 and 4 must re-run before permission 3.

## Checklist

- [x] Gate 1: record plan 00\'s baseline and the pin sha in `09-evidence/gate1.md`.
- [x] Gate 2: record `09-evidence/gate2-runs.json` and `gate2-logs.txt` (decision 71) with the repo SHA; keep the staging repo until the q2 PR merges.
- [x] Gate 3: record the contract test results of both CIs with their commits.
- [x] Gate 4: record `09-evidence/gate4.md`: the 07.2 report and, by hand, its repo SHA and the six split ids, plus one line per q2-originated patch row (08a rows 15 to 21) naming its luaunit test or differential fixture, or its declared change and the user\'s ruling (decision 164).
- [x] Gate 5 also checks the documents the epic leaves behind (decision 145): `grep -rniE '(decisions?|rulings?|plans?) [0-9]|claude-notes/|\bbd-[a-z0-9]{4,}' CONTRACT.md RELEASING.md README.md` in the repo, and the same grep over `dev-docs/pandoc-resources-pull.md`, `dev-docs/filter-host.md`, and the files `git diff --name-only <OLD-BASE> HEAD -- 'crates/**/*.rs' 'crates/**/*.lua' resources/pandoc-resources dev-docs` lists (new Rust and Lua sources, doc comments, test names and error messages in q2, excluding `claude-notes/`), finds nothing; record the empty output.
- [x] Gate 5: confirm the carry is gone and the tree ids agree (decision 150), and run `cargo fmt --all -- --check` and `cargo xtask verify` (with the WASM leg) on the development branch, record the fmt result as passing, and record `git rev-parse HEAD` (q2) and the repo tip SHA here, and the notices and line-ending check results.
- [x] Gate 6: record the successful `gh run list` line for the staleness alarm on `main`.
- [x] Permissions 0 to 5 in order (with 2b and 3a), each recorded with the evidence in the table. Permissions 6 and 7 are in plan [10](10-final-assembly.md).
- [x] Render this note with `q2 render --strict` before any push that adds or edits it.

## Where the work stands (2026-12-23)

All six gates have their evidence in `09-evidence/`, and permissions 0 to 5 are recorded. The public repo
`quarto-dev/quarto-pandoc-resources` has `main` and `v0.1.0` at `7815b4dcbab7b22e3b30bd2c63ca456390162304`, the
settings and both rulesets applied, and six `split/v0.1.0/*` tags. The private staging repo stays until the q2
pull request merges (decision 71).

Changes this plan made beyond recording gates, each approved by the user where it was a choice:

- Dropped the last carried patch (row 6) in q2 and the shared repo (user's ruling).
- Reworded a commit message holding an at-handle, which rewrote 10 commits, and force-pushed staging (user's ruling and yes).
- Removed internal planning references from comments and messages in both repos.
- Added two `hypersetup.latex` lines to `scripts/ci/pandoc-skew.txt`.
- Updated three stale tests (see `09-evidence/gate5.md`).
