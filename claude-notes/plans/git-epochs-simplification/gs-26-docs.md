---
title: 'GS-26: Docs: the user guide, the extension README, the package README, and the PR summary'
date: 2026-12-01
description: Brings the user guide, the extension README, the shared package README (including the new exports), the Rust crate's line in AGENTS.md, and the PR summary in line with the per-file decision, words the discard notice's reliability (delivered with the edit, also after a reconnect within 24 hours, nothing for a fresh load) and every accepted gap a user can meet, documents the rejoin that editor-only folders need after the upgrade, and says the design is now implemented.
status: done
depends-on: [gs-25a, gs-25b, gs-25c]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-26"
files: ["docs/guides/projects/sharing-git-projects.qmd", "vscode-sync-experiment/README.md", "docs/guides/projects/preview.qmd", "ts-packages/quarto-git-epochs/README.md", "scripts/make-golden.mjs", "vscode-sync-experiment/e2e/README.md", "claude-notes/plans/git-epochs/pr-summary.md"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-25a](gs-25a-spa-e2e.md), [GS-25b](gs-25b-vscode-demo-e2e.md), [GS-25c](gs-25c-real-binary-scene.md) (`depends-on: [gs-25a, gs-25b, gs-25c]`) ·
**Branch:** `gs/26-docs`.

## Goal

Say what users can rely on, and nothing that stopped being true. `docs/` documents usage, not technical detail. Write
user-facing prose to the Google developer documentation style guide (GDDSG) and apply the reader-expectations skill, and
say in the commit message that both were applied.

## Checklist

- [x] `docs/guides/projects/sharing-git-projects.qmd`, the claims that stop being true. Re-read each line in the file
  as it stands before writing (the numbers are as of 2026-12-02), and write what the text should say, in usage terms:
  - **Lines 50 to 53** ("A checkout, pull, rebase, or reset starts a new version ... the editor shows the owner's new
    version"): split the bullet. A checkout, pull, or rebase that moves HEAD still starts a new version and shows the
    replaced-file notice. A reset or a stash is a discard: it removes uncommitted edits from the shared document, and
    collaborators who have the file open see a notice that the owner discarded uncommitted changes.
  - **Lines 54 to 56** ("Edits typed during the switch stay with the previous version") stay, and say "switch".
  - **Lines 60 to 61** ("Switching back returns everyone to the earlier version. Each version's live document is
    kept, including edits nobody committed"): qualify. That holds for a switch. It does not hold for a reset or a stash,
    which delete the uncommitted text from the document, and it does not hold when the switch lands on a version that a
    collaborator's live document already holds (the Join gap below).
  - **Lines 63 to 65 and 165** (colocated jj "get the pause but not arrival ... the fallback path"): the fallback path no
    longer exists. Say that after `jj new` a file with an unsynced edit moves to a new document once, as the Colocated jj
    gap below says.
  - **Lines 83 to 87** ("A checkout, pull, rebase, or reset changes what a file contains ... Quarto starts a new
    version ... any edits that were never committed"): the same split as lines 50 to 53, and the same qualifier on
    "with any edits that were never committed".
  - **Lines 108 to 116** (the worked example): the example is a switch, so it stays true, but step 4's "including edits
    that were never committed" gets the qualifier "a switch keeps them; a reset or a stash would not have". Add one
    closing sentence that an owner's `git stash` in the same session deletes the file's uncommitted text for everyone,
    with a notice.
  - **Lines 154 to 156** ("A hub restart forgets what it had in memory ... anything still pending at the restart is
    lost"): each `q2 preview` run is a new session (the contract's Startup section). Say that the hub registers a file's
    document at its committed version only when the disk equals that version, and a file with uncommitted edits at
    start syncs as an ordinary file until the next commit.
  - **Lines 159 to 160** ("Two versions after `git add -p`. Staging part of a file can leave two versions of it"):
    replace with "Two peers who commit different parts of one document leave it under two versions"; staging by one
    owner no longer leaves two.
  - **Lines 161 to 162** ("Some operations still look like edits. `git stash pop` and `git restore` rewrite files
    without moving HEAD"): remove `restore` (decision S) after GS-25a's end-to-end `git restore` test passes, and state
    that `git stash pop` and `git checkout <rev> -- file` still arrive as ordinary edits, which is intended (they are
    row 1). The bullet becomes "`git stash pop` returns the stashed text as an ordinary edit".
  - **Lines 169 to 171** (two sync agents, "Use editor-only mode for VS Code on a preview's directory"): stays, and
    adds that editor-only works only in the hub's own directory (see the rejoin item below).
  - **Lines 172 to 174** ("Peers stay split after a reset"): remove; a reset is a discard that keeps one document.
  - "Who sees what" (after line 101): an owner's `git stash`, `git restore`, `git checkout -- file`, or `reset --hard`
    removes everyone's uncommitted edits from the live document, with a notice, and `git stash pop` brings them back
    **unless a collaborator's edit was pending when the stash ran** (the stash-pop gap below).
- [x] The same guide, the dirty-buffer case: after git rewrites a file whose editor buffer has unsaved text (a stash, a
  restore, a checkout of the file), VS Code keeps the buffer and refuses its saves with "The content of the file is
  newer", and Quarto shows the revert notice (`NOTICE_REVERT_BUFFER`); the guide tells the user to revert the file
  (File > Revert File), and describes the experimental setting `quartoHub.git.autoRevertDiscardedBuffers` (off by
  default), which reverts it for them and discards the unsaved text.
  Say what each choice does to the shared document: after a `git stash pop`, **Revert File** gives the buffer the file's
  text, so the typing you reverted leaves the shared document too, as you asked, while collaborators' edits made in
  the meantime stay; **Overwrite** keeps your typing in the shared document exactly once. Write it as what the user sees,
  not as a merge rule.
- [x] The same guide, **the gaps the contract lists that a user can meet**, each in one or two sentences of usage
  guidance (the contract's [Accepted gaps](../../designs/git-epoch-registry-contract.md#accepted-gaps) is the source;
  write what the user sees and does, not why):
  - **Join.** A checkout, a cherry-pick, a revert, or a squash that lands on a version a collaborator's live document
    already holds shows that document's live text, not the commit's text, and the extension shows
    `NOTICE_JOINED_LIVE` with "Use my checkout instead".
  - **Collaborators' edits not yet on the owner's disk** when a rewrite arrives (a browser edit inside the hub's 5 s
    window, or edits during a long stopped rebase) stay in the document they were made in; they are safe in that
    document's history.
  - **`git stash pop` after a stash with a collaborator's edit pending**: Quarto writes the collaborator's text into
    the cleaned tree, and git refuses the pop because the tree is dirty; commit or discard that text first. No text is
    lost.
  - **Editor-only stalls**: every `git add` or `git status` closes the gate for one quiet window, so typing during one
    can stall an editor-only buffer for up to 10 s.
  - **Two peers commit different subsets** of one document: it sits under two versions, and a later join at one
    commit overwrites the joiner's disk with both subsets.
  - **The discard notice** arrives with the edit it describes: the owner's stash or restore deletes the text, and the
    notice is attached to that deletion. A collaborator who was disconnected sees the notice when the deletion arrives,
    as long as it is less than 24 hours old. A collaborator who opens the file after the discard, or joins later, sees
    the deleted text gone and no notice. It also appears after someone undoes an edit by hand inside the hub's 5 s
    interval and then commits something else, and Quarto does not check who sent it. Say it in usage terms, not in
    terms of change messages.
  - **A stop in the middle of a write** (the editor or the machine stops while Quarto writes a shared version to
    disk): Quarto finishes or discards the interrupted write at the next start, and checks the last 50 changes of the
    document against the file. If the matching text is older than that, an edit can appear twice; a normal run never
    does this. (Contract, Accepted gaps: "A kill, then a disk that matches neither the baseline nor the write intent".)
  - **An editor peer that lost its record of the last shared text** (a failed check, or a file that changed on disk
    after the last shared text while its buffer differed from it, when the buffer closes) merges your next disk edit at
    the document's current state, which can revert a collaborator's edit that has not reached the disk yet. A git
    operation never does this. A buffer that closes with the disk unchanged since the last shared text (for example a
    "Don't Save" close) loses nothing.
  - **A stop between two saves of Quarto's own record** (the editor or the machine stops after Quarto recorded a shared
    version and before its document store reached disk): at the next start, an owner may publish a new document for the
    file, and every collaborator follows it. No text is lost.
  - **A stop while Quarto first shares a folder** (the editor or the machine stops after Quarto wrote the shared
    documents and before it wrote its record): the folder is bound with no record, so at the next start a clean file
    is treated as arriving at its version, a dirty file is treated as a rewrite, and an owner with a dirty file can
    create a second document for it. No text is lost. (Contract, Accepted gaps: "A kill between `originate`'s
    `repo.flush()` and its record write".)
  - **An undo saved outside the editor while Quarto was stopped**: if you undo an edit in another program and save the
    file while Quarto is not running, and the file was one that Quarto was writing when it stopped, Quarto can treat the
    undone text as its own earlier write and put it back at the next start.
  - **A file that never took part in sharing** (an attribute such as `filter` or LFS excluded it from the start) and that
    git then removes: the hub's project index keeps listing it. A file that gained the attribute later is unlisted when
    git removes it.
  - **Binary files edited outside the editor in a mirror folder** merge at once, like text edits, and the last writer
    wins: a mirror folder that used to ignore such a change now shows it. (Decision BS: state it as the behavior, with no wording that calls it pending.)
  - **A file git writes at the instant Quarto writes it** (the hub's own sync and git writing the same file within a few
    milliseconds): the later write wins, and a 500 ms guard and a second check make this rare. No fix is planned.
  - **Colocated jj**: a file with an unsynced edit takes the "dirty after a rewrite" path on `jj new` and flips the
    pointer once.
  - LFS-like files (a `filter`, `ident`, or `working-tree-encoding` attribute) sync as ordinary files, and a `git
    restore` or stash of one reaches everyone as an ordinary edit; the commands that clear an abandoned squash's pause
    (`git reset`, `commit`, `stash`, and a branch switch do; `git restore .` does not); the clean-file case of a
    relabeled document that loses the tie; editor-only working only in the hub's own directory (see the rejoin item
    below); a forgotten state
    marker (the "paused for git" banner is the only signal); an expired reflog entry at startup; a file returning from a
    sparse checkout; a commit and a stash or pull in one span; creation races; `skip-worktree` files; a squash merge or
    `cherry-pick -n` merging as ordinary edits; a repository with the reflog disabled; the hub's ordinary sync reverting
    a remote edit that is not yet on disk when its checkpoint is lost (disk wins, with a logged warning); and the
    "paused for git" banner appearing briefly after a `git add`.
- [x] **The rejoin note (F-113; GS-21).** Editor-only mode now starts only in the folder the hub serves. State in the
  guide's extension section, in one or two lines: a folder that was joined in editor-only mode before this release, and
  is not the hub's own directory, is refused at the next start and offers clone mode or a mirror; the user rejoins the
  project from that folder to continue. The check compares the folder's repository identity with the hub's `repo` entry and the folder
  with the hub's project directory recorded at join, so a second clone of the same repository is refused too. Write it as what the user sees and does, in
  the same section as the editor-only restriction below.
- [x] The same guide, **a file that is detached with nothing shared yet** (decision BQ): when a checkout leaves a file
  whose text differs from the version you checked out, and no collaborator has shared a document for that version, the
  extension detaches the file and shows `NOTICE_DETACHED` once ("your checked-out version differs from the shared
  one"). The file keeps its disk text, nothing is shared for it, and the notice does not repeat at later checks while
  the file's version is unchanged. If a collaborator later shares that version, Quarto offers "Adopt shared version" in
  a notice; until you adopt it, your file stays as it is. Write it as what the user sees and does.
- [x] The guide's extension section (about lines 121 to 148, "The VS Code extension (experimental)") never mentions the
  clone peer's notices: add the row 2 notice (`NOTICE_STOPPED_SYNCING`) and the detach notice at a stash pop. Its
  "Editor only" bullet (lines 127 to 128, "the directory a preview is already serving") adds that the mode is refused
  in any other checkout. Lines 146 to 148 (older builds) stay.
- [x] `vscode-sync-experiment/README.md`, "Known gaps" (lines 113 to 127): line 118 to 119 ("Editor-only mode pauses
  while git works, and edits typed during that pause can be set aside") stays for editor-only mode, and may stop being
  true for clone mode after GS-15 keeps keystrokes: recheck it against what GS-15 shipped. Lines 120 to 121 ("Files
  rewritten without a new commit (`git stash pop`, `git restore`) still look like edits") become: `git stash` and
  `git restore` are discards (a notice, and a clone peer detaches the file); `git stash pop` is an ordinary edit.
  Lines 122 to 123 (jj "does not re-attach files after a switch") say that a file with an unsynced edit moves to a
  new document once after `jj new`. Lines 100 to 103 (the Join offers) add that Editor only is refused outside the
  hub's own folder. Add the new clone peer notice and the editor-only restriction. **The guide says the README
  "describes every command and setting"** (guide lines 135 to 137), so the README documents
  `quartoHub.git.autoRevertDiscardedBuffers` (off by default; what it does and that it discards unsaved text) and the
  revert instruction that `NOTICE_REVERT_BUFFER` shows.
- [x] `docs/guides/projects/preview.qmd` (line 239, the `--git track|ignore` row of the flags table: "git checkouts in
  the project directory switch versions instead of counting as edits"): it says nothing about discards. Change it to
  say that with `track` a checkout switches versions, a commit disturbs nobody, and an owner's reset or stash discards
  uncommitted edits with a notice, instead of counting as edits.
- [x] `ts-packages/quarto-git-epochs/README.md`, every stale statement, not only the ones the first inventory found.
  Re-read each line before writing it. Line 3 ("the classifier, arrival, startup rule, registry operations, the git
  probe, and the gate and quiescence controller") loses the classifier and the startup rule and gains the decision
  (`decide`); line 4 to 5 ("builds the same modules") says the Rust crate builds the same modules except `startup`
  and `baseline`. Lines 15 to 18 (`classify`, the arrival's "five steps and the retire step", `startupDecision`, and
  `retire` and `moveForward` in the registry list), which become `decide` and `plainCommits`, the three arrival
  cases, `startupInputs` (TypeScript only; the Rust crate has no startup module, decision BA), and the `relabel` and
  `repair` operations; line 36 (`SCENARIO_TRACE=1 ... # print each step's verdict`) prints each step's rows; and lines
  41 to 43 (the scenario runner "compares the classifier verdict after every step"), which become the per-file `rows`,
  the document text, and the disk text (and say that a step may carry `expectFail` for a git command that fails by design, such as a
  stopped rebase, decision BR); and lines 45 and 46 (the golden documents: three are regenerated by their own tests with
  `UPDATE_GOLDEN`, the rest by `scripts/make-golden.mjs`, which keeps the other manifest entries). **Add the new
  exports, which the first inventory missed (F-116):** a `baseline` row (`baselineKey`, imported from
  `@quarto/quarto-git-epochs/baseline`, Node only, no Rust twin); a `discarded` row (`DISCARD_CHANGE_MESSAGE` as the
  constant `"git:discarded"`, `discardMarkers(doc, seen)`, the `fresh(time)` 24 hour test, and the aggregator keyed by
  document id and change hash with an injected clock and a 300 ms quiet interval; the module name is the one GS-9
  chose); the `vocabulary` row gains `DISCARD_CHANGE_MESSAGE`; and the `notices` row lists `NOTICE_REVERT_BUFFER`,
  `NOTICE_STOPPED_SYNCING`, and the three `NOTICE_OWNER_DISCARDED` forms. Check each name against `src/index.ts` and
  `package.json` `exports` before writing it. Lines 55 and 67 to 69 describe the swap module's retired
  handles (kept per path, at most 8), which stays true: **do not delete them**, and `DOC_SUPERSEDED` does not appear in
  the README.
- [x] `AGENTS.md` (the `quarto-git-epochs` bullet in the workspace structure, near line 276: "git epochs, Rust half:
  classifier, arrival and startup rules, flat sidecar registry ...") is stale: no plan edits it, so change the clause
  to "the per-file decision, arrival cases, flat sidecar registry" (the Rust crate has no classifier and no startup
  module after GS-22). Keep the rest of the bullet. This is the one place a plan edits `AGENTS.md`.
- [x] `vscode-sync-experiment/e2e/README.md` (near lines 100 and 104 to 105) if GS-25b did not already change it, and the
  contract's Fixtures sentence about `arrival-cases.json` sitting beside the old file (GS-24 renamed it), plus the status
  lines of the contract and the overview.
- [x] `claude-notes/plans/git-epochs/pr-summary.md`: the changed gaps and surface.
- [x] The contract and the overview: change their status lines to say the code now implements them; remove "until
  that plan lands".
- [x] `cargo xtask build-agents-docs`, then `cargo build --bin q2`, and `q2 render --strict` on every note changed.
- [x] Gate: `q2 render --strict` clean (filter the `Q-12-13` lines), and `cargo xtask lint`.

## Out of scope

Behavior changes.

## Notes from the run

- Guide: split the checkout and discard bullets, added the dirty-buffer, rejoin, detach, and notice sections, and
  regrouped Known gaps under five headings. The other lines the plan listed were rewritten as stated.
- `vscode-sync-experiment/e2e/README.md` already matched the per-file design (GS-25b), so it is unchanged.
- The contract's Fixtures sentence now says GS-24 renamed `arrival-cases.json`; the contract and the overview say the code implements them.
- `scripts/make-golden.mjs` is `ts-packages/quarto-git-epochs/scripts/make-golden.mjs`; the package README names it by that package-relative path.
- The package README documents the discard module as `discarded` (`createDiscardAggregator`), checked against `src/index.ts`.
- Decided: the "Other edge cases" gap bullet folds the contract's long tail into one bullet rather than one line each.
- End to end: `cargo xtask build-agents-docs`, `cargo build --bin q2`, then `target/debug/q2 render --strict
  docs/guides/projects/sharing-git-projects.qmd` (clean, 2 of 449 files) and `q2 docs llms
  guides/projects/sharing-git-projects.md` (shows the new rejoin section). Output inspected. Other warnings in the docs
  build (Q-13-4, Q-5-6) come from pages this plan did not touch.

## Clears

GS-27 can start.
