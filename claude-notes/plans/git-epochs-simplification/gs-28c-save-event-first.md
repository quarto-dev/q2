---
title: 'GS-28c: Make save-event-first the fake host default, and vary the order in the generator'
date: 2026-12-04
description: Real VS Code fires the save event before the file watcher on macOS and Windows (20 of 20 each). Makes that the default of FakeBufferHost.save, keeps watcher-first as an explicit option, and has the generated scenarios choose the order per save step so the invariants are checked in both.
status: todo
depends-on: [gs-28]
lane: C
size: 2
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-28c"
files: ["vscode-sync-experiment/src/core/test-support.ts", "vscode-sync-experiment/src/core/clone/generated/generate.ts", "vscode-sync-experiment/src/core/clone/generated/generated.test.ts", "claude-notes/designs/git-epoch-registry-contract.md"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-28](gs-28-windows-run-d.md) (the measurement is in its
notes) · **Branch:** `plan/gs-gs-28c`.

## Goal

`FakeBufferHost.save` defaults to `watcher-first`, but VS Code 1.101.2 fires the save event first on macOS and on Windows (20 of 20 each; the watcher
follows by 59 to 187 ms). The contract's rule holds in both orders, so no contract rule changes; its buffer rule states the default, and that sentence
changes. Order becomes a scenario dimension.

## Tests first

- [ ] A test per order for a clean save and for a save right after a git rewrite, naming the order, that pins the backstop and `pairBound` outcome. They
  pass in both orders before the default changes.
- [ ] The generator adds an `order` to each save step. A fixed seed list run that previously passed still passes, or the plan records which seeds
  changed and why. Seed 18 is GS-28a's: do not change the order of its scenario to hide it.

## Work

- [ ] Change the default of `FakeBufferHost.save` to `save-event-first`; update the contract's buffer-rule sentence and the fake's doc comment.
- [ ] Make the generator choose the order per save step; update the shrinker and the report to print it.
