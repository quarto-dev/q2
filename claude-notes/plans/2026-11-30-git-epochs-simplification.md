---
title: 'Epic: simplify git-epochs sync and fix the defects found after the epic'
date: 2026-11-30
description: 'Replaces the batch commit-or-checkout verdict with a per-file decision measured against the last-synced content, removes the retire step, and fixes five reproduced defects (three of them data loss) plus the defects found by reading and by five reviews. After the sixth review the extension keeps one Attachment per file, one reconcile, a write intent, and announces an owner discard with an Automerge change message; 52 plans with a dependency graph, tests first, a reference model and generated scenarios that guard the state machine, and a second git spike that settles how row 2 is detected.'
status: done  # rewritten 2026-12-01 from Fable's 2026-11-30 draft after a bug hunt; decisions A to M closed with Gordon 2026-12-01; split into plans 2026-12-01; second review (five agents) the same day closed N to R; the second git spike (2026-12-01) closed decision S (F-1 to F-3: index-mtime trigger, `SQUASH_MSG`, skip-worktree check); a review of F-4 to F-16 and F-20 closed decisions T to Z the same day; the third git spike (2026-12-01, macOS) closed F-10 and the delivery half of F-11 (decisions AA and AB); a fourth review by fresh readers (2026-12-02, five agents) closed AN to AT (F-58 to F-82), so every plan can start; a fifth review (2026-12-02: three builders and a simplifier, then a redesign approved by Gordon) closed AU to BC (F-83 on): one Attachment per file, one reconcile, the write intent, the discard marker on the change, mirror mode on reconcile, and 50 plans; a sixth review (2026-12-02: a builder, an adversary, and an auditor, then three verifiers) closed BF to BS (F-125 to F-143): the stale-blob guard, the buffer splice at re-pair, the detached-file rule, the write-time re-check, a detached entry with no document, and two model-based test plans, so 52 plans; a seventh review (2026-12-02: four builders, then two verifiers and the lead) asked whether each plan can be implemented in one session against today's code and closed BT to CB (F-144 to F-194): replayable generated scenarios, a three-way model, null-baseline mirrors, cut lines for six plans, and one skipped owner test
---

**Branch:** the integration line is `feature/git-epochs` (worktree `workspace-6`), not pushed. Each plan works on a
topic branch `gs/<n>-<slug>` cut from it and lands by rebase and fast-forward, as in
[the earlier epic's running rules](2026-11-18-git-epochs-epic.md#running-the-epic).
**Follows:** [the git epochs epic](2026-11-18-git-epochs-epic.md) (all plans done, plus GE-18a) and
[the registry contract](../designs/git-epoch-registry-contract.md), which this epic amends and which is normative.
Read [the overview](../designs/git-epochs-overview.md) first.
**Plans:** the directory [git-epochs-simplification/](git-epochs-simplification/) holds one file per plan: 52 after the sixth review, and 55 at the closeout (GS-28a to GS-28c, the fix plans that run D inserted): GS-1 to GS-29, with GS-3 split into GS-3a and GS-3b (and GS-3c added), GS-6 into GS-6a-1 to GS-6a-4, GS-6b-1 and
GS-6b-2, GS-12 into GS-12a to GS-12e, GS-13 into GS-13a, GS-13b, GS-13c-1, and GS-13c-2a to GS-13c-2c, GS-17, GS-19, GS-20,
and GS-23 into two each, GS-25 into three, and GS-18 reduced to GS-18b (GS-18a is merged into GS-12a and GS-18b), plus GS-18c; they are listed
[below](#plans-and-dependencies).
**Implementability and design review** (2026-12-01, after the third spike): five agents (four Sonnet and one Opus) read
the 31 plans against the code and the contract, and Gordon answered the questions that were his (decisions AC to AH). The
findings are F-21 to F-40 below. A **third review** (2026-12-01, two Sonnet agents: a builder that walked the 42 plans
in wave order, and a contradiction hunter) found F-43 to F-57; Gordon answered decisions AI to AM, and the fixes are in
the contract's eighth pass and the plans. A **fourth review** (2026-12-02: four Sonnet agents, one per
slice of the plans, and one that traced six sequences through the contract, none of whom had seen the review history)
found F-58 to F-82; Gordon answered decisions AN to AT, and the fixes are in the contract's ninth pass and the plans.
A **fifth review** (2026-12-02) asked two new questions: can a builder implement each plan as written (three Sonnet
agents, one per segment of the plans, who did not read the findings tables), and is there a simpler design (a Fable agent
that read the whole epic and the previous epic's code). Every BLOCKING and most IMPORTANT builder claims, and the
simplifier's factual premises, were re-checked by other agents before they were accepted (one claim was refuted). The
builders found 4 BLOCKING defects in the plans; the simplifier found two defects in the design as written (the
recent-state guard swallowed an extension owner's `git stash`, and the blob map was replaced wholesale for files a
decision skipped). Gordon chose to step back: four of the simplifier's six proposals were adopted (decisions AU to AX),
a spike confirmed that an Automerge change message survives fork, merge, save, load, and a Rust-to-JavaScript load, a
second spike confirmed the `changeAt` heads rule, and the plans were rewritten (F-83 to F-124; the design note is
[git-epochs-one-attachment-reconcile.md](../designs/git-epochs-one-attachment-reconcile.md)). The review of the review's own claims is in the findings table; [the contract](../designs/git-epoch-registry-contract.md) and the plans carry the fixes.
A **sixth review** (2026-12-02) asked the fifth review's question again of the redesigned plans, with three Sonnet
agents in different roles: a builder that walked the plans in wave order, an adversary that tried to break the design
with sequences, and an auditor that looked for contradictions between the plans, the contract, and the design note. Three
verifiers re-checked the claims. Gordon approved decisions BF to BO on 2026-12-02; the lead added BP for the seam names, and Gordon approved BQ to BS the same day after the plan editors found the row 6 gap. The findings (F-125 to F-143)
are below. The review added two plans, GS-3c and GS-18c, that check the state machine against a reference model and
against generated scenarios (decision BM), and decision BK confirms the splits of GS-3 and GS-13c-2 and keeps GS-12a whole, with its cut line. A second round of editing found that a clone peer's row 6 had no record to keep when no document existed; Gordon approved decisions BQ (a detached attachment may have `doc: null`), BR (`expectFail` stays), and BS (mirrors merge binary disk events) on 2026-12-02.
A **seventh review** (2026-12-02) asked an implementability question of all 52 plans: can an engineer who has never seen the project build each one in a working session, against the code as it is today? Four Sonnet agents read the plans in dependency order, two verifiers and the lead re-checked their claims, and Gordon approved decisions BT to BX (replayable generated scenarios, a three-way reference model, null-baseline mirrors, cut lines in place of splits, and one skipped owner test) and, after the editors' reports, BY to CB (a bound-file backstop condition, two accepted exceptions and scope limits, two editor choices, and three fixture judgments). The findings (F-144 to F-194) are below; the plan count stays 52.
**Second git spike:** [the spike plan](2026-12-01-git-epochs-spike-2.md) measured what each git command leaves behind,
on Linux, macOS, and Windows, and settled F-1, F-2, and F-3. [The contract](../designs/git-epoch-registry-contract.md#discards-that-leave-no-reflog-entry)
holds the resolution; GS-19b and GS-20b build the gate's new triggers, and GS-6a-1, GS-6a-2, GS-6b-2, GS-13a, and GS-13b use them.
**Third git spike:** [the spike plan](2026-12-01-git-epochs-spike-3.md) measured, on macOS, what a real VS Code does to
a clean and a dirty buffer when git rewrites its file (F-10, decision AA) and whether a hub's ephemeral message
reaches a JavaScript peer, in what shape, in what order, and to whom (F-11, decision AB). [The contract](../designs/git-epoch-registry-contract.md#after-a-decision)
holds the measured rules. Linux and Windows did not run.
**Reproductions:** The failing tests written on 2026-12-01 now live in the suites: GS-6a-1, GS-6a-2, GS-7, GS-13a, GS-13b, GS-14, and GS-15 ported them. The closeout (GS-29) deleted the original files, which remain in git history at the commit before the deletion (`git log --diff-filter=D -- claude-notes/plans/git-epochs-simplification-repros`).
**No braid strand:** this is plan work on an unpushed epic.

## Overview

Fable's design review of the finished epic (2026-11-30) found three sources of avoidable complexity. A bug hunt on
2026-12-01 reproduced five defects with failing tests and found four more by reading. Every defect comes from an
ordinary action: typing while you commit, `git switch -c`, an agent that edits one file and commits another. None is
in the shared pure functions that both implementations test against fixtures; all are in the glue
(`crates/quarto-hub/src/git_epochs.rs`, `vscode-sync-experiment/src/core/clone/clone-sync.ts`,
`vscode-sync-experiment/src/core/project-sync.ts`). GE-18a was the same kind of defect. A design review on
2026-12-01 (two independent agents, with every finding checked against the code) then found a further set in the
first pass of the new contract, and the contract was amended for them.

The three sources of complexity, and what this epic does with each:

1. **The system infers the cause of a change instead of reading the state.** `classify` returns one verdict for a
   whole batch, so one unsynced file turns a harmless operation into a checkout for every candidate (V1b, V5, R4).
   The per-file decision replaces it.
2. **A peer that is not the owner can retire a doc for everyone.** Arrival steps 2a and 2b fire on `reset --hard` and
   `git stash`, and V5 shows they also fire on `git switch -c` with an unsaved buffer. The retire step and the
   `retired` set go.
3. **The git logic exists twice** (Rust and TypeScript). Clone mode is essential and stays (B). The logic stays in
   TypeScript (C), because no defect found so far is in the duplicated logic. What would have caught the defects is
   one set of scenarios that runs through both peers and checks the doc and disk text, and the scenario runners
   (GS-4, GS-5) are the first plans after the fixtures.

What stays as it is: the blob id as the version key, the owner-written pointer, the follower swap module
(`ts-packages/quarto-git-epochs/src/swap.ts`), the gate on git's lock and state markers, the quiet window, the flat
`entries` map with generations, and the shared fixtures.

## Decisions

All settled with Gordon on 2026-12-01.

| Id | Question | Answer |
|---|---|---|
| A | When the **owner** discards uncommitted changes without changing a blob (`reset --hard`, `git stash`, `git restore`, `git checkout -- file`), is that an ordinary edit to the live doc, or a new doc? | **An ordinary edit, announced.** In a shared session the owner's uncommitted changes include the collaborators' edits, because the owner writes them to its disk, so a discard removes their work from the live view whichever way it is handled. As an ordinary edit, everyone stays in one doc, the doc's history keeps the discarded text, keystrokes typed at that moment merge as concurrent edits, and `git stash pop` brings the text back by merging. Retire, the alternative, moved everyone to a new doc, stranded their keystrokes, split clone peers, and left the old text in a doc nobody can open. The owner announces the deletion (see E) |
| B | Does the extension keep its git logic (clone mode and origination from a git clone)? | **Yes.** Clone mode is essential. Fable's "drop it" branch is removed |
| C | Does the extension run the probe and controller in TypeScript, or read them from a `q2` subprocess? | **TypeScript.** Every confirmed defect is in the glue, which a subprocess would not touch, and a subprocess adds a protocol and Windows process handling. Both reviewers agreed |
| D | The four choices the contract made that the first plan did not specify | **All four accepted.** The status route reports the decision table's `row` and, for an arrival, an `arrival` case instead of `step`. Startup runs the decision against a record that also stores each file's baseline, as a hash. The event name `moved-forward` stays for the relabel. The startup fixture replaces its old schema, and scenario steps are tagged by peer |
| E | How reliable is the discard notice? | (mechanism superseded by AX) **Best effort.** One ephemeral message per document, sent after the deletion merges. A follower that is disconnected or joins later does not see it, and the decision record is the durable trace. A durable index marker was rejected: the owner's row 2 writes no index change, so it would be a new write. The text stays "discarded uncommitted changes"; an author who undoes an edit by hand and then commits something else can trigger it, and the effect on followers is the same, so that is accepted |
| F | What does a clone peer show at row 2? | **A row-specific notice**, `NOTICE_STOPPED_SYNCING`: the file stopped syncing because the user discarded or stashed changes, and resumes when its text matches the shared version again. The contract states the reattach rule (`maybeReattach` already implements it) |
| G | How does a peer keep a relabel from orphaning the old blob? | **Per-peer repair keyed to the blob the peer attached at.** A peer re-registers `(path, attach blob, doc)` when that key disappears. A row 6 doc has no attach blob, so repair leaves it alone and V2 stays fixed. Keeping the old entry on relabel was rejected: it brings back the overwrite of the owner's working tree when someone checks out an old commit |
| H | What does startup do with no record, a corrupt record, or a baseline whose heads are missing? | **Run the decision with no usable baseline**: `blobChanged` true, `diskEqSynced` false, `plainCommits` false. A clean file arrives (row 5), a dirty one takes row 6. Arrival never sees a disk that differs from the blob |
| I | How does the extension keep its baseline consistent? | **Pair it with the binding mirror's text and heads at save time**, and check before every merge that the text at the baseline heads hashes to the key. A failed check means no usable baseline (H) |
| J | What happens to a file that is absent from the disk (a sparse checkout)? | **The absent-disk rule**: not a candidate, never merged, never a deletion unless a watcher delete event arrives while the gate is open. Excluding `skip-worktree` files is deferred; the rule makes it unnecessary for safety |
| K | How does `diskEqSynced` treat line endings? | **The hub compares line-ending variants** of the disk text against its raw checkpoint hash. No schema change. The alternative of storing a second normalized hash was rejected as a persisted-format change for little gain |
| L | What about a dirty owner that loses a creation race, and offline creators? | **Accept, document, and pin the end state with a scenario.** The race needs two creations at the same moment, which hub startup and extension origination avoid; clean losers converge |
| M | Phase 4 scope | **One JSON scenario format and two interpreters** (the hub's integration-test rig, the extension's clone harness), plus one real-binary smoke scenario. Each fix plan adds its own scenario |
| N | What does row 4 do when another document is already canonical at the new blob? | **Arrive only when the disk equals the blob; otherwise relabel.** After `reset --mixed` or `--soft` the disk holds the undone commit's text, so a Join would overwrite uncommitted work with another document's text. The relabeled document that loses the tie is handled by ordinary re-evaluation (an owner keeps it, a clone peer detaches). The decide fixture carries `arriveIfCanonicalElsewhere` |
| O | What happens when a clone peer's row 2 file fails to reattach after a stash pop? | **`NOTICE_DETACHED` at the first disk event that fails the reattach test**, once per file, and `NOTICE_STOPPED_SYNCING` says files "can" resume. Without it, a file stays detached when collaborators edited the doc during the stash, receives no edits, and shows nothing |
| P | When may a peer repair a registry key that another peer removed? | **Only while the peer's attach blob still equals its current HEAD blob for the path.** The attach blob has a lifecycle (arrival sets it, a relabel moves it, a detach, a rebind, or a switch clears it) and is persisted with the startup record. Repair that ignores the condition undoes every relabel and an amend, and a later checkout of the old commit then Joins over the working tree |
| Q | How are the oversized and under-connected plans fixed? | **GS-12 splits into GS-12a (baseline from writes and merges) and GS-12b (the bound-buffer save), and GS-6 into GS-6a (rows 1, 2, 5, 6) and GS-6b (rows 3 and 4, line endings, absent disk); decision AH splits both again.** Two edges are added: GS-16 waits for GS-14, and GS-18 waits for GS-17. The critical path grows by two waves |
| R | Which step kinds does the scenario format gain? | **`sync`, `peerRegister`, `peerRelabel`, `bufferOpen`, and `bufferSave`.** Without them the runners cannot express V1b (a sync before the expectation), V2, RF4, or the race (a foreign peer's sidecar change), or V4 and V5 (a buffer opened and saved). A restart step is not added; GS-16's scenario is optional |
| S | How does a peer notice a `git restore` or `git checkout -- file`, which write no reflog entry, and what else slips past the gate? (F-1 to F-3, second spike) | **The gate also closes when the `.git/index` mtime changes** (every command that rewrites working files does this, on Linux, macOS, and Windows), **and a disk-event test requests a decision as a backstop** (blob unchanged, disk equals the blob, disk differs from the baseline); the test never decides by itself. `SQUASH_MSG` joins the marker list. A watcher delete of a `skip-worktree` file is treated as absent. `checkout <rev> -- file`, `stash pop`, `cherry-pick -n`, and `merge --squash` are author edits (row 1), and the closing commit of a squash or `cherry-pick -n` relabels (row 3, an accepted gap). Gordon's option C alone was rejected as the trigger, because it needs a second decision path |
| T | What is the extension's baseline key, and where does "binary" come from? (F-6) | **One function, `baselineKey(bytes, binary)`, in the shared TypeScript package**: `sha256:` and the hex digest of the CRLF-normalized UTF-8 text, or of the raw bytes when `binary`. `binary` comes from the document kind (the extension list that `quarto-automerge-schema` and `quarto-project-files` mirror), and the NUL sniff in `probe.ts` leaves the baseline path (its only caller, `dirty.ts`, already branches on the document kind). The hub keeps its raw checkpoint hash and the line-ending variants. Nothing compares one peer's baseline with the other's, so the two forms need not match. GS-1 writes `baseline-key.json`, GS-3 the function |
| U | What does each peer check before it uses a baseline, and who runs the catch-up merge? (F-4, F-8) | **The extension checks that the heads are in the history and that the text at the heads hashes to the key; the hub checks only that the checkpoint heads are in the history, under both policies.** Under `ReadOnly` the hub's checkpoint pairs the current heads with the disk hash by design. The **catch-up merge is the extension's alone**: the hub's ordinary sync already forks at its checkpoint every 5 s. The hub's ordinary-sync fallback for an invalid checkpoint (fork at the current state, disk wins) stays, because skipping it would let a write-back overwrite the user's disk edit; it is an accepted gap. A *decision* never takes it (no usable baseline is row 5 or row 6) |
| V | How does a bound buffer interact with the baseline and the catch-up? (F-5, F-7) | **A save advances the baseline only when the binding mirror's text equals the saved text, and the catch-up skips every file with a bound buffer.** The mirror can include a remote edit the buffer has not received; the next converged save advances the baseline, and a stale baseline in between is harmless because the catch-up never touches bound files. Step 5 (buffers) is their only path. GS-12b and GS-14 each pin it with a test |
| W | How does the extension treat a line-ending-only edit? (F-12) | **As an ordinary edit.** The key folds CRLF, so the decision's `diskEqSynced` is true and the file is not a candidate; ordinary sync and the catch-up compare raw text, and the catch-up reads the document's text at the baseline heads (which the check already needs) and compares it byte for byte, so no second hash is stored. Ordinary sync is unchanged. Nothing is swallowed, and with `autocrlf=false` the edit reaches the document as git sees it |
| X | What shape does `arrival.json` take, and when? (F-16) | **The contract's shape (`role`, `policy`, `case`; no `blob`, no `retiredByOther`), in `arrival-cases.json` beside the old file until GS-24** deletes the old file and renames the new one. GS-1 writes it, GS-2 and GS-3 add an `arrival_case` function that reads it, and the old step 5 (dirty) rows move to `decide.json` as row 6, because arrival never sees a dirty disk. The additive rule of GS-1 is kept: the old arrival code still reads the old rows |
| Y | How does the discard message get built and received? (F-11, design half) | (mechanism superseded by AX) **The hub encodes `{type, peerId}` with `ciborium`** (already in the workspace through `quarto-hub-provider`; `quarto-hub` adds it), because samod's `broadcast` takes raw bytes and the JavaScript peers read only CBOR. **A receive window with per-sender, per-document deduplication and an injected clock defines the batch** (GS-9). **Every follower surface listens, including a clone peer**, whose disk the owner's discard rewrites (GS-11 for browsers, GS-17 for the extension, with a check that the subscription exists). Delivery to a peer that has the document open but not the index, ordering against the deletion's document change, and late receivers were measured in the third spike (decision AB) |
| Z | How are the hot-file plans ordered? (F-20) | **GS-15 waits for GS-14, and GS-10 waits for GS-8.** GS-14 and GS-15 share the catch-up and reconcile paths; GS-8 and GS-10 share the hub's decision recording. The edges add no wave to the critical path: GS-15 moves to wave 6 and still lands before GS-23, and GS-10 moves to wave 5 and GS-22 to wave 6, which still land before GS-24 |
| AA | What does the extension do with a buffer when git rewrites its file? (F-10, third spike) | **The contract's rule stands, now measured.** VS Code 1.146.0 reloads a clean buffer within 90 to 185 ms as one minimal edit event that follows the file watcher's event by 1 to 4 ms, and keeps a dirty buffer with no document event at all. A later save or autosave is refused with a non-modal "content of the file is newer" error (Compare, Overwrite) and leaves git's text on disk. So a detach (row 2 or 6) leaves the buffer alone and a stash cannot be undone by a plain save, a dirty buffer at a same-document row 5 resets with `NOTICE_EDITS_NOT_KEPT`, and the binding keeps a clean buffer's reload event out of the document. No code may wait for a document event after a rewrite |
| AB | How does the discard message reach a JavaScript peer? (F-11, delivery half, third spike) | (mechanism superseded by AX) **Decision Y's design stands, with measured details.** A peer with the document open (the index is not needed) receives the message already decoded to a plain object in `{ handle, senderId, message }`, with `senderId` the hub's samod peer id; a peer with only the index, a late joiner, and a disconnected peer get nothing, and a reconnect replays nothing. The document change arrived first in 200 of 200 trials, so the hub does not wait before it sends, and receivers still must not rely on the order. Bursts of 50 were delivered whole and in order. Invalid CBOR is dropped with a log line, so the encoder test is a safety net, not a hard gate, but the parser must validate the shape, since an ASCII string can decode as a CBOR string. The receive window's default quiet interval is 300 ms (a choice: the observed gaps were 4 to 54 ms), a parameter that GS-9 exposes |
| AC | What does the extension do with a dirty bound buffer after git rewrote its file, and with an owner's row 2 on a bound file? (review F-22, F-40) | **An owner's row 2 on a bound file merges the disk into the document at the baseline's heads (corrected by decision AJ; first written as the mirror's), advances the baseline, and only then announces; a dirty buffer is never refilled, because a WorkspaceEdit leaves it dirty and VS Code still refuses its saves (checked on VS Code 1.146.0, macOS: only File > Revert clears it).** The peer shows `NOTICE_EDITS_NOT_KEPT`, whose text tells the user to revert the file. The experimental setting `quartoHub.git.autoRevertDiscardedBuffers`, **off by default**, reverts the buffer itself (it shows the editor and runs `workbench.action.files.revert`). The docs say to revert manually, or to enable the setting. No popular VS Code extension reconciles a buffer with a git rewrite itself, so the default leaves that to the user |
| AD | How does a relabel assign a generation? (F-25) | **The document's existing generation only when no document is registered at the new blob; otherwise `max + 1`.** A relabel never displaces an established document: a squash merge and `reset --mixed HEAD~1` no longer make the relabeled document win the tie and Join clean peers to the hub's live text. Decision N's text (the relabeled document loses the tie) now holds |
| AE | What covers a file that does not participate (untracked, or with a `filter`, `ident`, or `working-tree-encoding` attribute)? (F-26) | **The extension keeps a baseline and the catch-up covers every synced file without a bound buffer, participating or not.** No decision ever acts on a non-participating file. This closes V3 for LFS and untracked `.qmd` files. A binary document's catch-up replaces the content (last writer wins, as ordinary sync does) |
| AF | Where does the hub merge an owner's row 2 deletion, and what stops the backstop from re-firing? (F-21, F-30) | **Inside the decision, through an ungated sync, before the gate opens; the merge advances the checkpoint.** A backstop built on state alone looped (a decision, a sync that the backstop skipped, another decision). The backstop also never fires for a file with no checkpoint yet, compares the disk with the blob by the tracked blob id (no subprocess, no blob read), and calls a new controller method that requests a decision. The discard message goes out after this merge |
| AG | What are the baseline's update points, and what shape does the startup record take? (F-23, F-24, F-27, F-33) | (the record shape amended by AU and BB; the seven update points replaced by AV) **Seven points, not three: a write, a merge, a bound save, an arrival's Create, Attach, or Join, a startup attach, a reattach, and a clean bound buffer after a splice.** The record is version 2: `{head, blobs, baselines: {path: {key, heads, doc}}, attach: {path: {blob, doc, gen}}, detached}`, written on every advance (debounced, serialized), seeded by origination, and pinned in GS-12a and GS-3, which removes GS-16's wait for GS-18's persistence. One function, `mergeDiskAtBaseline` (built on `changeAt`), does every disk-to-document merge in the extension |
| AH | Which plans are split? (F-41) | **Nine splits (counting GS-19 and GS-20 as separate plans) become twenty files, so 31 plans become 42 (decision AM then adds two): GS-6a, GS-6b, GS-13 (three), GS-17, GS-18, GS-19 and GS-20 (two each), GS-23, and GS-25 (three).** Splits take letter suffixes and renumber nothing. GS-23a (the extension) goes before GS-23b (the shared package), because the extension must stop using `retire` and `RegistryView.retired` before the package drops them. GS-15 now waits for GS-17a, so that the bound-file send reuses GS-17a's send function |
| AI | How does the extension keep a baseline from going stale across a kill or an unbind? (F-44) | (unbind clause amended by BI) **Persist the record synchronously after each advance (never debounced), skip the catch-up for a file whose disk already equals the document's current text, and re-pair or drop a baseline when a bound buffer unbinds with a mirror that differs from it.** A baseline one advance old after a kill made the catch-up apply a remote edit twice ("abc", a remote edit to "abcX", then `changeAt(H0, updateText "abcX")` gave "abcXX", reproduced on Automerge 3.5.0); a refused save followed by a closed tab did the same. The cost is one small write per advance |
| AJ | What happens to the binding under a dirty buffer that git rewrote, and where does an owner's row 2 fork? (F-45) | **The binding goes inert until the buffer is clean, then re-pairs; an owner's row 2 merges the disk at the baseline's heads, not the mirror's.** A live binding rejected the next keystroke and refilled the buffer from the document (or spliced at offsets the document no longer had), and a fork at the mirror's heads deleted the user's unsaved typing from the shared document. Forking at the baseline keeps typing that is already in the document and deletes only the discarded text. This corrects decision AC's "at the mirror's heads" |
| AK | What does a hub file with no checkpoint get at a switch? (F-46) | **No usable baseline: row 5 when the disk equals the blob, row 6 otherwise**, as the contract says; only the disk-event backstop never fires for it. GS-6a-1's test bullet that called such a file "not a candidate" was wrong |
| AL | How is a clone peer's discard of a tracked file that does not participate (a `filter`, `ident`, `working-tree-encoding`, or LFS file) handled? (F-50) | **An accepted gap with a pinning scenario**, listed in the contract and the user guide. Such a file is never a candidate, so its restored text reaches the document through the catch-up as an ordinary edit; the other peers cannot detect these attributes cheaply, and an untracked file cannot be restored at all |
| AM | Which plans are split in the third review? (F-56) | **GS-12a becomes GS-12a (key, record version 2, persistence, `docTextAt`) and GS-12c (`mergeDiskAtBaseline` and its callers); GS-6a-1 becomes GS-6a-1 and GS-6a-3 (row 5 through `arrival_case`).** GS-1, GS-13a, GS-13c, and GS-15 stay whole. 42 plans become 44. GS-14 waits for GS-12c, GS-6b-1 waits for GS-6a-3, and GS-16 waits for GS-17a (its first-start test reads the record `originate` writes) |
| AN | When does the extension's baseline first exist, and what does ordinary sync do without one? (F-60) | **GS-12a seeds a baseline the first time a file attaches, by any path:** a startup attach, an arrival's Create, Attach, or Join, a reattach or Adopt, and `followPointer`. Nothing seeded one before GS-13a, so GS-12c's rule "never merge a file with no usable baseline" would have stopped clone mode from syncing disk edits and left untracked and `filter` files out of the catch-up. A file whose baseline was dropped later still takes ordinary sync's old merge at the document's current state, an accepted gap that the hub already has |
| AO | What does a bound buffer do after git rewrote its file, and how does it come back? (F-61) | (re-pair order amended by BG) **A dirty buffer's binding is inert, also from birth; it leaves that state when the host reports the buffer clean (five check points); and re-pair merges the disk into the document at the baseline first, then sets the buffer from the document.** The earlier rule, "read the document and apply it to the buffer", overwrote text the user had chosen to keep (a revert after `git stash pop`, or Overwrite) at the next save, and no plan named the signal. The notice is a new constant, `NOTICE_REVERT_BUFFER`; `NOTICE_EDITS_NOT_KEPT` keeps its old meaning, because editor-only code and tests pin it |
| AP | Can the catch-up apply a remote edit twice after a kill? (F-62) | (the look-back amended by BH) **Only beyond a bounded window: the guard also recognizes a disk that equals the document at the current heads or after any of its last 50 changes, and advances the baseline to the matching heads.** The old guard compared the disk only with the current text, so a later remote edit made the catch-up fork at the stale baseline and insert the first edit again. Writing the record before the disk write was rejected: the same kill then looks like a row 2 discard, and an owner deletes text for everyone. More than 50 later changes is an accepted gap |
| AQ | What if the disk changes between the decision and arrival's write? (F-63) | **Arrival re-reads the disk right before it creates, writes, or registers, and takes the row 6 action when the disk no longer equals the blob.** The decision measures once, and the 5 s wait for an unavailable canonical document left a window in which a Join overwrote another tool's output |
| AR | Is the read-only viewer a receiver of the discard message? (F-64) | **No.** The viewer mounts no notice region and its re-render already shows the deletion. `hub-client` (also the editor that `q2 preview --ui editor` serves) is the browser receiver, and it subscribes only on the documents it shows |
| AS | Which plans split in the fourth review? (F-80) | **GS-13c becomes GS-13c-1 (notices, reattach) and GS-13c-2 (buffer rules), and GS-6a-1 hands decision U's validity tests to the new GS-6a-4.** 44 plans become 46. GS-17a, GS-16, and GS-11 are heavy and stay whole |
| AT | What about `git stash pop` after a stash with a collaborator's edit pending? (F-65) | **An accepted gap**, stated in the contract, the overview, and the user guide. Ordinary sync writes the collaborator's text into the cleaned tree and git refuses the pop; no text is lost |
| AU | How many places keep a synced file's state in the extension, and how does the hub's blob bookkeeping behave when a decision skips a file? (simplifier proposal 1; F-91, F-98, F-111) | **One `Attachment` per synced file** (`doc`, `blob`, `gen`, `state`, `baseline`, `pending`), created and replaced only by `attach()` with required fields, plus `detach`, `relabeled`, and `markRemoved`. `blob` is the blob at which a row was last applied to that path, set per file in both peers, never replaced wholesale, so a file a decision skipped is decided again. The hub's `last_tracked` and `generations` become one `HubAttachment` map; the hub keeps its per-file latch, and removals come from the unfiltered tree. This replaces the parallel `blobs`, `detached`, `removed`, `genOf`, attach map, and baselines map, and merges the former GS-18a into GS-12a |
| AV | How does a disk change reach a document in the extension? (simplifier proposal 3; amends U) | **One serialized per-file `reconcile`** (its core is `mergeDisk`) replaces `mergeDiskIntoDoc`, `onDocChange`, `onDiskChange`, `writeDoc`, and the catch-up; the decision calls it ungated for every attached unbound file, which is the former catch-up. Own writes are derived from the baseline and intent keys, so `lastWritten`, `ownWrites`, and `noteWritten` go. One baseline rule with three observers (`attach()`, `reconcile`, `pairBound`) replaces the seven update points of decision AG. The hub's `sync_document` is unchanged |
| AW | How does the extension survive a kill between a write and its record, without a guard that swallows a real revert? (simplifier proposal 2; amends AP; F-92) | (the look-back amended by BH) **A persisted write intent.** Before each document-to-disk write the peer records `pending = {key, heads}` beside the old baseline; at restart a disk whose key equals `pending.key` adopts it, and one that equals the baseline drops it. The recent-state look-back (current heads and the last 50 changes) runs only for a `suspect` file after an unclean start (`clean: false` in the record). In steady state a disk that returns to an earlier text, such as an owner's `git stash`, is a deletion. A spike confirmed that `changeAt` at the baseline heads returns heads whose text equals the disk text, even with concurrent remote edits |
| AX | How is the owner's discard announced? (simplifier proposal 6; replaces the mechanism of E, Y, AB) | **An Automerge change message, `git:discarded`, on the owner's row 2 merge** (hub: the fork's transaction; extension owner: `changeAt` with a message). Receivers read `getChangesMetaSince`. No CBOR, no `ciborium`, no receive window with sender dedup, no ephemeral listener. The marker rides on the deleting change, so it cannot arrive before the deletion, and a reconnecting follower receives it. Decision AR (the viewer is not a receiver) and the notice texts stay. The one step that no spike ran is a live samod-to-automerge-repo sync; GS-17b and GS-25a check it, and the ephemeral design is the fallback if it fails |
| AY | What does a receiver do with a replayed marker? | **A fresh load announces nothing** (the receiver's `seen` heads start at load); **a reconnect announces once, as an aggregate; a marker whose `time` is more than 24 hours behind the receiver's clock is ignored**; a `time` of 0 counts as fresh. The owner role does not run the receiver |
| AZ | Do mirror folders move onto `reconcile` in this epic? | **Yes, as GS-12e** after GS-12c. Two merge paths would keep the duplication the redesign removes. GS-12e deletes the old four functions. It changes one behavior: a mirror now merges binary disk events (the old `onDiskChange` ignored non-text documents) |
| BA | Does the Rust crate keep its `startup` module? | **No.** The module has no caller outside `crates/quarto-git-epochs`, and the hub runs no startup decision. GS-2 adds no `startup_inputs`, GS-22 deletes `startup.rs` and its test, and the startup fixture is read only by TypeScript, with no `docMatches` and no attach map |
| BB | The record shape and four small answers | **Record version 2 is `{version, clean, head, files: {path: {doc, blob, gen, state, baseline, pending}}}`** with `UrlHeads` everywhere (hex heads and `UrlHeads` throw when mixed; `handle.changeAt` returns `UrlHeads` or `undefined` for a no-op). **GS-12c measures the record write at 1,000 and 15,000 files**, and the record becomes an append-only journal only if that fails. **A persistent hub that reuses `sync-state.json` is out of scope** (G19). **Row 6 and Create take the disk text**, not a dirty buffer's text |
| BC | Which plans change shape? | **GS-3 splits into GS-3a (the key) and GS-3b (the pure functions and the record type); GS-13c-2 into GS-13c-2a (the inert hook, `bufferStale`, the dirty-buffer rule), GS-13c-2b (leaving inert and the re-pair), and GS-13c-2c (the auto-revert setting); GS-12d (recovery) and GS-12e (mirror) are new; GS-18a is merged into GS-12a and GS-18b.** The GS-9 edges of GS-10 and GS-17a go (the constant comes from GS-1). 46 plans become 50, and the critical path grows from 19 to 20 plans |
| BD | When is a dirty buffer's binding inert, now that the rewrite can happen before the buffer binds? (consistency audit; F-120) | **`Attachment.diskRewritten`** is set when git rewrote the file at a decision or at startup, or the peer's own reconcile, attach, or restore wrote it, while no buffer was bound; **at bind time** `bufferStale = diskRewritten && buffer is dirty`, and the flag clears. This covers a dirty buffer that VS Code restores and the peer binds after `startClone` returns, and it leaves an untouched file's dirty buffer live (no spurious notice). `markBufferStale` (GS-13c-2a owns the body) is stale when the buffer is dirty and the attachment is detached or a decision or the startup pass is in progress |
| BE | The pinned seams of the new core, and one edge | **`mergeDisk(rel, o?: { message?, noBaseline?: 'merge-at-current' \| 'skip', backstop?: boolean }): Promise<MergeResult>`** (GS-12c), defaults `noBaseline: 'skip'` and `backstop: false` so a decision, an owner's row 2, and a re-pair never merge without a baseline and never run the backstop; `reconcile` passes `'merge-at-current'` and `true`; a `message` also passes `time`. **`CloneHost.backstop(rel, disk): boolean`** is synchronous. **`relabeled(rel, blob, gen: number \| null)`** changes only `blob` and `gen`. **GS-17b waits for GS-17a**, which alone adds `isOwner()` and the owner harness `makeCloneEnv(hub, files, { owner: true })`; a scenario may name `owner` in `peers`. The registry's repair is `repairAttached` (Rust `plan_repair_attached`) |
| BF | Does ordinary sync merge a file whose attachment blob differs from HEAD's blob? (F-131) | **No.** After a decision drops a file (read failure, `cat_blobs` failure, failed attach), the attachment keeps its old blob (AU), and git has rewritten the file. Ordinary sync would merge git's rewrite into the old document as an author edit, and the next decision would read it as row 4 (relabel). For a participating file whose attachment blob differs from the HEAD blob (the tree the last decision read), ordinary sync requests a decision through the existing request path and its per-file latch, and returns without merging or writing. Hub: the ordinary path of `sync_document_gated` does it next to `backstop_after_read`. Extension: `reconcile` does it before step 3, through the new synchronous `ReconcileHost.staleBlob(rel)`; a decision's ungated pass skips the files the decision dropped. The disk-event backstop condition is unchanged |
| BG | How does a binding leave the inert state? (F-130; amends AO and AJ) | **By splicing the buffer, not by merging the disk at the baseline.** A clean buffer equals the disk, so at leave-inert the buffer text is the user's truth. Re-pair clears `bufferStale`, splices the difference between the buffer text and the binding mirror's text into the document at the mirror's heads, as for an ordinary local edit, and calls `pairBound`. `mergeDisk` at the baseline is no longer part of re-pair: the baseline an owner's row 2 writes cannot contain typing the document already holds, so a disk merge there inserted the saved text a second time (types T, owner stashes, the user clicks Overwrite: "abcXT" against "abc" at `H'`). After `git stash pop` and Revert the buffer takes the disk text, so the reverted typing leaves the document, as the user asked; concurrent collaborator edits made during the inert window survive, because the splice is relative to the mirror's heads |
| BH | Does the recent-state look-back apply to the owner's row 2? (F-133; amends AP and AW) | **No.** `mergeDisk` with a `message` skips the look-back; it runs only for a plain `reconcile` of a suspect file, where it guards the peer's own interrupted write, which the write intent already makes exact. After an unclean start the look-back found the stashed-away text among recent states, merged nothing, and `reconcile` wrote the document back over git's clean tree. Accepted gap: a user's external undo-and-save while the extension was down, on a suspect file, reads as the peer's own state, and the undone text is written back |
| BI | When does an unbind null the baseline? (F-135; amends AI) | **Only when key(disk) differs from the baseline's key.** With an unchanged disk a fork at the baseline is a no-op, so the doubling that motivated AI cannot occur, and `reconcile` then writes the document to the disk (decision V puts the typing in the document). This stops a "Don't Save" close from deleting collaborators' text through the no-baseline fallback |
| BJ | What about a kill between the record write and the document store's flush? (F-134) | **An accepted gap.** The record can name heads the store lacks; the baseline is then unusable and an owner may take row 6 (a new document and a pointer flip for all followers). No text is lost. The peer does not flush the store before every baseline commit (a disk write per reconcile write); it flushes at dispose. Direct fixes: a restored `pending` is validated (heads in the history, text hashes to the key) before it is adopted as the baseline, and the GS-12a harness `abort()` does not call `Repo.shutdown()`, so a test can produce a kill that beats the store |
| BK | Which splits does the sixth review confirm? | **GS-3 into GS-3a and GS-3b; GS-13c-2 into GS-13c-2a, GS-13c-2b, and GS-13c-2c.** GS-12a stays one plan with its cut line |
| BL | Where does the ephemeral discard fallback live now? | **In git, as a pointer.** The spec is `git show fc2d353f0^:claude-notes/designs/git-epoch-registry-contract.md` (the "Presence messages" and "Discard marker" sections of the ninth pass). The contract, the design note, GS-17b, GS-25a, and Risks name that command instead of "the contract's earlier text" |
| BM | Are model-based tests added? | **Yes, two plans.** GS-3c is an executable reference model with an exhaustive small-scope check (pure TypeScript, no git, no disk); GS-18c is a seeded generator of scenarios over the real clone harness, with invariants, kill injection, and shrinking. GS-12c conforms to the model, and GS-23a waits for GS-18c. 50 plans become 52, and the critical path grows from 20 to 21 plans |
| BN | How does `decide` treat a detached file? (F-132) | **A detached file with an unchanged blob is not a candidate (row `-`); one whose blob changed is decided like a file with no usable baseline, and a relabel (rows 3 and 4) never applies to it.** `decide` gains the input `stayDetached` (true when `state === 'detached'` and the blob is unchanged, the rule startup already used). The hub has no detached state, so its fixture rows carry `stayDetached: false`. Without it, `detach()` nulls the baseline, a clean detached file takes row 2 again, with its notice, at every later decision, and a detached peer's own commit relabels the shared document |
| BO | Does `reconcile` re-check before it writes? (F-137) | **Yes.** After persisting `pending` and immediately before the disk write it runs the synchronous gate `check()` again and re-reads the disk; if the gate closed or the disk no longer equals D, it drops `pending`, records the file as deferred, and does not write. The hub's `sync_document_gated` has the same read-then-write gap and keeps it as a pre-existing, accepted gap (git's write window is milliseconds; the `skip_file` 500 ms guard and the second gate check stay the mitigation) |
| BP | Which seam decisions does the sixth review pin? (F-138) | **GS-12c's ungated pass passes `noBaseline: 'skip'`** (a decision never merges at the current state; only an ordinary `reconcile` does). **`MergeResult` keeps the object shape `{ outcome, heads? }`** with outcomes `'skipped-equal' \| 'unchanged' \| 'merged' \| 'merged-at-current' \| 'no-baseline' \| ...` (GS-12c owns the final list). **The hub keeps a `head_blobs` cache** (path to HEAD blob, filled from the decision's tracked list and the startup `ls_tree`; a cache, not attachment state) for decision BF's guard in `backstop_after_read`. **`attach()` gains a `deferPersist` option** that the startup loop uses (one awaited `records.flush()` at the end). **The splice and `resetBuffer` primitives belong to GS-13c-2b** (GS-15 reuses them). `CloneSync` owns `reconcile`, `mergeDisk`, and `pairBound`; `CloneHost` carries none of them. Gordon confirmed on 2026-12-02 the choices that earlier rounds had made without sign-off: the hub's `head_blobs` cache, the `deferPersist` option, splice and `resetBuffer` in GS-13c-2b, the `originate` record-after-flush window as an accepted gap, and leaving the hot-exit revert-notice question unmeasured until GS-28 (which may add a bind-time buffer-equals-disk guard if the notice proves spurious) |
| BQ | What does a clone peer record at row 6 when there is no document to attach to? (F-139) | **A detached attachment may have `doc: null` and no handle.** The entry means "decided at this blob; nothing shared to attach to", with `blob` set to HEAD's blob, `gen: null`, `state: 'detached'`, `baseline: null`, and `pending: null`. A clone peer's row 6 attaches then detaches when a canonical document is registered at HEAD's blob and loads, and otherwise calls the new mutator `detachNoDoc(rel, blob)` (GS-12a); either way `NOTICE_DETACHED` shows once and `stayDetached` (decision BN) keeps the next decision quiet. The record loader accepts a null `doc` only in state `detached`; `restore` skips the document load for it; GS-18b shows the ordinary detach notice with "Adopt shared version" when the key `(path, blob)` appears in the registry, and the entry keeps `doc: null` until the user adopts. The model (GS-3c) includes the state and the event "registry gains the key" |
| BR | Does GS-24 delete `expectFail`? | **No.** It keeps the scenario step property `expectFail` (a git command that fails by design, such as a `git rebase` that stops for conflicts) and both interpreters' support for it. It changes only `rebase-stopped.json`'s expectation from `{"verdict": "none"}` (a `classify` concept that GS-24 deletes) to `{"rows": {}}`: no row is decided while the marker holds the gate closed |
| BS | Do mirrors merge binary disk events? (GS-12e) | **Yes; Gordon confirmed it on 2026-12-02.** A mirror runs the same reconcile as a clone peer, so a changed binary file replaces the document's content (last writer wins), and a binary event with unchanged bytes (a `touch`) changes nothing because the key compares bytes. GS-12e no longer blocks on a question; it records the confirmation and adds the `touch` test |
| BT | Can a generated counterexample be replayed, and what does a CI run cost? (F-159) | **Yes: the shared scenario schema gains the extension-only step kinds `restart`, `kill`, and the buffer steps the generator needs.** GS-4 owns a step dispatcher (an unregistered kind fails loudly) and registers `restart`; the plan that adds the harness capability registers its step (GS-13a registers `kill` and the buffer steps), so no edge is added. The Rust interpreter (GS-5) skips, as a whole, a scenario that contains an extension-only step, and asserts the skipped count. GS-18c measures its per-sequence cost before it fixes any seed count; CI runs a fixed list of about 20 seeds with no kills (the `GE18C_SEEDS` and `GE18C_KILLS` knobs name the larger sweeps), and the kill sweep runs by hand or nightly. A shrunk counterexample is written to `fixtures/scenarios/regression-<seed>.json` and replays in GS-4's interpreter |
| BU | What does GS-3c's model cover, and must GS-12c conform to it? (F-157) | **A three-way token merge (baseline, disk, document) over `decide`, the attachment lifecycle, the stale-blob guard, ordinary sync, and the dirty-buffer rule, with the registry as a plain map; two files at depth 4; exported as `@quarto/quarto-git-epochs/model`.** GS-12c does not conform to the model and the edge GS-3c to GS-12c goes: GS-18c, which waits for GS-3c, is the conformance test, because it runs the model's invariants against the real code |
| BV | How do mirror folders keep a baseline when they have open buffers? (GS-12e, F-158) | **They keep none.** A mirror's attachments have `baseline: null` and `reconcile` runs with `noBaseline: 'merge-at-current'`, which reproduces today's merge against the current document, so an open buffer cannot double. A mirror has no `pairBound`. `MergeResult` carries what the mirror needs to log `edited-offline`, so the two existing assertions keep passing |
| BW | Are GS-23a and GS-25b split? (F-160) | **No: each states a cut line.** GS-23a: the `retired`, `superseded`, and `resets` readers and the e2e helpers; then `switchTo` and `setInert`; then the gate's `held` option. GS-25b: H5, H2e, the audit, and the goldens; then the demo; then the real-VS-Code notice scenes, whose window helper and toast reader the plan names. GS-7, GS-13c-2a, GS-18b, and GS-18c state cut lines too. The plan count stays 52 |
| BX | What happens to the owner's `reset --hard` test between GS-13a and GS-17a? (F-161) | **GS-13a skips it, with a comment naming GS-17a, and records the exception to the green-suite rule in its "Notes from the run".** The owner runs the clone column until GS-17a. GS-17a re-enables the test rewritten for the new behavior (R2), and GS-23a no longer deletes it. Nothing is pushed in between |
| BY | Does the bound-file disk-event backstop need a fourth condition? (GS-13b) | **Yes: the disk text must differ from the binding's mirror text.** A save writes the mirror's text, so a save that types back to HEAD's text would otherwise request a decision that reads the file as row 2 and detaches it. A `git restore` still fires, because the mirror holds the typing. The contract and the design note carry the condition; GS-13b tests both orders of the save and watcher events, and GS-28 measures the real order |
| BZ | Which scope limits and exceptions does the seventh review accept? | **GS-12a's part A is a stopping point, not a green landing** (the restart cases of `clone-modes.test.ts` stay red until part B; no transitional shim), a second exception to the green-suite rule after BX. **GS-18c's kill coverage is limited** to step boundaries and the `beforeDiskWrite` and `afterDiskWrite` hooks: a kill between two record writes is unreachable without a `RecordQueue` seam, the `legacyCatchUp` counterexample is dropped, and "file unreadable" and "failed attach" are off the generator's menu; the hub and GS-12d's targeted kill tests cover those windows |
| CA | Two behaviors the editors chose | **The clone peer retries a failed batch `catBlobs` once per candidate path** and drops only the paths whose own call throws (GS-13a); the hub still drops the decision's blobs as a whole, an accepted difference. **GS-6a-1's row 5 mapping of the old arrival's retire-family actions is interim** (`RetireCreateFlip` runs `JoinAndWarn`, `ReBaseline` attaches with no flip) and GS-6a-3 replaces it |
| CB | Contract rows the fixtures needed | **A `ReadOnly` hub at row 6 follows the owner's row 6; there is no row 4 under colocated jj; a detached file whose blob changed has `plainCommits` false** (the decision text; the contract's fixtures text now says so). GS-1 |

## Defects

Five are reproduced by failing tests (in the repros folder, deleted at the closeout and kept in git history; the hub patches
apply to `crates/quarto-hub/tests/integration/git_epochs.rs`, and the clone tests are a vitest file for
`vscode-sync-experiment/src/core/clone/`, saved with a `.txt` suffix so nothing runs it in place). Four are from
reading the code and are not tested yet. Both hub patches applied cleanly to the tip on 2026-12-01.

| Id | Peer | What the user does | What happens | Plan |
|---|---|---|---|---|
| V1b | Hub | Saves an edit to `a.qmd` while a collaborator's browser edit to it has not reached disk yet, then runs `git switch -c topic` | **Data loss.** The verdict is checkout and arrival takes step 2a, `ReBaseline`, which records a checkpoint pairing the doc's current heads (with the collaborator's edit) with the disk hash (with the user's edit). Both syncs then report no changes, so the two sides stay apart until the next change reverts one of them. Test: `v1b_pending_remote_edit_and_unsynced_disk_edit_both_survive_a_branch_creation` (`hub-v1b.patch`) | GS-6a-1 |
| V2 | Hub | Has uncommitted edits to a file carried across a checkout (`git switch -m`, `git pull --autostash`), while a clone peer has already registered a doc for that version | The hub creates an unregistered doc (step 5) and moves the pointer. `reevaluate` then sees the hub's doc is not canonical and runs step 5 again after every sidecar change another peer makes: a new doc and a new flip each time, with a "file replaced" notice and lost in-flight edits in every browser. Test: `v2_unrelated_sidecar_changes_do_not_reseed_a_dirty_file` (`hub-v1-v2.patch`) | GS-7, GS-18b |
| V3 | Clone | Another tool edits unbound file `a.qmd`, then runs `git add b.qmd && git commit` | **Data loss.** The watcher event lands while the gate is closed and `onDiskChange` drops it. Nothing rescans the disk afterwards, so the edit never reaches the doc, and the next remote edit makes `onDocChange` write the doc over the disk (inferred). Test: `V3: external edit to an unbound file around a commit` | GS-14 |
| V4 | Clone | Keeps typing in VS Code just after running `git commit` in a terminal | **Data loss.** Every reflog change closes the gate for at least the 1 s quiet window, and up to the 30 s cap while autosave keeps producing file events. The binding drops keystrokes while suspended, and `reconcileOpenBuffers` resets the buffer to the doc at reopen. Test: `V4: typing during the commit quiet window` | GS-15 |
| V5 | Clone | Has unsaved changes in a buffer and runs `git switch -c topic` | The file is held, the verdict is checkout, and arrival takes step 2b: the shared doc is retired for everyone and an owner flips the pointer. Other peers stay in the retired doc. Test: `V5: git switch -c with an unsaved buffer` | GS-13a |
| R1 | Both | Uses Git LFS, or any `filter`, `ident`, or `working-tree-encoding` attribute | Blobs are read without filters (G4), so disk never equals the blob. At every checkout the hub seeds an unregistered doc for each such file and a clone peer detaches it | GS-19a, GS-20a |
| R2 | Extension owner | Checks out with a dirty file (step 5) in a project the extension originated | The owner detaches the file and writes no pointer change, so followers keep seeing the previous version. The hub, in the same case, seeds a doc from disk and flips | GS-17a |
| R3 | Editor-only | Opens an editor-only window on a checkout other than the hub's own directory | The bindings follow the hub's flips into the buffers, and an ordinary save writes the hub's version into that working tree; `git switch` then refuses. This is the open Windows failure of `hub-demo.e2e.ts` H2e | GS-21 |
| R4 | Hub | Runs `git reset --soft HEAD~1`, a `rebase` that only rewords, or `checkout -b`, with any one file unsynced | The batch verdict becomes checkout for every candidate. For `reset --soft`, every file the undone commit touched has no canonical doc at its old blob, so each gets a new doc and a flip | GS-6b-1 |

V1 as first suspected (a user edit with no pending collaborator edit, then `git switch -c`) did **not** reproduce: the
hub's WriteBack sync forks the doc at the checkpoint and merges the disk into the fork, which rescues the edit. Only
V1b, where the doc is also ahead of the disk, loses data.

### Findings from the design review

Two review agents read the first pass of the contract and the plan; every finding below was checked against the code
or the contract text before it was accepted. The contract carries the fix for each.

| Id | Finding | Where it is fixed |
|---|---|---|
| RF1 | A startup with no record let arrival run on a dirty disk, which would overwrite uncommitted edits (the old step 5 guarded it) | Decision H; GS-16 |
| RF2 | The extension's baseline could pair disk text with heads that include a remote edit, so the catch-up merge doubled or reverted text | Decision I; GS-12a, GS-12b |
| RF3 | A baseline whose heads are missing from the history reverts remote edits if the merge falls back to forking at the current state | Decisions H and I; GS-12a, GS-16 |
| RF4 | A relabel deletes the old registry key, so a peer still on the old blob keeps a doc that a newcomer cannot find (and amend does the same) | Decision G; GS-7, GS-12a, GS-18b |
| RF5 | An absent file (sparse checkout) is not an edit or a deletion, and the new catch-up merge must not read it as empty text | Decision J; GS-6a-2, GS-6b-2, GS-14 |
| RF6 | The hub's baseline is a raw hash, so a checkout that changes only line endings looked like a discard under `core.autocrlf=true` | Decision K; GS-6b-2 |
| RF7 | A dirty owner that loses a creation race stays split from clone peers until the next commit and pull | Decision L; GS-7 |
| RF8 | A clone peer's row 2 detach had no accurate notice, and the reattach rule was not in the contract | Decision F; GS-9, GS-13c |
| RF9 | The `discarded` message is new work for the hub (it sends no ephemeral messages today), and it is best effort | Decision E; GS-9, GS-10, GS-11 |

Rejected after checking: the claim that a stash and pop leaves a clone file detached for good (`maybeReattach` already
reattaches it when the text equals the doc, `project-sync.ts:637,666`; the part that held is RF8), and the claim that
a sparse checkout deletes every peer's file (the hub skips a missing file and the extension ignores delete events
while the gate is closed; the part that held is RF5).

### Findings from the second review

Five agents read the plans against the code on 2026-12-01, and Gordon and the author checked every blocking and
important claim before accepting it. The claim "git restore and git checkout -- file leave no trace" was reproduced
in a scratch repo: neither writes a reflog entry, `git stash` writes `reset: moving to HEAD`, and `git stash pop`
writes none. **Fixed** means the notes now say it; **open** means a decision or a spike is still needed.

| Id | Finding | Status |
|---|---|---|
| F-1 | `git restore` and `git checkout -- file` write no reflog entry and no marker, so the gate never closes and no decision runs; ordinary sync reads the discard as an edit, and a clone peer merges it into the shared document. The hub's early return for a decision with no reflog entry and no blob change would also skip it | **Fixed in the plans** (decision S, 2026-12-01, from the second spike). Every command that rewrites working files changes the `.git/index` mtime on all three platforms, so the gate also closes on an index change, and a disk-event test (blob unchanged, disk equals the blob, disk differs from the baseline) requests a decision as a backstop. Both build in GS-19b and GS-20b (the stat and the controller's request method) and GS-6a-2 and GS-13b (the backstop). Both failing tests are in the repros folder (`hub-f1-restore.patch`, `f1-restore.test.ts.txt`) |
| F-2 | `git sparse-checkout` leaves no reflog entry and no marker; its removal of a file arrives as a watcher delete with the gate open, which the contract treats as a real deletion (inferred) | **Fixed in the plans** (decision S). `sparse-checkout set --no-cone` marks every removed file `skip-worktree` (measured), so a watcher delete of a marked file is treated as absent (one `git ls-files -v` check). GS-19 and GS-20 add the probe call, GS-6b and GS-13 use it |
| F-3 | `git merge --squash` and `git cherry-pick -n` write no reflog entry and no state marker (`SQUASH_MSG`, `MERGE_MSG`, and `AUTO_MERGE` are not on the marker list); the closing `git commit` then writes the plain subject `commit: ...`, so the polluted document is relabeled (`merge --squash` verified) | **Fixed in the plans** (decision S). `SQUASH_MSG` joins the marker list (GS-19, GS-20), so a squash holds the gate until its commit. `cherry-pick -n` and the squash are author edits, and the closing commit relabels at the result (row 3); both are accepted gaps in the contract, since another branch's file never gets its own document that way |
| F-4 | Under `ReadOnly` the hub's checkpoint pairs the current heads with the disk hash (`sync.rs` near lines 282 to 291), so "the text at the baseline heads hashes to the key" fails for every `ReadOnly` file whose document is ahead of the disk | **Fixed in the plans** (decision U). The hash check is the extension's; the hub checks only that the checkpoint heads are in the history, under both policies. GS-6a and GS-14 say so |
| F-5 | The binding mirror's text can differ from the saved text when a remote edit has not reached the buffer, so the "pair with the mirror at save" rule can pair a disk text with heads whose text differs | **Fixed in the plans** (decision V). A save advances the baseline only when the mirror's text equals the saved text; GS-12b pins it with a test |
| F-6 | The baseline key differs between peers: the hub stores a raw `sha256` of the text; the extension's `docKey` is the CRLF-normalized text itself; binary detection differs (NUL sniff in `probe.ts`, extension list in `clone-sync.ts`) | **Fixed in the plans** (decision T). One `baselineKey(bytes, binary)` in the shared package, with the document kind deciding binary; GS-1 writes its fixture, GS-3 the function, GS-12a uses it |
| F-7 | A bound buffer's keystrokes are already in the document but not in the baseline, so a catch-up merge after a save forks at the old baseline and applies the whole disk text again, doubling them | **Fixed in the plans** (decision V). The catch-up skips every file with a bound buffer; step 5 handles them. GS-14 pins it, GS-15 relies on it |
| F-8 | The contract listed the catch-up merge for every peer, but the hub's `sync_document` already forks at its checkpoint; and `sync.rs` (near lines 150 to 157) forks at the current heads when the checkpoint heads are invalid, which is the revert the contract forbids for a file with no usable baseline | **Fixed in the plans** (decision U). Step 4 is extension-only; a hub decision treats an invalid checkpoint as no usable baseline; the ordinary-sync fallback stays and is an accepted gap, because skipping it would let a write-back overwrite the disk edit |
| F-9 | `onDiskChange` in `project-sync.ts` is a second disk-to-document merge: it calls `updateText` against the current document, loses a remote edit that lands between its read and its change, and records no baseline | **Fixed in the plans**: GS-12a makes it use the baseline-aware merge |
| F-10 | Step 5 says a detached file's buffer is reset to the document; at row 2 the document still holds the stashed text, so a dirty buffer would be refilled with it and a save would undo the stash. For a row 5 attach to the same document, a dirty buffer is kept by VS Code (a conflict) rather than reloaded, so "VS Code has already reloaded the buffer" is false there. (Checked: today an inert binding's `applyRemote` returns early, so the code does not reset a detached file's buffer; the wrong rule was in the contract and GS-15.) | **Fixed in the plans** (decision AA). The contract's rule (leave the buffer alone at a detach; reset a dirty buffer and show `NOTICE_EDITS_NOT_KEPT` at a same-document row 5) was measured and stands: VS Code keeps a dirty buffer and refuses the later save, and reloads a clean one. GS-13 and GS-15 build it |
| F-11 | The hub's discard message has gaps: samod's `broadcast` takes raw bytes and JS peers read only valid CBOR (`quarto-hub` has no CBOR crate, though `ciborium` is in the workspace); "one notice per batch" has no defined batch for ephemeral messages; the preview SPA and hub-client (current handle only) have no receiver; a clone peer is not a recipient though the owner's discard rewrites its disk; ordering against the document change is not guaranteed | **Fixed in the plans** (decisions Y and AB): `ciborium` encoding (GS-10), a receive window with an injected clock (GS-9), receivers in browsers (GS-11), the extension, and the clone peer (GS-17), and an assertion in GS-25 that a browser receives the message. Delivery and ordering were measured: the document-open peer receives the decoded map, and the change arrives first |
| F-12 | The line-ending variants fix the row but not the churn: ordinary sync still compares the raw hash and merges the CRLF text into the document, and the extension's step 4 compares normalized keys, so a line-ending-only edit can be swallowed | **Fixed in the plans** (decision W). The key folds CRLF for the decision; ordinary sync and the catch-up compare raw text, so a line-ending-only edit is an ordinary edit. GS-6b and GS-14 test it |
| F-13 | GS-26 missed claims: user guide lines 61 and 62, 155 to 158, the clone-peer notices, six accepted gaps, and README line 118 | **Fixed** in GS-26 |
| F-14 | GS-28 omitted Windows tests: GS-6b-2's autocrlf and absent-disk tests, the CRLF baseline round trip, GS-16's persisted record read, GS-25c's real-hub scene, and the clippy cross-check for GS-5, GS-7, GS-8, GS-10 | **Fixed** in GS-28 |
| F-15 | Wrong paths and names: `demo/` is `vscode-sync-experiment/demo/`; the route field is `time_ms`; unrelated `quarto_project_files::discovery::classify` trips the `classify` re-grep; readers missing from the inventory | **Fixed** (see the inventory below) |
| F-16 | The contract specifies a new `arrival.json` shape (`role`, `policy`, a `case` field), and no plan writes it | **Fixed in the plans** (decision X). `arrival-cases.json` beside the old file (GS-1), read by `arrival_case` (GS-2, GS-3), renamed at GS-24 |
| F-17 | A commit followed by a stash or pull in one reflog span is more common than the accepted gap's wording suggests (a script or an agent); `git mv` leaves a ghost file until the commit; `core.logAllRefUpdates=false` leaves no reflog at all; `.gitattributes` can change across a switch; the hub reads text with `from_utf8_lossy` | **Partly settled** by the second spike. `git mv` leaves an absent file until the commit (measured; the absent-disk rule covers it). With the reflog off, `switch` and `reset --hard` still move the index and reach a decision; a plain commit is noticed at the next trigger, as row 4 or row 5 (accepted gap, one startup log line). A switch across a new `eol=crlf` attribute changed no disk bytes (row 4 where the blobs renormalize); a filter file takes row 6 and is excluded by participation (R1). `git switch` rewrites a `skip-worktree` file and keeps the mark. Still open, minor: the commit-plus-stash span, and `from_utf8_lossy` |
| F-18 | The contract linked a `#discard-notice` anchor that does not exist | **Fixed** |
| F-19 | GS-1 turned both suites red: the vocabulary tests assert exact equality with `vocabulary.json`, the old registry reader panics on an unknown op, and the old scenario runners run every file in `fixtures/scenarios` | **Fixed**: GS-1 adds the vocabulary names to both enums, puts the new registry rows in `registry-attach.json`, and makes the old runners skip scenarios that declare `peers`; GS-22 and GS-23 leave the enum names, and GS-24 removes them from the enums and the JSON in one commit |
| F-20 | Same-wave hot files: GS-14, GS-15, GS-16, GS-17, GS-18 all edit `clone-sync.ts`; GS-14 and GS-15 share the catch-up and reconcile paths; GS-8 and GS-10 both touch the hub's decision recording | **Fixed in the plans** (decision Z): GS-15 waits for GS-14, and GS-10 waits for GS-8. The rest stay as shared files, resolved at rebase |
| F-21 | The hub's disk-event backstop tested state alone, so after a row 2 decision opened the gate the next sync found the same state, requested another decision, and skipped the merge: a loop that never merged the deletion and wrote a `discarded` record every cycle | **Fixed in the plans** (decision AF). GS-6a-2 |
| F-22 | An extension owner's row 2 on a file with a bound buffer never reached the document (the catch-up skips bound files; step 5 spliced only rows 1 to 4), yet followers were told; a stale baseline then repeated row 2 and its notice at every trigger | **Fixed in the plans** (decision AC). GS-15 and the contract's step 5 |
| F-23 | No plan recorded a baseline when a file arrived (Create, Attach, Join, a startup attach, a reattach) or after a clean bound buffer was spliced, so every unedited attached file had no usable baseline and was a row 5 or 6 candidate at every later decision, and a stale baseline turned a later `reset --soft` into row 6 (R4 again) | **Fixed in the plans** (decision AG). GS-13a, GS-13c, GS-15, GS-16 |
| F-24 | The startup record's shape was pinned by no plan (`record.ts` whitelists three fields and rejects other versions; persistence ran only at startup end and dispose; writes were not serialized), so a kill left a baseline older than the document store and the catch-up could double an edit | **Fixed in the plans** (decision AG). GS-12a, GS-3 |
| F-25 | A relabel kept the document's old generation, so it usually won the tie at the new blob and displaced an established document (a squash merge, `reset --mixed HEAD~1`), contradicting decision N's text | **Fixed in the plans** (decision AD). GS-2, GS-3, GS-6b-1, GS-13a |
| F-26 | V3 survived for files that do not participate: their disk events are dropped while the gate is closed and the catch-up skipped them | **Fixed in the plans** (decision AE). GS-12a, GS-14 |
| F-27 | GS-16 read back the attach blob that GS-18 persisted, with no edge between them | **Fixed in the plans** (decision AG). The record shape is GS-12a's; GS-18a owns the lifecycle and waits for GS-16 |
| F-28 | GS-17's subscription named `presence.ts`, but `Presence` exists only per bound editor buffer, so unopened files and binary documents were missed and the fake host had no presence path | **Fixed in the plans.** GS-17b subscribes in `ProjectSync.track()` |
| F-29 | The attach blob had unnamed setters (the hub's startup registration, extension origination, a reattach or Adopt, a sidecar replaced), and GS-17 needed GS-14 and GS-15 for its stash and bound-file cases | **Fixed in the plans.** GS-7, GS-17a, GS-18a, and the contract |
| F-30 | The backstop had no mechanism: no controller method to request a decision, a gate trait that received only a path, a blob hash that existed only for candidates, no rule for a file's first sync; GS-6b's skip-worktree item had no hub code to attach to (the hub has no delete path) | **Fixed in the plans** (decision AF). GS-19b, GS-6a-2, GS-6b-2 |
| F-31 | A `ReadOnly` hub's created document was registered at `max + 1`, so re-evaluation re-ran after every foreign sidecar change | **Fixed in the contract.** The document stays unregistered, as at row 6. GS-6a-1 applies it |
| F-32 | GS-3 put a synchronous SHA-256 in the browser-safe package index, and `contentKey` had two more callers and a test that pins its return value | **Fixed in the plans.** `baselineKey` is exported from the Node entry; GS-3 changes the tests |
| F-33 | The baseline-aware disk merge had no owner, and GS-12a and GS-14 contradicted each other (`mergeDiskIntoDoc` was "baseline-aware" in one and "not safe" in the other) | **Fixed in the plans** (decision AG). GS-12a builds `mergeDiskAtBaseline` on `changeAt` |
| F-34 | `plainCommits` had no public owner (the test was private to the file GS-22 deletes), and the hub would have two arrival functions after GS-22 | **Fixed in the plans.** GS-2 and GS-3 export it; GS-6a-1 moves the hub to `arrival_case`; GS-22 deletes the old one |
| F-35 | The participation filter, applied to `tracked`, made a commit that adds a `filter` attribute look like git removed every file, so the hub or an owner unlisted every document | **Fixed in the plans.** GS-19a and GS-20a compute removals from the unfiltered tree |
| F-36 | The discard message's hub test could not observe the message as planned (no server in `Rig`, no replay, Rust-observer ordering unmeasured), and the JavaScript decode test read hex that the hub test could not hand it | **Fixed in the plans.** An in-process duplex observer; a committed `discarded-cbor.json` that both sides check; `cbor-x` declared |
| F-37 | GS-1 had strict-reader traps (a third vocabulary copy, array lengths, `expect.rows` on steps with no verdict, the skip after the run, a `decide` schema with no `peer` and no action vocabulary, a startup row that the pure function could not express) | **Fixed in the plans.** GS-1 and the contract's fixtures |
| F-38 | GS-24 never renamed `arrival-cases.json`, missed registry rows and three goldens that `make-golden.mjs` does not write, and left `fixtures.test.ts` validators | **Fixed in the plans.** GS-24 |
| F-39 | Plans GS-25, GS-26, GS-27, GS-28 missed H2e, wrong README targets, the rebuild order, the Linux-only steps of the VS Code workflow, notices in a real VS Code, and "before GS-13 ships" (GS-28 is in wave 16) | **Fixed in the plans.** GS-25b, GS-26, GS-27, GS-28 |
| F-40 | A reset of a dirty bound buffer through `applyEdit` leaves it dirty and VS Code still refuses its saves, even when the text equals the disk | **Fixed in the plans** (decision AC), measured. GS-13c and the contract's dirty-buffer rule |
| F-41 | Eight plans were too large for one session | **Fixed in the plans** (decision AH) |
| F-42 | The accepted gaps lacked cases the review found: a repair that brings back a Join of an old commit, a Join after a cherry-pick or revert, collaborator edits not yet on disk at a rewrite, an abandoned squash, an editor-only stall behind the index trigger | **Fixed in the contract.** Listed under Accepted gaps. One claim, that a clone peer's commit can be reverted in two working trees through repair and a stash (the Opus review's A7), was not verified and is not accepted: it needs a spike |
| F-43 | GS-13a makes `decide()` stop emitting `held`, `retired`, and `reset`, but `clone-modes.test.ts` (near lines 347 to 355) and `arrival.test.ts` (near lines 63 to 72) still assert them, so the suite is red from GS-13a to GS-23a | **Fixed in the plans.** GS-13a updates both tests |
| F-44 | A kill with a debounced record, or a refused save followed by a closed tab, leaves a stale baseline that is valid by both extension checks; the catch-up forks at it and applies the remote edit or the typing a second time (data duplication) | **Fixed in the contract and the plans** (decision AI). GS-12a, GS-12b, GS-12c, GS-14, GS-16 |
| F-45 | The dirty-buffer rule left the binding live, so the next keystroke refilled the buffer or spliced at wrong offsets, and an owner's row 2 forked at the mirror's heads and deleted unsaved typing; GS-15 also said the buffer resets, against the rule | **Fixed in the contract and the plans** (decision AJ). GS-13c, GS-15 |
| F-46 | GS-6a-1 said a hub file with no checkpoint is not a candidate and, two bullets later, that it is decided as row 5 or 6; the contract says the latter | **Fixed in GS-6a-1** (decision AK) |
| F-47 | An extension owner's row 6 creates a document and flips but recorded no baseline, so the next decision created and flipped again (V2 for the owner) | **Fixed in the contract and GS-17a** (update point 4 gains row 6; two-decision test) |
| F-48 | A relabel never said that the attach entry's generation follows the registered one, so a later repair could register the key at a lower generation | **Fixed in the contract, GS-1, and GS-18a** |
| F-49 | The startup fixture (`baseline`, `headsKnown`, no `doc`, no `gen`) did not match the version 2 record; the `doc` check and a version 1 record had no test; the fixture file names differed | **Fixed in the contract, GS-1, GS-3, and GS-16.** The fixture is now stated to abstract the record |
| F-50 | A clone peer's discard of a tracked non-participating file reaches the document as an ordinary edit | **Accepted gap** (decision AL) |
| F-51 | The contract's mtime-skip claim, the backstop's location, the `SQUASH_MSG` command list, and the term "a disk peer" were inaccurate or unchecked | **Fixed in the contract.** The squash list is measured on git 2.55.0 |
| F-52 | GS-2's and GS-3's replays of "the 11 scenarios" go red once GS-6a-1 and GS-13a add `peers` and `sync` steps | **Fixed in the plans.** The replays skip scenarios that declare `peers` |
| F-53 | GS-2 needs `sha2` and `hex` and the crate has neither; GS-3 kept `baselineKey` out of `src/index.ts` and then exported everything from it | **Fixed in the plans** (named dependencies; a `./baseline` subpath) |
| F-54 | Missing seams and homes: GS-4's fake watcher fires no event for a `git` step; GS-13b needs a git blob id that TypeScript lacks and must run after the own-write echo check; GS-13a has no role option; GS-13c needs a `BufferHost` revert method, a setting field, and a reconcile that skips inert bindings; GS-17a's send has no home; GS-12a's baseline-aware merge would break mirror and editor-only modes; GS-6a-2's guard is held only in the arrival branch and row 2 documents are not in `handles`; GS-10's test needs the dial half | **Fixed in the plans** |
| F-55 | GS-17a's origination test ("the first start attaches") ran before GS-16 in wave 6 | **Fixed in the plans.** The test moved to GS-16, which now waits for GS-17a |
| F-56 | GS-12a and GS-6a-1 were too large for one session | **Fixed in the plans** (decision AM) |
| F-57 | Smaller errors: GS-12a's and GS-13c's "Clears", the GS-25b file paths, the inventory's "GS-23" and "GS-25", decision AH's "Eight splits", and GS-1's claim that `registry.test.ts` holds a copy of the vocabulary | **Fixed in the plans and the epic** |

### Findings from the fourth review

Five agents read the amended plans as fresh readers on 2026-12-02: four took a slice of the plans against the code, and
one traced six sequences (a stash with a collaborator's edit pending, a branch creation under a pending browser edit, an
offline clone peer, an interactive rebase, a hand-resolved merge, and a kill between a write and the record) through the
contract alone. Every blocking claim and the strongest important ones were checked against the code or the text before
they were accepted; two blocking claims were downgraded (the dirty-to-clean signal exists as a query, `BufferHost.isDirty`,
but not as an event; GS-23b's helper readers are covered by GS-23a's re-grep but were not named), and the agents' stray
`git apply` left the tree clean.

| Id | Finding | Where it is fixed |
|---|---|---|
| F-58 | The hub's re-evaluation path (`switch(force)`) shares `arrive_one` with the decision path; GS-6a-3 left it on the old function, GS-7 only commented it, and GS-22 deletes that function, so the path had no valid arrival function and, between GS-6a-3 and GS-7, an owner's dirty document could reach Join | **Fixed in the plans.** GS-6a-3 flags the path, GS-7 migrates it (a clean file through `arrival_case`, a dirty owner file keeps its document), GS-22 deletes the old function |
| F-59 | GS-8 removes `discarded` and `step` from the route type, but five readers (`hub-demo.e2e.ts`, `demo/stories/hub.ts`, `observer.ts`, `observer.test.ts`, `editor.ts`) changed only in GS-25, so the extension typecheck (which includes `-p e2e` and `-p demo`) was red for five waves | **Fixed in the plans.** GS-8 updates the readers and runs the typecheck |
| F-60 | GS-12c forbids merging a file with no usable baseline, and nothing before GS-13a or GS-16 seeded one: clone mode stopped syncing disk edits, and GS-14's untracked and `filter` tests could not pass | **Fixed in the plans** (decision AN). GS-12a, GS-12c, GS-14 |
| F-61 | After a revert, an Overwrite, or a pop, re-pair applied the document to the buffer and the next save overwrote the text the user kept; no plan named how the extension learns that a buffer is clean again | **Fixed in the contract and the plans** (decision AO). GS-13c-2, GS-15 |
| F-62 | After a kill, a later remote edit made the catch-up fork at the stale baseline and apply the written remote edit a second time (`abcRRS`) | **Fixed in the contract and the plans** (decision AP). GS-12c, GS-14 |
| F-63 | Arrival measured the disk once; a change inside the arrival window (up to 5 s) was overwritten by a Join | **Fixed in the contract and the plans** (decision AQ). GS-6a-3, GS-13a |
| F-64 | The viewer has no notice region, `swapStatus` has no entry point for a discard, and the browser subscription plumbing was unnamed | **Fixed in the contract and the plans** (decision AR). GS-11, GS-25a |
| F-65 | `git stash pop` after a stash with a collaborator's edit pending is refused by git, which the contract and the overview contradicted | **Fixed** (decision AT): the contract's accepted gaps, the overview, GS-26 |
| F-66 | The contract said two things about where an owner's row 2 merge forks on a bound buffer (the mirror's heads, then the baseline's) | **Fixed in the contract** |
| F-67 | The hub never updated its `generations` map after a relabel, so repair could register a key at a lower generation than the relabel; GS-2 and GS-6b-1 both claimed decision AD | **Fixed in the plans.** GS-2 owns the rule, GS-6b-1 the hub effect, GS-7 the repair argument |
| F-68 | Repair ran while the gate was closed (the extension's `onSidecarSwitched`, and the hub's re-evaluation), against the contract | **Fixed in the contract and the plans.** GS-7, GS-18b |
| F-69 | The hub's backstop could livelock (six paths drop a file without merging it), did not check `deciding` first, merged only text documents at row 2, and chose the registry's document over the index's | **Fixed in the plans.** GS-6a-2 |
| F-70 | Hub rows 1, `-`, 3 versus 4, and 5 versus a row 4 arrival were unobservable until GS-8, seven waves after the rows exist | **Fixed in the plans.** A test-only row log in GS-6a-1, read by GS-5; GS-8 adds the row to the decision ring, and the log stays test-only |
| F-71 | A foreign sidecar change that arrived during a decision was swallowed by `remember_sidecar_heads` | **Fixed in the plans.** GS-7 |
| F-72 | GS-19a filtered the list that removals are computed from, and the rule for what counts as a set attribute was not defined | **Fixed in the contract and the plans.** GS-19a, GS-20a |
| F-73 | `CheapState` gains a required field and the extension's fake probes no longer type-check | **Fixed in the plans.** GS-20b |
| F-74 | GS-21 named the wrong module, no source for the identity or `project_root` at start, and no rule for a non-git project | **Fixed in the plans.** GS-21 |
| F-75 | The discard message's details: JavaScript senders pass a plain object, the send belongs after the catch-up, the owner role is derived in `startClone`, the receive window must exist before `track()`, the aggregator's API, the singular form, and a notice of its own for a dirty buffer | **Fixed in the plans.** GS-9, GS-17a, GS-17b, GS-13c-2 |
| F-76 | The attach-state container had no owner, an owner's row 6 left a stale attach entry that repair could register, and the race scenarios could not be made deterministic | **Fixed in the plans.** GS-12a owns the container, GS-18a the rules and the repair guard, GS-17a the row 6 clear, GS-7 and GS-18b the scenarios |
| F-77 | Cleanup readers: the e2e registry helpers still read the retired map, GS-24's registry merge did not say how the readers change, `from-hub-run.bin` cannot be regenerated by GS-24's gate, and the golden that keeps a `retired` map was ambiguous | **Fixed in the plans.** GS-23a, GS-23b, GS-24 |
| F-78 | The e2e plans ran against stale embedded bundles, asserted text that the old behavior also produces, planned a case no real hub can run, and left the demo tests and the VS Code workflow unwired | **Fixed in the plans.** GS-25a to GS-25c |
| F-79 | The user guide lacked six gaps, GS-27's sequence contradicted the table and never dirtied the file, and GS-28 omitted the Windows tree-sitter install | **Fixed in the plans.** GS-26, GS-27, GS-28 |
| F-80 | Clone-peer mechanics: no kill helper, the persistence mechanism, harness gaps, the binary key, unnamed host plumbing, `maybeReattach` that can never fire after a decision, a binding that refills a dirty buffer at birth, and two plans too large | **Fixed in the plans** (decision AS). GS-4, GS-12a, GS-13a to GS-13c-2, GS-14 to GS-16 |
| F-81 | Row 3 on the hub relabeled before the committed edit reached the document, and the contract did not say how a remote edit reaches a bound file's disk or that the mirror resets after an owner's row 2 | **Fixed in the contract and the plans.** GS-6b-1, GS-15 |
| F-82 | Smaller errors: stale line references, `plain-commits.json` rows for merge, cherry-pick, and revert commits, the golden `.bin` pin, README lines, `AGENTS.md`, `filetime`, and GS-22's test list | **Fixed in the plans** |

### Findings from the fifth review

Three builders (Sonnet, one per segment: the hub, the clone peer, and the owner, followers, fixtures, e2e, and docs)
walked the 46 plans in wave order as engineers who had never seen the project, without reading the findings tables or the
history; a Fable simplifier read the whole epic and the previous epic's code. Other agents re-checked every BLOCKING claim,
the important claims that could be checked against the text, and the simplifier's factual premises. One builder claim was
refuted (that the startup attach map is incomplete for a file that arrived through a decision: `baselines[].doc` is
seeded at every arrival). Four were partly right (F-95's edge is missing but the plan text it quoted does not say what
the claim says; F-98 depends on the design under which it was written; F-83's precondition can be built, but the plan did
not say how; GS-6a-1's `restart_after` cannot work there because `HubContext::new` resyncs). Builder counts: hub 0
BLOCKING, 7 IMPORTANT, 19 MINOR; clone peer 2, 13, 7; owner, followers, and the rest 2, 8, 7. The simplifier's
proposals 1, 2, 3, and 6 were adopted (decisions AU to AX); 4 and 5 are deferred until the redesign settles.

| Id | Finding | Where it is fixed |
|---|---|---|
| F-83 | GS-6a-1's "no checkpoint" test had no way to create its precondition: `Rig::build` syncs every file and `sync_state_mutex` is `pub(crate)`; moving `Rig::restart_after` there cannot work either, because `HubContext::new` resyncs and recreates the checkpoint | **Fixed in the plans.** GS-6a-1 adds `GitTestHooks.forget_checkpoint`; GS-6a-4 owns `Rig::restart_after` |
| F-84 | Nobody owned making the Rust scenario interpreter assert `expect.rows` against the hub's row log | **Fixed in the plans.** GS-5, GS-6a-1, GS-8 |
| F-85 | The `SyncGate` change in GS-6a-2 had no signature and unclear replace-or-add semantics | **Fixed in the plans.** GS-6a-2 adds a default-bodied `SyncGate::backstop_after_read` beside `closed_after_read` (the contract names the position, not the method) |
| F-86 | GS-6b-1 asserted a `checkpoint:<path>` event that the ungated sync never pushes | **Fixed in the plans.** GS-6a-2 adds a `sync:<path>` event for the in-decision sync; GS-6b-1 asserts it |
| F-87 | GS-19a and GS-19b named no signatures, run in parallel on `probe.rs` and `controller.rs`, and gated only `quarto-git-epochs` | **Fixed in the plans** |
| F-88 | GS-6b-2's autocrlf recipe (a stash of an unedited file) rewrites nothing and cannot fail first | **Fixed in the plans.** `checkout-index -f` under `core.autocrlf=true` |
| F-89 | GS-2's `disk_eq_synced` had no `kind`, and `startup_inputs` ignored `docMatches` | **Fixed in the plans** (decision BA) |
| F-90 | Nineteen smaller hub items: pinning tests with no failing step, `disk_is_blob` folding one direction, GS-6a-3's rig translator, GS-6a-4's tamper test premise, GS-7's hook, GS-8's record key, GS-10's byte fixture, GS-22's reader list, and an unowned "no reflog" startup log line | **Fixed in the plans.** GS-6a-2 owns the log line |
| F-91 | **Both peers replace the blob map wholesale after a decision, including for files the decision skipped** (read failure, `cat_blobs` failure, absent disk, failed attach); at the next decision such a file reads as row 2 and an owner announces a discard | **Fixed** (decision AU). GS-6a-1, GS-6b-2, GS-12a, GS-13a |
| F-92 | **The recent-state guard (decision AP) swallowed an extension owner's `git stash`** on an unbound file: the disk equals a recent document state, so the merge was skipped, the discard notice still went out, and the next remote edit wrote the stashed text back | **Fixed** (decision AW). GS-12c, GS-12d, GS-17a |
| F-93 | **BLOCKING.** GS-20a (wave 0) asserted "a baseline in the record", which needs GS-12a's record and GS-17a's origination writer | **Fixed in the plans.** The assertion moves to GS-17a |
| F-94 | **BLOCKING.** GS-12b's no-doubling tests needed the catch-up merge, which is two plans later | **Fixed in the plans.** GS-12b asserts the baseline's key and heads; the cases move to GS-12c |
| F-95 | GS-13a rewrites `decide()` and GS-14 tests filter files, with no edge to GS-20a | **Fixed.** GS-13a depends on GS-20a (no wave changes) |
| F-96 | Nobody exposed the clone's per-file decision row to the scenario runner | **Fixed in the plans.** GS-13a adds `CloneState.lastRows`, GS-4 reads it |
| F-97 | GS-4 left the `write` step's event behavior open, GS-1's smoke scenario ran `docEdit` before the commit, and `peerRegister` had no generation | **Fixed in the plans.** GS-1, GS-4 |
| F-98 | A record write in the middle of a decision persisted the new HEAD and blob map before the files were applied, so a kill left a file looking unchanged | **Fixed** (decisions AU, AW). GS-12a persists the last completed decision |
| F-99 | `kill()` had no semantics; the harness's `FakeBufferHost.dispose()` is empty (the watcher already unregisters, which the builder had wrong) | **Fixed in the plans.** GS-12a |
| F-100 | `mergeDiskAtBaseline` had no return value or mode, and no way to enumerate the last 50 states | **Fixed in the plans.** GS-12c pins `mergeDisk`'s results; GS-12d owns the enumeration and its cost cap |
| F-101 | GS-13c-1 would show `NOTICE_DETACHED` at the reopen right after a row 2 stash, when the contract says at the first disk event | **Fixed in the plans.** GS-13c-1 adds `eventSinceDetach` and a test |
| F-102 | The binding members and the host save and revert signatures were unnamed, and GS-13c-2 had eleven items | **Fixed in the plans** (decision BC). GS-12b, GS-13c-2a to GS-13c-2c |
| F-103 | The disk guard's test seam did not exist (`CloneHost.loadDoc` is built inside `ProjectSync`) | **Fixed in the plans.** GS-13a adds `beforeArrival` |
| F-104 | GS-3's shapes: `moveForward` returned no generation, no replay peer model, `contentKey`'s fate | **Fixed in the plans** (decision BC). GS-3a, GS-3b |
| F-105 | GS-12b's save event was unnamed and `NoBuffers` implements `BufferHost` too | **Fixed in the plans.** GS-12b |
| F-106 | GS-20a and GS-20b left the TypeScript signatures open; the clone harness uses the real probe; `CloneGate` had no `requestDecision` | **Fixed in the plans.** GS-13b adds `CloneGate.requestDecision` |
| F-107 | Smaller TypeScript items: `./baseline` before GS-3a exists, the CRLF rule for `gitBlobId`, `publish-git.ts` | **Fixed in the plans** |
| F-108 | **BLOCKING.** GS-24 regenerated the goldens with a script that rewrites `manifest.json` from an empty object, dropping the three entries it does not write, and the decode test asserted `retired` | **Fixed in the plans.** GS-24: the script merges, the three entries lose `retired`, the decode test compares only `entries` |
| F-109 | **BLOCKING.** No plan built an extension-owner harness, and `makeCloneEnv` builds a clone | **Fixed in the plans.** GS-17a's first item is `makeCloneEnv({ owner: true })` |
| F-110 | GS-13a and GS-17a both claimed the `role` option and `isOwner()` | **Fixed in the plans.** GS-13a adds the option (default `'clone'`); GS-17a adds `isOwner()` |
| F-111 | Nobody owned the attach-state setters at arrival | **Fixed** (decision AU): every arrival ends in `attach()` |
| F-112 | GS-18a's repair guard test could not pass before GS-18b rewrote repair | **Fixed** (decision BC). GS-18a merged into GS-12a and GS-18b |
| F-113 | GS-21 left other editor-only binders refused (`demo.ts`, `hub-demo.e2e.ts`, `join.test.ts`) and compared roots without the prefix | **Fixed in the plans.** GS-21 |
| F-114 | GS-23b's edit of the fixtures event list would have turned `fixtures.test.ts` red before GS-24 | **Fixed in the plans** |
| F-115 | GS-25c had no way to build an extension owner or run against the real hub's owner | **Fixed in the plans.** GS-25c |
| F-116 | Smaller owner, follower, and docs items: GS-11's clock (now moot), the aggregate text for one open file, the package README's new exports, a duplicated assertion owner, and `NOTICE_REVERT_BUFFER`'s text | **Fixed in the plans** |
| F-117 | The hub's `sync_in_decision` could not carry GS-10's change message (`sync_document` has no commit argument), the first-sync backstop test had no seam, `Done.step` was removed in one plan and kept in two, and GS-1 and GS-10 disagreed about the golden's location | **Fixed in the plans.** GS-6a-2, GS-10, GS-6a-1, GS-1, GS-5 |
| F-118 | The hub's removal rule differed between the contract, GS-19a, and GS-6a-1; a file with a filter attribute from its first appearance is never unlisted | **Fixed.** Removals are attachments (and indexed, previously tracked files) absent from `Decision.tree_paths`; the gap is in the contract's accepted gaps |
| F-119 | `mergeDisk`'s signature and defaults differed across GS-12c, GS-13c-2b, GS-15, and GS-17a; the owner's row 2 would have run the backstop and skipped the merge; `requestDecision` took `now` in one plan; `RegistryClient.moveForward` had no owner | **Fixed** (decision BE) |
| F-120 | A dirty buffer that VS Code restores binds after `startClone` returns, so inert-at-birth (which held only during a decision) did not protect it | **Fixed** (decision BD). GS-12a, GS-13c-2a, GS-16 |
| F-121 | GS-17b's owner test needed GS-17a's harness with no edge; the scenario schema did not allow `owner` in `peers`; `peerRegister` had no `gen` | **Fixed.** GS-17b waits for GS-17a; the contract and GS-1 allow `owner` and `gen` |
| F-122 | GS-13a and GS-23a both claimed the `clone-modes.test.ts` assertions; GS-23a removed `isOwnWrite`, `switchTo`, `setInert`, and `genOf` that the new plans still use | **Fixed in the plans.** GS-13a owns the assertions; GS-23a inlines `switchTo` and removes `setInert`; GS-12a owns `genOf` |
| F-123 | GS-12d's tests needed a startup reconcile it did not provide, `restore` named no track-and-bind order, and `flushRecord` was undefined | **Fixed in the plans.** GS-12d, GS-12a, GS-12c |
| F-124 | GS-1, GS-13a, GS-14, and GS-16 had more than fourteen items and no cut line; GS-6a-2 and GS-1 likewise | **Fixed in the plans** |

The Linux and Windows check of spike 3's dirty-buffer facts still comes late (GS-28); it stays in the risks.

### Findings from the sixth review

Three Sonnet agents read the 50 redesigned plans on 2026-12-02, each in a different role: a builder that walked the plans
in wave order as an engineer who had never seen the project, an adversary that tried to break the design with sequences
(a stash, an unclean start, a failed decision, a detached file), and an auditor that looked for contradictions between
the plans, the contract, and the design note. Three verifiers then re-checked every BLOCKING claim and the strongest
IMPORTANT ones against the code and the text. They refuted no claim outright (one sub-claim in each of I-5 and C6 fell);
six claims were partly right. Counts: the builder found 5 BLOCKING, about 30 IMPORTANT, and about 20 MINOR; the
adversary 3, 5, and 5; the auditor 0, 11, and 6, plus debris. Gordon approved decisions BF to BO on 2026-12-02, and BP
pins the seam names. The adversary's ids are F1 to F8 and the auditor's C1 to C9.

| Id | Severity | Finding | Status |
|---|---|---|---|
| F-125 | BLOCKING | GS-13a test 3 asserted `lastRows` 5 or 6 for a file whose blob is unchanged and whose disk equals the baseline; the row is `-` | Fixed in GS-13a |
| F-126 | BLOCKING | `ProjectSync.clone` is null during `clone.start()`, so the inert hook, the bind-time rule, `onDocChange` routing, the GS-14 forwarder, and GS-16's inert-from-birth test failed at startup | Fixed: `startClone` assigns `this.clone` before `start()`. GS-12c, GS-13c-2a, GS-14, GS-16 |
| F-127 | BLOCKING | GS-12d test 7 needed the body of `noteDiskRewritten` that GS-13c-2a creates, which is outside its closure | Fixed: GS-12a gives it a one-line body |
| F-128 | BLOCKING | GS-12b test 1 (RF2) needed a hold before the apply, and `holdApply` holds after; the test's order was also wrong against `onLocalEdit` (`text-binding.ts` line 117) | Fixed in GS-12b: a new `deferApply` helper |
| F-129 | BLOCKING | GS-15 and contract step 5 spliced only for files with rows 1, 3, 4, or an owner's row 2, so typing into a file that is not a candidate (`-`) was overwritten (V4) | Fixed: step 5 covers every bound text file whose mirror differs from its buffer. GS-15, contract |
| F-130 | BLOCKING (F1) | Overwrite after an owner's row 2 on a dirty bound buffer doubled the typing: the re-pair merged the disk at a baseline that cannot contain typing the document already holds | Fixed (decision BG). GS-13c-2b, GS-15, contract, design note |
| F-131 | BLOCKING (F2) | Ordinary sync merged git's rewrite of a file that a decision had dropped, on the hub and in the extension | Fixed (decision BF). GS-6a-1, GS-6a-2, GS-12c, GS-14 |
| F-132 | BLOCKING (F3) | Detached files were candidates at every decision, because `detach()` nulls the baseline; the old code skipped them | Fixed (decision BN). GS-1, GS-2, GS-3b, GS-13a |
| F-133 | IMPORTANT (F4) | After an unclean start the look-back overrode the owner's row 2 and wrote the stashed text back | Fixed (decision BH). GS-12c, GS-12d. The undo-and-save while down is an accepted gap, contract |
| F-134 | IMPORTANT (F5, I-1) | A record can name heads the store has not flushed; `abort()` flushed, so no test could produce a kill that beats the store; an adopted `pending` was not validated | Fixed (decision BJ) except the window itself, an accepted gap, contract. GS-12a, GS-12d, GS-16 |
| F-135 | IMPORTANT (F6) | An unbind with a differing disk nulled the baseline, and the no-baseline fallback then deleted collaborators' text after a "Don't Save" close | Fixed (decision BI). GS-12b |
| F-136 | IMPORTANT (F7) | The design note said the startup bind of a restored dirty buffer is stale unconditionally; decision BD says only after a rewrite. Whether a hot-exit restart shows a spurious revert notice stays unmeasured | Fixed in the design note; the measurement is GS-28's |
| F-137 | IMPORTANT (F8) | `reconcile` had no write-time re-check; the hub's `sync_document_gated` has the same read-then-write gap | Fixed in the extension (decision BO). GS-12c. The hub's gap is pre-existing and an accepted gap, contract; GS-10 notes it |
| F-138 | IMPORTANT | Seam disagreements: one owner and one signature for `mergeDisk`, `reconcile`, and `pairBound` (`CloneSync`, promises); `CloneHost` gains `isBufferDirty`, `hasBuffer`, `resetBuffer`, `spliceBuffer`, and `revertBuffer`; `MergeResult` can say a no-op; `setBaseline` is a no-op when nothing changed; the `attach()` order; `markBufferStale` is unconditional | Fixed (decision BP). GS-12a to GS-12e, GS-13c-2a to GS-13c-2c, GS-14 |
| F-139 | IMPORTANT | `stayDetached` was consumed by nothing; row 6 for a path with no attachment is undefined; `arrivalCase` had no consumer; the old `enact` branches `ordinary-sync`, `stay-live`, and `re-baseline` wrote no blob; GS-16 wrote an empty record at `clean: false`; the snapshot `head` rule | Fixed in GS-3b, GS-12a, GS-13a, GS-16. The row 6 case for a path with no attachment is resolved by decision BQ (GS-12a, GS-13a, GS-16, GS-18b) |
| F-140 | IMPORTANT | GS-4 fired only `change` events (now `create` and `delete` too); the `lastRows` flip had no checklist item; GS-12c tests 2 and 7 had no seams (now unit tests over `Reconciler`); awaited persists at startup cost N record writes | Fixed in GS-4, GS-13a, GS-12c; `deferPersist` (decision BP) in GS-12a and GS-16 |
| F-141 | IMPORTANT (C1 to C9) | Contradictions: `CloneSync.blobs`, the inert hook until GS-23a, `plan_move_forward`, `skip_worktree` consumers, the row-log owner, the `suspect` versus null-baseline order, the `attach()` step order, GS-6b-1's reflog recipe (git 2.55.0 still appends to an existing `logs/HEAD` under `-c core.logAllRefUpdates=false`), the GS-11 and GS-17b handle readiness | Fixed in the contract, the design note, and the plans |
| F-142 | IMPORTANT | GS-24's gate did not typecheck the extension; GS-25b lacked its GS-11 edge; the discard fallback's spec text was overwritten (now `git show fc2d353f0^:...`, decision BL); stale epic rows E, Y, AB, AG; a duplicated `GS-28 -> GS-29` line; a stale "autocrlf stash test"; GS-26's missing gaps; GS-28's missing fake-filter run | Fixed in GS-24, GS-25a, GS-25b, GS-26, GS-28, and this epic |
| F-143 | MINOR | The remaining MINOR findings: the interleaved-prefix limit of the look-back, `suspect` clearing, a line-ending-only difference between `pending` and the baseline, the relabel of a document that already holds the key, the mirror's absent-file branch, the `originate` record-after-flush window, and the debris notes | Fixed in the plans, except the look-back's interleaved-prefix limit and the `originate` window, which are accepted gaps, contract |

The state machine now has two guards that are not tied to one finding. The reference model (GS-3c) restates the
contract as an executable model with an exhaustive small-scope check, and the generated scenarios (GS-18c) run seeded
sequences through the real clone harness with the model's invariants. A divergence between the model and the code is a bug in one of them.

### Findings from the seventh review

The seventh review asked one question of all 52 plans: can an engineer who has never seen the project implement each
plan in one working session, against the code as it is today? Four Sonnet agents read the plans in dependency order
(the hub, the extension core, the clone peer and owner, and the tail), none of whom read the findings tables or the
contract's review history, and checked every code claim against the code. Two Sonnet verifiers and the lead then
re-checked the BLOCKING and IMPORTANT claims against the code and the plan text. Counts: the hub 1 BLOCKING, about 27
IMPORTANT, about 18 MINOR; the extension core 0, about 25, about 20; the clone peer and owner 4, about 31, about 7; the
tail 0, about 10, about 18. Verified and kept: every row below. Refuted: "`this.clone` is assigned after `start()`"
(GS-12c assigns it before), "Part A alone leaves the old `startupDecision` unable to read the record" (the plan names
an adapter; which part ships it was unclear), and "two owners of `isDeciding`" (one `CloneHost` member). Corrected: the
GS-6a-2 stale-blob test does not pass vacuously, it fails for the wrong reason. Not re-verified by a second reader: the
tail agent's GS-11, GS-21, and GS-25a to GS-25c helper claims (the editors read the code again), and the GS-3c and GS-18c
cost estimates, which are estimates; the plans now measure them. The code the plans name was almost always real. Gordon
approved decisions BT to BX on 2026-12-02, and BY to CB later the same day.

| Id | Severity | Finding | Status |
|---|---|---|---|
| F-144 | BLOCKING | GS-19a's second removal test (a file that gained a filter attribute, then removed by git) cannot pass: `last_tracked` is replaced wholesale at `git_epochs.rs` near line 835, and GS-19a has no dependency | The test moves to GS-6a-1, where the `HubAttachment` map exists. GS-19a, GS-6a-1 |
| F-145 | IMPORTANT | GS-6a-2's stale-blob test kept the `fail_read` hook installed during the ordinary sync, so the read failed before the guard; "exactly one decision" had no observable; three of five drop paths had no seam | Fixed in GS-6a-2: hook order, a request counter, seams for the missing paths |
| F-146 | IMPORTANT | `skip_file` silently skips a `sync_all` right after a decision, so GS-6a-2's and GS-6b-2's tests could pass for the wrong reason | Fixed: the tests sleep 1.5 s of real time |
| F-147 | IMPORTANT | GS-5's nextest filter did not match its own test; no constructor started a `Rig` over an existing repo; `Rig`'s visibility was left open | Fixed in GS-5 |
| F-148 | IMPORTANT | GS-6a-1: row 5 through the old `arrive_one` could still return a retire-family action with no flip; the row log was overwritten by a later empty decision; no second cut line | Fixed in GS-6a-1 |
| F-149 | IMPORTANT | A forced re-evaluation record had no row after GS-7 deleted `Done.step`, but GS-8 made `row` mandatory; GS-7 and GS-6a-2 read the HEAD blobs from two sources; GS-8 named a route test that does not exist | Fixed: one source (`head_blobs`), one record shape. GS-7, GS-8 |
| F-150 | IMPORTANT | GS-2: the `Row` serde spelling, `DecideOutput`'s serialization, the `deny_unknown_fields` claim, and the cut line were unspecified | Fixed in GS-2 |
| F-151 | IMPORTANT | `makeCloneEnv` overwrote `options.clone`, so five plans' test seams were unreachable | GS-12a spreads `opts.options?.clone` in both places |
| F-152 | IMPORTANT | No seam made `catBlobs`, a disk read, or an attach fail; `CloneHost.attach` does not exist; the disk-guard and relabel-guard tests in GS-13a had no mechanism | GS-13a owns `SyncOptions.clone.gitProbe` and `beforeAttach` and names the mechanisms |
| F-153 | IMPORTANT | GS-12c said a decision's ungated pass passes `backstop: true`; GS-13b and GS-14 said `false` | `false` (decision AF settled that a backstop on the decision's own pass loops). GS-12c, GS-13b, GS-14, the design note |
| F-154 | BLOCKING | GS-13c-2b's first test needed GS-17a and GS-15, and GS-15 waits for GS-13c-2b | The first test is built from hand-set state; the full owner scenario moves to GS-15 |
| F-155 | BLOCKING | GS-13a's `dropped` test spied on `reconcileAll`, which GS-14 creates | `CloneSync.lastDropped()` in GS-13a; GS-14 consumes it. GS-17b says how the `HeadlessOwner` joins the harness |
| F-156 | IMPORTANT | GS-12a and GS-13a both claimed the `createDoc` change | GS-12a alone; GS-13a keeps one regression assertion |
| F-157 | IMPORTANT | GS-3c's model merged by union (cannot express a discard), called `relabel` (needs Automerge), had an implausible budget and no `./model` export, and GS-12c had no test that conformed to it | Decision BU. GS-3c, GS-12c, GS-18c, the design note |
| F-158 | IMPORTANT | Mirrors had no `pairBound`, so GS-12e's fork at a stale baseline doubled saved typing; the `edited-offline` events had no seam | Decision BV. GS-12e |
| F-159 | BLOCKING | GS-18c's shrunk scenarios kept steps GS-4 cannot replay; the seed budget was unmeasured and probably far too large; kill boundaries, two invariants, `legacyCatchUp`, and two events had no seam | Decision BT. GS-1, GS-4, GS-5, GS-13a, GS-18c |
| F-160 | IMPORTANT | GS-7, GS-13c-2a, GS-18b, GS-18c, GS-23a, and GS-25b were over one session with no cut line | Decision BW |
| F-161 | IMPORTANT | The owner's `reset --hard` test (`owner-writer.test.ts` near line 191) goes red at GS-13a | Decision BX. GS-13a, GS-17a, GS-23a |
| F-162 | IMPORTANT | GS-12d kept the baseline when a `pending` failed validation, against the contract; the kill-in-a-hook mechanism was unspecified; `dispose` wrote `clean: true` before the store flushed | Fixed in GS-12d and GS-12a: no usable baseline, a hanging hook, flush first |
| F-163 | IMPORTANT | GS-12a: the kill seam had no named option or `abort()`; test 13 depended on timing; the cut left the branch red; `genOf` was keyed by document; two checklist gaps | Fixed in GS-12a |
| F-164 | IMPORTANT | GS-12b: `FakeBufferHost.bind` did not return `mirrorState`, so its tests failed for the wrong reason | Fixed in GS-12b |
| F-165 | IMPORTANT | GS-12c: look-back and `AttachHost` stubs unnamed; binary compared by text; a rejected `beforeReadDisk` unspecified; a throwing write hook would clear `pending` | Fixed in GS-12c |
| F-166 | IMPORTANT | GS-13c-2a: the bind-time rule had no owner method or flush trigger, so the notice waited for a decision | `CloneSync.bufferBound` |
| F-167 | IMPORTANT | GS-13c-2b used `deferApply` where `holdApply` is needed, a revert fake created later, and missed `vscode-host.ts` and `Binding.reconcile` | Fixed in GS-13c-2b |
| F-168 | IMPORTANT | GS-13c-2c: the revert ran inside the synchronous `attach()` before the binding existed | The revert is queued after the attach loop |
| F-169 | IMPORTANT | GS-13c-1's clean-buffer reload had no fake | `FakeBufferHost.reloadClean` |
| F-170 | IMPORTANT | GS-14's V3 tests already pass after GS-12c (the event is deferred and drained) | Rewritten around a lost event |
| F-171 | IMPORTANT | GS-15 had no host member to read the buffer text | `CloneHost.bufferText`, from GS-13c-2b |
| F-172 | IMPORTANT | GS-16's startup `DecisionAction` was mis-typed, and a missing reflog mark made `plainCommits` true | Fixed in GS-16 |
| F-173 | IMPORTANT | GS-17a's store-before-record test had no seam in `originate` | Fixed in GS-17a |
| F-174 | IMPORTANT | GS-18b's deferred re-evaluation never ran: the decision still holds the gate when `reevaluate` runs, and nothing wires `onReopen` to it | Fixed in GS-18b |
| F-175 | IMPORTANT | GS-13b: `requestDecision` had two owners; the bound-file backstop ran before `pairBound`, and the real save-versus-watcher order is unmeasured | GS-20b owns it; the fake supports both orders; GS-28 measures |
| F-176 | IMPORTANT | GS-1: no per-row `action`/`event` table, no rule for paths absent from `expect.rows`, and the fixture rows disagreed with the contract | Fixed in GS-1 |
| F-177 | IMPORTANT | GS-3b copied a Rust twin outside its closure; the replay edited a runner with other semantics; `RecordV2` lacked `clean` | Fixed in GS-3b |
| F-178 | MINOR | GS-3a: `binary` is on `SelectedFile`; lone CR; the vitest `source` condition | Fixed in GS-3a |
| F-179 | IMPORTANT | GS-4: `sync` had no quiescence signal, so `expect.disk` after it flaked; `files` and `gpgsign` | Fixed in GS-4 |
| F-180 | MINOR | `DISCARD_CHANGE_MESSAGE` had two owners in the TypeScript vocabulary | GS-9 owns the constant; GS-24 owns the equality test |
| F-181 | IMPORTANT | GS-11 did not say which notice region is a receiver, or that `installSwapConsumers` returns two unsubscribes | Fixed in GS-11 |
| F-182 | IMPORTANT | GS-21 did not thread `hubRoot` into `BindContext`; the binder audit missed `writeProjectMeta` | Fixed in GS-21 |
| F-183 | IMPORTANT | GS-25a's audit missed `flipped`, `seeded`, and `moved-forward` waits; no helpers for `stash`, `restore`, or `checkout -- file` | Fixed in GS-25a |
| F-184 | IMPORTANT | GS-25b's real-VS-Code scenes rested on a window helper and a toast reader that do not exist | Fixed in GS-25b |
| F-185 | IMPORTANT | GS-25c named the helper file as the scenario's home; the config runs only tagged tests; `standaloneHub()` is async | Fixed in GS-25c |
| F-186 | MINOR | GS-26's list of false doc lines was incomplete and one range was wrong | Fixed in GS-26 |
| F-187 | MINOR | GS-27's `build_all.rs` justification was wrong; "the reset" meant `reset --soft` | Fixed in GS-27 |
| F-188 | MINOR | GS-29 deleted the repros folder that about ten notes link to | Fixed in GS-29 |
| F-189 | MINOR | GS-23a's inventory still deleted the owner's test | Fixed in GS-23a |
| F-190 | MINOR | GS-19a and GS-19b: private-helper recursion, three `seen_sig` sites, stale lines, and untested hub and preview suites after the index trigger | Fixed in GS-19a, GS-19b |
| F-191 | MINOR | GS-6a-3, GS-6a-4, GS-6b-1, and GS-6b-2: a binary foreign-document helper, the arrival-case mapping, the tamper test's order, concrete assertions, a private function under test | Fixed |
| F-192 | MINOR | GS-10 and GS-22 minor details | Fixed |
| F-193 | MINOR | Stale line numbers across the plans | Fixed where the editors found them |
| F-194 | MINOR | GS-12e's `writeFileDoc` naming belongs to GS-12c | Fixed |

## Plans and dependencies

A plan starts only when every plan it waits for is complete. There is no partial dependency: a plan never waits for a
phase of another plan. When a plan finishes, it states in its **Clears** section which plans it unblocks, and that
list matches the edges below. The files are in [git-epochs-simplification/](git-epochs-simplification/); the plans
listing does not show them (it lists top-level files only), so this table is the index.

The plans are additive first, then they switch the consumers, then they delete: every plan leaves the unit and integration
suites green, because nothing the old code reads is removed until its last reader is gone (GS-22 to GS-24). Two accepted
exceptions: GS-13a skips the owner's `reset --hard` test until GS-17a re-enables it (decision BX), and GS-12a's part A is a
stopping point whose restart cases stay red until part B (decision BZ). The browser
and VS Code e2e suites and the demo are the exception: they go red from GS-6a on, because they assert the retire
behavior, and stay red until GS-25a to GS-25c rewrite them. Nothing is pushed in between.

| Plan | What | Waits for |
|---|---|---|
| [GS-1](git-epochs-simplification/gs-01-fixtures.md) | Shared fixtures, added beside the old ones: `decide.json`, the startup fixture over `files` rows, `baseline-key.json`, `arrival-cases.json`, the repair rows, the scenario schema, the `git:discarded` constant and the vocabulary additions in both languages, and a skip in the old scenario runners | nothing |
| [GS-2](git-epochs-simplification/gs-02-rust-pure-core.md) | Rust pure core: `decide`, `arrival_case`, the line-ending comparison, relabel and repair rules (no `startup_inputs`, decision BA) | GS-1 |
| [GS-3a](git-epochs-simplification/gs-03a-ts-baseline-key.md) | TypeScript baseline key: `baselineKey`, `diskEqSynced`, the `./baseline` export, and the `contentKey` migration | GS-1 |
| [GS-3b](git-epochs-simplification/gs-03b-ts-pure-core.md) | TypeScript pure core: `decide`, `arrivalCase`, `startupInputs` and the version 2 record type, `relabel`, `repairAttached`, and the replay, with the `stayDetached` input (decision BN) | GS-3a |
| [GS-3c](git-epochs-simplification/gs-03c-ts-reference-model.md) | TypeScript reference model: an executable restatement of the contract (a three-way token merge, the lifecycle, the stale-blob guard) with an exhaustive check of two files at depth 4, exported as `./model` (decisions BM, BU) | GS-3b |
| [GS-4](git-epochs-simplification/gs-04-ts-scenario-runner.md) | The TypeScript scenario interpreter over the clone harness, with a step dispatcher that the plans adding a harness capability register into (decision BT) | GS-1 |
| [GS-5](git-epochs-simplification/gs-05-rust-scenario-runner.md) | The Rust scenario interpreter over the hub rig (and moving `Rig` out of the test file); it skips a scenario that has an extension-only step (decision BT) | GS-1 |
| [GS-6a-1](git-epochs-simplification/gs-06a1-hub-decision-wiring.md) | Hub: the `HubAttachment` map (decision AU) and the per-file decision in `switch` for rows 1, 2, 5, and 6 (V1b); the test-only row log; a dropped file is decided again and ordinary sync leaves it alone (decision BF); row 5 still arrives through the old function | GS-2, GS-5, GS-19a, GS-19b |
| [GS-6a-2](git-epochs-simplification/gs-06a2-hub-backstop-and-merge.md) | Hub: the row 2 merge inside the decision, the replaced early return, and the disk-event backstop with the controller's request method (F-1, decision AF), plus the stale-blob guard on the ordinary sync path and the `head_blobs` cache (decision BF); the hub's read-then-write gap is noted as pre-existing (decision BO) | GS-6a-1, GS-19b |
| [GS-6a-3](git-epochs-simplification/gs-06a3-hub-arrival-case.md) | Hub: row 5 arrives through `arrival_case` behind the disk guard (decision AQ) | GS-6a-2 |
| [GS-6a-4](git-epochs-simplification/gs-06a4-hub-no-usable-baseline.md) | Hub: a checkpoint whose heads are not in the document's history is no usable baseline (decisions H, U, AK) | GS-6a-3 |
| [GS-6b-1](git-epochs-simplification/gs-06b1-hub-relabel-rows.md) | Hub: relabel rows 3 and 4 (R4, decision N), the generation after a relabel (decision AD), and the row 3 sync before the relabel | GS-6a-4 |
| [GS-6b-2](git-epochs-simplification/gs-06b2-hub-line-endings-absent-disk.md) | Hub: line endings (RF6), the absent-disk rule (RF5), and the skip-worktree and sparse-checkout round trip (F-2) | GS-6b-1, GS-19b |
| [GS-7](git-epochs-simplification/gs-07-hub-reevaluation.md) | Hub: re-evaluation and repair read the attachment, with the sidecar change hash (V2, RF4, the race scenario) | GS-6b-2 |
| [GS-8](git-epochs-simplification/gs-08-status-route.md) | Status route shape (`row`, `arrival`), the row in the decision ring, and every reader of the route | GS-6b-2 |
| [GS-9](git-epochs-simplification/gs-09-shared-notices.md) | Shared package: the discard marker helper (`discardMarkers`, `fresh`, the aggregator), `NOTICE_OWNER_DISCARDED`, `NOTICE_STOPPED_SYNCING`, `NOTICE_REVERT_BUFFER` | nothing |
| [GS-10](git-epochs-simplification/gs-10-hub-discard-message.md) | Hub: the owner's row 2 merge carries the `git:discarded` change message (decision AX) | GS-6b-2, GS-8 |
| [GS-11](git-epochs-simplification/gs-11-browser-discard-notice.md) | Browsers read the discard marker from change metadata and show the notice | GS-9 |
| [GS-12a](git-epochs-simplification/gs-12a-extension-baseline.md) | Extension: the `Attachment` store, `attach()` and its mutators, the version 2 record with `clean` and `pending`, the serialized queue, `kill()` (which does not flush the store, decision BJ), the `deferPersist` option for the startup loop, `detachNoDoc` and a `doc` that may be `null` in state `detached` (decision BQ), `noteDiskRewritten`, and every attach site (the lifecycle of the former GS-18a) | GS-3b |
| [GS-12b](git-epochs-simplification/gs-12b-bound-save-baseline.md) | Extension: `pairBound`, the baseline of a bound buffer at a save and at an unbind | GS-12a |
| [GS-12c](git-epochs-simplification/gs-12c-merge-disk-at-baseline.md) | Extension: `reconcile` and `mergeDisk` in clone mode (the stale-blob guard, the write-time re-check, no look-back for an owner's row 2), the write intent, serialization, `deferred`, the derived own-write, and the record-write measurement; the record-write measurement | GS-12a, GS-12b |
| [GS-12d](git-epochs-simplification/gs-12d-unclean-start-recovery.md) | Extension: recovery after an unclean start (`clean`, `suspect`, `pending` validated before it is adopted, the 50-change look-back for a plain `reconcile` only, decisions BH and BJ) | GS-12c |
| [GS-12e](git-epochs-simplification/gs-12e-mirror-reconcile.md) | Extension: mirror mode on `reconcile` and attachments, with mirrors merging binary disk events (decision BS) and keeping no baseline (decision BV); the old four merge functions deleted | GS-12c |
| [GS-13a](git-epochs-simplification/gs-13a-clone-decide.md) | Extension clone peer uses `decide` for rows 1 to 6 on attachments (V5), the clone's row 6 with or without a canonical document (decision BQ), `lastRows`, the arrival disk guard (decision AQ), the failure-injection seams, the interpreter's `kill` and buffer steps (decision BT), and the skipped owner test (decision BX) | GS-3b, GS-4, GS-12a, GS-12b, GS-20a |
| [GS-13b](git-epochs-simplification/gs-13b-clone-backstop-sparse.md) | Extension clone peer: the disk-event backstop (F-1) in `reconcile` and at a bound file's disk event (decision BY), skip-worktree, and the sparse-checkout round trip | GS-13a, GS-12c, GS-20b |
| [GS-13c-1](git-epochs-simplification/gs-13c1-clone-notices-reattach.md) | Extension clone peer: the row 2 notices and the reattach rule (decision O) | GS-13b, GS-9 |
| [GS-13c-2a](git-epochs-simplification/gs-13c2a-inert-binding.md) | Extension clone peer: the `inert()` bind hook, `bufferStale`, and the dirty-buffer rule with `NOTICE_REVERT_BUFFER` | GS-13c-1 |
| [GS-13c-2b](git-epochs-simplification/gs-13c2b-repair-rebind.md) | Extension clone peer: leaving inert and the re-pair (a splice of the buffer at the mirror's heads, then `pairBound`, decision BG), and the splice and `resetBuffer` primitives | GS-13c-2a, GS-12c |
| [GS-13c-2c](git-epochs-simplification/gs-13c2c-auto-revert-setting.md) | Extension: the experimental `quartoHub.git.autoRevertDiscardedBuffers` setting and `revertBuffer` | GS-13c-2b |
| [GS-14](git-epochs-simplification/gs-14-catch-up-merge.md) | Extension: the decision reconciles every attached unbound file it did not drop, ungated and with `noBaseline: 'skip'` (V3, decisions BF and BP) | GS-13a, GS-12c |
| [GS-15](git-epochs-simplification/gs-15-keystrokes-during-pause.md) | Extension: keep keystrokes during the pause, a splice for every bound text file whose mirror differs from its buffer (V4, reusing GS-13c-2b's primitives) | GS-13c-2b, GS-14, GS-17a |
| [GS-16](git-epochs-simplification/gs-16-extension-startup.md) | Extension: startup restores attachments from the record (a null `doc` loads nothing, decision BQ) and runs the decision (RF1, RF3) | GS-12d, GS-13c-2b, GS-14, GS-17a |
| [GS-17a](git-epochs-simplification/gs-17a-owner-column.md) | Extension owner: the owner harness, row 6 flips (R2), the row 2 marker, the origination record, and the owner test re-enabled (decision BX) | GS-14 |
| [GS-17b](git-epochs-simplification/gs-17b-follower-subscriptions.md) | Every follower surface reads the discard marker in `ProjectSync.track()` and shows the notice | GS-9, GS-13a, GS-17a |
| [GS-18b](git-epochs-simplification/gs-18b-extension-reevaluation.md) | Extension: re-evaluation and repair read the attachment (V2, RF4, the race scenario), the detach notice when the registry gains the key of a `doc: null` entry (decision BQ), with the repair guard of the former GS-18a | GS-13c-1, GS-16, GS-17a |
| [GS-18c](git-epochs-simplification/gs-18c-generated-scenarios.md) | Generated scenarios: a seeded generator over the real clone harness with the model's invariants, kill injection, and shrinking, measured before its seed counts are fixed, about 20 seeds in CI (decisions BM, BT); it is the model's conformance test (decision BU) | GS-3c, GS-15, GS-18b |
| [GS-19a](git-epochs-simplification/gs-19a-participation-rust.md) | Participation attributes in the Rust probe and the hub (R1), removals from the unfiltered tree | nothing |
| [GS-19b](git-epochs-simplification/gs-19b-gate-triggers-rust.md) | The Rust gate's new triggers: the index stat, `SQUASH_MSG`, the skip-worktree call, and `request_decision` (decision S) | nothing |
| [GS-20a](git-epochs-simplification/gs-20a-participation-ts.md) | Participation attributes in the TypeScript probe and the extension (R1), removals from the unfiltered tree | nothing |
| [GS-20b](git-epochs-simplification/gs-20b-gate-triggers-ts.md) | The TypeScript gate's new triggers: the index stat, `SQUASH_MSG`, `skipWorktree`, and `requestDecision` (decision S) | nothing |
| [GS-21](git-epochs-simplification/gs-21-editor-only-identity.md) | Editor-only refuses a foreign checkout (R3) | nothing |
| [GS-22](git-epochs-simplification/gs-22-rust-cleanup.md) | Rust cleanup: remove classify, retire, held, step 2a and 2b, the sidecar `retired` map, and the unused startup module | GS-6b-2, GS-7, GS-8, GS-10 |
| [GS-23a](git-epochs-simplification/gs-23a-extension-cleanup.md) | Extension cleanup: stop using the old code (superseded set, `resets`, retire, held, `switchTo`, `setInert`, `snapshot`), then remove it | GS-9, GS-12d, GS-12e, GS-13c-2c, GS-14, GS-15, GS-16, GS-17a, GS-17b, GS-18b, GS-18c, GS-22 |
| [GS-23b](git-epochs-simplification/gs-23b-package-cleanup.md) | Shared package cleanup: `retire`, `classify`, arrival steps 2a and 2b, the held set, `DOC_SUPERSEDED`, the old `startupDecision`, the old `repair` | GS-23a |
| [GS-24](git-epochs-simplification/gs-24-fixtures-cleanup.md) | Fixtures cleanup: delete the old fixtures, merge `registry-attach.json`, rename the new ones, keep `expectFail` and change `rebase-stopped.json` to `{"rows": {}}` (decision BR), regenerate the goldens (the manifest rule) | GS-22, GS-23b |
| [GS-25a](git-epochs-simplification/gs-25a-spa-e2e.md) | The preview SPA e2e suites follow the new behavior, with a real hub's discard marker reaching a browser | GS-11, GS-19a, GS-19b, GS-24 |
| [GS-25b](git-epochs-simplification/gs-25b-vscode-demo-e2e.md) | The VS Code e2e suites, the demo, H2e, and real-VS-Code notice assertions follow the new behavior | GS-11, GS-20a, GS-20b, GS-21, GS-24 |
| [GS-25c](git-epochs-simplification/gs-25c-real-binary-scene.md) | One real-binary scene: a real hub, a clone peer, an extension owner, and a browser | GS-11, GS-17b, GS-24 |
| [GS-26](git-epochs-simplification/gs-26-docs.md) | User guide, extension README, package README, and the PR summary | GS-25a, GS-25b, GS-25c |
| [GS-27](git-epochs-simplification/gs-27-verification.md) | Rebuild the embedded artifacts, run lint, and exercise the real binary end to end | GS-26 |
| [GS-28](git-epochs-simplification/gs-28-windows-run-d.md) | Windows run D, in CI on windows-latest: the invalidated items and the new ones | GS-27 |
| [GS-28a](git-epochs-simplification/gs-28a-seed-18-lost-update.md) | Seed 18: a token lost when a buffer opens during an incoming edit | GS-28 |
| [GS-28b](git-epochs-simplification/gs-28b-jupyter-hang-windows.md) | Windows nextest hangs in the Jupyter tests | GS-28 |
| [GS-28c](git-epochs-simplification/gs-28c-save-event-first.md) | Make save-event-first the fake host default, and vary the order in the generator | GS-28 |
| [GS-29](git-epochs-simplification/gs-29-closeout.md) | Closeout: delete the repros, reconcile every checklist, set statuses | GS-28a, GS-28b, GS-28c (and, through them, every plan) |

Run D found three defects and inserted GS-28a, GS-28b, and GS-28c after GS-28, as GE-16a was.

**The spike gates.** [The second git spike](2026-12-01-git-epochs-spike-2.md) ran, and decision S settled F-1 to F-3: the
gate closes on a change to git's index file as well as the reflog and the markers, a disk-event test backs it up,
`SQUASH_MSG` is a marker, and a delete of a `skip-worktree` file is absent. GS-19b and GS-20b build the probe and
controller changes (wave 0: GS-19b and GS-20b), and GS-6a-1, GS-6a-2, GS-6b-2, GS-13b, GS-25a, and GS-26 use and document them.
[The third git spike](2026-12-01-git-epochs-spike-3.md) ran on macOS and settled F-10 and the delivery half of F-11
(decisions AA and AB): the contract's buffer rule and the discard message's design stand with measured details, and
neither GS-9 nor GS-13c-2a waits for anything but the plans in the table. Linux and Windows did not run; GS-28's first run
is the place to repeat the VS Code leg's save-conflict check there.

**Waves** (plans in a wave can run in parallel; computed from the plans' `depends-on` lists on 2026-12-02, after the sixth review):

| Wave | Plans |
|---|---|
| 0 | GS-1, GS-9, GS-19a, GS-19b, GS-20a, GS-20b, GS-21 |
| 1 | GS-2, GS-3a, GS-4, GS-5, GS-11 |
| 2 | GS-3b, GS-6a-1 |
| 3 | GS-3c, GS-6a-2, GS-12a |
| 4 | GS-6a-3, GS-12b |
| 5 | GS-6a-4, GS-12c, GS-13a |
| 6 | GS-6b-1, GS-12d, GS-12e, GS-13b, GS-14 |
| 7 | GS-6b-2, GS-13c-1, GS-17a |
| 8 | GS-7, GS-8, GS-13c-2a, GS-17b |
| 9 | GS-10, GS-13c-2b |
| 10 | GS-13c-2c, GS-15, GS-16, GS-22 |
| 11 | GS-18b |
| 12 | GS-18c |
| 13 | GS-23a |
| 14 | GS-23b |
| 15 | GS-24 |
| 16 | GS-25a, GS-25b, GS-25c |
| 17 | GS-26 |
| 18 | GS-27 |
| 19 | GS-28 |
| 20 | GS-28a, GS-28b, GS-28c |
| 21 | GS-29 |

The critical path is GS-1, GS-3a, GS-3b, GS-12a, GS-12b, GS-13a, GS-13b, GS-13c-1, GS-13c-2a, GS-13c-2b, GS-16, GS-18b, GS-18c, GS-23a, GS-23b, GS-24, GS-25a, GS-26, GS-27, GS-28, GS-28a, GS-29 (22 plans, waves 0 to 21). The redesign of the fifth review (decisions AU to BC) added GS-12d and GS-12e, split GS-3 and GS-13c-2, merged GS-18a away, and removed the GS-9 edges of GS-10 and GS-17a. The sixth review added GS-3c (wave 3) and GS-18c (wave 12) and the edges GS-3b to GS-3c, GS-3c and GS-18b to GS-18c, GS-18c to GS-23a, and GS-11 to GS-25b; the cleanup and the tail moved one wave later, and the critical path gained GS-18c. The seventh review removed the edge GS-3c to GS-12c (decision BU) and added GS-15 to GS-18c (the generator types into bound buffers during a pause, which GS-15 makes lossless); no wave moves, because GS-12c still waits for GS-12b and GS-15 is two waves before GS-18c. The plans in the same wave still run in parallel. Three lanes suit the epic: the hub and the Rust crate (GS-2, GS-5, GS-6a-1 to GS-6a-4, GS-6b-1, GS-6b-2, GS-7, GS-8, GS-10, GS-19a, GS-19b, GS-22), the extension (GS-3a to GS-3c, GS-4, GS-12a to GS-12e, GS-13a to GS-18c, GS-20a, GS-20b, GS-21), and the shared and browser plans (GS-9, GS-11), which then join whichever lane is free for GS-23a onward.

The edges, for tools:

```text
GS-1    -> GS-2, GS-3a, GS-4, GS-5
GS-2    -> GS-6a-1
GS-3a   -> GS-3b
GS-3b   -> GS-3c, GS-12a, GS-13a
GS-3c   -> GS-18c
GS-4    -> GS-13a
GS-5    -> GS-6a-1
GS-6a-1 -> GS-6a-2
GS-6a-2 -> GS-6a-3
GS-6a-3 -> GS-6a-4
GS-6a-4 -> GS-6b-1
GS-6b-1 -> GS-6b-2
GS-6b-2 -> GS-7, GS-8, GS-10, GS-22
GS-7    -> GS-22
GS-8    -> GS-10, GS-22
GS-9    -> GS-11, GS-13c-1, GS-17b, GS-23a
GS-10   -> GS-22
GS-11   -> GS-25a, GS-25b, GS-25c
GS-12a  -> GS-12b, GS-12c, GS-13a
GS-12b  -> GS-12c, GS-13a
GS-12c  -> GS-12d, GS-12e, GS-13b, GS-13c-2b, GS-14
GS-12d  -> GS-16, GS-23a
GS-12e  -> GS-23a
GS-13a  -> GS-13b, GS-14, GS-17b
GS-13b  -> GS-13c-1
GS-13c-1-> GS-13c-2a, GS-18b
GS-13c-2a-> GS-13c-2b
GS-13c-2b-> GS-13c-2c, GS-15, GS-16
GS-13c-2c-> GS-23a
GS-14   -> GS-15, GS-16, GS-17a, GS-23a
GS-15   -> GS-18c, GS-23a
GS-16   -> GS-18b, GS-23a
GS-17a  -> GS-15, GS-16, GS-17b, GS-18b, GS-23a
GS-17b  -> GS-23a, GS-25c
GS-18b  -> GS-18c, GS-23a
GS-18c  -> GS-23a
GS-19a  -> GS-6a-1, GS-25a
GS-19b  -> GS-6a-1, GS-6a-2, GS-6b-2, GS-25a
GS-20a  -> GS-13a, GS-25b
GS-20b  -> GS-13b, GS-25b
GS-21   -> GS-25b
GS-22   -> GS-23a, GS-24
GS-23a  -> GS-23b
GS-23b  -> GS-24
GS-24   -> GS-25a, GS-25b, GS-25c
GS-25a  -> GS-26
GS-25b  -> GS-26
GS-25c  -> GS-26
GS-26   -> GS-27
GS-27   -> GS-28
GS-28   -> GS-28a, GS-28b, GS-28c
GS-28a  -> GS-29
GS-28b  -> GS-29
GS-28c  -> GS-29
```

**Shared files.** Plans that can run at the same time touch the same files, and they resolve conflicts when they rebase; shared files are not dependencies. The known overlaps: `crates/quarto-hub/src/git_epochs.rs` (the chain GS-6a-1 to GS-6b-2, then GS-7, GS-8, GS-10, GS-19a, GS-22) and the hub's test file `crates/quarto-hub/tests/integration/git_epochs.rs` (GS-5 moves `Rig` out of it first); `crates/quarto-hub/src/sync.rs` (GS-6a-2, GS-10); `crates/quarto-git-epochs/src/` (GS-2, GS-19a, GS-19b, GS-22), where GS-19a and GS-19b run in parallel and both edit `probe.rs` and `controller.rs`; `vscode-sync-experiment/src/core/clone/clone-sync.ts` and `project-sync.ts` (GS-12a to GS-12e, GS-13a to GS-18b, GS-20a, GS-23a); `vscode-sync-experiment/src/core/clone/record.ts` (GS-12a, GS-12d, GS-16, GS-17a); the reference model and scenario generator, which add files beside the pure core and the scenario files (GS-3c, GS-18c); `vscode-sync-experiment/src/core/text-binding.ts` (GS-12b, GS-13c-2a, GS-13c-2b, GS-15); `ts-packages/quarto-git-epochs/src/` (GS-3a, GS-3b, GS-3c, GS-9, GS-20a, GS-20b, GS-23b); and the shared fixtures and scenario files (GS-1, GS-4 to GS-7, GS-13a to GS-15, GS-18c, GS-24). GS-14 and GS-15 share the reconcile and splice paths, and GS-8 and GS-10 share the hub's decision recording; decision Z chains each pair with an edge. GS-6a-1 to GS-6b-2 are one chain on the same hub files, so they never rebase against each other.

## Running the epic

- **Test first.** Every plan starts with its test specifications and fixtures, runs them to see them fail for the
  right reason, then implements. Rust plans gate each task on `cargo clippy -p <crate> --all-targets -- -D warnings`
  and `cargo nextest run -p <crate>`; TypeScript plans on the package's vitest suite and `npm run typecheck`.
  `cargo xtask lint` runs at each plan's end. `.claude/rules/` applies: integration tests live in `tests/integration/`
  behind one `main.rs`; platform gates follow `cross-platform.md`.
- **Repros.** A plan that takes a failing test from the repros folder lands the test with its fix, not before, so the
  integration line is never red. The test gets a name that describes the behavior, not the defect id.
- **No pushes.** Nothing goes to the remote until the epic is done and Gordon agrees. Never use a silent push; check
  the remote tip after.
- **End to end.** A plan that changes anything a user can run is not done until it has been exercised through the real
  binary, the output inspected, and the invocation and a snippet recorded in its "Notes from the run" (`AGENTS.md`).
  A plan that cannot do so says so.
- **Rebuild chains.** Changes to `quarto-sync-client`, `quarto-hub-mcp`, or the schema package need
  `cargo xtask build-hub-mcp-bundle`; changes that reach the WASM need the preview-SPA chain; docs changes need
  `cargo xtask build-agents-docs`. GS-27 rebuilds every embedded artifact, because a plan that finished early may have
  left one stale.
- **Snapshots.** A plan that adds or changes snapshot files reports the count and the reason in its commit message.
- **Plan files.** Each plan keeps its checklist current (`- [x]`), fills "Notes from the run" with what ran, what did
  not, and surprises, and ends by stating what it **Clears**. Render-check any note you change with
  `q2 render --strict <file.md>`.
- **Spelling and prose.** American spelling. Notes are qmd: follow `claude-notes/instructions/writing-notes.md`.
- **Auditing the plans.** After editing plans, check that no plan relies on another that is not in its dependency
  closure: compute each plan's transitive `depends-on` and read every mention of a plan outside it (forward references
  in "Clears" and "Out of scope" are fine).

## Removal inventory

Everything the epic removes, every reader found in the repository on 2026-12-01 (including e2e tests, demo stories,
and docs), and the plan that owns the change. A plan re-greps before it deletes, because this list is as of that date.

| Removed | Readers | Plan |
|---|---|---|
| The sidecar `retired` map: its creation and tests | `crates/quarto-git-epochs/src/registry/doc.rs` (production creation near line 18, the `Retire` op's `expect` near line 82); `crates/quarto-hub/src/index.rs` (a test helper near line 1210, in the `#[cfg(test)]` module that starts near line 588, and its test near lines 1304 to 1321); `crates/quarto-hub/src/sync.rs` (`retired: vec![]` near 1489 and 1495); the Rust and TypeScript registry modules; `origination/originate.ts` (`retired: {}`); the Rust crate's `registry/doc.rs`; `project-sync.ts` (the `registryView` default `{ entries, retired: [] }` near line 310, and every `RegistryView.retired` consumer); `scripts/make-golden.mjs` (near lines 16, 41, and 70); the e2e helpers `vscode-sync-experiment/e2e/helpers/registry-dump.ts` (the `readRetired` import and call), `registry-crosscheck.e2e.ts` (near lines 50 and 69), and `hub-demo.e2e.ts` (near line 161) | GS-22, GS-23a, GS-23b |
| `plan_retire`, the retired checks in `canonical`, repair, and re-evaluation | `crates/quarto-git-epochs/src/registry.rs`; the hub's `reevaluate` and `arrive_one`; `registry.ts`; `registry-client.ts` | GS-22, GS-23a, GS-23b |
| `classify`, its fixtures, and its tests | `classify.rs`, `classify.ts`, their tests; `fixtures/decision-tables/classify.json`; `crates/quarto-git-epochs/tests/integration/scenarios.rs` (calls `classify`); the hub's `switch` | GS-22, GS-23b, GS-24 |
| Arrival steps 2a and 2b, the actions `re-baseline`, `retire-create-flip`, and `stay-live`, and the input `retiredByOther` | `arrival.rs`, `arrival.ts` and their tests; `fixtures/decision-tables/arrival.json`; the hub's `arrive_one`; `clone-sync.ts` `enact` | GS-22, GS-23a, GS-23b, GS-24 |
| The controller's held set and its `disk_differs_from_synced` option | `controller.rs`, `controller.ts` and their tests; `clone-sync.ts` (`snapshotAtTrigger`); `controller.ts` (`GateState.held`, near lines 36 to 43); the extension's `gate.ts` (the `diskDiffersFromSynced` option near lines 14 and 41, the initial `held` near line 36, `heldPaths()` near lines 92 to 94); `controller.test.ts` (near lines 61, 91, 103 to 107, and 123); the comment in `project-sync.ts` near line 635 | GS-22, GS-23a (the extension), GS-23b (the package) |
| The extension's superseded set | `clone-sync.ts` (the set near lines 111 and 121); `clone-modes.test.ts` (the "1 superseded" status near 258 to 264, and `registryView().retired` near line 250, "never a retired one" near line 269, and the `held`, `reset`, `retired` event assertions near lines 345 to 356); `extension.ts` (the quick pick "your doc was superseded", near line 327); `project-sync.ts` (near lines 299 and 303); filled at `clone-sync.ts` near lines 469 and 638 | GS-23a (GS-18b changes the `retired` branch of `reevaluate`, and with it the near-258 test, earlier) |
| `resets` of `PointerBatch` | `pointer-writer.ts`; `origination/owner-writer.ts` and its test; the producer in `clone-sync.ts` (near line 483, which also carries the numeric `discarded`); `owner-writer.test.ts` near lines 192 to 205 | GS-23a |
| `DOC_SUPERSEDED` | `notices.ts`; `notice.test.ts` (pins it near line 95); `ts-packages/quarto-git-epochs/README.md` (it holds no `DOC_SUPERSEDED`; the stale rows are its lines 15 to 18) | GS-23b, GS-26 |
| The numeric `discarded` field of the status route's decisions, and `step` | `DecisionRecord` and the route in `quarto-hub`; `crates/quarto-preview/tests/integration/git_status.rs`; `q2-preview-spa/e2e/helpers/editor.ts` (type near line 76) and `embed-git-epochs.spec.ts` (asserts `discarded` near line 227); `vscode-sync-experiment/demo/src/observer.ts` and `demo/tests/unit/observer.test.ts`; `vscode-sync-experiment/e2e/tests/cross-client/hub-demo.e2e.ts` (near line 154) and `demo/stories/hub.ts` (near line 146) | GS-8 (the types and every reader's predicate), GS-25a and GS-25b (the rest of the expectations) |
| The event names `reset` and `retired` | `fixtures/vocabulary.json`, `vocabulary.rs`, `vocabulary.ts`; `CloneEvent` in `clone-sync.ts`; `q2-preview-spa/e2e/git-epochs-viewer.spec.ts` and `embed-git-epochs.spec.ts` (`waitForDecision` with `reset` and `retired`); `vscode-sync-experiment/e2e/helpers/registry-dump.ts` (`readRetired`), `hub-demo.e2e.ts` H5, `registry-crosscheck.e2e.ts`; `vscode-sync-experiment/demo/src/observer.ts` and its test, `vscode-sync-experiment/demo/stories/hub.ts`, `vscode-sync-experiment/demo/.../journal-content.ts` | GS-23a (`CloneEvent`), GS-24 (the names in `vocabulary.rs`, `vocabulary.ts`, and `vocabulary.json` together, because the vocabulary tests assert exact equality), GS-25a to GS-25c (e2e and demo) |
| The golden documents that hold `retired` entries | `fixtures/golden/retire.bin`, `golden/manifest.json`, the Rust `golden.rs`, and, because their tests build documents with `retire`, `from-hub-run.bin` (written by `registry-crosscheck.e2e.ts`), `ge05-registry-ops.bin` (`registry.test.ts`), and `from-rust-registry-ops.bin` (`golden.rs`), none of which `make-golden.mjs` writes (it is at `ts-packages/quarto-git-epochs/scripts/make-golden.mjs`, not the repository root) | GS-24 (one golden keeps a `retired` map, to test that readers ignore it) |
| Doc claims that become false | `docs/guides/projects/sharing-git-projects.qmd` (about lines 50, 51, 83, 161, 162, 172 to 174); `vscode-sync-experiment/README.md` (about lines 120 and 121); the demo caption in `vscode-sync-experiment/demo/stories/hub.ts` (about line 141); `vscode-sync-experiment/e2e/README.md` (near lines 100 and 104 to 105) | GS-25b, GS-26 |
| The Rust `startup` module (`startup_decision`, its test, `pub mod startup`) | `crates/quarto-git-epochs/src/startup.rs` and `tests/integration/startup.rs`; no caller outside the crate (decision BA) | GS-22 |
| The extension's parallel per-file state and merge functions: `genOf`, the `detached` and `removed` sets, the attach map, the separate baselines map, `lastWritten`, `ownWrites`, `noteWritten`, `mergeDiskIntoDoc`, `onDocChange`, `onDiskChange`, `writeDoc`, the catch-up and its recent-state guard | `clone-sync.ts` near lines 119-128 and 181-199; `project-sync.ts` near lines 474, 632, 652, and 660 | GS-12a (`genOf`, `detached`, `removed`, the maps), GS-12c (the own-write maps and the clone-mode merge paths), GS-12e (the four functions for mirrors), GS-23a (`switchTo`, `setInert`, `snapshot`; the bind hook is `inert()` from GS-13c-2a on, and `setInert` ends with GS-23a) |
| `plan_move_forward` and `plan_repair` (the thin wrapper over `plan_relabel`, and the old repair) | `crates/quarto-git-epochs/src/registry.rs` and the hub's `git_epochs.rs`; GS-2 keeps `plan_move_forward` as a wrapper over `plan_relabel` while the hub still calls it | GS-22 |
| Nothing: `CloneSync.blobs` stays, and the hub gains `head_blobs` | `CloneSync.blobs` (the participating tree at the last decision) serves `isTracked`, `adopt`, `maybeReattach`, `useMyCheckout`, `decide`'s tree scan, and the repair guard's HEAD blob; the hub's `head_blobs` (GS-6a-2) serves the stale-blob guard. Both are caches, not attachment state (decisions AU, BP) | GS-12a, GS-6a-2 |
| The ephemeral `discarded` presence message design (never built): its CBOR encoding, `ciborium`, the receive window with sender dedup, `discarded-cbor.json`, the presence listener | The earlier GS-9, GS-10, GS-11, GS-17a, and GS-17b texts; `presenceService.ts` stays as it is | Replaced by the change message (decision AX); GS-9, GS-10, GS-11, GS-17a, GS-17b. The spec stays in git (decision BL) |

`ts-packages/preview-runtime/src/gitStatus.ts` holds only `tracking` and `paused` and reads none of the removed
fields, so no plan changes it.

Two caveats for the re-greps. `classify` also names an unrelated `quarto_project_files::discovery::classify` in
`crates/quarto-hub/src/git_epochs.rs` (near lines 174 and 648), which stays. And the status route's time field is
`time_ms`, not `time`. `ts-packages/quarto-git-epochs/src/swap.ts` has many `retired` hits (the swap coordinator's retired handles); they are not the registry's `retired` and stay.

## Windows

Windows is not in the automatic CI matrix, but `main` lets a manual run add it (the `runners` input of
`test-suite.yml`, `ts-test-suite.yml`, `hub-client-e2e.yml`, and `q2-preview-spa-e2e.yml`;
`claude-notes/instructions/windows-dev.md`, section CI). The epic invalidates these runs, and GS-28 reruns them on
`windows-latest` from the pushed epic branch:

- **Run A:** the hub gate and checkpoint integration tests (the checkpoint becomes the baseline), and the autocrlf
  item (the comparison now folds line endings).
- **Run B:** the TypeScript suites against real repositories.
- **Run C:** the scripted scenario and the Playwright subset (H5 and S10 change), and H2e (changed by GS-21).

New tests that need a Windows run: the `git check-attr` probe call, the fake-filter test (it needs `sh` for
`filter.*.clean`, which Git for Windows provides), the persisted startup record write (it must not hold a handle
across a directory rename, per `.claude/rules/cross-platform.md`), the identity comparison of GS-21 (case,
backslashes, 8.3 names), the keystroke splice, which needs a real VS Code (the branch-only
`vscode-extension-e2e.yml` is Linux-only today, and GS-28 adds the `runners` input), GS-6b-2's autocrlf test and
absent-disk test, the baseline round trip with a CRLF disk, the persisted record read after a restart (GS-16), and
the real-hub scene of GS-25c. The JSON scenarios need no shell, so they run unchanged. The second git spike took its
Windows facts the same way, from a throwaway branch with a matrix workflow
([the spike plan](2026-12-01-git-epochs-spike-2.md#the-ci-leg-linux-macos-and-windows)). A push publishes the branch,
so every run needs Gordon's agreement first.

## Considered and not proposed

- **A narrower fix for skipped files** (a per-file blob without the `Attachment` record, fifth review). Rejected by
  Gordon in favor of decision AU, which removes the whole class of "site X did not set field Y" defects.
- **Relabel, then re-evaluate in one rule** (simplifier proposal 4) and **an owner backstop that annotates ordinary sync
  with no requested decision** (proposal 5). Deferred until the redesign lands; proposal 5 challenges decisions S and AF,
  and its value shrinks if the per-file blob removes the latch.
- **Deterministic doc ids.** Deriving the doc id from the project, the path, and the blob id would remove the
  registry, but a commit would then start a new doc, which breaks "a commit disturbs nobody" (D1) and resets
  attribution at every commit. Keeping the doc across a commit needs an alias map, which is a registry again.
- **Dropping clone mode** (Fable's alternative to B). Rejected: clone mode is essential.
- **Not closing the gate on plain commits.** The controller cannot tell a commit from a rewrite until the quiet
  window ends, so the gate still closes; GS-14 and GS-15 make the pause lossless instead.
- **Keeping the old registry entry on a relabel.** Rejected in G: it brings back the working-tree overwrite.
- **A durable discard marker in the index** (E), **flipping a dirty owner to the race winner** (L), and **seeding
  generations from creation time** (L).
- **Excluding `skip-worktree` files** (J). Deferred, and the absent-disk rule plus the delete check cover the risk.
- **The disk-event test as the only trigger for row 2** (option C alone). Rejected as the trigger: it needs a second
  decision path, and it races git's half-finished writes. It stays as a backstop that only requests a decision.
- **Flushing the document store before every baseline commit** (decision BJ). It costs a disk write per reconcile write;
  the peer flushes at dispose and accepts the window instead.
- **Merging the disk at the baseline when a binding leaves the inert state** (decision BG). A splice of the buffer at the
  mirror's heads replaced it, because the baseline cannot contain typing the document already holds.
- **Giving mirrors a `pairBound`** (decision BV). A mirror never decides, so a null baseline and a merge at the current state keep today's behavior with no buffer-layer work.
- **Splitting GS-23a and GS-25b** (decision BW). Cut lines give a stopping point without new edges.
- **A conformance test of GS-12c against the model** (decision BU). GS-18c runs the model's invariants against the real code, which is the same check at a larger scale.
- **A `detached` input to `decide`** (decision BN). `stayDetached` alone is enough; the relabel guard lives in GS-13a's
  `enact`.
- **Closing the gate on `.git/HEAD` or ref mtimes instead of the index.** No command that touches files leaves the ref
  file alone while the index stays put, and the index covers `restore`, which moves no ref.

## Risks

- **The two measured beliefs (F-10, F-11) are measured on macOS only.** VS Code's save conflict and file-watcher
  timings, and the hub's message delivery, were not run on Linux or Windows. Windows watcher latency is the likeliest
  to differ. GS-28's first run repeats the check there; if a platform keeps a dirty buffer differently, GS-28 inserts a fix
  plan after itself and the contract's step 5 records the difference (GS-13c-2a to GS-13c-2c ship long before GS-28 runs).
- **A stale baseline for a bound file loses no text, because the catch-up skips it (decision V), but the decision reads it.**
  So the baseline follows one rule with three observers (`attach()`, `reconcile`, and `pairBound`, decision AV). A later plan
  that lets the catch-up touch a bound file must first make the baseline current at every save.
- **Row 2 is not reached by `git restore` or `git checkout -- file` until GS-19b or GS-20b, and GS-6a-2 or GS-13b, land (F-1).**
  The decision never runs for them today, because git writes no reflog entry and no marker. The user guide keeps its
  known gap until GS-26, which removes it only after GS-25a's e2e test for `git restore` passes.
- **The index trigger closes the gate for every `git add`, `rm`, `mv`, and `status`.** Each costs one decision pass with no
  candidates. If that proves expensive on a large repository, narrow the trigger first (compare the index's size and mtime
  only when a disk event is pending) before dropping it.
- **Row 2 cannot tell `git checkout -- file` from an author who undoes every change by hand.** For the owner both are
  an ordinary edit. A clone peer detaches in both cases, which is safe.
- **Decision A lets one command remove everyone's uncommitted work from the live view.** That was true under retire
  too, in another form; the notice explains it, and the doc's history keeps the text, though no UI restores it. A
  collaborator typing in the reverted region at that moment keeps their keystrokes, placed as any concurrent delete
  places them.
- **The extension's baseline is new state.** A wrong key is a new source of defects. GS-12a's and GS-12b's checks and GS-13a to
  GS-16's scenarios are the guard, and the baseline is persisted so that a restart does not lose it.
- **The catch-up merge and the keystroke splice depend on document heads the extension does not record today.** If
  recording them proves hard, stop and bring it to Gordon rather than falling back to a merge at the current state.
- **Per-file decisions change the hub e2e expectations** (GE-13, GE-14, the demo stories); GS-25a and GS-25b own them.
- **GS-12a and GS-12c now carry the central refactor** of `clone-sync.ts` and `project-sync.ts` (the store and every attach
  site; `reconcile`, the intent write, and serialization). Each names a cut line (GS-12a between the store and the
  call-site migration, whose two parts must not land separately; GS-12c between `mergeDisk` and the intent write). GS-16
  and GS-17a are also heavy.
- **The live samod-to-automerge-repo sync of a change message was not measured.** The spike measured every other step on
  both stacks. GS-17b runs the first live check and GS-25a the second; if it fails, the ephemeral design is the fallback
  and GS-9, GS-10, GS-11, GS-17a, and GS-17b return to their earlier text (the spec is `git show fc2d353f0^:claude-notes/designs/git-epoch-registry-contract.md`, decision BL).
- **The record write cost with the intent** is two synchronous whole-file writes per document-to-disk write, at most
  15,000 entries. GS-12c measures it; a journal replaces the file only if the measurement fails.
- **A mirror now merges binary disk events** (GS-12e); the old code ignored non-text documents there.
- **The reference model and the generated scenarios guard the state machine** (GS-3c, GS-18c). A divergence between the
  model and the code is a bug in one of them, and the plan that finds it decides which. `FakeBufferHost` is only as real
  as GS-28's VS Code check, so the generated scenarios share the Windows and VS Code risk above. The per-sequence cost of the generated
  scenarios (real git subprocesses) is unmeasured; GS-18c measures it first and keeps only about 20 seeds without kills in CI.
- **The store-flush window is an accepted gap** (decision BJ). A kill between the record write and the store's flush can
  make the baseline unusable and let an owner take row 6, which flips every follower to a new document. No text is lost.
- **A user's undo-and-save while the extension was down is read as the peer's own state** on a suspect file (decision BH),
  and the undone text is written back.
- **Windows.** GS-28 runs in CI and needs Gordon's agreement to push the branch.
