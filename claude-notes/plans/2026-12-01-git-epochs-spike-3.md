---
title: 'Git epochs: the third spike (VS Code buffers at a git rewrite, and the hub''s ephemeral message)'
date: 2026-12-01
description: 'Two scripted experiments that the next session runs: what a real VS Code does to clean and dirty buffers when git rewrites their files (F-10), and whether a CBOR message that the Rust hub broadcasts on a document reaches a JavaScript peer, in what order, and to whom (F-11), so that GS-9, GS-10, GS-13, and GS-15 can be built on measured behavior.'
status: done  # run 2026-12-01 on macOS only; both legs ran; Linux and Windows did not run (see Notes from the run)
epic: 2026-11-30-git-epochs-simplification.md
---

**Epic:** [the simplification epic](2026-11-30-git-epochs-simplification.md) · **Follows:**
[the second git spike](2026-12-01-git-epochs-spike-2.md) · **Resolved:** open findings F-10 and the delivery half of
F-11 (decisions AA and AB) · **Unblocked:** [GS-9](git-epochs-simplification/gs-09-shared-notices.md) and
[GS-13](git-epochs-simplification/gs-13-clone-peer-decision.md), which no longer wait for a spike.
**Branch:** the epic branch for the note changes. The experiment code is throwaway and lives in the job's scratch
directory, in a scratch worktree for anything that must build against the repository, and is never committed (the
results go into this file, and a small fixture goes to the plans that need it).

## Why a third spike

The contract now marks two things **provisional** because each rests on a belief about software the epic does not
control. Both beliefs decide what a plan builds, and a wrong guess costs a rewrite of that plan, so each gets one
scripted run before its plan starts.

1. **F-10, the buffer at a git rewrite.** The contract's step 5 says a detached file's buffer is left alone and that a
   dirty buffer at a same-document row 5 resets to the document with `NOTICE_EDITS_NOT_KEPT`. It rests on the belief
   that VS Code reloads a clean buffer from disk when a file changes underneath it, and keeps a dirty one (with a
   save conflict at the next save) instead of reloading. Nobody has measured it for the commands that matter
   (`restore`, `checkout -- file`, `stash`, `switch`, `reset --hard`).
2. **F-11, the hub's discard message.** The hub has never sent an ephemeral message. samod 0.16's `broadcast` takes
   raw bytes, and its documentation says the JavaScript implementation processes only valid CBOR. The contract needs
   to know whether a JavaScript peer receives such a message, in what shape, whether it arrives before or after the
   document change that carries the deletion, and which peers get it. GS-9 builds the receive window from the
   answers.

## What it must settle

| Question | Feeds |
|---|---|
| A. For a clean buffer, a dirty buffer, and a dirty buffer with autosave on, what does VS Code do when git rewrites the file (`restore`, `checkout -- file`, `stash`, `stash pop`, `switch` to a branch that changes the file, `reset --hard`, and a plain `commit` as the control): does the buffer text change, does `isDirty` change, which events fire, and how long after the git command? | The contract's step 5; GS-13 (detach), GS-15 (reset and splice) |
| B. What does `document.save()` do for a dirty buffer after such a rewrite: does it overwrite the file, raise a conflict, or fail, and what does the disk hold afterward? | Whether a dirty-buffer detach can lose the stash, and the user path in the notice |
| C. Does the extension host see the rewrite as a `TextDocumentChangeEvent` (with the contents) or only as a file watcher event, and is the order stable against `onDidChangeTextDocument`? | The ordering assumptions in GS-13's detach and GS-15's reconcile |
| D. Does a JavaScript peer on a document receive a CBOR map that the Rust hub broadcasts with `DocHandle::broadcast`, and in what shape does `ephemeral-message` present it? | GS-9's parser; GS-10's encoder; GS-11 |
| E. Does it arrive at a peer that has the file's document open but not the index, at a peer that has only the index, and at a peer that connected afterward? | Which follower surfaces can receive it (decision Y); the "best effort" wording |
| F. Against the Automerge change that carries the deletion, does the message arrive before, after, or in either order, and is the order stable? | Whether the hub must wait after the merge, and whether receivers can rely on an order (the contract says they must not) |
| G. Are two messages sent 50 ms apart both delivered, in order, and what happens to a burst of fifty? | The receive window's default length and its deduplication |
| H. Does a message that is not valid CBOR do any harm to the JavaScript peer (an exception, a closed connection)? | The encoder test's safety net |

## Leg A: VS Code (F-10)

**Environment.** A real VS Code under the extension's existing end-to-end harness (`vscode-sync-experiment/e2e/`,
`npm run test:e2e -w quarto-hub-vscode`, which drives a real VS Code with Playwright), or a plain extension-host run
with `@vscode/test-electron` (already a dev dependency). The experiment loads **no q2 code**: it installs a throwaway
extension that records VS Code's own behavior, so the answer is about the editor, not the epic. Run it on macOS
locally first. Linux in CI needs `xvfb-run` and is optional. A Windows run needs the `runners` input that GS-28 adds,
so it is out of scope here unless that input already exists.

**Setup per case.** A scratch repository with a tracked `a.qmd` (three lines) and one commit; the file open in an
editor; `files.autoSave` set to `off` (and, for the autosave cases, `afterDelay` with a 1 s delay); `files.hotExit`
off; `files.watcherExclude` unchanged. Three buffer states: **clean** (opened, not touched), **dirty** (a line typed,
not saved), and **dirty on disk too** (the file edited on disk before the command, then the buffer typed into, so the
stash or restore has a real change to discard).

**Commands, each run against each buffer state.** `git restore a.qmd`; `git checkout -- a.qmd`; `git stash`;
`git stash pop`; `git switch other` where `other` changes `a.qmd`; `git reset --hard HEAD~1`; and, as controls,
`git commit --allow-empty` and `git switch -c topic`.

**What the throwaway extension records, with a monotonic timestamp from the command's start:**

- every `onDidChangeTextDocument` for `a.qmd` (reason, and the contents of each change);
- `document.isDirty` and `document.getText()` at 100 ms, 500 ms, 1 s, 3 s, and 10 s after the command returns;
- every `onDidSaveTextDocument`, and the outcome of an explicit `document.save()` called at 3 s (a resolved value, a
  rejection with its message, or a modal that the harness must dismiss, noted by the harness);
- the file's bytes on disk before the command, right after, and after the save;
- every notification or dialog VS Code raised (the harness screenshots the window at 1 s and 3 s, saved as evidence,
  and records the text of any modal).

Each case runs three times to show stability. The whole matrix is 3 buffer states × 8 commands × 3 repeats.

**Reading the results.**

| Result | Meaning for the epic |
|---|---|
| A clean buffer reloads, and a dirty one is kept with a conflict at save | The provisional rule stands: a detach leaves the buffer alone, and a same-document row 5 with a dirty buffer resets and shows `NOTICE_EDITS_NOT_KEPT` |
| A dirty buffer is kept and a save overwrites the file with no conflict | A detach still leaves the buffer alone, but a save then undoes the stash. The notice for a row 2 detach must say so, and GS-13 must decide whether to keep the document's text on disk by refusing the save (an extension-side guard) |
| A dirty buffer is reloaded and its typing lost | Step 5's "dirty buffer at a row 5" case is moot (VS Code already did the reset); the splice must run before the reload, or the typing is gone at every rewrite. GS-15 changes |
| `onDidChangeTextDocument` fires with a full-document replace for a clean buffer | The binding sees git's rewrite as an edit, which `applyingRemote` and the gate must keep out of the document. GS-13 asserts it |
| The events arrive before the file watcher event, or the reverse, with no stable order | GS-13 and GS-15 must not depend on an order between them |

## Leg B: samod ephemeral messages (F-11)

**Environment.** Native on any OS; no VS Code. A scratch worktree of the repository builds a throwaway Rust test (or
example) against `quarto-hub` and `samod` 0.16 that starts a hub repo on a websocket, creates a project (an index
document and two file documents), and, on a command from the script, calls `DocHandle::broadcast` with CBOR bytes
encoded by `ciborium`. One or more Node processes join through `@automerge/automerge-repo` (the same library
`quarto-sync-client` wraps) and report what they receive. Nothing is committed; the code stays in the scratch
directory. The hub's real code path (`quarto-hub/src/git_epochs.rs`) is not under test, only the transport.

**Cases.**

1. **Open peer.** A Node peer finds file document `a`, then the hub broadcasts `{ "type": "discarded", "peerId": "hub" }`.
   Record whether `handle.on('ephemeral-message')` fires, and the exact value of the payload field (the decoded map,
   a `Uint8Array`, or something else), and its `senderId` and `count`.
2. **Document open, index not open.** A peer that never requested the index document. Same record.
3. **Index only.** A peer that has the index and not file `a`. Expect no delivery; record it.
4. **Late joiner.** A peer that connects and opens `a` after the broadcast. Record that nothing arrives.
5. **Reconnect.** A peer that disconnects, misses a broadcast, and reconnects. Record that nothing arrives.
6. **Ordering against the document change.** The hub applies a text change to `a` with `with_document` and broadcasts
   immediately, then again after waiting for one sync round. The peer logs the order of its `change` event and its
   `ephemeral-message` event. One hundred trials each; record the counts of before, after, and a tie.
7. **Burst.** Two broadcasts 50 ms apart, then fifty in 200 ms. Record how many arrive, in what order, and whether
   any are coalesced or dropped.
8. **Invalid payload.** A broadcast of raw bytes that are not CBOR. Record whether the peer throws, closes its
   connection, or ignores it.
9. **A second hub-side peer.** A second Rust `samod` peer (the shape of the hub's own integration rig) on the same
   document. Record whether it receives the message through `DocHandle::ephemera()` or its equivalent. GS-10's test
   observes messages this way.

**Reading the results.**

| Result | Meaning for the epic |
|---|---|
| A JavaScript peer with the document open receives the decoded map | GS-9's parser reads that shape; GS-10 encodes with `ciborium` as decision Y says |
| The payload arrives undecoded (bytes) | GS-9's parser decodes CBOR itself; the shared package takes a small CBOR dependency or a decoder, and the decision's text changes |
| Delivery needs the index open, or fails for a document-only peer | Every follower surface must open the index, and the contract's list of receivers narrows or gains a precondition |
| The message arrives before the change in a measurable fraction of trials | The sender waits (a measured delay, or an acknowledgement) before it sends, and the receive window is longer than that delay |
| Bursts are dropped or coalesced | The window's deduplication cannot count messages; it counts distinct senders and documents, which is what decision Y says |
| Invalid payloads close the connection | The encoder test is a hard gate in GS-10, not a nicety |

## Checklist

- [x] Read this plan and [the contract's step 5 and Presence messages](../designs/git-epoch-registry-contract.md#after-a-decision)
  once. Do not change the epic's code. The experiment code lives in scratch directories under `$CLAUDE_JOB_DIR/tmp`
  and in one throwaway worktree.
- [x] Leg B first (it blocks GS-9, which is in wave 0): write the Rust test and the Node peer script, run the nine
  cases, and record the results in "Notes from the run" with the exact payload shapes.
- [x] Leg A: write the throwaway extension and the matrix runner, run it on macOS, and record the results table, the
  evidence screenshots' names, and any modal text.
- [x] Amend the contract in the same commit as the results: replace the two **provisional** markers (step 5 for F-10;
  the Delivery and ordering bullet for F-11) with the measured rule, rewriting rather than appending. Set the epic's
  F-10 and F-11 rows to Fixed in the plans, add a decision id AA for each (or one, if they settle together), and amend
  GS-9, GS-10, GS-11, GS-13, GS-15, and GS-17 for what the results change. Render-check every changed note.
- [x] Say in "Notes from the run" what did not run (Linux, Windows) and what that leaves open.

## Stop rule

If a leg cannot run (VS Code will not start under the harness, or the hub test cannot join a JavaScript peer), stop
that leg after one hour, record the blocker, and leave its provisional marker in the contract. Do not guess the
answer. The other leg's result is still useful.

## Out of scope

Building any of the epic's code. The hub's real discard path (GS-10) and the extension's detach (GS-13). Windows runs
(GS-28). Whether VS Code's conflict dialog is good UX: the spike records what happens, not what is right.

## Notes from the run

**Run on 2026-12-01 (macOS only).** macOS 27.2.1 (arm64); VS Code 1.146.0 (commit `69047191fc`, the installed app,
driven through `@vscode/test-electron`); Node 24.5.0 for the driver and the extension host's Node 24.22.1; Rust `samod`
0.16.0 with `ciborium` 0.2.2; JavaScript peers on `@automerge/automerge-repo` 2.6.0-alpha.5 with
`@automerge/automerge` 3.5.0 (the versions in the workspace's `node_modules`). Leg B ran first, then leg A. Both ran to
completion, so no stop rule applied.

**Scratch paths (all under `$CLAUDE_JOB_DIR/tmp/spike3/`, none committed).** `legb.mjs` (the Node driver and JS peers),
`legb-run1.log` to `legb-run3.log` (outputs; run 1 had two script errors, see Surprises, and runs 2 and 3 are the
reported ones), `vscode/ext/test/index.js` (the throwaway extension-host recorder), `vscode/run.mjs` (the launcher),
`vscode/results.json` (the 96-run matrix), `vscode/an.mjs` (the analysis), `vscode/cdp.mjs` and
`vscode/shots/notifications.json` plus `window-0.png` (the notification read over CDP). The Rust half was one example
file, `crates/quarto-hub/examples/spike3_hub.rs`, plus a `ciborium` dev dependency, in a throwaway worktree
`.worktrees/spike3-scratch` at the epic's HEAD. It is deleted at the end of the run and was never committed. These
scratch files disappear with the job directory; the tables below are the durable record.

## Leg B: samod ephemeral messages (F-11)

The hub example is a samod 0.16 `Repo` with in-memory storage and the hub's share policy (read-write, no announce), an
axum `/ws` route that calls `accept_axum`, an index document and two file documents (`a`, `b`). Its stdin takes
commands (`bcast`, `burst`, `trial`, `edit`, `rustpeer`). Five JavaScript peers share one Node process, each with its own
`Repo` and `WebSocketClientAdapter`. The message is the contract's, `{"type": "discarded", "peerId": "hub"}`, encoded
with `ciborium`: 27 bytes, `a26474797065696469736361726465646670656572496463687562`.

| Case | Result (runs 2 and 3 identical) |
|---|---|
| 1. Peer with `a` and the index open | Receives it. `handle.on('ephemeral-message')` gives an event with exactly the keys `handle`, `senderId`, `message`. `message` is the **decoded map**, a plain `Object` (not a `Uint8Array`): `{"type":"discarded","peerId":"hub"}`. `senderId` is the hub's samod peer id (`peer-<digits>`), not the `peerId` field. There is no `count` or `sessionId` key in this version |
| 2. Peer with `a` open, index never requested | Receives it, same shape |
| 3. Peer with the index only | Receives nothing (0 messages) |
| 4. Peer that connects and opens `a` after the broadcast | Receives nothing |
| 5. Peer that disconnects, misses a broadcast, and reconnects | Misses the broadcast, and nothing is replayed after the reconnect (1 message before, 1 after reconnecting, with no new send). A broadcast sent after the reconnect arrives (2), so the connection recovered |
| 6a. Change then broadcast at once (100 trials) | The `change` event came **before** the `ephemeral-message` event in 100 of 100 trials; 0 reversed, 0 tied, 0 missing |
| 6b. Change, wait until every peer that has the document acknowledged the new heads (2 to 4 ms, mean 2.8 ms), then broadcast (100 trials) | Change first in 100 of 100 |
| 7a. Two broadcasts 50 ms apart | Both delivered, in order, 53.5 ms apart at the peer |
| 7b. Fifty broadcasts in about 200 ms (4 ms apart) | 50 received, 50 unique, in order, none coalesced or dropped |
| 8. Payload that is not CBOR | `ffffffff` and `1c1c` produced no event, no exception, and no disconnect. The JS repo logged `error handling inbound message Error: Data read, but end of buffer not reached` (from `cbor-x`) once per peer that has the document. A valid message sent afterward arrived, and an edit still synced |
| 9. Second Rust samod peer | `DocHandle::ephemera()` yields the **raw bytes** (27 bytes, identical to the sent bytes), so GS-10's test can read the message that way and decode it with `ciborium` |

**Reading it against the plan's table.** A document-only peer receives the decoded map, so GS-9's parser reads an
object and the shared package needs no CBOR decoder. Delivery needs the document, not the index (case 3 is the only
peer that does not get it). The message never arrived before the change in 200 trials, on loopback with a one-character
change; the order follows from the hub sending the document's sync message first on the same connection. Bursts are not
dropped or coalesced. A non-CBOR payload is harmless to the peer.

## Leg A: VS Code (F-10)

The recorder ran inside the extension host of a real VS Code and loaded no q2 code. Per run it made a repository under
the workspace (`a.qmd`, three lines; commits `c1`, `other`, and `c2` on `main`), opened `a.qmd` in an editor, set up the
buffer state, ran the git command with an async `execFile`, then recorded `onDidChangeTextDocument`,
`onDidSaveTextDocument`, a file-system watcher on `a.qmd`, and snapshots of `isDirty`, the buffer text, and the disk
text at 100 ms, 500 ms, 1 s, 3 s, and 10 s. At 3 s it called `document.save()`. Settings: `files.autoSave` off
(`afterDelay` with 1000 ms for the autosave state), `files.hotExit` off, `files.watcherExclude` unchanged, VS Code's
built-in git extension left on. The matrix is 4 buffer states (the plan's three plus **dirty with autosave**) by 8
commands by 3 repeats, 96 runs, no harness errors. **All 32 state-by-command groups gave the same result in all three
repeats.**

How each state was set up: **clean** is opened untouched (for `restore`, `checkout --`, and `stash` the disk was
edited before opening, so git has a change to discard); **dirty** is `TYPED` appended and not saved; **dirty on disk**
is the disk edited externally, the buffer reloaded, then typed into; **dirty with autosave** is dirty with a 1 s
autosave. For `stash pop` a stash existed before the open. For `restore`, `checkout --`, and `stash` the **dirty** state
leaves the disk equal to HEAD, so git rewrites nothing; those cells are controls.

**Results by buffer state when git rewrites the file on disk** (restore, `checkout --`, `stash`, `stash pop`,
`switch other`, `reset --hard HEAD~1`, whichever changed the disk):

| Buffer state | Buffer text | `isDirty` | Events | `document.save()` at 3 s | Disk after the save |
|---|---|---|---|---|---|
| Clean | Reloaded to git's text within 90 to 185 ms of the command returning | stays false | `watch-change`, then one `onDidChangeTextDocument` 1 to 4 ms later (18 of 18, the watcher first): `reason` null, `isDirty` false, **one minimal range replacement** (for example range 1:0 to 2:0, `rangeLength` 9, text `line2\n`), not a whole-document replace | resolves true in under 1 ms (nothing to save) | Git's text |
| Dirty | **Kept**: the typed text stays for the full 10 s | stays true | the watcher event only (about 90 to 200 ms after); **no** `onDidChangeTextDocument` | resolves **false** in 2 to 8 ms | **Git's text, unchanged**: the save does not overwrite the file |
| Dirty on disk | Kept (typed text plus the old disk edit) | stays true | the watcher event only | resolves false | Git's text |
| Dirty, autosave 1 s | Kept | stays true for 10 s | the watcher event only; autosave does **not** write | resolves false | Git's text |

The VS Code window, read over CDP in a rerun of the `reset --hard` cell for the dirty, dirty-on-disk, and autosave states
(the log dedupes by text, so it holds one entry for the three), shows a **non-modal error notification**: "Failed to save 'a.qmd': The content of the file is newer. Please
compare your version with the file contents or overwrite the content of the file with your changes." with two buttons,
**Compare** and **Overwrite**. No modal dialog appeared in the three CDP-observed runs (the 96-run matrix itself recorded only `save()` outcomes, not notifications). The notification appears only when a save is
attempted (an explicit save, or the autosave); at the moment git rewrote the file VS Code showed nothing, and the
editor kept showing the typed text with the dirty dot.

**Controls and the cells where git did not rewrite the file.** `commit --allow-empty` and `switch -c topic` fired no
event for any buffer state, and a dirty buffer saved normally (and the autosave wrote it at 1.1 to 2.0 s). `restore`,
`checkout --`, and `stash` on a **dirty** buffer rewrote nothing (the disk already equalled HEAD), so nothing fired and
the save succeeded. `git switch other` with a **dirty on disk** state was refused by git (exit 1, local changes would
be overwritten), so it behaves as a control: no event, save succeeds. For `stash pop` the **dirty on disk** setup skipped the external disk edit (git would refuse
the pop over it), so that cell equals the **dirty** cell.

**Reading it against the plan's table.** The first row applies: a clean buffer reloads and a dirty buffer is kept with a
save conflict. The rest of the table adds three facts. A save is refused, not an overwrite, so a stash cannot be undone
by a plain save, and an autosave cannot do it either. The clean reload reaches an extension as an ordinary minimal
edit event, so the binding sees git's rewrite as a user edit (GS-13 asserts that `applyingRemote` and the gate keep it
out of the document). The watcher event comes first, and a dirty buffer gets no document event at all, so nothing may
depend on seeing a document event for a rewrite.

## Surprises

- **Case 8's first payload was valid CBOR.** The ASCII bytes of `not-cbor-at-all` start with `0x6e`, which is a text
  string of length 14, so the JavaScript peer delivered the string `ot-cbor-at-all` as the message. Truly invalid
  bytes (`ffffffff`, `1c1c`) were dropped with a log line. A parser must therefore validate the shape (a map with a
  string `type` and `peerId`), because a peer delivers whatever decodes.
- **My first "synced" wait (6b) hit its 2 s timeout on every trial**, because the readiness test compared the wrong
  field. After switching to `last_acked_heads` the wait is 2 to 4 ms. The reported 6b is the second version.
- **The `ephemeral-message` event has no `count`.** The plan expected one. The event carries `handle`, `senderId`, and
  `message`.
- **The first screenshots captured the whole desktop, including unrelated terminal sessions,** because the harness used
  macOS `screencapture`. They were deleted without being kept, and the notification text was read from the VS Code
  window's own DOM over CDP instead.
- **The extension-host Node (24.22.1) differs from the driver's (24.5.0).** Irrelevant to the results; recorded so a
  rerun matches.

## What did not run

- **Linux and Windows** for both legs. VS Code on Linux needs `xvfb-run`; Windows needs the `runners` input that GS-28
  adds. The file-watcher timings (90 to 200 ms), the save conflict, and the notification text are measured on macOS
  only; whether Linux and Windows behave the same is unmeasured, and file-watcher latency is the likeliest to differ.
- **Cases the plan did not ask for and nothing measured:** what the user sees after clicking **Overwrite** or
  **Compare** (unmeasured), what the real q2 binding does with the events above (GS-13 and GS-15 test that),
  a remote JavaScript peer behind a relay or a mirror (the 200 of 200 ordering is one hub, one connection, loopback),
  a change large enough that the hub's sync message is split, and a Rust peer's view of the message ordering.
- **No CI run and no push.**

## Clears

Both legs have run. [GS-9](git-epochs-simplification/gs-09-shared-notices.md) can start after leg B, and
[GS-13](git-epochs-simplification/gs-13-clone-peer-decision.md) after leg A (it still waits for its other plans).
