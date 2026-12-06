---
title: 'GS-28a: Seed 18, a token lost when a buffer opens during an incoming edit'
date: 2026-12-04
description: Finds and fixes the lost update that the generated scenario seed 18 exposes on Windows and on a loaded Mac. A document edit arrives, a buffer opens on the same file, and the edit's token is missing from the extension's document after the decision.
status: done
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

- [x] A deterministic test of the interleaving, without the generator: a collaborator's edit arrives, then a buffer opens on the file,
  and the decision runs. Drive the order with the fake clock and the harness hooks, not sleeps. It fails before the fix with T7 missing.
- [x] Keep seed 18 in the fixed list. It must pass 20 times in a row on a Mac with one busy loop per core.

## Work

- [x] Reproduce under load and record which step drops T7: use `clone-harness.ts`'s failure diagnostics (`[clone env diag]`), then
  log the attachment state, the mirror heads and the document heads around `bufferOpen`. Do not guess a cause before the log shows one.
- [x] Fix at the cause. Anything that changes a design decision of the epic (the buffer rules, the attachment states) goes to Gordon first.
- [ ] Rerun the filtered Windows suite: `ts-test-suite.yml` with `runners='["windows-latest"]'` after Gordon pushes. (Deferred to the owner, below; the plan counts as done.)

## Details

**Cause (found, not guessed).** Seed 18 failed in about 70% of runs with two busy loops per core (0 of 20 after the fix; one busy loop
per core did not reproduce it before the fix in a 40-run loop of the unshrunk scenario, so the 2x load is the reproduction recipe).
The order is: a collaborator's edit (T7) reaches the document while the gate is closed, so the disk write waits; a buffer then opens
on the *disk* text, which lacks T7; the binding is born suspended, so its bind-time `pull` is skipped; `TextBindingCore` took its
mirror from the document (with T7). At the decision's step 5, `keepTyping` sees buffer ≠ mirror, calls `splice()`, and the lag is
spliced into the document as the user deleting T7.

**Fix** (`text-binding.ts`, `binding.ts`, `test-support.ts`). `TextBindingCore` records `lagging` at `start()` when the buffer
differs from the document and is not dirty (a new `isBufferDirty` accessor, set by the VS Code `Binding` from `document.isDirty` and by
`FakeBufferHost`). `splice()` does nothing while `lagging`; an applied or no-op `pull` and an accepted local edit clear it. A *dirty*
buffer that differs (a stale buffer's typing, which the owner's Overwrite re-pairs) is not lagging, so GS-13c-2b and GS-15 are unchanged.

**Tests.** `text-binding.test.ts` (core unit) and `keystrokes-during-pause.test.ts` (a remote edit arrives while the gate is closed,
then a buffer opens on the older disk text). Both failed before the fix with the document missing the remote text. Seed 18 stays in the
fixed list and passed 20 of 20 with one busy loop per core; the full `vscode-sync-experiment` suite is 768 passed, and `typecheck` and
`build` are clean.

**Decided.** The gate-closed path is the only one that skips the bind-time pull, so the fix keys on the birth state, not on a dropped
keystroke (a first attempt that keyed on dropped keystrokes broke the owner's row 2 and the Overwrite tests, which re-pair without any
drop). **Watch:** a clean, lagging buffer that git reloads while the gate is still closed has that reload skipped by `splice()` too; the
reload then reaches the document at the next pull. No test shows a loss, but it is untested.

## Deferred to the owner

- Rerun the filtered Windows suite after the push: `gh workflow run ts-test-suite.yml --ref feature/git-epochs -f runners='["windows-latest"]'`
  (the plan's last Work item; it needs a push).

## Clears

[GS-29](gs-29-closeout.md) waits for this plan (its `depends-on` is every plan).
