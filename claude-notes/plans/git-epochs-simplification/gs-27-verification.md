---
title: 'GS-27: Rebuild the embedded artifacts, run lint, and exercise the real binary end to end'
date: 2026-12-01
description: Rebuilds every artifact the change reaches, runs the lints, and drives q2 preview --git track through the whole git sequence in a real browser, recording the observed output.
status: todo
depends-on: [gs-26]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-27"
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-26](gs-26-docs.md) (`depends-on: [gs-26]`) ·
**Branch:** `gs/27-verification`.

## Goal

Tests passing is necessary and not sufficient (`AGENTS.md`). This plan rebuilds what a plain `cargo build` leaves
stale and exercises the feature through the binary a user runs.

## Checklist

- [ ] Rebuild the embedded artifacts the change reaches, in this explicit order: the hub-client embed and its WASM first, then the preview SPA, then the MCP bundle (so the
  bundle's `wasmSha256` stamp matches the shared embed and `q2 mcp` prints no generation-mismatch warning), then the
  Rust build, and **the docs step last, after the Rust build** (staging renders the docs with `q2` itself). The commands:
  `cd hub-client && npm run build:wasm`, `cargo xtask build-hub-client-embed`, `cargo xtask build-q2-preview-spa`,
  `cargo xtask build-hub-mcp-bundle`, `cargo build --bin q2`, then `cargo xtask build-agents-docs` and
  `cargo build --bin q2` again. Also rebuild the `ts-packages` `dist/` outputs, as `cargo xtask verify` does.
- [ ] `cargo xtask lint`, `cargo xtask verify --skip-hub-build` at least, and `npm run build:all` from `hub-client/`
  if hub-client changed.
- [ ] End to end, recorded here: `q2 preview --git track --ui editor --allow-edit` on a temp repo with one browser.
  Run `git stash`, `git stash pop`, `git restore`, `git checkout -- file`, `git reset --hard`, a commit, `git switch -c`, a
  `git switch`, a switch back, and `git reset --soft HEAD~1`. **Make the file dirty, and let the hub sync it (a few
  seconds), before each of `git stash`, `git restore`, `git checkout -- file`, and `git reset --hard`:** each of them
  on a clean tree changes nothing, and the discard (row 2) only exists when the disk differs from the last-synced
  content. After each command, inspect `/api/preview/git-status` (the `row`, `arrival`, and `kind` fields) and
  the document text, and check that the browser shows the discard notice after **all four** of `git stash`,
  `git restore`, `git checkout -- file`, and `git reset --hard` (row 2 per the contract; the index trigger, not the
  reflog, closes the gate for `restore` and `checkout --`; the notice is the single-file form, `NOTICE_OWNER_DISCARDED_THIS_FILE`,
  because it rides on the deleting change and the browser must have the file open **before** the command: reload the
  page after one of them and check that the fresh load shows no notice), and no notice after the others (the pop is row 1, a commit
  is row 3, the switches are rows 5 and 6, and `git reset --soft HEAD~1` is row 4). Record the invocation, a snippet of each output, and that
  it was inspected. If a browser is not available, say so.
- [ ] The same sequence for a clone peer in VS Code if a display is available; otherwise say it was not run.
- [ ] Recommend to Gordon, and run only if he agrees: `cargo nextest run --workspace` with the pass and skip counts
  compared against a baseline measured on `main` that day, and the direct dependents of any crate changed.

## Out of scope

Windows (GS-28).

## Notes from the run

(Filled in when the plan runs.)

## Clears

GS-28 (`depends-on: [gs-27]`) can start.
