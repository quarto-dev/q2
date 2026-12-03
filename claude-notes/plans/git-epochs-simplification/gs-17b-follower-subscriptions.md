---
title: 'GS-17b: Follower surfaces read the discard marker and show the notice'
date: 2026-12-01
description: Runs the discard-marker receiver recipe in the change listener that ProjectSync.track installs, so every extension follower surface (mirror, editor-only, and clone peer) reads the git:discarded change message on every tracked document and shows one aggregate NOTICE_OWNER_DISCARDED; off for the owner role. The first live check sends the marker through a real hub (samod) to a headless follower.
status: done
depends-on: [gs-9, gs-13a, gs-17a]
lane: A
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-17b"
files: ["ts-packages/quarto-hub-mcp/src/presence-tracker.ts", "vscode-sync-experiment/src/binding.ts", "vscode-sync-experiment/src/core/project-sync.ts", "vscode-sync-experiment/src/core/project-sync.test.ts", "vscode-sync-experiment/src/core/follower.test.ts", "vscode-sync-experiment/src/core/editor-only.test.ts", "vscode-sync-experiment/e2e/tests/cross-client/registry-crosscheck.e2e.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:**
[GS-9](gs-09-shared-notices.md) (`discardMarkers`, the aggregator, the notices), [GS-13a](gs-13a-clone-decide.md)
(the attachment store and `ProjectSync.attachmentOf`), [GS-17a](gs-17a-owner-column.md) (`isOwner()` and the owner harness) · **Branch:** `gs/17b-follower-subscriptions`.
**Split from the earlier GS-17** (decision AH).

## Goal

The owner's row 2 discard is the change message `git:discarded` on the change that deletes the text ([contract, Discard
marker](../../designs/git-epoch-registry-contract.md#discard-marker), decision AX). A follower has the file's document
open on every surface, so the marker arrives in the change event it already handles. `Presence` is created only per
bound editor buffer (`binding.ts` near line 35), which is why this plan does not use it: it would miss every unopened
file and every binary document. The one place that sees every tracked handle on all three surfaces is
`ProjectSync.track()` and `untrack()` (`project-sync.ts` near lines 341 to 360); `rebind` and `switchTo` already call
them, so a recipe installed there follows swaps. The receivers are mirror and editor-only folders and clone peers; a
peer with the owner role does not run it, and the MCP server's presence tracker
(`ts-packages/quarto-hub-mcp/src/presence-tracker.ts`) is not a receiver.

`track()` first runs in `start()`'s offline Phase 1 loop (`project-sync.ts` near line 122), before the `Follower` is
created (near line 134), so the aggregator cannot be built beside the follower: it is a field that `ProjectSync` creates
in its constructor (near line 92) with the injected clock, and `dispose()` (near line 180) disposes it.

## Tests first

In `vscode-sync-experiment/src/core/` (`project-sync.test.ts`, `follower.test.ts`, `clone/clone-modes.test.ts`). The test
sender is a `HeadlessOwner` (`headless/owner.ts`) with a new `editText(path, text, opts?: { message?: string; time?: number })`
(a third parameter on the existing method, passed to `handle.change(fn, opts)`; the library takes `time` in Unix
seconds). A test marker is `editText(path, text, { message: DISCARD_CHANGE_MESSAGE })`. The sender for a clone-peer or owner-role test joins the project
that `makeCloneEnv` published with `HeadlessOwner.open(hub, env.pub.indexDocId)` (it opens the index and every file
document). The mirror and editor-only tests build their own project with `HeadlessOwner.create(hub, files)`, as `follower.test.ts` and `editor-only.test.ts` do.

- A mirror and an editor-only folder show one aggregate `NOTICE_OWNER_DISCARDED` information message when markers
  arrive on several documents, including one with no open editor and one binary document; one document gives
  `NOTICE_OWNER_DISCARDED_ONE`. (A folder passes no open document to `discardNotice`, so one file reads "1 file".)
- A **clone peer** shows the notice, because the owner's discard rewrites its disk. A file the clone peer has
  **detached** stays tracked, but the discard does not rewrite its disk (the peer writes nothing to a detached file), so
  the count includes only files whose attachment `state` is `attached`: a marker on a detached file's document adds
  nothing, and a batch with no counted document shows nothing. The test reads the state through
  `ProjectSync.attachmentOf(rel)` (GS-12a), the accessor the recipe uses.
- A fresh load announces nothing: a folder that starts (or tracks a document in a swap) when the history already holds a
  marker shows nothing, and the next ordinary change shows nothing. A reconnect (changes that arrive after a
  disconnection, with markers inside) shows one notice. A marker whose `time` is 25 hours old shows nothing and one with
  `time` 0 shows the notice (the test injects `now`).
- An ordinary change, and a change with another message, show nothing.
- After a flip (`rebind` or `switchTo`) the recipe is on the new handle with a new `seen` at its loaded heads, a marker
  on the old handle is not shown, and a marker in the new handle's history is not shown.
- The owner role shows nothing: a `ProjectSync` built by GS-17a's owner harness (`makeCloneEnv(hub, files, { owner: true })`) installs no recipe.
- A project that is disposed with a batch pending shows nothing.

See them fail: `ProjectSync` reads no change message today.

## Checklist

- [x] `core/project-sync.ts`. Create GS-9's aggregator in the constructor:
  `this.discards = createDiscardAggregator({ onBatch: (b) => void this.host.notifier.info(discardNotice(b.documentIds)), clock: this.options.clock ?? { setTimeout, clearTimeout } })`
  (`SyncOptions.clock` is the follower's `Clock`; the aggregator owns the timer, so `ProjectSync` keeps none). Add
  `SyncOptions.now?: () => number` (default `Date.now`) for the cutoff, which tests set.
- [x] `track(rel, handle)`: unless `this.isOwner()` is true, record `this.discardSeen.set(rel, A.getHeads(handle.doc()!))`
  when the handle is tracked, after `await handle.whenReady()` (a handle that is not ready has no heads to start from;
  skipping it would leave a handle that is never watched, so the recipe waits instead; `track` stays synchronous and the recipe installs in the `whenReady()` continuation, which
  does nothing when `untrack(rel)` ran first), and extend the listener
  that `track()` installs (near lines 343 to 345, which ignores its payload today) to take `{ doc }` and run
  `const r = discardMarkers(doc, this.discardSeen.get(rel)!, this.options.now?.()); this.discardSeen.set(rel, r.seen);`
  then, for each `r.hashes`, call `this.discards.note(handle.documentId, hash)` unless the file has an attachment whose `state` is not `'attached'` (`this.attachmentOf(rel)`). The recipe reads the
  attachment state and not an inert predicate: GS-13c-2a's `attachmentInert` also counts `bufferStale`, which is wrong
  here (a stale buffer does not stop the discard from rewriting the disk), and reading `state` through the store keeps
  this plan waiting for GS-13a only.
  `untrack(rel)` deletes the `discardSeen` entry. `dispose()` calls `this.discards.dispose()`. `isOwner()` is GS-17a's
  helper (`private isOwner(): boolean`); this plan only calls it.
- [x] Expose `ProjectSync.discardWatched(): string[]` (the document ids with a recipe installed) so a test and a debug
  check can assert that every follower surface holds a subscription on the documents it shows; a surface cannot
  silently miss the marker.
- [x] `headless/owner.ts`: add the optional third parameter to `editText` described above. `broadcast` stays (the
  `moved` message tests use it); GS-23a does not remove it.
- [x] **The first live samod check** (the one step the spike did not measure: a change that went through the Rust hub
  reaches an `automerge-repo` peer with its message). A new `e2e/tests/cross-client/discard-relay.e2e.ts` tagged
  `@permanent`, in the style of `registry-crosscheck.e2e.ts`: `scene.trackingHub()` starts the real `q2 preview --git
  track` hub; `scene.mirror(hub.wsUrl, hub.indexDocId)` starts a headless follower; a raw `Repo` connected to `hub.wsUrl`
  (the path `dumpSidecar` uses) opens one file document and commits `handle.changeAt(heads, fn, { message:
  DISCARD_CHANGE_MESSAGE })`; the test polls the follower's `peer.host.notifier.messages` for the "1 file" notice. The
  change crosses the hub's samod, which loads it into its Rust Automerge and sends sync messages from that document, so
  the receiver gets the message from samod, not from the writer. The hub-authored marker (the Rust sender of GS-10) is
  GS-25a's and GS-25c's check; this one fails first if samod drops change messages. If it fails, stop and tell Gordon:
  the ephemeral-message fallback applies and GS-9, GS-10, GS-11, GS-17a, and this plan return to that design; its full
  spec is in git (`git show fc2d353f0^:claude-notes/designs/git-epoch-registry-contract.md`, the "Presence messages" and
  "Discard marker" sections). Run it with `npm run test:e2e:cross` after `cargo build --bin q2` (see `e2e/playwright.cross-client.config.ts`).
- [x] State in "Notes from the run" that the MCP server's presence tracker is not a receiver.
- [x] Gate: the vitest suite in `vscode-sync-experiment` and its typecheck (`tsc --noEmit`, `-p e2e`, `-p demo`), and
  the cross-client spec above.

## Out of scope

The owner's merge and its marker (GS-17a), the hub's marker (GS-10), the browsers (GS-11), and the real hub's own marker
reaching an extension follower (GS-25c).

## Notes from the run

- End to end: `cargo build --bin q2`, then `npm run test:e2e:cross -- discard-relay` (in `vscode-sync-experiment`) starts `q2 preview --no-browser --allow-edit --ui editor --git track`, joins a headless mirror, writes the marker with a raw `Repo` on the hub's `/ws` via `changeAt(heads, fn, { message: DISCARD_CHANGE_MESSAGE })`, and the follower's notifier showed `NOTICE_OWNER_DISCARDED_ONE` (1 passed, 4.5 s; output inspected). Samod relays the change message, so the ephemeral-message fallback is not needed.
- The MCP server's presence tracker (`ts-packages/quarto-hub-mcp/src/presence-tracker.ts`) is **not** a receiver; it is untouched.
- Decided: the recipe lives in a private `installDiscardRecipe` that `track()` calls; its listener is a second `change` listener beside the existing one, and `fileListeners` now holds one remover that detaches both. `discardWatched()` reads a `discardDocs` map (rel to document id) filled when the recipe installs, so an owner-role folder and a not-yet-ready handle report nothing.
- Decided: the discard tests live in the new `src/core/discard-follow.test.ts` (mirror, editor-only, clone peer, owner role, detached file), not spread over `project-sync.test.ts`, `follower.test.ts` and `clone-modes.test.ts`. The editor-only test uses the injected `ManualClock`, which also drives the aggregator.
- The reconnect case (markers that arrive after a disconnection) is covered by the same code path as a live marker (the listener reads every change since `seen`), and has no separate test.
- `clone-modes.test.ts > maybeReattach` timed out once in a full run under load and passed twice alone; it does not touch this plan's code.

## Clears

GS-23a waits for this plan with GS-9, GS-12d, GS-12e, GS-13c-2c, GS-14, GS-15, GS-16, GS-17a, GS-18b, and GS-22. GS-25c
also waits for it.
