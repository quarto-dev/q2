---
title: 'GE-18a: A commit must not delete the registry entry of an unchanged file'
date: 2026-11-26
description: Fixes the defect the GE-18 correctness review found, where moving a doc forward from a blob onto itself deletes its registry entry, in the Rust crate and its TypeScript twin.
status: done
depends-on: [ge-18]
lane: A
epic: ../2026-11-18-git-epochs-epic.md
---

**Epic:** [git epochs](../2026-11-18-git-epochs-epic.md) ·
**Found by:** the composition review in [GE-18](ge-18-docs-and-closeout.md) ·
**Branch:** `ge/18a-move-forward-same-blob` off `feature/git-epochs`. Nothing is pushed.

## Goal

A commit batch can include a file whose blob did not change, because its disk text differed from the synced text
when git started. For that file the old and new blobs are equal. `plan_move_forward` (Rust) and `moveForward`
(TypeScript) then put the new key and delete the old key, which are the same key, so the registry loses the
entry. Make an equal-blob move do nothing, in both twins, with one shared fixture row.

## Scenario

1. Two files, `a.qmd` and `b.qmd`, are synced and committed under `--git track`.
2. `b.qmd` is edited, synced, and committed with `git add b.qmd && git commit`.
3. `a.qmd` has an edit saved on disk that has not synced yet.
4. The content rule fails for `a.qmd`, and the reflog tiebreak (only `commit:` entries) says commit.
5. The commit branch moves every candidate forward, including `a.qmd` from its blob to itself.

Consequence: no registry entry names `a.qmd`'s doc at its blob. A later switch away and back cannot find the doc.
The extension reaches the same call (`clone-sync.ts`, `decide()`, held files join `changed`).

## Checklist

- [x] Test first, Rust registry: `move_forward_onto_the_same_blob_keeps_the_entry` fails with `left: []`.
- [x] Test first, hub: `committing_one_file_keeps_the_registry_entry_of_an_unsynced_dirty_file` fails on the
  entry assertion, after the `moved-forward` decision assertion passes.
- [x] Test first, shared fixture row `move-forward-onto-the-same-blob-keeps-the-entry`: fails in the TypeScript
  suite.
- [x] Fix `plan_move_forward`: equal blobs plan no ops.
- [x] Fix `moveForward`: equal blobs return the document unchanged.
- [x] Green: `cargo nextest run -p quarto-git-epochs` (91), `cargo nextest run -p quarto-hub git_epochs` (27),
  `npx vitest run` in `ts-packages/quarto-git-epochs` (206) and in `vscode-sync-experiment` `src/core/clone` (56),
  and `cargo clippy -p quarto-git-epochs -p quarto-hub --all-targets -- -D warnings`.
- [ ] Not done: a clone-sync-level test in the extension. The shared fixture row covers the function it calls;
  the call path was read, not run.

## Notes from the run

- No `.snap` file changed. The fixture file is `ts-packages/quarto-git-epochs/fixtures/decision-tables/registry.json`,
  read by both suites.
- The hub's decision log still lists `a.qmd` under `moved-forward` for the scenario, though nothing moved. That is
  cosmetic and left alone.
- Findings 2 and 3 of the same review (the hub's `find_doc` retry inside the 5 s window, and a transient first git
  failure in the TypeScript controller) remain unverified and are not part of this plan.
