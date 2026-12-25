---
title: 'Gate 6: the staleness alarm has run on main'
description: 'Permission row 0 of plan 09: the alarm PR, the dispatch and the successful run.'
---

## Permission row 0

The owner approved the push and the PR, then told the worker to merge it. [quarto-dev/q2#1689](https://github.com/quarto-dev/q2/pull/1689) was squash-merged from `3ca73032f` as `3ebe61a4d7d74875d56d26cc72d6b2c1dfaf9fa8`. The owner ruled that one red check did not block the merge: "Workspace TS suites (ubuntu-latest)" got `504 Gateway Timeout` while downloading `pandoc.wasm`. The lint and test suite jobs passed.

## Run

`git rev-parse origin/main` before the dispatch, and the dispatch:

```text
3ebe61a4d7d74875d56d26cc72d6b2c1dfaf9fa8
$ gh workflow run pandoc-resources-pull-check.yml --repo quarto-dev/q2 --ref main
```

```text
$ gh run list --repo quarto-dev/q2 --workflow=pandoc-resources-pull-check.yml --branch main --json databaseId,headSha,conclusion --limit 5
[{"conclusion":"success","databaseId":51228310209,"headSha":"3ebe61a4d7d74875d56d26cc72d6b2c1dfaf9fa8"}]
```

The log of the "Measure the lag" job (the "File the warning" job was skipped):

```text
ok: 0 commit(s) on quarto-cli main touch the vendored paths since 4550edb47a9e666dfdb4cfa4e19ce96706a04899 (threshold: more than 10).
quarto-cli main: 37ceb08601595ed145b874270ced7a931048db1d
import-dry-run check: skipped: quarto-pandoc-resources is not public yet
```
