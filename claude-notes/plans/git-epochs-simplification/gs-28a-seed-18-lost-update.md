---
title: 'GS-28a: Seed 18, a token lost when a buffer opens during an incoming edit'
date: 2026-12-04
description: Finds and fixes the lost update that the generated scenario seed 18 exposes on Windows and on a loaded Mac. A document edit arrives, a buffer opens on the same file, and the edit's token is missing from the extension's document after the decision.
status: todo
depends-on: [gs-28]
lane: C
size: 2
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-28a"
files: ["vscode-sync-experiment/src/core/clone/generated/generated.test.ts", "vscode-sync-experiment/src/core/clone/clone-sync.ts", "vscode-sync-experiment/src/core/text-binding.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-28](gs-28-windows-run-d.md)
(`depends-on: [gs-28]`; the evidence is in its notes, Windows runs 2 and 3) · **Branch:** `plan/gs-gs-28a`.

## Goal

`generated.test.ts` seed 18 fails with `f1.qmd: model document tokens [T2,T4,T5,T7], extension document tokens [T2,T4,T5]` at step 26.
The shrunk scenario is: write `f0.qmd` T6, fs change event, `git commit -- f0.qmd f1.qmd`, `docEdit f1.qmd` T7, `bufferOpen f1.qmd`,
`sync`. It fails on Windows in two runs out of two and on a Mac under CPU load, so it is a real ordering race, not slowness. Find the
interleaving that drops T7 and fix it in the product, not in `quiesce` (a convergence-driven `quiesce` was tried and did not change the result).

## Tests first

- [ ] A deterministic test of the interleaving, without the generator: a collaborator's edit arrives, then a buffer opens on the file,
  and the decision runs. Drive the order with the fake clock and the harness hooks, not sleeps. It fails before the fix with T7 missing.
- [ ] Keep seed 18 in the fixed list. It must pass 20 times in a row on a Mac with one busy loop per core.

## Work

- [ ] Reproduce under load and record which step drops T7: use `clone-harness.ts`'s failure diagnostics (`[clone env diag]`), then
  log the attachment state, the mirror heads and the document heads around `bufferOpen`. Do not guess a cause before the log shows one.
- [ ] Fix at the cause. Anything that changes a design decision of the epic (the buffer rules, the attachment states) goes to Gordon first.
- [ ] Rerun the filtered Windows suite: `ts-test-suite.yml` with `runners='["windows-latest"]'` after Gordon pushes.
