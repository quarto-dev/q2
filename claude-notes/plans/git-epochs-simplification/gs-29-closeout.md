---
title: 'GS-29: Closeout'
date: 2026-12-01
description: Deletes the repros folder, reconciles the 52-plan list (the split, new, and deleted ids) and every plan's checklist against what landed, sets the statuses, and prepares the push summary for Gordon.
status: done
depends-on: all
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-29"
files: ["claude-notes/plans/git-epochs-simplification-repros/hub-f1-restore.patch", "claude-notes/plans/git-epochs-simplification-repros/hub-v1b.patch", "claude-notes/plans/git-epochs-simplification-repros/hub-v1-v2.patch", "claude-notes/plans/git-epochs-simplification-repros/f1-restore.test.ts.txt", "claude-notes/plans/git-epochs-simplification-repros/clone-v3-v4-v5.test.ts.txt"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** every other plan (`depends-on: all`, described as GS-28 and through it every plan), including any
fix plan GS-28 inserted · **Branch:** `gs/29-closeout`.

## Goal

Leave the integration line consistent and ready for Gordon to decide on the push. Nothing is pushed here.

## Checklist

- [x] Delete `claude-notes/plans/git-epochs-simplification-repros/` (its tests live in the suites now), after a grep
  for every note that names it (`grep -rln git-epochs-simplification-repros claude-notes --include=*.md`, which
  skips `_site/` and `.quarto/`), and fix each hit in the same commit. As of 2026-12-02 the hits are the following ten
  files, and each becomes the text given:
  - `plans/2026-11-30-git-epochs-simplification.md` (the epic), line 50 (the "Reproductions" link) and line 168 ("the
    repros folder" link): both are Markdown links, which fail `q2 render --strict` once the folder is gone. Line 50
    becomes plain text: the reproductions were failing tests, now ported into the suites by GS-6a-1, GS-6a-2, GS-7,
    GS-13a, GS-13b, GS-14, and GS-15, and the originals are in git history at the commit before this plan's deletion
    (`git log --diff-filter=D -- claude-notes/plans/git-epochs-simplification-repros`). Line 168 drops the link and
    keeps the sentence.
  - `plans/2026-12-01-git-epochs-spike-2.md`, lines 564 and 752: code-formatted paths, not links, to
    `hub-f1-restore.patch`. They stay as the historical record, with the words "(deleted at the closeout; in git
    history)" added after each.
  - `gs-06a1-hub-decision-wiring.md` (V1b, `hub-v1b.patch`), `gs-06a2-hub-backstop-and-merge.md` (F-1,
    `hub-f1-restore.patch`), `gs-07-hub-reevaluation.md` (V2, `hub-v1-v2.patch`), `gs-13a-clone-decide.md` (V5),
    `gs-13b-clone-backstop-sparse.md` (F-1, `f1-restore.test.ts.txt`), `gs-14-catch-up-merge.md` (V3), and
    `gs-15-keystrokes-during-pause.md` (V4; V3, V4, and V5 are in `clone-v3-v4-v5.test.ts.txt`): code-formatted paths
    that name the file a plan ported from. Each plan's checklist item is done by then, so reconcile it (the ported test
    exists in the suite: name the test) and drop the path or mark it "(deleted; in git history)".
  - This plan, which names the folder in its own first item: leave it, marked done.
- [x] Reconcile the plan list with the directory: **52 plan files** (the epic's table is the index), and a count of
  `ls claude-notes/plans/git-epochs-simplification/gs-*.md | wc -l` that prints 52 (plus any fix plan that GS-28
  inserted, which the count then names). The list includes the plans that review added, split, renamed, or removed
  (decisions AH, BC, BK, and BM):
  - GS-6a-4 (the hub's no-usable-baseline rule);
  - GS-13c-1 (notices and reattach), and GS-13c-2 split into **GS-13c-2a** (`gs-13c2a-inert-binding.md`, the old
    `gs-13c2-clone-buffer-rules.md` renamed), **GS-13c-2b** (`gs-13c2b-repair-rebind.md`), and **GS-13c-2c**
    (`gs-13c2c-auto-revert-setting.md`);
  - GS-3 split into **GS-3a** (`gs-03a-ts-baseline-key.md`) and **GS-3b** (`gs-03b-ts-pure-core.md`, the old
    `gs-03-ts-pure-core.md` renamed);
  - **GS-12d** (`gs-12d-unclean-start-recovery.md`) and **GS-12e** (`gs-12e-mirror-reconcile.md`), new;
  - **GS-3c** (`gs-03c-ts-reference-model.md`) and **GS-18c** (`gs-18c-generated-scenarios.md`), the two model-based test
    plans, new (decision BM);
  - **GS-18a is deleted** (`gs-18a-attach-blob-lifecycle.md` no longer exists; its fields and lifecycle went to GS-12a,
    its repair guard and the sidecar-replaced case to GS-18b). Grep the epic, the contract, the overview, the design
    note, and every plan for `GS-18a`, `gs-18a`, `gs-03-ts`, `gs-13c2-clone`, and a bare `GS-3` or `GS-13c-2`
    (without a suffix); each hit is either fixed or a deliberate historical mention in a decision row.

  Every link and every plan name in the epic, the contract, and the overview resolves to a file that exists, and no
  file name or heading still says GS-13c, GS-13c-2, or GS-3 without its suffix. Recompute the waves from the plans'
  frontmatter `depends-on` (the epic's wave table is derived from them), and check that each plan's "Waits for" line and
  "Clears" section equal the frontmatter edges, in both directions: for every plan P and every plan Q in P's
  `depends-on`, Q's "Clears" names P.
- [x] **Reconcile every checklist.** Re-read the checklist of every plan, all 52 files including the new and split ones
  (GS-3a, GS-3b, GS-3c, GS-12d, GS-12e, GS-13c-2a, GS-13c-2b, GS-13c-2c, GS-18c), against what landed: verify every `- [ ]` and
  `- [x]` against the code (a grep or a test run per item, not the mark), correct the marks (do not trust stale
  checkmarks), fill each plan's "Notes from the run", and set each plan's `status: done`. A plan whose checklist
  names a function (`attach`, `reconcile`, `mergeDisk`, `pairBound`, `discardMarkers`, `HubAttachment`) is verified
  with a grep for that name at the file the plan gave. Where a plan used its "Cut line", record where the cut fell. The plans that state one include GS-7, GS-13c-2a, GS-18b, GS-18c,
  GS-23a, and GS-25b (decision BW), and GS-12a states its own; grep `Cut line` across the plan directory for the
  complete list and reconcile every plan that states one.
- [x] Reconcile [the epic](../2026-11-30-git-epochs-simplification.md): the removal inventory against the tree (grep
  every removed name once more), the decisions against the contract, and set the epic's `status: done`.
- [x] Run `q2 render --strict` on every note the epic changed or added (batch them in one call; filter `Q-12-13`).
- [x] Commit the reconciled plan files together.
- [x] Carry the open items forward. (1) The dirty-buffer facts of spike 3 (a dirty buffer kept, its save refused, File >
  Revert File clears it) were measured on macOS only: state whether GS-28 repeated them on Linux and Windows, and what
  remains unrun. (2) The discard marker's live samod-to-automerge-repo sync was not measured by the spike: state what
  GS-17b (headless follower), GS-25a (browser), and GS-25c (browser and the extension-owner relay) found, and that the
  design note's fallback was not needed (or was). (3) The record-write cost at 1,000 and 15,000 files from GS-12c, and
  whether GS-28 saw a different cost on Windows.
- [x] Write the pre-push summary for Gordon: what changed, the snapshot and golden file counts from GS-24 and GS-25b,
  the Windows run's results, the open Linux and Windows buffer check above, and the recommendation for a wider test
  run (`cargo nextest run --workspace`, or `nextest -p` on the direct dependents), with the delta against a baseline
  measured on `main` that day.

## Out of scope

Pushing, which waits for Gordon.

## Notes from the run

Plan count: 55 files, which is the 52 planned plus GS-28a to GS-28c, the fix plans that run D inserted. `epic check` reports 0 problems. Every plan's `depends-on` edge appears in the dependency's "Clears" section; the check found GS-28's Clears missing the three fix plans and added them, and gave GS-28a to GS-28c their own Clears. The epic's plan table, wave table, and edge list now include the three fix plans (GS-29 is wave 21).

Removal inventory: re-grepped every removed name across `crates`, `ts-packages`, `vscode-sync-experiment`, `q2-preview-spa`, `hub-client/src`, and `docs`. No production hits remain. The hits that remain are negative tests (`fixtures.test.ts` asserts `retiredByOther` is gone; `mirror-reconcile.test.ts` asserts the old function names are absent), `retire.bin` (the one golden that keeps the ignored `retired` map), `plan_repair_attached` (a different, current function), and `admin/classify.rs` (the unrelated `classify`).

Checklist reconciliation: every plan says `status: done`. Open boxes remain in five plans, and each plan now says why in its own "Closeout reconciliation" paragraph (GS-28a already lists its open item under "Deferred to the owner"). Two of them are real gaps, not owner steps: GS-13c-2b has no test for the revert-equals-disk case or the stash-pop path, and GS-14 stopped at its cut line, so seven decision-level items have no test. Cut lines: GS-14 cut after the V3 path; GS-12a and GS-23a report no cut; the other plans with a cut line have every box checked, so nothing fell on the cut.

Repros folder deleted. Hits fixed: the epic (2), spike 2 (2), and seven plans, which now mark the path "(deleted at the closeout; in git history)". Three plan front matters still list the deleted files under `files:`; they stay as the historical record.

Gate evidence: `npm run typecheck` in `vscode-sync-experiment` is clean. `npx vitest run` gave 772 passed, 1 skipped, 1 todo, 3 failed. The three failures are timeouts, not assertion failures, at a machine load average of about 112: the `wait-5s` test (15 s limit), and generated seeds 22 and 29 (180 s limit). Seed 29 passed when rerun alone; the `wait-5s` test and seed 22 timed out again under the same load. This closeout changes no code, so rerun those two on a quiet machine before the push.

Open items carried forward:

- **Dirty-buffer facts (spike 3).** GS-28 did not repeat them on Linux or Windows. The Windows save-order measurement ran on macOS and Windows (save event first, 20 of 20 on both), but the refused-save and Revert File checks remain unrun, as does whether VS Code's git extension rewrites `.git/index` on `status`.
- **Discard marker over live sync.** GS-17b (headless follower, `discard-relay`), GS-25a (the marker reached both open browser guests in all four discard variants), and GS-25c (real hub plus clone peer) all received it. The design note's fallback was not needed.
- **Record-write cost.** GS-12c measured 5 ms at 1,000 files and 62 ms at 15,000 files. The Windows timings were not taken.

## Clears

Nothing: this is the last plan.
