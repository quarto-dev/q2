---
title: 'GS-28c: Make save-event-first the fake host default, and vary the order in the generator'
date: 2026-12-04
description: Real VS Code fires the save event before the file watcher on macOS and Windows (20 of 20 each). Makes that the default of FakeBufferHost.save, keeps watcher-first as an explicit option, and has the generated scenarios choose the order per save step so the invariants are checked in both.
status: done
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

- [x] A test per order for a clean save and for a save right after a git rewrite, naming the order, that pins the backstop and `pairBound` outcome. They
  pass in both orders before the default changes.
- [x] The generator adds an `order` to each save step. A fixed seed list run that previously passed still passes, or the plan records which seeds
  changed and why. Seed 18 is GS-28a's: do not change the order of its scenario to hide it.

## Work

- [x] Change the default of `FakeBufferHost.save` to `save-event-first`; update the contract's buffer-rule sentence and the fake's doc comment.
- [x] Make the generator choose the order per save step; update the shrinker and the report to print it.

## Details and evidence

- **Tests first.** `src/core/clone/save-order.test.ts`: a clean save and a save right after a git rewrite and buffer reload, each named by order; all four passed in both orders before the default changed. Its default-order test failed first (`['watcher','save',...]` received), then passed. `generator.test.ts` gained a test that every save step has an order and the seeds use both (failed first).
- **Generator.** `bufferSave` and `bufferOverwrite` carry `order`. The order comes from a second PRNG stream (`prng(seed ^ 0x5a5a5a5a)`), so the events the main stream picks do not move: a test pins the sha256 of the fixed seeds' steps, ignoring `order`, to its pre-change value. No fixed seed's scenario changed apart from `order`. **Seed 18 has no save step**, so its order cannot hide GS-28a's defect.
- **Runner, report, shrinker.** The scenario runner passes `order` to the host (absent: the host default). The report prints each save step's order (`save orders (step:order)`); the shrinker is generic over step arguments, so a shrunk scenario keeps `order` in its JSON.
- **Contract.** The buffer-rule sentence at the backstop paragraph now states the measured order (save event first, 20 of 20 on macOS and Windows) and that the rule holds in both; no rule changed.
- **Gate.** `npm run typecheck` ok; full `vitest run` 774 passed, 1 failed: `keystrokes-during-pause` "merges the disk at the baseline..." (expected 1 revert notice, got 0). It never calls `save`, passed 12 of 12 on three isolated reruns, and the full run was under heavy machine load, so it is load flakiness and not the order. `cargo xtask lint` ok. `q2 render --strict` of the contract and this plan: no error on either file (six Q-12-13 listing errors are other pages' listing items in the partial render).
- **End to end.** This plan changes test support only; there is no user-visible feature. The generated scenarios ran through the real clone harness (`generated.test.ts`, fixed seeds, passes with the new default and per-step orders).

## Clears

[GS-29](gs-29-closeout.md) waits for this plan (its `depends-on` is every plan).
