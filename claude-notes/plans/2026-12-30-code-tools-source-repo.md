---
title: 'code-tools: resolve source: repo to the page source URL'
date: 2026-12-30
description: 'Makes the Code button open the source file in the website repository when code-tools has source set to repo, as Quarto 1 does.'
status: done
braid:
  strand: bd-phzlmf62
  priority: P2
  labels: [html]
---

Issue: <https://github.com/quarto-dev/q2/issues/1839>

## Overview

`code-tools: { source: repo }` wrote the literal string `repo` into
`data-quarto-source-url`, so the Code button opened a relative URL. Quarto 1
rewrites that value in `website-navigation.ts::handleRepoLinks` to
`{repo-url}/blob/{repo-branch}/{repo-subdir}/{source}`.

q2 now resolves it when it builds the button
(`crates/quarto-core/src/transforms/code_tools.rs`), from the same
configuration and with the same URL builder as the `source` repository action
(`repo_coordinates` and `RepoActionsConfig::source_url`).

Without a `repo-url`, Quarto 1 warns and leaves the broken `repo` link. q2
warns with Q-13-11 and leaves the View Source control out, as
`repo-actions` does with its links.

## Work items

- [x] Failing unit tests in `code_tools.rs` and a pipeline test in `repo_actions_pipeline.rs`
- [x] Move the `source` URL logic to `RepoActionsConfig::source_url`
- [x] Resolve `source: repo` in `apply_code_tools`, and report Q-13-11 without a `repo-url`
- [x] Correct the module comment in `repo_actions.rs`
- [x] Update the Q-13-11 catalog entry and page, and the repository actions guide
- [x] Render the issue's example with `q2` and check the button
