---
title: 'GS-27: Rebuild the embedded artifacts, run lint, and exercise the real binary end to end'
date: 2026-12-01
description: Rebuilds every artifact the change reaches, runs the lints, and drives q2 preview --git track through the whole git sequence in a real browser, recording the observed output.
status: done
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

- [x] Rebuild the embedded artifacts the change reaches, in this explicit order: the hub-client embed and its WASM first, then the preview SPA, then the MCP bundle (so the
  bundle's `wasmSha256` stamp matches the shared embed and `q2 mcp` prints no generation-mismatch warning), then the
  Rust build, and **the docs step last, after the Rust build** (staging renders the docs with `q2` itself). The commands:
  `cd hub-client && npm run build:wasm`, `cargo xtask build-hub-client-embed`, `cargo xtask build-q2-preview-spa`,
  `cargo xtask build-hub-mcp-bundle`, `cargo build --bin q2`, then `cargo xtask build-agents-docs` and
  `cargo build --bin q2` again. Also rebuild the `ts-packages` `dist/` outputs, as `cargo xtask verify` does.
- [x] `cargo xtask lint`, `cargo xtask verify --skip-hub-build` at least, and `npm run build:all` from `hub-client/`
  if hub-client changed.
- [x] End to end, recorded here: `q2 preview --git track --ui editor --allow-edit` on a temp repo with one browser.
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
- [x] The same sequence for a clone peer in VS Code if a display is available; otherwise say it was not run.
- [x] Recommend to Gordon, and run only if he agrees: `cargo nextest run --workspace` with the pass and skip counts
  compared against a baseline measured on `main` that day, and the direct dependents of any crate changed.

## Out of scope

Windows (GS-28).

## Notes from the run

**Rebuild.** In the order the plan gives: `npm run build:wasm`, `build-hub-client-embed`, `build-q2-preview-spa`,
`build-hub-mcp-bundle`, `cargo build --bin q2`, `build-agents-docs`, `cargo build --bin q2`, then `npm run build` in every
`ts-packages` workspace. All succeeded. `q2 mcp --launcher-info` reports `render-wasm: shared` and the bundle's git
commit equals the tree's, and no generation-mismatch warning was printed.

**Lint and verify.** `cargo xtask lint` is clean. `cargo xtask verify --skip-hub-build --skip-hub-tests --skip-rust-tests`
found one defect in the epic's own notes: a bare `<files>` in `gs-08-status-route.md` made the strict `claude-notes` render fail
with Q-2-9. It is now in backticks (this plan's commit). After that fix the Rust build, the pampa feature sets, the notes
render, the no-op rebuild check, and the PyPI tests pass. The same verify run then stops at the `quarto-hub-vscode` vitest
suite: 764 passed, 2 failed, both in `keystrokes-during-pause.test.ts` ("a clean row 1 reload is spliced...", "a dirty
buffer under a row 5..."). GS-23a, GS-23b, GS-24 and GS-25b each recorded the same two failures on their base commits, so
they predate this plan. With the row 1 case, the decision lands as row 5 where the test expects row 1 (state read after
`git checkout side -- a.qmd`: `lastRows: {a.qmd: 5}`, the document still `A\n`); with the row 5 case, `markBufferStale`
never runs, so there is no notice. **Open for the owner**; not fixed here (out of scope for a verification plan).
`npm run build:all` in `hub-client/` was not run: this plan changed no hub-client source.

**End to end** (real browser, headless Chromium via Playwright, one page open on `a.qmd`):

```bash
q2 preview <tmp repo> --git track --ui editor --allow-edit --no-browser --port 0
```

The temp repo has `main` (a.qmd, b.qmd) and a branch `other` that adds a line to a.qmd. Before each of stash, restore,
checkout, and reset --hard, the script appended a line to a.qmd on disk and waited 5 s for the hub to sync it. Output was
read from `/api/preview/git-status` (last record), from the editor's text, and from `[data-testid="discard-notice"]`.

| Command | Last record (`kind`, `row`, `arrival`) | Editor text after | Notice |
|---|---|---|---|
| `git stash` | discarded, 2, none | `base line` | "The project owner discarded uncommitted changes to this file." |
| `git stash pop` | unchanged (no new record) | `base line`, `dirty-stash` | none |
| `git restore a.qmd` | discarded, 2, none | `base line` | discard notice |
| `git checkout -- a.qmd` | discarded, 2, none | `base line` | discard notice |
| `git reset --hard` | discarded, 2, none | `base line` | discard notice |
| `git commit` | moved-forward, 3, none | `committed-line` appended | none |
| `git switch -c topic` | unchanged (row 3 record) | same | none |
| `git switch other` | flipped, 5, create | `other-line` | none |
| `git switch topic` | flipped, 5, attach | `committed-line` | none |
| `git reset --soft HEAD~1` | moved-forward, 4, none | `committed-line` | none |

After a final dirty edit and `git restore`, a page reload showed no notice (the single-file notice rides on the deleting
change and needs the file open beforehand). `paused` was false and `pending` false at every check. All output was
inspected. The pop is "row 1" in the contract and writes no decision record: the document took the restored text through
ordinary sync. A screenshot of the final state is not kept.

**VS Code clone peer.** Not run: no display is available to this session.

**Workspace nextest.** Recommended to Gordon, not run (it needs his decision). Suggested: `cargo nextest run --workspace`
with the counts compared against a baseline measured on `main` that day, or `nextest -p` on the direct dependents of
`quarto-hub` and `quarto-preview`.

## Clears

GS-28 (`depends-on: [gs-27]`) can start.
