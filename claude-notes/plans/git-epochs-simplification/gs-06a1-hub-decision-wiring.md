---
title: 'GS-6a-1: Hub: the attachment map and the per-file decision in switch (V1b; rows 1, 2, 5, and 6; row 5 still arrives through the old function)'
date: 2026-12-01
description: Replaces the hub's last_tracked and generations with one per-file HubAttachment map whose blob is set per applied row (decision AU), makes switch call decide once per candidate file against the checkpoint so a pending remote edit plus an unsynced disk edit survives a branch creation, adds the test-only row log with the scenario interpreter's expect.rows assertion and the forget_checkpoint seam; rows 3 and 4 keep the existing relabel until GS-6b-1, the row 2 merge and the disk-event backstop wait for GS-6a-2, and the validity check of a present checkpoint waits for GS-6a-4.
status: done
depends-on: [gs-2, gs-5, gs-19a, gs-19b]
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-6a1"
files: ["crates/quarto-hub/src/git_epochs.rs", "crates/quarto-hub/tests/integration/git_epochs.rs", "crates/quarto-preview/tests/integration/git_status.rs", "claude-notes/plans/git-epochs-simplification-repros/hub-v1b.patch", "claude-notes/plans/git-epochs-simplification-repros/hub-v1-v2.patch", "crates/quarto-hub/src/sync_state.rs", "ts-packages/quarto-git-epochs/fixtures/scenarios/reset-hard.json", "ts-packages/quarto-git-epochs/fixtures/scenarios/stash-and-pop.json"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-2](gs-02-rust-pure-core.md), [GS-5](gs-05-rust-scenario-runner.md), [GS-19a](gs-19a-participation-rust.md) (the
participation filter, so `tracked` is final, and the unfiltered `Decision.tree_paths`), [GS-19b](gs-19b-gate-triggers-rust.md)
(the index stat in `cheap_state`) · **Branch:** `gs/6a1-hub-decision-wiring`. **Split four times** (decision Q,
decision AH, decision AM, decision AS): GS-6 became GS-6a and GS-6b, GS-6a became this plan and
[GS-6a-2](gs-06a2-hub-backstop-and-merge.md), which holds the row 2 merge inside the decision, the replaced early
return, and the disk-event backstop; the swap of row 5 onto `arrival_case` is
[GS-6a-3](gs-06a3-hub-arrival-case.md), and the validity check of a present checkpoint with its tamper test is
[GS-6a-4](gs-06a4-hub-no-usable-baseline.md). [GS-6b-1](gs-06b1-hub-relabel-rows.md) and
[GS-6b-2](gs-06b2-hub-line-endings-absent-disk.md) hold the relabel rows, line endings, and the absent-disk rule.

## Goal

`crates/quarto-hub/src/git_epochs.rs` `switch` (near line 585) classifies a whole batch and then arrives. Replace that
with one `decide` call per candidate file, as [the contract's table](../../designs/git-epoch-registry-contract.md#the-table)
says. This fixes V1b. Two pieces of hub state change with it, because the decision needs a per-file notion of "the blob
at which a row was last applied" (decision AU): `last_tracked: Mutex<BTreeMap<String, String>>` and
`generations: Mutex<HashMap<String, i64>>` (`git_epochs.rs` near lines 139 and 140) become one map,
`attachments`. Rows 3 and 4 still take the existing relabel path (`plan_move_forward`, called inline in `switch`) in
this plan, so the suite stays green.

**Cut line.** The plan has two commits that can land as two sessions. Commit 1 is the attachment map with **no
behavior change** (the existing suite is the safety net). Commit 2 is the decision wiring, the row log, and the new
tests. If the session runs out between them, stop after commit 1.

## The attachment map (commit 1)

```rust
/// One synced file's attachment on the hub (decision AU). `blob` is the blob at which a row was last applied to
/// this path; a file that a decision skips or fails to handle keeps its old value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HubAttachment {
    pub doc: String,                // the document the index lists for the path
    pub blob: String,
    pub generation: Option<i64>,    // Some: this peer holds the registry key (path, blob, doc) at that generation
}
```

`GitEpochs` gets `attachments: Mutex<BTreeMap<String, HubAttachment>>` in place of the two fields, with these
methods (each takes the lock briefly and never nests with another `GitEpochs` lock):

| Method | Meaning |
|---|---|
| `fn attach(&self, path: &str, doc: &str, blob: &str, generation: Option<i64>)` | Replaces every field at once |
| `fn relabeled(&self, path: &str, blob: &str, generation: Option<i64>)` | Sets `blob` and `generation` together; no-op without an entry. This plan passes the entry's own generation; [GS-6b-1](gs-06b1-hub-relabel-rows.md) passes the generation the relabel registered |
| `fn forget(&self, path: &str)` | Removes the entry |
| `fn attachment(&self, path: &str) -> Option<HubAttachment>` and `fn attachments(&self) -> BTreeMap<String, HubAttachment>` | Reads (clones) |

Every site that touched the old fields changes as follows. Line numbers are as of 2026-12-02; re-grep before editing:

| Site | Today | After |
|---|---|---|
| `startup` (near lines 383 to 415) | `generations.insert` only when it planned a registration; `last_tracked` replaced wholesale | One `attach` per index-listed tracked file: `blob` is the HEAD blob; `generation` is `Some(g)` when the file was clean and the key was registered **or already present** (look the exact key `(path, blob, doc)` up in the view and take its generation), `None` for a dirty file |
| `apply_decision` (near lines 506 to 516) | `prev` is a clone of `last_tracked`; a quiet decision with empty `prev` adopts `tracked` | No `prev`. The quiet test reads the attachments (below); there is no adoption |
| `reevaluate` (near lines 541 to 565) | reads `last_tracked` and `generations` | Reads `attachments()` for `blob`, `doc`, and `generation`, with its logic unchanged; [GS-7](gs-07-hub-reevaluation.md) rewrites it |
| `switch`, no sidecar (near line 588) | `last_tracked` replaced wholesale | Nothing is written: a wholesale write is what decision AU removes |
| `switch`, end (near line 835) | `last_tracked` replaced wholesale, even for files a decision skipped | Per applied row only (the row rules below); then every attachment whose path is not in `tree_paths` (a file git removed) is dropped. An attachment whose path is in the tree but not in `tracked` (a file that gained an excluding attribute) is kept |
| `arrive_one` (near lines 948 and 1005) | `generations.insert(doc, generation)` | `arrive_one` returns the generation in `Done` (new field `generation: Option<i64>`, and `doc: String`, the document attached): the registered generation for a registered create and for the fork branches, the canonical entry's generation for a join or attach, `None` for an unregistered create. `switch` calls `attach` from it after the index and registry writes |

**The removal computation.** [GS-19a](gs-19a-participation-rust.md) made `removes` come from the unfiltered tree that
the decision carries (`SwitchInput.tree_paths`, from `Decision.tree_paths`). This plan keeps that and replaces its "was
tracked before" test (`prev`) with "has an attachment": the removals are the indexed files with an attachment whose path is
not in `tree_paths`. It then calls `forget` for each removed path (and only for those: a file that gained an excluding
attribute is still in the tree, keeps its attachment, and is simply not a candidate, so a later removal by git still
unlists it; the first test below pins this). The hub keeps no tree set of its own. A
file git adds is a tracked path with no attachment, so `blobChanged` is true for it.

**Commit 1 keeps the three wholesale writes** (the quiet adoption, the no-sidecar return, and the end of `switch`)
through a temporary helper `fn adopt_tracked(&self, tracked: &BTreeMap<String, String>)`, which replaces every
attachment's blob from `tracked` and keeps its `doc` and `generation`, so commit 1 changes no behavior. Commit 2
deletes the helper and its three call sites, which is the AU fix; the rows of the table that read "nothing is written"
and "per applied row only" describe the state after commit 2.

The old early return in `apply_decision` ("a decision with no reflog entry and no blob change", near line 507) stays
in this plan and is computed from the map: with a reflog, `entries.is_empty()`; without one, no tracked path whose
attachment is missing or whose attachment's `blob` differs. [GS-6a-2](gs-06a2-hub-backstop-and-merge.md) replaces it.

## Tests first (commit 2)

All in `crates/quarto-hub/tests/integration/git_epochs.rs` (the interpreter module is GS-5's `scenario.rs`). Add
`todo!()` stubs first for the functions the new tests call, so the crate's single `integration` binary compiles and each
test fails by assertion or panic.

- **V1b.** Port `git-epochs-simplification-repros/hub-v1b.patch` (deleted at the closeout; in git history) by hand (both tests; the second is a guard that
  passes today). The patch appends at the end of the file with three lines of context, so it applies cleanly only to
  the file as it stood when it was written; earlier plans append their own tests, so do not run `git apply`. Rename the
  tests to describe behavior. The first fails with the collaborator's or the user's edit missing. (Take only
  `hub-v1b.patch` here; `hub-v1-v2.patch` belongs to GS-7.)
- **Row 2 for `git stash` and `reset --hard`:** the owner's document stays the same document and a `discarded`
  decision is recorded. The deletion reaches the document text at the next sync (the next 5 s tick); GS-6a-2 moves that
  merge into the decision. Today the retire path creates a new document, so both fail.
- **A file with no checkpoint (decision AK):** a file that was never synced when `git switch` runs has no usable
  baseline, so it is decided as row 5 when the disk equals the blob and as row 6 otherwise, and it gets a document at
  row 5 or 6 instead of being skipped. The precondition needs a seam: `Rig::build` runs `sync_all`, and so does every
  `HubContext::new` (`context.rs` near line 463, "Perform initial sync on startup"), which writes a checkpoint for any
  readable file, so editing `sync-state.json` between a stop and a start cannot leave a file without one (that edit
  works for GS-6a-4's tamper test, which keeps the content hash). Add the test seam
  `GitTestHooks.forget_checkpoint: Mutex<Vec<String>>` (relative paths): at the start of `switch`, where the checkpoint
  snapshot is read (near line 610), each listed path's document has its checkpoint removed with
  `ss.remove_checkpoint(doc_id)` (`sync_state.rs` near line 123, keyed by the id `switch` looks up in `snapshot`, near
  line 639) and the list is drained ([GS-6a-2](gs-06a2-hub-backstop-and-merge.md) adds a second drain point at the start of `sync_all`). The test pushes `a.qmd` after a `write` and a `git switch`, runs `Rig::settle`,
  and asserts the row. Under `ReadOnly`, a row 6 document is created and left unregistered (F-31): test that too.
- **A dropped file is decided again (decision AU, F-91):** `switch` to a branch that rewrites `a.qmd` while
  `GitTestHooks.fail_read` fails the read of `a.qmd` (the decision drops the file, near lines 631 to 637). Remove the
  hook and trigger another decision (a `git add` of an unrelated new file changes the index, GS-19b). Assert that
  `a.qmd` is now **row 5** and no `discarded` is recorded. Under the old wholesale replacement it would have read as
  "blob unchanged, disk equals the blob, disk differs from the checkpoint", which is row 2, and the owner would have
  merged git's rewrite into the old document as a discard. A twin test runs an **ordinary sync** (a hub tick of the periodic sync) between the failed decision and the repeated
  one and asserts that the tick does not merge git's text into the old document (decision BF, F-131): the attachment
  keeps the old blob for a dropped file (decision AU), and ordinary sync must leave such a file alone. The guard is
  [GS-6a-2](gs-06a2-hub-backstop-and-merge.md)'s, so the twin lands here `#[ignore = "GS-6a-2: decision BF guard"]` and
  GS-6a-2 removes the attribute. A second case with `GitTestHooks.fail_attach` (a failed
  attach, near lines 861 to 867) on a file with a canonical document.
- **A file that gained a filter attribute and is later removed by git keeps its unlisting (moved here from
  [GS-19a](gs-19a-participation-rust.md), F-144).** GS-19a replaces `last_tracked` wholesale with the participating-only
  map (near line 835 today), so a file that left the participating set loses its "tracked before" record and a later
  removal is missed; the attachment map of this plan keeps the entry. Setup: `git config filter.fake.clean cat` and
  `git config filter.fake.smudge cat` in the rig's repository (no LFS needed; the filter only has to be configured for
  `check-attr` to report it), a synced `a.qmd` and `b.qmd`. Commit 1 adds `.gitattributes` with `a.qmd filter=fake`: assert
  that `a.qmd` is still listed in the index with the same document and that `b.qmd` is untouched (the file left the
  participating set, but it is still in the tree). Commit 2 is `git rm a.qmd`: after the decision, assert that
  `ctx.index().get_file("a.qmd")` is `None` and that the document is still in the registry. **Fails first** because
  commit 1's `adopt_tracked` helper and the old wholesale writes drop the attachment of a file that left `tracked`; it
  passes once commit 2 deletes the helper and the removal reads `tree_paths`. (The first-appearance case, a file that
  carried the attribute when it was first added, has no attachment and is not unlisted when git removes it; GS-19a
  keeps that case.)
- **The row log (review 2026-12-02, F-70).** `GitTestHooks` (near line 90) gains
  `rows: Mutex<Vec<Vec<(String, String)>>>`: one group per non-forced decision in which at least one candidate ran, a
  group being `(path, row)` for **every participating file** of that decision, the row spelled as `Row::as_str`
  (`"1"` to `"6"`) and `-` for a file that is not a candidate (or that the decision dropped). It is test-only and
  additive, and not part of the route. `switch` pushes the group at the end of each non-forced decision with at least
  one candidate and never clears the log: a later decision with no candidate (every `git add` changes the index and
  decides every file) pushes nothing, so it cannot overwrite the rows a step is about to assert on. Test first: V1b
  records row 1 for the edited file, a plain commit records row 3, and an untouched file records `-`.
- **The interpreter asserts `expect.rows` (F-84).** In GS-5's `scenario` module: before each step the interpreter
  clears `GitTestHooks.rows`; after the step (and its `settle` or `sync`) a step with `expect.rows` compares every
  listed `(path, row)` with the **last group** and fails with "no decision ran" when the log is empty, except that a
  step whose listed rows are all `-` passes on an empty log. Remove the comment GS-5 left. Test first:
  `runner-smoke.json` with a wrong row fails.
- **Row 5 does not reach the retire arms (F-148).** `arrive_one` builds `retired_by_other` from the sidecar's `retired`
  map and calls the old `arrive`, which can return `ReBaseline`, `RetireCreateFlip`, `StayLive`, `OrdinarySync`, or
  `DetachAndAsk` (near lines 881 to 1018); the last three set `done.event = None` and return `Some(done)`, so `switch`
  would attach with no flip. Test the mapping in the checklist item "Row 5" below: (a) a clean row 5 file whose own
  document is canonical at the new blob and equals it (the existing `switching_back_attaches_the_existing_canonical_doc`,
  near line 484, with an assertion on the attachment's `blob` and `generation`): same document, no flip, no event;
  (b) the same with the document edited so that it differs from the disk (git rewrote the disk to the blob): same
  document, the disk now holds the document's text, a `joined` record, no `retired` record and no `Retire` op in the
  sidecar; (c) a case collision (`A.qmd` beside `a.qmd`): the attachment keeps its old blob and the file is decided
  again at the next trigger. Fails first for (b): the old arm retires and creates a new document.
- **Scenarios**, with `"peers": ["hub"]`, in `fixtures/scenarios/`:
  - `switch-create.json` (new). Steps, in the shape of the existing scenario files: `git init`, config
    (`core.autocrlf false`), write `a.qmd` (`# A1`) and `b.qmd` (`# B`), `git add -A`, commit; `sync`;
    `git switch -c other`; write `a.qmd` (`# A2`); `sync`; `git commit -am other` (expect rows `a.qmd: 3`,
    `b.qmd: -`); `git switch main` (expect rows `a.qmd: 5`, `b.qmd: -`; `expect.doc` and `expect.disk` for `a.qmd` are
    `# A1`; the pointer changed, because the commit relabeled the first document away and Create made a new one).
  - The migrated `reset-hard.json` and `stash-and-pop.json` get `peers: ["hub"]` and a `sync` step after every `write`
    that an expectation depends on (a `write` of dirty text followed by `git stash` would otherwise leave the
    checkpoint at the old text and give no row 2). Each existing scenario starts with `git init`, config, a write, and
    a commit, so GS-5's interpreter runs the steps up to and including the first commit with plain git and starts the
    `HubContext` after it (an unborn repository is off).
  - Adding `peers` makes the old runners skip these three files, which drops their old `verdict` coverage until
    GS-22, and a scenario whose `peers` is only `["hub"]` is skipped by GS-4's TypeScript interpreter, which drops
    their TypeScript coverage until GS-13a adds `clone` to their `peers`; say both in the commit message.

## Checklist

- [x] Commit 1: the attachment map, as the tables above say; the existing suite (`cargo nextest run -p quarto-hub`) is
  green and unchanged.
- [x] Stubs and failing tests, as above; see them fail.
- [x] `switch` computes `blob_changed` (`attachment(path).is_none_or(|a| a.blob != blob)`), `disk_eq_synced`,
  `disk_eq_blob`, and `plain_commits` per file and calls `decide`:
  - `disk_eq_synced`: false when the file has no checkpoint (`synced_hash` is `None`), where `blob_changed` becomes
    true and `plain_commits` false (decisions H, U, and AK), so a clean file takes row 5 and a dirty one row 6 and
    nothing is merged; otherwise the raw hash equality `synced_hash == disk_hash`. The line-ending variants come in
    GS-6b-2, which swaps this for `quarto_git_epochs::baseline::disk_eq_synced`; a comment names it. A checkpoint
    counts as usable exactly when it exists; the validity check is GS-6a-4.
  - `disk_eq_blob`: `disk_is_blob(&c.disk, blob)` (`git_epochs.rs` near lines 162 to 171, no subprocess; its
    CRLF-only folding is GS-6b-2's to widen).
  - `plain_commits`: `quarto_git_epochs::decide::plain_commits(reflog.as_deref())` (GS-2), false under jj.
  - the call: `decide(&DecideInput { peer: Peer::Hub, role: Role::Owner, policy: Some(policy), .. })`; a `None`
    result is a non-candidate (`-`). The candidate test is "blob changed or disk differs from the baseline".
- [x] `SwitchInput.held` and the `held` argument go; `switch` no longer reads `held` (the baseline comparison replaces
  the content rule's held set). `Decision.held` stays on the controller until GS-22 removes it. `SwitchInput.prev` goes
  too (the attachments replace it).
- [x] Apply the row, owner only (the hub is always the owner):
  - **Row 1:** nothing (ordinary sync).
  - **Row 2:** record `discarded` (the event GS-1 added; no change message yet: GS-10). Nothing is merged here:
    GS-6a-2 merges inside the decision.
  - **Rows 3 and 4:** the existing inline relabel (`plan_move_forward` with `old = attachment.blob`, record
    `moved-forward`), then `relabeled(path, new_blob, <the entry's own generation>)`. No arrival at row 4 yet
    (GS-6b-1).
  - **Row 5:** arrival through the existing `arrive_one`, then `attach(path, done.doc, blob, done.generation)`.
    `arrive_one` stops computing `retired_by_other` and passes `false` to the old `arrive` (the sidecar's `retired` map
    no longer influences a decision; GS-22 deletes the field), which removes `StayLive` from reach. Map the remaining
    arms that were not arrivals (an interim mapping that GS-6a-3 replaces, decision CA): `ReBaseline` (the file's own document is canonical at the new blob) attaches to `cur`
    with the generation of the key `(path, blob, cur)` in the view, no flip, no event; `RetireCreateFlip` runs the
    `JoinAndWarn` arm against `cur` (write the document's text to the disk, checkpoint, no flip, event `joined`) and
    plans no `Retire` op; `OrdinarySync` (a case collision) leaves the attachment as it is; `DetachAndAsk` and
    `StayLive` return `Err` (a `debug_assert!` fires in tests), because the hub reaches them only for a jj or retired
    file. Delete the `retired_by_other` computation in this plan.
  - **Row 6, and rows 5 and 6 under jj:** a new private `GitEpochs::seed_from_disk(&self, repo: &Repo, ss: &mut
    SyncState, c: &Cand) -> Result<Done>`: create a document from the disk (`create_doc`, near line 1029), write its
    checkpoint (`self.checkpoint`), flip, leave it unregistered, event `seeded`; then `attach(path, new_doc, blob,
    None)` (the blob is **HEAD's**, so the next decision sees `blobChanged` false and the unregistered document is
    not re-created, defect V2).
- [x] Restructure `switch` so the `ss_mutex` guard (near line 756, taken only in the non-commit branch today) is taken
  once before the per-candidate loop and covers every row, because GS-6a-2 syncs row 2 files and GS-6b-1 syncs row 3
  files under it. The batch `Commit` branch (near lines 725 to 738) disappears: rows 3 and 4 run inside the same loop.
  `switch` no longer calls `classify` (near line 704); the other `Peer::Hub` use, near line 902, builds the old arrival
  input and stays until GS-6a-3. The retire and `ReBaseline` branches of `arrive_one` become unreachable and stay until
  GS-22.
- [x] The decision record: `DecisionRecord` keeps its fields in this plan (the route shape is GS-8). The `records`
  map is keyed `(event, row)`; `step` is `Some(row spelled "1" to "6")` and `discarded` is `None`, so
  `crates/quarto-preview/tests/integration/git_status.rs` (near lines 213 and 214, which assert that `step` is a string
  and `discarded` is present) stays green until GS-8 rewrites them. Only `Done.discarded` is removed here; `Done.step: &'static str` stays (the old arrival still fills it, and the record uses the row string instead) until GS-6a-3 makes it optional and GS-7 deletes it. The forced (re-evaluation) path keys its records by `Done.step`, which keeps the field read.
- [x] The row log and the interpreter's `expect.rows`, as above.
- [x] **Second cut line.** Inside commit 2, cut after the decision wiring, the row log with the interpreter's
  `expect.rows` assertion, V1b, the row 2 tests, the no-checkpoint and dropped-file tests, and the moved removal test
  are green. The three scenario files (`switch-create.json` and the migrated `reset-hard.json` and
  `stash-and-pop.json`) and the update of the old retire tests are a second session on the same branch; do not merge
  between them, because the old retire tests stay red until they are rewritten.
- [x] Update the existing hub tests that asserted retire (near the reset-hard cases): they now expect the same doc and a
  `discarded` record.
- [x] Gate: `cargo clippy -p quarto-hub --all-targets -- -D warnings` and `cargo nextest run -p quarto-hub -p
  quarto-preview` (preview is in the gate because it reads the route), plus the Windows cross-check from
  `.claude/rules/cross-platform.md`.

## Out of scope

The early return for a decision with no reflog entry and no blob change (replaced in GS-6a-2), the row 2 merge inside
the decision, and the backstop (GS-6a-2); the swap of row 5 onto `arrival_case` (GS-6a-3); the validity check of a
present checkpoint and the tamper test (GS-6a-4); the relabel rules for rows 3 and 4, `reset --soft`, and the
attachment's generation after a relabel (GS-6b-1); line endings and the absent-disk rule (GS-6b-2); re-evaluation
(GS-7); the status route shape (GS-8); the discard message (GS-10); deleting the old code (GS-22).

## Notes from the run

Two commits on `plan/gs-gs-6a1` (the helper named the branch `plan/gs-gs-6a1`): commit 1 is the attachment map with no
behavior change (552 hub tests green), commit 2 is the decision wiring, the row log, the interpreter's `expect.rows`
and the scenarios.

**Decided (left open by the plan):**

- `Done.doc` is `Option<String>` (not `String`): an `OrdinarySync` arrival attaches nothing, and `None` says so.
- The `attachment(path)` read method of the plan's table is not added: nothing reads one entry (callers use the
  `attachments()` snapshot), and an unused method fails `-D warnings`. `relabeled` is used by rows 3 and 4.
- Startup attaches only index-listed tracked files (no entry for a tracked file with no document), so a file the
  index does not list has `blobChanged` true at the first decision.
- `RetireCreateFlip` (row 5 with an edited own canonical document) runs the join arm in place: it writes the document's
  text to the disk, checkpoints, records `joined`, and flips nothing (the interim mapping GS-6a-3 replaces).
- The "decided again" tests (dropped file, failed attach) trigger the second decision with `git switch -c third`
  rather than a bare `git add`: with a reflog the controller reports `Some(vec![])` for an index-only change, and the
  early return in `apply_decision` (kept here, GS-6a-2 replaces it) treats that as quiet, so no row is logged.
- The jj commit test now syncs the edit before the commit (after a sleep past the G1 mtime skip): without a
  checkpoint at the edit the decision is row 5 and jj seeds a fresh document, where the old classifier registered
  the old one forward regardless.
- Existing tests updated to rows: the dirty-file seeded record is step `6` (was `5`), the drifted-doc join is
  step `5` (was `4`), and the jj row-5 fallback records `seeded` (was `flipped`). The old retire test
  (`reset_hard_retires_the_edited_doc_and_flips_to_a_fresh_one`) is replaced by the row 2 test.
- `ROW_GAPS` in `scenario.rs` skips the `expect.rows` of `stash-and-pop` step 10 (`git stash pop`), whose decision is
  quiet for the same reason. GS-6a-2 removes the entry. The interpreter also accepts the per-path map form of
  `expect.pointer` that the TypeScript runner uses.

**Scenarios.** `switch-create.json` is new; `reset-hard.json` and `stash-and-pop.json` gain `peers: ["hub"]` and a
`sync` after each dirty write. Their old `verdict` coverage is dropped until GS-22, and a scenario whose `peers` is
only `["hub"]` is skipped by GS-4's TypeScript interpreter, which drops their TypeScript coverage until GS-13a adds
`clone` to their `peers`.

**End to end.** The hub integration tests drive a real `HubContext` over real git repositories; no browser or
`q2` binary path is involved in this plan (the status route shape is unchanged: `step` is a row string and
`discarded` is `None`). Not run through the `q2` binary.

## Clears

[GS-6a-2](gs-06a2-hub-backstop-and-merge.md) can start.
