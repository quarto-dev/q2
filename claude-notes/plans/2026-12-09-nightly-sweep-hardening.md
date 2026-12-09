---
title: 'Nightly autofix sweep: hardening against untrusted input'
date: 2026-12-09
description: 'Reduce the lethal-trifecta risk of the nightly autofix sweep: limit which issue text reaches the agents, keep agent-written code from running with secrets in CI or on the laptop before review, and check diffs deterministically.'
status: in-progress
braid:
  strand: bd-8dbvnv7w
  priority: P1
  labels: [autofix, security]
---

## Overview

The nightly sweep (`/nightly-issue-sweep`, `.claude/workflows/nightly-autofix.js`)
combines the three parts of a "lethal trifecta":

- **Untrusted input:** issue bodies and comments, which anyone can write,
  and CI logs sampled from other PRs, including fork PRs (`ci_failures.py`).
- **Private data and credentials:** the agents run as the maintainer, with
  their SSH key (git pushes go over SSH), their `gh` token, and the local
  `.braid.toml` secret.
- **Code execution and outbound channels:** the agents build and test
  their own changes locally under bypassPermissions, push branches, and
  open PRs whose CI runs that code.

A review on 2026-12-09 found:

1. Repo-level Actions secrets (`MINISIGN_SECRET_KEY`, `HOMEBREW_TAP_TOKEN`,
   `QUARTO_HUB_MCP_CLIENT_SECRET`, `Q2_SANDBOX_DEPLOY_KEY`) are readable by
   a workflow on any branch. Pushing a branch with a new `on: push`
   workflow, or a `v*` tag (which triggers `release.yml`), runs code with
   them, with no PR and no review. The `gh` token lacks the `workflow`
   scope, but pushes go over SSH, so that doesn't help.
2. `main` has no required reviews or status checks, and admins aren't
   enforced, so the maintainer's credentials can push to it directly.
3. `default_workflow_permissions` is `write`, and `test-suite.yml`,
   `ts-test-suite.yml`, and `hub-client-e2e.yml` set no `permissions:`.
   A test in a same-repo PR can read a write-capable `GITHUB_TOKEN` from
   `.git/config` (`persist-credentials` defaults to true).
4. Before CI runs at all, agent-written `build.rs`, tests, and npm scripts
   run on the maintainer's laptop.
5. Untrusted text reaches the fix agent through the issue, through the
   gate's `summary` (pasted into the fix prompt), and through test names
   parsed from other PRs' logs.

Any gate written into a workflow file can be removed by the PR it is
supposed to guard, because `pull_request` and `push` runs use the
branch's own workflow files. A gate on running CI has to live outside the
repository content: GitHub's approval step for fork PRs is the one
available.

## Work items

### Phase 1: only posit-dev members' issues (bd-27124zmb)

- [x] `select_candidates.py` fetches the posit-dev member list (fails
      closed if it can't) and skips issues whose author or last body
      editor isn't a member.
- [x] It writes a member-only copy of each candidate issue to
      `.worktrees/autofix-issues/`; non-member comments don't count as
      activity after a gate marker.
- [x] The gate and fix agents read that file instead of `gh issue view`;
      the workflow drops candidates without one.
- [x] `test_select_candidates.py` covers the filter and the issue file.

### Phase 2: repository settings (maintainer, admin)

- [ ] Move the four repo-level secrets into environments whose deployment
      policy allows only `main` and `v*` tags (as `npm-publish` and `pypi`
      already do).
- [ ] Rulesets: require a PR to update `main`, with no admin bypass;
      restrict creation of `v*` tags.
- [ ] Set `default_workflow_permissions` to `read`; add
      `permissions: contents: read` to the test workflows.

### Phase 3: fork-based PRs from a bot account

- [ ] Create a machine user with no write access to `quarto-dev/q2`, and
      its fork.
- [ ] Sweep and repair modes push to the fork and open PRs from it.
- [ ] Set fork PR approval to "all external contributors", so no autofix
      CI runs until a maintainer has read the diff and approved the run.
      Fork PR runs get no secrets and a read-only token. Check on a test
      PR whether each new push needs approval again.

### Phase 4: split the pipeline

- [ ] Planner: reads the member-only issue file, read-only tools, no
      credentials; writes a structured plan (files, test, expected size).
- [ ] Plan reviewer: reads the plan and the code, never the issue; looks
      for network access, environment variables, process spawning, and
      changes to build or CI.
- [ ] Implementer: reads only the plan; the gate summary is no longer
      pasted into its prompt.
- [ ] A script, not an agent, checks the diff before any push and rejects
      changes to `.github/`, `.claude/`, `build.rs`, `Cargo.toml`,
      `Cargo.lock`, `package.json`, lockfiles, `.cargo/`, `xtask`, and
      `scripts/` (the PR gets `autofix:needs-human`).
- [ ] Treat test names parsed from other PRs' logs as data: validate their
      shape before they go into a prompt.
- [ ] Repair mode reads only PR comments by posit-dev members.

### Phase 5: isolate the runtime

- [ ] Run the sweep under the bot's credentials in a separate macOS user
      or a container, so the maintainer's SSH key, `gh` token, and local
      secrets are out of reach of agent-written code.
