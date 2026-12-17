---
title: 'TeX output epic: worker protocol'
date: 2026-11-18
description: 'How three lane agents run the 73 plans of the TeX output epic unattended, with no orchestrator: claiming, working, landing on the integration branch, and the console handoff.'
---

Part of the [TeX output epic](../2026-09-23-pandoc-hybrid-latex.md). All plans: [index](index.md). This page is the **only** instruction an agent needs beyond its plan: it says how to pick a plan, branch, work, land and hand off. Read it once at the start of a session. The helper `scripts/tex-epic.py` performs the mechanical steps (its tests are `scripts/tex-epic-test.py`).

## The setup

| What | Where |
|---|---|
| Integration branch | `feature/tex-output`, checked out in **workspace-2** (`/Users/gordon/src/q2/.worktrees/workspace-2`). **Nobody edits there.** It changes only when `land --finish` fast-forwards it. |
| Lane A (crate and compile spine) | `workspace-3` |
| Lane B (front end: resolution, templates, fixups) | `workspace-4` |
| Lane C (independent and late work: CI, beamer, ConTeXt, preview, knitr, docs) | `workspace-5` |
| Plan branch | `plan/tex-<id>`, for example `plan/tex-3.2`, created by `claim` from the integration tip |
| State | git only. A plan is **done** when its file on `feature/tex-output` says `status: done`; **claimed** when its branch exists; **orphaned** when claimed but checked out in no worktree (its agent ended). |

The helper (run it with `cwd` in your lane worktree; always use workspace-2\'s copy, which is the merged one):

```bash
TEX=/Users/gordon/src/q2/.worktrees/workspace-2/scripts/tex-epic.py
python3 -I $TEX next      # RESUME <id> | CLAIM <id> | STEAL <id> | NONE <why>
python3 -I $TEX status    # every plan: done, in-progress, orphaned, ready, blocked
python3 -I $TEX claim <id> [--resume]
python3 -I $TEX land [--abort]
python3 -I $TEX check     # validates the dependency index, lanes and hot-file chains
```

**Always:** no pushes (Gordon pushes); no subagents; no handoff or status files on disk; no `git stash` (the stash stack is shared by every worktree); commits go on your plan branch only; do not touch another lane\'s worktree or branch; the only write to workspace-2 is `land --finish`.

## The session: one plan, then stop

1. **Orient.** `pwd` (you should be in your lane worktree), `git status` (no uncommitted changes to tracked files; untracked files are ignored), then `next`.
   - `RESUME <id>`: you are on an unfinished plan branch, or an orphaned one exists. `claim <id> --resume` for an orphan; continue where its commits and checklist stop. Read `git log --oneline feature/tex-output..plan/tex-<id>` first.
   - `CLAIM <id>`: the next ready plan of your lane. `STEAL <id>`: your lane has none, so take the lowest-level ready plan of another lane.
   - `NONE`: print the handoff as `IDLE` (the `NEXT` line's "waiting" list is its content) and stop.
2. **Claim.** `claim <id>`. Exit code 3 means someone claimed it first: run `next` again (at most three times).
3. **Read.** The plan file, its "Block context", the decisions it cites in the epic, and the "Done when" of each plan it depends on (`git log --oneline -30 feature/tex-output` shows what has landed). Do not re-read the whole epic.
4. **Do the plan** (rules below).
5. **Finish.** Re-read the plan and verify every `- [ ]` and `- [x]` against what was done, not against stale checkmarks; fix the wrong ones; record the end-to-end evidence the plan requires (invocation, output snippet, "inspected"); set `status: done` in the front matter; commit. This is the last commit.
6. **Land** (below), then **print the handoff** (below) and stop.

One session is one plan. At the **first compaction alert** at any point, stop working, commit what is done to the plan branch, update the plan\'s checklist, print the handoff as `PARTIAL` and stop; leave the worktree on the plan branch.

## Doing the plan

- **Tests first**, as the plan\'s Phase 1 says; run them and watch them fail for the expected reason before implementing (AGENTS.md: fix bugs test-first). Work the checklist one item at a time and check items off in the plan file as you go.
- **Gate** (each plan ends green): `cargo clippy -p <crate> --all-targets -- -D warnings` and `cargo nextest run -p <crate>` for every crate the plan touches (never pipe nextest through `tail`; capture long runs to a log in the scratchpad and read it with grep or tail), plus the Windows cross-check when the plan adds `cfg` gates or platform code (`cargo clippy -p <crate> --all-targets --target x86_64-pc-windows-msvc -- -D warnings`), `cargo xtask lint`, and `npm run build:wasm` from `hub-client/` when the plan changes wasm-shared code. Plans that touch `hub-client/` also run `npm run build:all`.
- **Block boundary.** If your plan is the last plan of its block to land (every other plan of the block says `status: done` on the integration branch, see `status`), also run `cargo xtask verify` (`--skip-hub-build --skip-hub-tests` unless the block touches hub-client or the wasm exports) before `land` (with no lock held), and report its result.
- **End to end.** For any CLI- or user-visible plan, run the real binary (`cargo run --bin q2 -- render ...`), read the output, and record it, as AGENTS.md requires. If you cannot (no browser, no TeX), say so in the plan and the handoff.
- **TeX tooling.** TinyTeX 2025 is at `~/Library/TinyTeX/bin/universal-darwin` and is **not** on `PATH`; add it for a command, never change the machine\'s TinyTeX (no `tlmgr remove`, no package installs into it for tests). `biber` in that install is broken (`usage: lipo`).
- **Hot files.** The chains below serialize plans that edit the same files; `next` and `claim` already enforce them, so you never start a plan whose hot-file predecessor is unmerged. Edit only the files your plan owns; a plan that needs a change in another plan\'s area records the need in its own plan (checklist item or "Open" note) rather than editing ahead.
- **Snapshots.** Report added, modified and removed `.snap` files with counts and a summary in the commit message and the handoff, and flag surprises.
- **Conventions.** American spelling; plans and notes are qmd (escape an apostrophe after a code span, no indented code blocks), and you check any note you changed with `q2 render --strict <file>` (only your files, one call; the `q2` on `PATH`, not `cargo run`). Do not open braid strands for in-plan work; a bug or follow-up that lies outside every plan gets one strand (`braid create`; the `/braid` skill has the syntax), named in the handoff.
- **hub-client changelog.** The two-commit rule needs a stable hash: commit the changelog entry **after** your pre-gate rebase onto the integration tip (hashes are final from then on), before `land`. If `land` has to rebase again and the hashes change, it exits 6 with `fix the hashes`: correct them, commit, run `land` again.
- **Docs and embeds.** A plan that changes `docs/` runs `cargo xtask build-agents-docs` (never commit `agents-docs-dist/`). A plan that changes Rust compiled into the preview or the MCP launcher follows AGENTS.md\'s rebuild chains only when it needs to run those surfaces.
- **The crate (plans 5.1 to 5.6).** The crate lives in its own repository, the checkout `/Users/gordon/src/tinytex-rs` (linked as `external-sources/tinytex-rs`). Only lane A touches it, and plans 5.1 to 5.5 run in series, so there is no lock. Before editing, check the branch and that `git status` is clean. Work on a branch `plan/tex-<id>` in that repository, run its gate there, and when the plan is done fast-forward that repository\'s default branch locally. **Do not push it and do not create the remote tag.** Anything a plan says needs a push, remote CI, repository visibility or Gordon\'s access goes in a section `## Deferred to Gordon` at the end of the plan file (what, why, the exact command), and the plan still counts as done; the handoff lists it. The q2-side checklist and `status: done` land in q2 through the normal `land`. Plan 6.5a pins the crate by a path dependency or `[patch]` until Gordon pushes the tag; never commit a path that exists only on this machine without recording the swap in `## Deferred to Gordon`.

## Landing

Landing replaces a plan\'s commits on the integration branch as a straight line: no merge commits.

Landing is optimistic, like `git push`: you gate first, then `land` checks in one call, in seconds, whether anything came in. The land lock is held only inside that call, never across your gate, so nobody waits for anybody's gate and there is no lock to go stale.

1. **Gate on a current base.** Before your final gate run `git rebase feature/tex-output` (a conflict is step 3). Run the plan's gate, and the block-boundary verify if it applies, on that tree, with no lock held. Commit the hub-client changelog entry now, after this rebase, so that its hashes are final.
2. **`land`** does everything else in one call:
   - nothing came in since your base: it fast-forwards workspace-2, detaches your worktree at the new tip and deletes your branch. Your gate already ran on exactly this tree. Exit 0, `LANDED`.
   - commits came in that cannot affect your gate (notes only, or crates that are neither dependencies nor dependents of the crates you touched, by `cargo metadata`; any path the helper does not recognize counts as affecting): it rebases, fast-forwards and prints `LANDED`. Exit 0.
   - commits came in that touch crates your gate covers: it rebases your branch, releases the lock, lists the commits and the affected crates, and exits **6** (`RETRY`). Rerun the gate for those crates (clippy and nextest, and their dependents when the incoming change is in a dependency), plus the block-boundary verify if the incoming commits changed anything it covers. Then run `land` again. The second call lands at once if nothing else came in, and otherwise classifies again. Three exits of 6 in a row for the same plan is a blocker.
   - the rebase changed this plan's hub-client commit hashes but cannot affect the gate: exit 6 with `fix the hashes`; correct the hashes in `hub-client/changelog.md`, commit, run `land` again. No gate rerun.
3. A rebase conflict exits 5, with the lock released. Resolve it by reading both plans and keeping both intents; `git rebase --continue`; **rerun the gate**; run `land` again. A conflict you cannot resolve from the two plans is a blocker (`land --abort`).
4. If `land` exits 3 the lock stayed held for two minutes (the helper waits that long itself, and reclaims a lease older than five minutes or held by a dead process): run `land` once more; a second exit 3 is a blocker. If anything is red, fix it and rerun; a red gate you did not cause is attributed from the plans' dependency order (which plan touched which crate), not by bisecting blindly; three attempts at the same failure is a blocker. A full-workspace nextest is for attributing a failure, not a landing requirement.

## The handoff

When the session ends, **print** this to the console, at most 30 lines, in this shape. Do not write it to disk. The first three lines are the lede: they say what happened, what Gordon must do, and what comes next, so a reader can stop after them. Everything below the rule is evidence. Leave a blank line between the groups, as shown.

Status is one of `LANDED` (the plan is on the integration branch), `PARTIAL` (stopped early, still on the plan branch), `BLOCKED` (an implementation blocker or a step that needs Gordon) or `IDLE` (`next` returned `NONE`, so nothing was claimed; the `NEXT` line says what is waiting on what). `IDLE` is not a blocker: `ASK` is `nothing`.

```text
HANDOFF  lane B · workspace-4 · plan 3.2 · LANDED | PARTIAL | BLOCKED | IDLE

ASK:   nothing | <the blocker, decision or Gordon-only step (push, tag, access), and what unblocks it>
NEXT:  this lane: <next plan> ; ready elsewhere: <ids> ; waiting: <ids>

---

Branch:    plan/tex-3.2 landed on feature/tex-output at <sha> (N commits) | still on plan/tex-3.2 at <sha> | none claimed
Gates:     clippy ok, nextest ok (<crates>); windows cross-check ok | n.a.; lint ok; block verify ok | n.a.
E2E:       <invocation> -> <what was inspected>
Snapshots: none | <n> added, <n> modified (<summary>)

Decided:   <choices you made that the plan left open, one line each>
Deferred:  see ASK | none
Watch:     <surprises, hot files, anything the next agent must know>
```

Anything in `## Deferred to Gordon` in the plan file goes in `ASK` too, since those steps are Gordon's actions. Put a `Watch` item in `ASK` as well when it is a warning Gordon must see, such as a hot-file or ordering problem for the next agent.

## Running unattended

Decide everything the plan and the epic leave open yourself, record each choice in the plan\'s Details and in the handoff, and keep going. **Stop only** for these:

- **A serious design problem** (the plan contradicts a settled decision `D<n>`, two plans conflict, or a choice with user-visible consequences is not settled anywhere): use `AskUserQuestion` and **wait** for the answer; never proceed on a timeout.
- **An implementation blocker**: a dependency recorded as done that is not; an environment failure you cannot work around; a gate that stays red after three attempts at the same failure; a conflict you cannot resolve; the land lock held through two `land` calls; a step that needs Gordon\'s action (a push, access, credentials, a human step). Commit your work to the plan branch, set `status: blocked  # <reason>` only if the plan cannot proceed, **stay on the plan branch** (that keeps other lanes from resuming it), print the handoff as `BLOCKED`, and stop.

Everything else is not a reason to stop: do not ask for confirmation to commit, to run tests or to continue.

## Lanes and hot-file chains

Lane assignment decides only who goes first; any lane may take a ready plan of another lane when its own has none. Every plan appears once. `check` validates both blocks against the dependency index and verifies the dependencies and chains together are acyclic.

```text
# tex-epic:lanes
A: 5.1 5.2 5.3a 5.3b 5.4a 5.4b 5.5 5.6 6.4 6.5a 6.5b 6.6 6.7 6.8a 6.8b 6.9 6.10 7.5 10.2
B: 1.1 1.2 1.3 1.4 1.5 1.6 1.7 2.1 2.2 3.1 3.2 3.3 3.4 3.5 3.6 3.7 3.8 4.1 4.2 4.3 4.4 4.5 4.6 6.3a 6.3b 6.12
C: 6.1 6.2 6.11 7.1 7.2 7.3 7.4 8.1 8.2 8.3 8.4 8.5a 8.5b 8.6 8.7 8.8 8.9 9.1 9.2 9.3 9.4 9.5 9.6 9.7 9.8 10.1 10.3 10.4
```

A plan may start only when every plan before it in each chain it belongs to is done (not merely claimed):

```text
# tex-epic:chains
format-rs: 1.4 2.2 3.2 3.3 7.2 7.3
render-to-file: 1.6 1.7 2.2
pandoc-write-prepare: 1.5 3.2 3.3 3.4 3.5 3.7 6.5a 6.9
pipeline-stages: 3.2 4.1 6.5a 7.2 7.3
user-filters: 1.5 3.7 3.8
error-catalog: 2.1 3.7 6.8a
pandoc-request-formats: 1.2 2.2 8.1
hub-client-panes: 8.5b 8.6 8.7 8.9
presenter: 9.2 9.7 9.8
```

## Starting a lane

One-time setup, by Gordon: put `feature/tex-output` in workspace-2 (`git -C workspace-3 switch --detach`, then `git -C workspace-2 switch feature/tex-output`), leave workspaces 3, 4 and 5 clean on a detached HEAD or a parking branch, and run `python3 -I scripts/tex-epic.py check`.

The prompt for each session (the lane letter and path change):

```text
You are lane A in /Users/gordon/src/q2/.worktrees/workspace-3. Read
/Users/gordon/src/q2/.worktrees/workspace-2/claude-notes/plans/2026-11-18-tex-output-epic/worker-protocol.md
and run one plan exactly as it says. Run unattended. Stop only for a serious design
problem or an implementation blocker, and end with the console handoff.
```

If a previous agent\'s handoff names something for the next agent, paste it after the prompt.
