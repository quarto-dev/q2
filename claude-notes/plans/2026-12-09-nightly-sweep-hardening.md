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

A review on 2026-12-09 found gaps in the repository's settings that let
anyone pushing with maintainer credentials, including a hijacked agent,
run code with release secrets without review. The details stay in the
maintainer's local sweep notes, not in this public note, until phase 2
fixes them. The review also found that agent-written build scripts and
tests run on the maintainer's laptop before any review, and that
untrusted text reaches the fix agent through the issue, through the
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

- [ ] Apply the settings changes from the 2026-12-09 review (secrets,
      rulesets, workflow token permissions), then summarize them here.

### Phase 3: fork-based PRs from a bot account (bd-tf2erbas)

- [x] Machine account `cscheid-autofix-bot`, with no role on quarto-dev/q2
      or in the org (created 2026-12-09).
- [x] The workflow and scripts run as the bot: housekeeping aborts under
      any other `gh` identity, and sets up the `fork` remote.
- [x] Sweep and repair modes push to the bot's fork and open PRs from it;
      the sweep finds its PRs by author; the bot's needs-human and repair
      markers are comments, since it can't label PRs or rerun CI.
- [x] `pr_status.py` reports fork runs waiting for approval as
      `awaiting_approval`, not red; only the bot's markers count.
- [x] The trust filter accepts the bot's comments, so its gate markers
      count.
- [ ] One-time setup (the checklist in the nightly-issue-sweep skill,
      § Running it as the bot): `chmod 700` on the maintainer's home, the
      bot's macOS user, its `gh` login and fork, its clone.
- [ ] Set fork PR approval to "all external contributors". Under the
      current "first-time contributors", the bot's runs stop needing
      approval after its first merged PR. This also affects other outside
      contributors (7 fork PRs from two people in the last 200 PRs).
- [ ] Trial: a dry run, then one real fix, as the bot.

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

- [ ] Covered by phase 3's separate macOS user. Revisit whether a
      container is worth it once the sweep has run that way for a while.
