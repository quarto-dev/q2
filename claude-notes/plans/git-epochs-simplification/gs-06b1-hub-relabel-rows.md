---
title: 'GS-6b-1: Hub: relabel rows 3 and 4 (R4, decision N), the attachment generation after a relabel, and the sync before a row 3 relabel'
date: 2026-12-01
description: Gives the hub the contract's row 3 and row 4 relabel rules, so a commit made inside the sync interval keeps its edit in the document, a clean row 4 file arrives when another document is canonical at the new blob, a reset --mixed never joins over uncommitted text, and the attachment takes the generation the relabel registered (plan_relabel).
status: done
depends-on: [gs-6a4]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-6b1"
files: ["crates/quarto-hub/tests/integration/git_epochs.rs", "crates/quarto-git-epochs/src/controller.rs"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-6a-4](gs-06a4-hub-no-usable-baseline.md) · **Branch:** `gs/6b1-hub-relabel-rows`. **Split from the earlier GS-6b**
(decision AH): line endings, the absent-disk rule, and the sparse-checkout round trip are
[GS-6b-2](gs-06b2-hub-line-endings-absent-disk.md).

## Goal

Finish the hub's side of [the contract's table](../../designs/git-epoch-registry-contract.md#the-table) for rows 3 and
4: the row 4 arrival rule of decision N, the hub effects of the relabel generation rule of decision AD (the pure rule,
`plan_relabel`, is [GS-2](gs-02-rust-pure-core.md)'s), and the row 3 rule that the hub syncs a file before it relabels
it. This fixes R4. After [GS-6a-1](gs-06a1-hub-decision-wiring.md) rows 3 and 4 already share one inline relabel (no
arrival at row 4, the attachment's generation passed through unchanged); this plan changes that.

## Tests first

All in `crates/quarto-hub/tests/integration/git_epochs.rs`. Whether each test already passes after GS-6a-1 is stated,
because the decision wiring moved most of R4 there.

- **R4 (pinning test).** `git reset --soft HEAD~1` with one unsynced file; assert no new doc and no flip for the files
  the undone commit touched. It passes after GS-6a-1 (the file is row 4 and relabels), so it is a pinning test; it
  failed before the epic.
- **Decision N, dirty disk (pinning test).** `git reset --mixed HEAD~1` on a file whose parent blob already has a
  canonical document registered by another peer, with the disk holding the undone commit's text. Assert the disk text
  is **not** overwritten, the owner keeps its document, and no Join is recorded. It passes after GS-6a-1, because row 4
  relabels and never arrives there yet; it pins the `diskEqBlob`-false half of `arriveIfCanonicalElsewhere`.
- **Decision N, clean disk.** A row 4 file whose disk equals the new blob and whose blob already has another canonical
  document: make the commit with no reflog entry so `plainCommits` is false while the disk, the checkpoint, and the new
  blob agree. Use the recipe of [GS-6a-2](gs-06a2-hub-backstop-and-merge.md)'s missing-reflog test: build the repository
  with `Rig::build(.., commit = false)`, set `core.logAllRefUpdates` to false **before the first commit**, and commit by
  hand. A per-command `git -c core.logAllRefUpdates=false commit` does **not** work: once `logs/HEAD` exists git still
  appends the entry (verified on git 2.55.0), so `plainCommits` would be true and the file would take row 3, not row 4.
  Sync the edit before the commit (disk, checkpoint, and the new blob then agree). The controller detects the commit by
  the HEAD change alone: `tick` enters the pending state when `head != self.last_head`
  (`crates/quarto-git-epochs/src/controller.rs` near lines 307 to 311), whatever the reflog says, so no `git add` is
  needed and `Rig::settle` runs the decision, whose `reflog` is `None`. Assert that the status accessor reports
  `pending` after the commit and before the first tick, and, after `settle`, that the row log (GS-6a-1) has `a.qmd: 4`
  (a `plain_commits(None)` of false is what makes it row 4 and not row 3). Then assert that the owner **arrives** at the
  canonical document (the pointer flips, `joined` or the attach event) instead of relabeling. **Fails** after GS-6a-1,
  which always relabels at row 4.
- **The relabel's own document does not count as "registered at the new blob".** `plan_relabel` gives the relabeled
  document `max + 1` only when a **different** document is registered at `(path, new_blob)`; the relabeled document
  itself already holds that key when a relabel repeats (a decision re-run after the first relabel's registry write
  landed but before the attachment updated, or a `git switch` back to a blob the document already holds). Test it: the
  document registered at `(path, newBlob)` is the relabeled one, and the relabel keeps its generation instead of
  taking `max + 1`. **Fails** if the check does not exclude the document itself (the generation would jump on every
  repeat).
- **Row 3 syncs before it relabels** (contract, [the table](../../designs/git-epoch-registry-contract.md#the-table)):
  edit `a.qmd` on disk and commit it within the hub's 5 s interval, before any sync has merged the edit. After the
  decision the document holds the edit, and the ordering log `GitTestHooks.events` shows the file's `sync:<path>`
  entry (pushed by GS-6a-2's `sync_in_decision` helper) **before** the `registry` entry that relabels it. Also assert the document text before the decision lacks
  the edit and after has it. Concrete texts: `a.qmd` is committed as `# A\n\nbase\n` (blob B0) and synced; the test writes
  `# A\n\nbase\n\nedit\n` to the disk and commits it (blob B1) before any sync. After `settle`, assert the document
  text is `# A\n\nbase\n\nedit\n`. Then `git switch -q --detach HEAD~1` (the disk becomes `# A\n\nbase\n`) and `git switch -q
  main`, with a `settle` after each switch, and assert that the disk text and the document text are both still
  `# A\n\nbase\n\nedit\n`: with the relabel before the sync, the document registered at B1 holds the older text `# A\n\nbase\n`,
  and the switch back joins it and writes that older text over the disk. **Fails** after GS-6a-1: the relabel runs first
  and ordinary sync merges the edit later.
- **The attachment's generation after a relabel (decision AD, hub effect).** Relabel the owner's document to a blob
  where another document is already established (the squash case), so it registers at `max + 1` (`plan_relabel`'s
  `generation`). Then a foreign peer deletes that key (`regdoc::apply_in`, as the V2 repro does) and the existing repair
  in `reevaluate` puts it back: assert it is registered again at the generation the relabel registered, not at the one
  the hub recorded at startup. A second case: a row 6 document, relabeled at a commit, gets its first generation
  (`max + 1`). **Fails** after GS-6a-1, which passes the entry's old generation to `relabeled` (and `None` for a row 6
  document).
- **Scenarios**, with `"peers": ["hub"]`: `reset-soft.json` and `reset-mixed.json`, each with the `sync` steps after
  every `write` that an expectation depends on and `expect.rows` per step. They pass after GS-6a-1 for the row 4
  steps; the squash and clean-arrival steps are covered by the tests above.

## Checklist

- [x] Tests first, as above; see the failing ones fail and label the pinning ones.
- [x] Row 3: for each row 3 file the decision first merges it through `sync_in_decision` (GS-6a-2: the ungated sync
  under the `ss_mutex` guard, which pushes `sync:<path>`), and then relabels. Row 4 does not sync first (its disk equals
  the checkpoint by definition).
- [x] Rows 3 and 4 follow the contract: `plan_relabel(&view, path, old_blob, new_blob, doc)` (GS-2) replaces the
  inline `plan_move_forward` call, its `ops` join `reg_ops`, and `relabeled(path, new_blob, plan.generation)` (GS-6a-1)
  sets the attachment's blob and generation together. The "generations" bookkeeping needs no other site: the attachment
  is the only record. Arrive instead of relabeling only when `DecideOutput.arrive_if_canonical_elsewhere` is true and
  another document is canonical at the new blob (`registry::canonical(&view, path, new_blob)` names a document other than
  `c.cur`): that file takes the row 5 arrival path (`arrive_one`, then `attach`).
- [x] Gate: `cargo clippy -p quarto-hub -p quarto-git-epochs --all-targets -- -D warnings` and
  `cargo nextest run -p quarto-hub -p quarto-git-epochs`, plus the Windows cross-check.

## Out of scope

The pure relabel rule (GS-2); line endings, the absent-disk rule, and sparse checkout (GS-6b-2); re-evaluation
(GS-7); the status route shape (GS-8); the discard message (GS-10); deleting the old code (GS-22).

## Notes from the run

- Tests first: 7 tests added to `crates/quarto-hub/tests/integration/git_epochs.rs`. Before the change three failed for
  the expected reasons (row 3 did not sync first, the attachment kept the old generation, row 4 never arrived); the
  pinning tests (`reset_soft_relabels_and_makes_no_new_doc`, `reset_mixed_over_a_canonical_elsewhere_keeps_the_dirty_disk`,
  `a_repeated_relabel_keeps_the_generation`, `a_row_6_document_gets_a_generation_at_its_first_commit`) passed already.
- Implementation (`crates/quarto-hub/src/git_epochs.rs`): the relabel arm calls `plan_relabel` and passes its generation to
  the attachment; row 3 merges through `sync_in_decision` first (a failed merge skips the relabel, so the file is decided
  again); `Cand::arrives_in(&view)` sends row 4 with `arrive_if_canonical_elsewhere` and another canonical document to
  `arrive_one`, and the prefetch of canonical documents uses it too.
- Scenarios `reset-soft.json` and `reset-mixed.json` added (`peers: ["hub"]`): commit (row 3), then reset (row 4). The Rust
  interpreter and the TS vitest suite (20 files, 513 passed) both pass.
- Gate: clippy and `cargo nextest run -p quarto-hub -p quarto-git-epochs` (697 passed). The Windows cross-check could not run:
  `aws-lc-sys` compiles C for the target and fails from macOS; a Windows user can run the native clippy command.
- End to end: the hub is exercised through the real `HubContext` over real git repositories in the integration tests; no
  separate binary run (the change has no CLI surface).
- Decided: a row 3 merge failure skips the relabel for that file (decided again later) rather than relabeling an unmerged file.

## Clears

[GS-6b-2](gs-06b2-hub-line-endings-absent-disk.md) can start.
