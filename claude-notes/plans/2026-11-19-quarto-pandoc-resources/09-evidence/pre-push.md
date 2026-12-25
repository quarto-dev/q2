---
title: 'Pre-push irreversibles check'
description: 'The checks plan 9 runs before the first public push of the shared repo.'
---

Run on 2026-12-23 in `~/src/quarto-pandoc-resources` at `7815b4dcbab7b22e3b30bd2c63ca456390162304`.

| Check | Command | Observed |
|---|---|---|
| Default branch of the public repo | `gh api repos/quarto-dev/quarto-pandoc-resources --jq .default_branch` | `main` |
| Only tag | `git for-each-ref refs/tags` | `q1/base` only |
| Public repo has no tag | `git ls-remote --tags origin` | empty |
| Seeded tip | `git rev-parse q1/base` | `8762a612aa572a1cbca986ce78915f689c2ee450`, equal to SEED-TIP |
| filter-repo build | `git filter-repo --version` | `a40bce548d2c` |
| filter-repo command | the command in `README.md` against the one in plan 01a | identical |
| History rules | `scripts/check-history` and `scripts/check-history --imports` | both `ok` |
| Secrets | `gitleaks git --log-opts="--all"`, and again with `-m` (gitleaks 8.30.1) | 2415 and 2812 commits, no leaks |
| Secret scanning on the public repo | `gh api repos/quarto-dev/quarto-pandoc-resources --jq .security_and_analysis` | secret scanning and push protection both enabled, so GitHub can reject the push |

The local branches `backup/pre-reword-qpr9` and `backup/q2-carry-qpr9` hold the history before the reword.
They are not pushed: the public pushes name `q1/base` and `main` only.

Not read: the organization's Actions policy (`gh api orgs/quarto-dev/actions/permissions` and
`.../permissions/workflow`). Both return 403 even with the `admin:org` scope, which the owner added and was
then told to remove: the account is a `member` of `quarto-dev`, and GitHub answers these only for owners.

What was read instead, on 2026-12-23:

- `gh api repos/quarto-dev/quarto-pandoc-resources/actions/permissions` prints `enabled: true` and
  `allowed_actions: all`.
- Every `uses:` in the shared repo's workflows is its own `ci.yml` or a GitHub `actions/*` action pinned
  to a commit id.
- The organization's default token permission stays unknown. The workflows declare `permissions:`, which
  should override it (inferred, not tested).
