---
title: 'Git epochs: simplify the decision model before the push'
date: 2026-11-30
description: 'Replaces the batch commit-or-checkout verdict with a per-file decision from three equalities, removes the retire step and the retired set, and lists the two scope decisions that decide how much of the TypeScript twin stays.'
status: draft  # written from a read-only design review on 2026-11-30; Phase 1 waits for decision A, Phase 2 for decisions B and C
---

**Branch:** `feature/git-epochs` (worktree `workspace-6`), not pushed. Work on a topic branch cut from it.
**Follows:** [the git epochs epic](2026-11-18-git-epochs-epic.md) (all plans done) and
[the registry contract](../designs/git-epoch-registry-contract.md), which this plan amends.
**No braid strand:** this is plan work on an unpushed epic.

## Overview

A design review of the finished epic (2026-11-30, read-only: plans, design notes, the Rust crate, the hub module, the
swap coordinator, and the extension's clone engine) found the core sound and three sources of avoidable complexity:

1. **The system infers the cause of a change (git or the user) instead of reading the state.** `classify` returns one
   verdict for a whole batch, and the trigger for a rewrite with an unchanged blob is the reflog. That needs the held
   set and the reflog-subject rules, and it still misses `git restore`, `git checkout -- file`, and `git stash pop`.
2. **A peer that is not the owner can make a global registry decision.** Arrival step 2b (`reset --hard`, `git stash`)
   retires the shared doc for everyone. It alone needs the grow-only `retired` map, the retired-aware repair rule, the
   `stay-live` action, and the extension's superseded set, and it causes the accepted gap "peers stay split after a
   reset".
3. **The git logic exists twice** (Rust and TypeScript) because the extension can be a disk peer with git: clone mode,
   and a git clone that originates a project.

Phase 1 fixes items 1 and 2 and applies whatever the scope decisions say. Phase 2 addresses item 3 and depends on
decisions B and C.

What stays as it is: the blob id as the version key, the owner-written pointer, the follower swap module
(`ts-packages/quarto-git-epochs/src/swap.ts`), the gate on git's lock and state markers, the quiet window, the flat
`entries` map with generations, and the shared-fixture approach.

## Decisions for Gordon

Each has a recommendation. Nothing in the checklist starts before the decision it names.

| Id | Question | Recommendation |
|---|---|---|
| A | When the **owner** discards uncommitted changes without changing a blob (`reset --hard`, `git stash`, `git restore`, `git checkout -- file`), is that an ordinary edit to the live doc, or a new doc? | An ordinary edit. The owner's working tree is the truth for followers, the revert is usually small, and the doc's history keeps the discarded text. The cost: the revert is attributed to the hub actor, which the epic called noise. The alternative keeps a fresh doc and a flip for the owner only, with no shared `retired` state |
| B | Does the extension need git logic at all? That is clone mode (G21) plus origination from a git clone (G24 with `repo` and `owner`). | Gordon decides; this is product scope. Keeping it keeps the sidecar and the twin. Dropping it leaves mirror mode, editor-only mode, plain-folder origination, and a hub-local registry, and removes the TypeScript classifier, arrival, startup, registry, and most of the probe |
| C | If B keeps the extension's git logic: does the extension run the probe and controller in TypeScript, or read them from a `q2` subprocess? | Keep TypeScript unless drift shows up. A subprocess removes about 500 lines and their tests but adds a hidden subcommand, a line protocol, and process handling on Windows, which already cost a fix plan (GE-16a) |

A note on B, because it is not obvious from the plans. In clone mode a working tree is both a git checkout and a live
mirror of a shared doc, so collaborators' uncommitted edits land as dirty changes in every clone. Git then refuses a
pull that touches those files until the user discards them, and discarding is the step 2b case. Phase 1 makes that
discard local (the peer detaches), which removes the global effect but not the tension.

## Phase 1 design: one per-file decision

Replace `classify` (a batch verdict) and arrival step 2b with one pure function per changed file. Inputs are three
equalities and one flag, all already computed by both disk peers:

- `blobChanged`: the HEAD blob id of the path differs from the one at the last decision.
- `diskEqDoc`: disk content equals the attached doc's content (CRLF-normalized text, or a byte hash).
- `diskEqBlob`: disk content equals the HEAD blob's content.
- `plainCommits`: the reflog span since the last decision is non-empty and holds only `commit`, `commit (amend)`, or
  `commit (initial)` entries. Without a reflog it is false.

| Row | `blobChanged` | `diskEqDoc` | `diskEqBlob` | Action |
|---|---|---|---|---|
| 1 | no | yes | any | Nothing |
| 2 | yes | yes | any | Relabel: move the doc forward to the new blob, unless another doc is already canonical there, in which case arrive |
| 3 | no | no | no | Ordinary sync (an author edit) |
| 4 | no | no | yes | The file became clean. Owner: ordinary sync (decision A). Clone peer: detach this peer's file; no registry write |
| 5 | yes | no | any, with `plainCommits` | Relabel, then ordinary sync (the author saved and committed inside the sync window) |
| 6 | yes | no | yes | Arrive (today's steps 1, 3, and 4) |
| 7 | yes | no | no | Today's step 5: the owner seeds an unregistered doc; a clone peer detaches and asks |

What this changes in behavior:

- A checkout batch no longer drags an unrelated file into arrival. Row 2 relabels a file whose doc already holds the
  new blob's content, where today a checkout verdict sends it through arrival and can flip the pointer.
- `git restore`, `git checkout -- file`, and `git stash pop` are handled: they land in rows 3 and 4 like any other
  change with an unchanged blob. They leave the "Known gaps" list.
- A reset or stash by one peer no longer retires a doc for the others. "Peers stay split after a reset" leaves the
  gaps list.
- Row 4 for a clone peer is found from a watcher event, with no reflog entry needed.

What it removes:

- `retired` from the sidecar, `plan_retire`, the retired checks in `canonical` and `plan_repair`, and the retired
  golden documents. The sidecar stays at `version: 1`, because nothing has been pushed.
- Arrival step 2b and the actions `retire-create-flip` and `stay-live`, the inputs `retiredByOther`, and the
  `discarded` field of the status route.
- The controller's held set and its `disk_differs_from_synced` option. While a decision is pending the gate is closed,
  so nothing syncs anyway; the held set existed only to feed unchanged-blob files to the batch verdict.
- The extension's superseded set and the `resets` list of `PointerBatch`.
- The event names `reset` and `retired`.

What it keeps on purpose:

- The stat of `logs/HEAD` in `check()`. It remains the cheap signal that HEAD may have moved; a wake-up with no blob
  change now produces no decision.
- The 500 ms mtime skip, because git still releases `index.lock` just before HEAD moves.
- Colocated jj behavior (the gate, and row 7 for every changed file).

## Checklist

### Phase 0: decisions

- [ ] Gordon answers A, B, and C. Record the answers in this file and set `status: approved`.

### Phase 1: per-file decision, no retire (after decision A)

Tests first, in the shared fixtures, then Rust, then TypeScript, then the consumers. Gate Rust tasks on
`cargo clippy -p <crate> --all-targets -- -D warnings` and `cargo nextest run -p <crate>`; gate TypeScript tasks on the
package's vitest suite and `npm run typecheck`.

- [ ] Amend the contract (`claude-notes/designs/git-epoch-registry-contract.md`): replace "Classifier" and arrival step
  2 with the table above; remove `retired`, the retire operation, and the retired clauses of repair and canonical
  selection; update the event vocabulary and the status route shape. Update the overview note to match.
- [ ] Fixtures (`ts-packages/quarto-git-epochs/fixtures/`): add `decision-tables/decide.json` with one row per table
  row and per peer, plus the jj and `ReadOnly` variants; delete `classify.json`; remove the 2a, 2b, `stay-live`, and
  `retiredByOther` rows from `arrival.json` and the retire rows from `registry.json`; drop `reset` and `retired` from
  `vocabulary.json`; regenerate the golden documents with `scripts/make-golden.mjs`.
- [ ] Scenarios: change the expectations in `reset-hard.json` and `stash-and-pop.json`; add `restore.json` and
  `checkout-file.json`. Run them and see them fail for the right reason.
- [ ] Rust crate `quarto-git-epochs`: add `decide`; delete `classify`; simplify `arrive`, `registry`, and
  `registry/doc`; remove the held set from `controller`; update `vocabulary`.
- [ ] Hub (`crates/quarto-hub/src/git_epochs.rs`): `switch` calls `decide` per candidate instead of one `classify`;
  remove the retire branch of `arrive_one`, the `retired_by_other` computation, and the retired check in
  `reevaluate`; drop `discarded` from `DecisionRecord` and the status route. Update
  `crates/quarto-hub/tests/integration/git_epochs.rs` and `crates/quarto-preview/tests/integration/git_status.rs`.
- [ ] TypeScript package: the same changes in `classify.ts` (deleted), `arrival.ts`, `registry.ts`, `controller.ts`,
  and `vocabulary.ts`, with a new `decide.ts`.
- [ ] Extension (`vscode-sync-experiment/src/core/clone/`): `clone-sync.ts` uses `decide`; row 4 detaches; remove the
  superseded set, the retire branch of `enact`, `resets` from `pointer-writer.ts`, and the retire call in
  `registry-client.ts`. Update `headless/owner.ts` and `origination/originate.ts` where they read `retired`.
- [ ] Web clients: remove the `discarded` handling from `ts-packages/preview-runtime/src/gitStatus.ts` and the
  notice text that reports it, if nothing else uses it.
- [ ] Docs: update "Known gaps" in `docs/guides/projects/sharing-git-projects.qmd` and the extension README; then
  `cargo xtask build-agents-docs`.
- [ ] End to end through the real binary, recorded here: `q2 preview --git track --ui editor --allow-edit` on a temp
  repo with one browser; run `git stash`, `git stash pop`, `git restore`, a commit, a `git switch`, and a switch
  back; inspect `/api/preview/git-status` and the doc text after each.
- [ ] Rebuild the embedded artifacts the change reaches: `cargo xtask build-hub-mcp-bundle`,
  `cargo xtask build-hub-client-embed`, the preview SPA chain, then `cargo build --bin q2`.
- [ ] `cargo xtask lint`, and `q2 render --strict` on every note this plan changes.

### Phase 2: the twin (after decisions B and C)

Exactly one of the two lists applies.

**If B drops the extension's git logic:**

- [ ] Remove clone mode (`src/core/clone/`, the attach offer in Join, the detached status item) and the `repo` and
  `owner` writes from origination; a git clone originates a plain project.
- [ ] Remove `classify`, `decide`, `arrival`, `startup`, `registry`, and the non-marker parts of `probe` and
  `controller` from the TypeScript package. Keep the marker probe that editor-only mode uses, the swap module, the
  notices, and the moved message.
- [ ] Move the hub's registry from the sidecar doc to hub memory; remove the `epochs`, `owner`, and `repo` index keys
  and return the index schema to version 3. Remove generations, repair, and the sidecar-creation race handling.
- [ ] Remove the cross-client scenarios, demo stories, and fixtures that exercise clone mode; keep the hub and
  follower ones.
- [ ] Update the contract, the overview, the docs page, and the extension README.

**If B keeps it:**

- [ ] Apply decision C. If the answer is the subprocess: add a hidden `q2` subcommand that runs the probe and
  controller for a directory and writes gate states and decisions as JSON lines, reading activity notes on stdin and
  exiting when stdin closes; replace `probe.ts` and `controller.ts` with a client for it; reuse the spawn and
  teardown code of the Join command.
- [ ] If the answer is TypeScript: no change beyond Phase 1.

### Closeout

- [ ] Recommend to Gordon, and run only if he agrees: `cargo nextest run --workspace` and `cargo xtask verify`, with
  the pass and skip counts compared against a baseline measured on `main` that day.
- [ ] Re-read this checklist against what landed, correct the marks, set `status: done`, and commit.
- [ ] Update `claude-notes/plans/git-epochs/pr-summary.md` for the changed gaps and surface.

## Considered and not proposed

**Deterministic doc ids.** Deriving the doc id from the project, the path, and the blob id, with a deterministic first
change seeded from the blob, would remove the registry entirely. A commit would then start a new doc, which breaks "a
commit disturbs nobody" (D1) and resets attribution at every commit. Keeping the doc across a commit needs an alias
from the new blob to the old doc, and that alias map is a registry again.

## Risks

- **Row 4 cannot tell `git checkout -- file` from an author who undoes every change by hand.** For the owner both are
  an ordinary edit, so nothing depends on the difference. A clone peer detaches in both cases, which is safe.
- **Decision A makes an owner's discard visible as an edit.** A collaborator typing inside the reverted region at that
  moment keeps their keystrokes, placed as any concurrent delete places them.
- **Per-file decisions change the hub e2e expectations** (GE-13, GE-14, the demo stories). Expect to update notices
  and decision records, not only unit fixtures.
- **Windows.** Phase 1 touches code the three Windows runs covered. Rerun the run A and run B items it changes before
  the push; that step needs Gordon's machine.
