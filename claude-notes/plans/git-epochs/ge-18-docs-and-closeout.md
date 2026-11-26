---
title: 'GE-18: Docs and closeout'
date: 2026-11-18
description: Writes the user docs for sharing a git project (git-aware sync) and the VS Code extension, reconciles every plan checklist with what landed, runs the final verification and composition review, and prepares the pull request for Gordon without pushing.
status: done
depends-on: [ge-17, ge-19]
lane: A
epic: ../2026-11-18-git-epochs-epic.md
---

**Epic:** [git epochs](../2026-11-18-git-epochs-epic.md) · **Waits for:** [GE-17](ge-17-windows-run-c.md),
[GE-19](ge-19-demo.md) ·
**Unblocks:** the pull request for the whole epic ·
**Branch:** `ge/18-docs-and-closeout` off `feature/git-epochs`, merged by rebase and fast-forward. Nothing is pushed in
this plan; the pull request waits for Gordon.

## Goal

Finish the epic. Document what users can now do and what they cannot, make sure every plan file says what actually
landed, run the full verification, have the finished work reviewed once more as a whole, and hand Gordon a pull request
summary and a pre-push recommendation. Gordon decides when to push and which held items become strands.

## Decisions implemented

- **G33:** `q2 preview --git <track|ignore>` is documented: experimental, default `ignore`, a value is required, and it
  conflicts with `--join`, `--static`, and `--hub-url`; `track` means this preview owns the project\'s pointer.
- **G35:** the accepted gaps are stated in the docs, not hidden: the hub restart gap, a stale pointer while the owner is
  offline, extension builds older than this epic overwriting a working tree on a flip, two tips after `git add -p`,
  `git stash pop` and `git restore` still looking like edits, `jj edit` onto another commit under colocated jj
  changing the tree with no trigger, nested repos and submodules, two sync agents on one
  directory, unknown retention on the public server, file deletions on mirror folders of older builds, arrival under
  colocated jj being unsupported, and peers staying split after a `reset --hard` or `git stash` by one peer.
- **G13, G15, G19, G21, G22, G24:** the extension\'s user-facing behavior (modes, join, attach, share) is documented in
  its README and in a section of the live-share docs, marked experimental.
- **G4:** colocated jj is documented as gate-only (no arrival: files take the step 5 fallback) and non-colocated jj
  as off.
- **Epic closeout rules:** the old plan is already marked superseded; the held items are reviewed, not opened;
  nothing is pushed.

## Context

- **Where docs live today.** `docs/guides/projects/preview.qmd` covers the default preview, the editor UI, a
  `### Sharing` section on `--share`, the static preview, and a `### Flags` section that says "the live-session flags
  (`--share`, `--allow-edit`, `--ui`, `--join`)". The sidebar entry is in `docs/_quarto.yml`. The extension\'s only
  documentation is `vscode-sync-experiment/README.md`, rewritten here.
- **Docs are user-facing.** Document usage, not internals (`AGENTS.md`). The site is rendered with Quarto 2:
  `cargo run --bin q2 -- render docs/`, never `quarto`. Staging the embedded docs fails if the site loads a remote
  subresource.
- **Embedded docs trap.** `q2 docs llms`, `q2 agents-info`, and `q2 docs serve` read `agents-docs-dist/`, which is stale
  until `cargo xtask build-agents-docs` and then `cargo build --bin q2` run (in that order: staging renders with `q2`).
- **The hub-client changelog entry** is owned by GE-7 (two-commit workflow: the change, then the changelog with the
  hash). This plan verifies it exists.
- **Rules that apply at the end.** Reconcile each plan\'s checklist against what landed before handing off
  (Gordon\'s finishing rule). A workspace-wide test run is recommended to Gordon, not run unprompted; when it is run,
  report its delta against a live baseline measured at the time, not a figure from an older document. A braid strand
  is only for work outside every active plan.

## Test specifications

This plan adds no product tests. Its checks are the documentation render, the embed check, the lint, the full verify,
and the review. Each states what it proves:

| Check | A pass proves | It does not prove |
|---|---|---|
| `cargo run --bin q2 -- render docs/` | The new docs sections parse and render under Quarto 2 | That the prose is accurate; the review checks that |
| `q2 docs llms --embed-info` | The embedded docs carry the new pages and the right source commit | Anything about the rest of the binary |
| `cargo xtask lint` | The custom lint rules hold, including `ci-test-suite-unwired` for the new packages | Test coverage |
| `cargo xtask verify` and `cargo xtask check-noop-rebuild` | Rust and hub-client build, the workspace tests pass, and a second build compiles nothing | Windows behavior (GE-15 to GE-17) |
| The composition review | Independent readers found no unaddressed blocking or important defect in the finished work | That there are none |

## Checklist

- [x] Confirm GE-17 is complete, including its final statement and any fix plans it inserted (each must be complete).
- [x] Confirm GE-19 is complete. After the rebuild below, run its rot check (`npm run test:demo -w quarto-hub-vscode`;
  it needs R, rv, uv, and VS Code, and opens real windows) and record the result; a failure is a defect, handled like
  any other.
- [x] **Docs, usage.** Create the page "Sharing a git project" at `docs/guides/projects/sharing-git-projects.qmd`
  (Gordon chose a sibling page over a section of `preview.qmd`, and this title, on 2026-11-26; the title avoids the
  phrase "live share"). Link it from `### Sharing` in `preview.qmd`, list it in the `docs/_quarto.yml` sidebar, and
  mark it experimental. It opens with what `--git track` does (a checkout, pull, rebase, or reset in the shared directory is handled as a switch of
  versions, not as edits; commits disturb nobody), what collaborators see (the notice that the project owner\'s
  checked-out version changed, and that edits typed during the switch stay with the previous version), the
  "paused for git" indicator, colocated jj support and non-colocated jj off, and that `--git` conflicts with `--join`,
  `--static`, and `--hub-url`. In `preview.qmd`, add `--git` to the `### Flags` text with a link to the new page.
- [x] **Docs, gaps.** On the same page, list the accepted gaps from G35 in plain language.
- [x] **Docs, how it works.** On the same page, add a short "How it works" section in terms of ideas, not
  internals (no blob ids, sidecar, or generations; those stay in the design contract): each version of a file is its
  own live document, so people on the same version edit together and people on different versions never merge; a
  commit disturbs nobody, while a checkout, pull, rebase, or reset starts a new version; and switching back returns
  you to that version\'s live document, including edits that were never committed.
- [x] **Docs, who sees what.** On the same page, add a table of the three kinds of peer: owner (the `--git track`
  hub, or the folder that shared the project; has its own checkout and writes the pointer), follower (browsers, mirror
  and editor-only folders; no checkout of its own, shows the owner\'s version), and clone peer (the extension attached
  to the user\'s own clone; its own checkout, its own version, never writes the pointer). State the consequence plainly:
  a browser guest cannot browse a different branch; only a clone peer can.
- [x] **Docs, terms.** Carry the user-facing subset of the epic\'s Vocabulary table (owner, follower, clone peer,
  version) into the docs section and the extension README, and say once that "host" and "guest" are not used (the
  only place they survive is the `--git track` help text).
- [x] **Docs, worked example.** On the same page, add a short walkthrough built from the GE-19 demo and the GE-14
  transcripts, not new material: the owner runs `git switch`; followers see the notice and swap; a clone peer on the
  other branch stays put; the owner switches back and everyone returns to the earlier documents.
- [x] **Docs, extension.** On the same page, add "The VS Code extension (experimental)": the three modes (mirror,
  editor only, clone) in a sentence each, the Join session and Share this folder flows, and a link to the README for
  detail.
- [x] **Extension README.** Rewrite `vscode-sync-experiment/README.md`: every command (Connect to Document, Disconnect,
  Create Folder from Project, Join session, Leave session, Share this folder), the modes and how a folder gets its mode,
  attach and the clone check, rebinding, the `quartoHub.userName` and `quartoHub.q2Path` settings, requirements (git on
  `PATH`, `q2` for ticket joins), the known gaps, and "experimental". It must say that extension builds older than this
  epic can overwrite a working tree when a project owner switches versions, and that older web clients ignore a flip.
  The stale "workspace member" line is already fixed by GE-8; confirm.
- [x] **Public server warning.** Put the warning (anyone with the link can read and edit; publishing cannot be undone)
  in the README, the docs section, and confirm the Share this folder dialog shows it.
- [x] Render the docs: `cargo run --bin q2 -- render docs/`. Fix anything it reports.
- [x] **Rebuild every embedded artifact** (the epic\'s rule; a plan that finished early may have left one stale):
  `cargo xtask build-hub-mcp-bundle`, `cd hub-client && npm run build:wasm`, `cargo xtask build-q2-preview-spa`,
  `cargo xtask build-hub-client-embed`, then `cargo build --bin q2`; check `q2 mcp --launcher-info`. The agents docs
  come last, because staging renders with `q2`.
- [x] Rebuild the embed: `cargo xtask build-agents-docs`, then `cargo build --bin q2`; run `q2 docs llms --embed-info`
  and record the source commit, the dirty marker, and the page count. Staging fails on a remote subresource: fix the
  page, not the allowlist.
- [x] Verify the hub-client changelog entry from GE-7 exists with real commit hashes; if hub-client changed, run
  `cd hub-client && npm run test:wasm` (the changelog render test). Do not add a new entry unless it is missing.
- [x] **Reconcile the plans.** Re-read the epic and each of GE-1 to GE-17 and GE-19. For every `- [ ]` and `- [x]`,
  check the box against the code, the tests, and the notes; correct wrong marks; fix stale status lines; commit the updated
  plan files. Set the epic\'s `status:` to `done` with a one-line comment, and confirm the table "What became of D1 to
  D36" still matches what landed.
- [x] Confirm the old plan `2026-11-17-git-aware-live-share-epochs.md` is marked superseded with the pointer to the epic.
- [x] **Design overview.** Write `claude-notes/designs/git-epochs-overview.md` (front matter and a description), under
  100 lines, for contributors: the mental model (the blob id is a lookup key, not the document\'s identity, and a
  commit moves a document forward to the new blob, so one document can live under several blobs); the pipeline
  (detect, gate, classify, arrival, flip); the owner, follower, and clone peer split; links into the contract\'s
  decision tables. Link it from the epic, the contract, and the pull request summary.
- [x] **Terminology check.** Grep the new docs and the extension README for "host" and "guest"; the only allowed hit is
  the `--git track` help text. Also grep them for "live share" (Gordon does not want that name in user-facing text) and
  fix every hit. Epic and plan file names keep it, as history.
- [x] **Lint and render.** `cargo xtask lint`. Then `q2 render --strict` on the claude-notes files this epic touched
  (the epic, the changed plans, the design doc from GE-1, the design overview, the pull request summary), not the
  whole directory unless Gordon asks. A single-file render prints about 56 lines of Q-12-13 listing noise about other plans; ignore those and
  fix anything that names your file.
- [ ] **Full verification, with Gordon\'s agreement first.** `cargo xtask verify` includes the workspace nextest run, which
  Gordon\'s rule says to recommend, not run unprompted. Ask. If he agrees, run `cargo xtask verify` (not
  `--skip-hub-build`: the WASM leg is affected), then `cargo xtask check-noop-rebuild`, and report the pass and skip
  counts against a baseline measured at that time on `main`, accounting for the difference.
- [x] **Composition review.** Launch two independent review agents (model `sonnet`, no sub-agents of their own, read-only,
  nothing edited or committed), one on correctness and mechanics (git operations, the registry, arrival, the gate,
  the extension modes) and one on clients, UX, plan quality, and conventions, as the review that started this epic
  did. Also have the second reader check the "How it works" and "Who sees what" text and the design overview against
  the finished behavior, and report any claim the code does not support. Ask each for severity (blocking, important, minor), evidence (file and line, or the exact command and output),
  a suggested change, and under 900 words. Verify every blocking or important claim yourself; drop or correct what
  you cannot confirm and say which. Fix confirmed defects with new tasks or plans; record the rest in the notes.
- [ ] **Held items.** Present the epic\'s held items 1 to 12 to Gordon with what the epic learned about each. Create no
  braid strand without his say-so, and use `braid`, never `br`. Record his decisions in the notes.
- [ ] **Windows tooling branch.** Confirm the results and the final statement are copied into the notes of GE-15 to
  GE-17, and that nothing from `scripts/git-epochs-windows/` is reachable from `feature/git-epochs`
  (`git log feature/git-epochs -- scripts/git-epochs-windows` prints nothing). Then, only after Gordon agrees, delete
  the tooling worktree (`git worktree remove /Users/gordon/src/q2/.worktrees/windows-git-epochs`), delete
  the branch locally (`git branch -D windows/git-epochs`) and on the remote
  (`git push origin --delete windows/git-epochs`), and check with `git ls-remote origin windows/git-epochs`.
- [x] **Pull request summary.** Write a draft for Gordon (detail chosen by the plan author; confirm the path:
  `claude-notes/plans/git-epochs/pr-summary.md`, with front matter and a description): what changed per plan; every
  snapshot file added, modified, or removed, with counts and what changed, calling out anything surprising; the e2e
  transcripts from GE-4, GE-13, and GE-14; the Windows results and final statement; the known gaps; the demos and how to
  run them, including the GE-19 demo and playground. List the affected snapshot files so Gordon can review the diffs.
- [x] **Pre-push recommendation.** In the summary, recommend (do not run unprompted) `cargo nextest run --workspace` and,
  more cheaply, `cargo nextest run -p <crate>` for the direct dependents of each crate touched (`cargo tree -i
  quarto-hub`, `cargo tree -i quarto-preview`, `cargo tree -i quarto`, and the new `quarto-git-epochs` crate).
- [x] Land this plan: rebase onto `feature/git-epochs`, fast-forward, set this plan\'s `status:` to `done`.
- [ ] Wait for Gordon. Only if he says to push: `git push origin feature/git-epochs`, then check that
  `git ls-remote origin feature/git-epochs` prints `git rev-parse HEAD`; never silence the push.

## Gates

- `cargo run --bin q2 -- render docs/`, `cargo xtask build-agents-docs`, `cargo build --bin q2`, and
  `q2 docs llms --embed-info` as above.
- `cargo xtask lint`; `q2 render --strict` on the affected claude-notes files.
- `cargo xtask verify` and `cargo xtask check-noop-rebuild`, after Gordon agrees.
- Cross-platform: the Windows evidence is GE-15 to GE-17; this plan adds no platform-specific code.

## End-to-end verification

The docs are verified by rendering them and by the review reading them against the finished behavior. The feature itself
was verified end to end in GE-4, GE-13, GE-14, and GE-17; this plan records pointers to those transcripts in the pull
request summary and does not redo them. The embedded-docs check is run through the real binary:
`q2 docs llms --embed-info`, and open the new section with `q2 docs serve` or `q2 agents-info`.

## Exit criteria

- The docs (including "How it works", "Who sees what", and the worked example), the extension README, and the design
  overview are written, render, and (for the docs) are embedded.
- Every plan file\'s checklist matches what landed, and the epic is `done`.
- Lint, render, and (with Gordon\'s agreement) the full verification are green, or each failure is explained.
- The composition review ran and every confirmed blocking or important defect is fixed or recorded.
- The held items are reviewed with Gordon; the Windows tooling branch is handled as he decides.
- The pull request summary and the pre-push recommendation are with Gordon. Nothing is pushed.

## Out of scope

- Pushing, opening the pull request, or running the workspace tests unprompted.
- Creating braid strands for the held items without Gordon\'s say-so.
- New features; documentation of extension distribution or publishing (out of scope for the epic).
- Fixing Windows defects (fix plans from GE-15 to GE-17 are separate plans).

## Notes from the run

**Done in this session (2026-11-26, lane A).** Docs page `docs/guides/projects/sharing-git-projects.qmd` (with usage,
gaps, how it works, who sees what, worked example, extension section, terms), links from `preview.qmd` (`### Sharing`
and the `### Flags` table) and the sidebar; the extension README rewrite; `claude-notes/designs/git-epochs-overview.md`
(linked from the epic and the contract); the pull request summary draft `pr-summary.md`. The page renders with no
`profile-pass` warning (`q2 render docs/guides/projects/sharing-git-projects.qmd`). The prose was written with the
reader-expectations methodology (Gopen and Swan, 1990) and GDDSG wording; the plan did not ask for it, Gordon did.
Terminology grep: no "host", "guest", or "live share" in the new page, the README, or the overview, except the
`--host` flag literal in the README. No `.snap` file changed on the branch.

**Composition review (two read-only Sonnet agents).**

- *Docs and clients reviewer.* Confirmed: the `--git` conflicts, default, and required value
  (`crates/quarto/src/main.rs`), the no-project-directory message, colocated jj behavior, the quoted notice texts, and
  the extension commands. Fixed after I checked each myself: the hub restart gap was misdescribed (G35 says the registry
  survives and the hub's in-memory state does not); a sentence claimed old names survive in the `--git track` help text
  (the `--git` help has none; other help text and `preview.qmd` still say "host" and "guest"); command titles now match
  `package.json` ("Join Session"); the README gained Attach, Rebind, and Detached Files entries. Left alone: pre-existing
  "host" and "guest" wording in `preview.qmd` (not part of this change).
- *Correctness reviewer.* **Confirmed by me:** finding 1. `plan_move_forward` (`crates/quarto-git-epochs/src/registry.rs`)
  and `moveForward` (`ts-packages/quarto-git-epochs/src/registry.ts`) add the new key and delete the old one, and when
  `oldBlob == newBlob` the two keys are the same, so the entry is deleted. I did not trace whether the hub's and the
  extension's callers reach it (the reviewer says a commit of file B while file A has an unsynced edit does). **Not
  verified by me, recorded as claims:** finding 2 (the hub's `find_doc` does not retry within the 5 s window) and
  finding 3 (a transient first git failure makes the TypeScript controller throw where the Rust one goes off), and the
  minor classifier and arrival edge cases (silent divergence in a repo with no reflog; `check()` resetting the quiet
  window; `\r` in reflog subjects). Agreement of the arrival table, registry selection, classifier, startup rule, and
  controller state machines between Rust and TypeScript was reported fine.
- **Decision needed from Gordon:** fix finding 1 (a test-first change in both packages plus a fixture row) in this plan
  or a small follow-up plan, and whether to verify and fix findings 2 and 3 first. I made no code change.

**Closeout run (2026-11-26, after the review).**

- *GE-18a landed* (`c3a01a292` on `feature/git-epochs`; see [GE-18a](ge-18a-move-forward-same-blob.md)). Finding 1 was
  reproduced with three failing tests (Rust registry, hub, shared fixture row failing in TypeScript) and fixed in both
  twins. Gordon chose to ignore findings 2 and 3 as irrelevant to the epic; they stay unverified claims.
- *Rebuild chain, run twice.* First at `f6c11fc2e`, then again after GE-18a, because 18a changed the Rust crates and
  the TypeScript registry. Second run exit 0. `q2 docs llms --embed-info`: source real, commit
  `92ef2112d` (dirty only because the notes were still uncommitted), 438 pages. `q2 mcp --launcher-info`: bundle
  19 files, render WASM shared.
- *Rot check (`npm run test:demo -w quarto-hub-vscode`).* First run: 19 passed, 2 failed (`hub-vscode-clone` and
  `vscode-share` in E1, a text edit not reaching the other editor within 30 s). Not GE-18a: the failures persisted with
  the guard removed. Cause: a stale bundle. The demo runs the built extension (`dist/extension.js`), as GE-19's notes
  warn, and it predated the current source. After `npm run build -w quarto-hub-vscode`, both stories passed, and a full
  rerun passed 21 of 21 (9.8 min).
- *Hub-client changelog.* The GE-7 entry exists (hub-client `changelog.md`). `cd hub-client && npm run test:wasm`: 48
  files passed, 481 tests passed, 28 skipped.
- *Lint and render.* `cargo xtask lint` is clean. `q2 render --strict` on the 27 claude-notes files this epic touched
  found one error: the pull request summary linked to a docs page outside the notes project (`not in the project index`).
  Fixed by naming the path in code font. Clean after the fix.
- *Plans.* GE-1 to GE-17 and GE-19 are `status: done` with no open boxes, except GE-19's headed-run tempo check, which
  needs Gordon to watch a run. The old plan `2026-11-17-git-aware-live-share-epochs.md` is `status: superseded`.
  `git log feature/git-epochs -- scripts/git-epochs-windows` prints nothing. I confirmed the D1 to D36 table is present
  in the epic; I did not re-derive each row against the code.

**Not done yet in this plan:** rebuild chain (started; see the handoff), the GE-19 rot check, `cargo xtask lint`, the
strict render of the notes, plan reconciliation beyond the mechanical check (every plan but GE-18 and GE-19 has zero
open boxes and `status: done`; GE-19 has one open box, the headed-run tempo check that needs Gordon), setting the epic
`status: done`, the full verification (needs Gordon's agreement), the held items (need Gordon), the Windows tooling
branch (needs Gordon), and landing.

**Decisions before the run (2026-11-26).** Gordon chose a sibling docs page, "Sharing a git project"
(`docs/guides/projects/sharing-git-projects.qmd`), over a section of `preview.qmd`, and asked that "live share" not
appear in user-facing text. Still open for Gordon, to settle before or during the composition review: the `hub-demo.e2e.ts`
H2e failure on Windows (recommendation: investigate first, since the notes say an editor-only extension wrote the
clone\'s disk, which G20 says it never does), and what to do about the `annotated-qmd` CRLF failure that GE-17 skipped
(recommendation: keep the skip, record the unproven later TypeScript steps in the pull request summary).
