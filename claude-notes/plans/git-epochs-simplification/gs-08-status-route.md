---
title: 'GS-8: Status route shape: row and arrival instead of step and discarded count'
date: 2026-12-01
description: Changes the hub's decision record and the /api/preview/git-status route to report the decision row, an arrival case, and the discarded kind, and updates every reader of the route so the TypeScript typechecks stay green.
status: done
depends-on: [gs-6b2]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-8"
files: ["crates/quarto-preview/tests/integration/git_status.rs", "crates/quarto-hub/tests/integration/git_epochs.rs", "crates/quarto-hub/src/git_epochs.rs", "q2-preview-spa/e2e/helpers/editor.ts", "vscode-sync-experiment/demo/src/observer.ts", "vscode-sync-experiment/demo/tests/unit/observer.test.ts", "vscode-sync-experiment/e2e/tests/cross-client/hub-demo.e2e.ts", "vscode-sync-experiment/demo/stories/hub.ts", "q2-preview-spa/e2e/embed-git-epochs.spec.ts", "ts-packages/preview-runtime/src/gitStatus.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-6b-2](gs-06b2-hub-line-endings-absent-disk.md) ·
**Branch:** `gs/8-status-route`.

## Goal

Decision D: each decision in the route's `decisions` list carries `kind`, `time_ms`, `files`, `row` (a string), and, for an
arrival, `arrival` (`create`, `attach`, or `join`). The numeric `discarded` field and `step` go. This plan changes the
route, **every reader of it** (the types, and the two predicates that read `discarded`, so each TypeScript typecheck
that imports the route's type stays green). The rest of the e2e and demo expectations that assert the old behavior
change in [GS-25a](gs-25a-spa-e2e.md) and [GS-25b](gs-25b-vscode-demo-e2e.md).

Where the two values come from. After [GS-6a-1](gs-06a1-hub-decision-wiring.md) `switch` groups its records by
`(event, row)` and puts the row string (`"1"` to `"6"`) in `step`, and after [GS-6a-3](gs-06a3-hub-arrival-case.md) the
key is `(event, row, case)`, where `case` is `Done.case`, the `ArrivalCaseKind` that `arrival_case` returned (`None`
for rows that do not arrive). This plan renames `step` to `row`, derives `arrival` from the key's `case`, and drops
`discarded`.

**The re-evaluation record.** `switch(force)` (a sidecar change re-evaluating a registered document that lost the tie)
runs no `decide`, so it has no row, but `row` is a mandatory string. A forced re-evaluation record has **`row: "-"`**
and `arrival` set to the case `arrival_case` returned (`create`, `attach`, or `join`; `None` only while the old
`arrive` still runs the forced path, until [GS-7](gs-07-hub-reevaluation.md) migrates it). This plan keys the forced
path's records with the literal `"-"` and no longer reads `Done.step` for them, so GS-7 can delete the field without
touching the route; GS-7 states the same record.

## Tests first

Change `crates/quarto-preview/tests/integration/git_status.rs` (near lines 213 and 214, which assert that `step` is a
string and that `discarded` is present) to the new shape: a flipped decision carries `row` and `arrival`, and no record
has `step` or `discarded`. The hub has no route test of its own (`crates/quarto-hub/tests/` holds none for
`/api/preview/git-status`; the route is served from `quarto-preview`). The hub-side tests that read the record are in
`crates/quarto-hub/tests/integration/git_epochs.rs`: change the ones that read `d.step` or `rec.discarded` (near lines
619, 714, and 773; re-grep `\.step` and `\.discarded` in that file) and the status accessor test
(`the_status_accessor_reports_gate_state_and_keeps_twenty_decisions`, near line 1079) to `row` and `arrival`, and add
one assertion that a forced re-evaluation record carries `row` `"-"`. They fail first because the record still has the
old fields.

## Checklist

- [x] Tests first, as above; see them fail.
- [x] `DecisionRecord` and `GitStatus` in `crates/quarto-hub/src/git_epochs.rs` (near lines 64 and 77) carry
  `row: String` and `arrival: Option<String>`; remove `discarded` and `step`. The time field keeps its current name and
  format (it is `time_ms`, in milliseconds). A record's `row` and `arrival` tell a row 3 from a row 4 and a row 5 from a
  row 4 arrival, which the events alone cannot (both pairs record `moved-forward` and `flipped`). The decision ring
  holds one record per `(event, row, arrival)` group, so rows with no event (row 1, a non-candidate `-`) have no record
  there.
- [x] **The test-only row log stays.** [GS-6a-1](gs-06a1-hub-decision-wiring.md) added `GitTestHooks.rows` and the
  scenario interpreter's `expect.rows` assertion over it. The ring cannot carry that assertion: rows 1 and `-` produce no record, and recording one
  per file per decision would flood a 20-entry ring (every `git add` changes the index and decides every file). Keep
  the log and the interpreter as they are, and leave a comment on `GitTestHooks.rows` saying why.
- [x] Update every reader of the route so the types and the meaning survive. Re-grep before editing (the list below is
  as of 2026-12-02; put anything extra in "Notes from the run"):
  - `q2-preview-spa/e2e/helpers/editor.ts` (near line 76): the type loses `step` and `discarded` and gains `row` and
    `arrival`.
  - `vscode-sync-experiment/demo/src/observer.ts` (near lines 10, 11, and 53): the type, and the text that prints the
    discarded count.
  - `vscode-sync-experiment/demo/tests/unit/observer.test.ts` (near lines 5 and 30): the `dec()` helper builds
    `step: null, discarded: null`, and one test passes `{ discarded: 2 }`.
  - `vscode-sync-experiment/e2e/tests/cross-client/hub-demo.e2e.ts` (near line 154),
    `vscode-sync-experiment/demo/stories/hub.ts` (near line 146), and `q2-preview-spa/e2e/embed-git-epochs.spec.ts`
    (near line 227): each polls `(d.discarded ?? 0) >= 1`; change the predicate to `d.kind === 'discarded'`, which is
    what the hub records at row 2 from GS-6a-1 on.
  Their remaining behavior assertions (the `retired` and `reset` events, the stories' captions) stay for GS-25a and
  GS-25b.
- [x] `ts-packages/preview-runtime/src/gitStatus.ts` reads only `tracking` and `paused`: confirm it needs no change.
- [x] Gate: `cargo clippy -p quarto-hub -p quarto-preview --all-targets -- -D warnings`,
  `cargo nextest run -p quarto-hub -p quarto-preview`, and the typechecks of the TypeScript consumers:
  `npm run typecheck` in `vscode-sync-experiment` (it runs `tsc --noEmit`, then the same with `-p e2e` and `-p demo`,
  and `e2e` and `demo` import `q2-preview-spa/e2e/helpers/editor.ts`) and in `q2-preview-spa`, plus the demo's unit
  test for `observer.ts`.

## Out of scope

The remaining e2e and demo expectations (GS-25a and GS-25b).

## Notes from the run

- `DecisionRecord` now has `row: String` and `arrival: Option<String>`; `step` and `discarded` are gone. A record whose
  decision had no row (forced re-evaluation) is labeled `"-"`. Disk-guard fallback to row 6 still overrides the label.
- The observer narration lost its count: `retired` and `discarded` both say "The hub discarded the unsaved edits in
  `<files>`." (the count no longer exists on the route).
- `ts-packages/preview-runtime/src/gitStatus.ts` reads only `tracking` and `paused`: no change needed.
- Gate: clippy clean for quarto-hub and quarto-preview; `cargo nextest run -p quarto-hub -p quarto-preview` 995 passed,
  1 skipped; `npm run typecheck` green in `vscode-sync-experiment` and `q2-preview-spa`; demo `observer.test.ts` 6 passed.
- End to end: the route is exercised through the real HTTP server in `quarto-preview` `git_status` tests (a decision
  JSON carries `row` and `arrival`, and no `step` or `discarded`); output inspected via assertions. No browser run.
- Decided: `arrival` is carried from the record key's case; commit-verdict decisions with no row report `"-"`.

## Clears

GS-10 can start (it waits for this plan and GS-6b-2, so that the two do not rebase against each other in the hub's
decision recording; decision Z). GS-22 waits for this plan together with GS-6b-2, GS-7, and GS-10.
