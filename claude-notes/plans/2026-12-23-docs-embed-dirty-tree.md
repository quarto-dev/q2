---
title: 'Release pipeline: stop staging the docs from a dirty tree (bd-8e96g942)'
date: 2026-12-23
description: 'Packages the hub-client WASM release asset outside the checkout, and makes `build-agents-docs` name the files when the tree is dirty.'
status: done  # confirmation needs the next nightly, see below
braid:
  strand: bd-8e96g942
  priority: P3
---

Issue: <https://github.com/quarto-dev/q2/issues/1687>

## Overview

`q2 docs llms --embed-info` reports `(dirty)` for released binaries. `embed_info` in
`crates/xtask/src/build_agents_docs.rs` sets the flag when `git status --porcelain` prints
anything, untracked files included.

**Likely cause.** The "Package hub-client WASM pkg" step of `web-payloads`
(`.github/workflows/release-pipeline.yml`) wrote `quarto-hub-client-wasm-<version>.tar.gz` and its
`.sha256` to the repository root before the docs were staged. Neither is ignored. The step arrived in
`1ff0eff89`, between v0.34.0 (clean) and v0.35.0 (dirty). This is inferred: the CI logs do not name
the file. It cannot explain v0.32.0, which predates the step.

**Change.** The step writes both files under `$RUNNER_TEMP/hub-client-wasm-pkg`. The checksum is
computed from inside that directory, so it still names the bare file, and the uploaded artifact stays
flat. `build-agents-docs` now prints the status lines when the tree is dirty, so if another file is
involved the next run's log names it.

## Work items

- [x] Failing test for `dirty_entries` on a temporary git repository
- [x] Print the dirty entries in `build-agents-docs`
- [x] Package the WASM asset outside the checkout
- [x] Run the packaging step's script locally and check the checkout stays clean

After merge, the next nightly has to report `"dirty":false` in `Stage docs embed` before the strand
is closed.
