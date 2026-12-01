---
title: 'Git epochs: overview for contributors'
date: 2026-11-26
description: 'The mental model behind git-aware sync: one document per version of a file, one attachment and one reconcile per file, a per-file decision after each git operation, and the owner, follower, and clone peer roles, with links into the normative contract.'
---

**Status, 2026-12-01.** This page describes the design that
[the simplification epic](../plans/2026-11-30-git-epochs-simplification.md) is building, as a set of small plans.
Until those plans land, the code still makes one commit-or-checkout verdict per batch and still retires documents;
where this page and the code disagree, the code is out of date, not the page. The second git spike settled how the peers notice
a `git restore` or `git checkout -- file`, which write no reflog entry: the gate also watches git's index file (see
[the contract](git-epoch-registry-contract.md#discards-that-leave-no-reflog-entry)). The
[contract](git-epoch-registry-contract.md) is normative, and
[the epic](../plans/2026-11-18-git-epochs-epic.md) records the original decisions and why they went the way they did.
The contract's tenth pass (2026-12-02) gave the extension one attachment and one reconcile function per file and put
the discard marker on the change itself; [the design note](git-epochs-one-attachment-reconcile.md) says why.

## The problem

Two programs keep a folder on disk in step with Automerge documents: the preview hub (`crates/quarto-hub`) and the
VS Code extension (`vscode-sync-experiment`). Without git awareness, both treat a `git switch` as if a person had
retyped every file it touched. Collaborators' live edits are then merged into text that git replaced wholesale, and
the result lands in arbitrary places. Git-aware sync prevents that merge: when git replaces a file with another
version, the file moves to the document for that version instead.

## The mental model

**Each version of a file has its own document.** A version is identified by its **blob id**, git's content hash of
the file at HEAD. The blob id is a lookup key, not the document's identity. People on the same version of a file
edit one document together, whichever clone or branch they are on. People on different versions are in different
documents, and those documents never merge.

**A commit keeps the document.** Committing does not rewrite the file, so the document that holds the text stays; the
system only relabels it under the new blob id. Nobody is disturbed by a commit.

**A rewrite switches documents.** A checkout, pull, rebase, or merge replaces the file's text. The peer then looks up
the new blob id and attaches to that version's document, or creates one.

**A discard is an edit.** When the project owner throws away uncommitted changes (`git stash`, `git restore`, `git checkout -- file`, and `reset --hard`), no blob id changes, so no version changes. The deletion reaches everyone as an ordinary edit. That edit's change carries the message
`git:discarded`, and followers who receive it see a notice saying the owner discarded uncommitted changes. `git stash pop` brings the text back the same
way, unless a collaborator's edit was pending when the stash ran: ordinary sync then writes that edit into the cleaned
tree, and git refuses the pop (see [the accepted gaps](git-epoch-registry-contract.md#accepted-gaps)).

**The registry** is a separate document (the sidecar) that answers one question: which document stands for this path
at this blob id? Each entry is its own key, so peers that register at the same time never overwrite each other. When
two documents stand for the same version, the one with the lowest generation wins, which keeps an established
document ahead of a newcomer.

**Each file has one attachment.** A disk peer keeps one record per synced file: the document it is attached to, the
blob it was last decided at, whether the peer holds a registry key for it, whether it is attached or detached, and
the baseline (what the peer last knew to be equal on disk and in the document). In the extension one function,
`attach`, creates or replaces that record, so no code path can update one part and forget another. The hub keeps the
same record without the baseline, which is its sync checkpoint.

**One function moves text between disk and document.** In the hub that is `sync_document`; in the extension it is
`reconcile`, built to the same shape. It merges a disk change on a fork at the baseline, writes the document back when
it is ahead, and sets the baseline. Files open in an editor are the exception: the editor's buffer owns them.

## Who does what

| Role | Examples | Has its own checkout | Writes the pointer |
|---|---|---|---|
| Owner | A `q2 preview --git track` hub; the extension folder that originated a project | Yes | Yes |
| Follower | Browsers, the MCP server, the extension's mirror and editor-only folders | No | No |
| Clone peer | The extension attached to a user's own git clone | Yes | No |

**The pointer** is `files[path]` in the project's index document: one document per path, the one followers show.
Only the owner writes it, so followers always see the version the owner has checked out. Changing it is a **flip**.
Ownership is a convention that every client follows, not a permission, and it never moves.

**Followers** have no checkout. They follow the pointer through one shared swap module, which freezes the file while
the new document loads, keeps edits typed in the meantime with the previous document, and shows one notice per
batch.

**Clone peers** follow their own checkout instead of the pointer. Each tracked file attaches to the document for the
version on its own disk, so a clone on a feature branch works in the feature branch's documents while the owner
stays on `main`. A clone peer never changes anything other peers depend on: when its file is in a state nobody else
shares, it detaches that file and asks the user what to do.

The extension's three folder modes map onto the roles: a **mirror** is a follower that writes the pointer's version
to its own folder, **editor only** is a follower inside the hub's own directory that writes nothing, and **clone** is
a clone peer (or the owner, for the folder that originated the project).

## What happens when git acts

Every disk peer runs the same sequence, in Rust for the hub (`crates/quarto-git-epochs`) and in TypeScript for the
extension (`ts-packages/quarto-git-epochs`).

1. **Pause.** A cheap check before every sync notices git's lock files, its state markers (a rebase, a merge, or a squash in
   progress), a change to the HEAD reflog, and a change to git's index file (the one signal that `git restore` leaves). While any of them is present, sync pauses in both directions, so a
   half-written tree never merges.
2. **Wait for quiet.** The peer waits until git has been quiet for one second (at most 30 seconds), then reads HEAD,
   the reflog since the last decision, and the blob ids of the tracked files.
3. **Decide, one file at a time.** For each file, the peer compares three things it can check directly: whether the
   file's blob id differs from the blob the peer last decided that file at, whether the disk still matches what the peer last synced, and whether the disk matches
   the committed version. The answers say whether the user edited the file, discarded edits, committed, or whether
   git rewrote the file. No file's outcome depends on another file's. A file that is absent from the disk (a sparse
   checkout) is skipped, and a file whose baseline cannot be trusted is treated as if git had rewritten it, so a
   dirty one is never overwritten. A file the decision could not handle keeps its old blob and is decided again next
   time.
4. **Arrive.** A file that git rewrote attaches to its new version's document, or a new one is created and
   registered.
5. **Flip.** The owner writes all of the decision's pointer changes to the index in one change. Followers swap.
6. **Reconcile.** Before sync resumes, the extension runs `reconcile` for every attached file that has no open
   buffer, whether or not git tracks it, which merges any disk change that arrived while paused and writes any remote
   edit that did; then it applies what the user typed during the pause. The hub needs no such step, because its
   periodic sync rescans the disk and merges from its checkpoint. An owner's discard (a stash, a restore) is merged
   inside the decision, and the merge's change carries the discard marker.

**Why "what the peer last synced" and not "the document".** The document is often legitimately ahead of the disk: a
collaborator's edit waits a few seconds for the hub to write it, and VS Code holds unsaved typing. Comparing the disk
with the document would make those files look changed. Comparing with the content the peer last knew to be on both
sides makes "changed" mean that the disk changed. The baseline is a hash, compared after line endings are folded, so
a checkout that only changes line endings (`core.autocrlf`) does not look like an edit. The hub records the baseline
in its sync checkpoint. The extension keeps it in the file's attachment and sets it by one rule: only when it has just
seen that the disk equals the document at some heads (at an attach, in `reconcile`, or when a saved buffer matches).
Before it writes a document to the disk it records the intended write, so a restart after a kill can tell whether the
write landed.

## What users see

- **Followers** see "This file was replaced because the project owner's checked-out version changed." after a flip,
  a count of their edits that stayed with the previous version if they were typing, and a notice when the owner
  discards uncommitted changes. Browsers also show a "paused for git" banner during a long pause.
- **Clone peers** see a notice when a file detaches (with "Adopt shared version" and "Stay detached"), a different
  notice when their own discard or stash stops a file syncing (the file can resume when its text matches the shared
  version again), and a notice when a file joins collaborators' uncommitted live edits (with "Use my checkout
  instead"). After a stash and a pop, the file reattaches silently when the shared document has not moved on. When
  collaborators edited it in the meantime, the restored text no longer matches, and the detach notice appears at the
  pop instead of the file staying detached without a word.
- **The discard notice travels with the edit.** The marker is on the change that deletes the text, so a follower who
  was disconnected sees the notice when the change arrives, unless the discard is more than 24 hours old. A follower
  who opens the document fresh, or joins later, sees no notice. The hub's decision record is the durable trace.
- **The hub** reports its pause state and its last 20 decisions at `/api/preview/git-status`.

The user guide, `docs/guides/projects/sharing-git-projects.qmd`, states what users can rely on and the gaps they
accept.

## Where the code lives

| Piece | Rust | TypeScript |
|---|---|---|
| Decision, arrival, registry, probe, controller | `crates/quarto-git-epochs` | `ts-packages/quarto-git-epochs` |
| Startup inputs (only the extension has a startup record) | | `ts-packages/quarto-git-epochs/src/startup.ts` |
| The disk peer that uses them | `crates/quarto-hub/src/git_epochs.rs`, with `sync.rs` for the one sync function | `vscode-sync-experiment/src/core/clone/clone-sync.ts` and `project-sync.ts`, which hold the attachments, `attach`, and `reconcile` |
| Follower swap, notices, the moved message, the discard marker | The constant `git:discarded`, set in `sync.rs` | `ts-packages/quarto-git-epochs/src/swap.ts`, `notices.ts`, `moved.ts`, `discarded.ts` |
| Shared fixtures | read by both | `ts-packages/quarto-git-epochs/fixtures/` |

**Where the defects have been.** The shared fixtures keep the two implementations of the pure logic in agreement,
and they do. Every defect found after the epic (GE-18a, and V1b to V5 in the simplification plan) was in the disk
peers that use that logic. A change to `git_epochs.rs`, `clone-sync.ts`, or `project-sync.ts` therefore needs a
scenario test that checks the resulting document text and disk text, not only the decision.
Two model-based test plans now cover the composition of those pieces: an executable reference model of the contract that
a small-scope search explores exhaustively, and randomized generated scenarios, with invariants such as no loss, no
doubling, and convergence, that run over the real clone harness.

## Where to read next

- The sidecar, the index keys, the decision table, arrival, startup, and the surfaces:
  [the contract](git-epoch-registry-contract.md).
- The work in progress, and the reproduced defects it fixes:
  [the simplification plan](../plans/2026-11-30-git-epochs-simplification.md).
- The original decisions and the rejected alternatives: [the epic](../plans/2026-11-18-git-epochs-epic.md).
