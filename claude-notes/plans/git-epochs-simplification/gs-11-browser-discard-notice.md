---
title: 'GS-11: hub-client reads the discard marker and shows the notice'
date: 2026-12-01
description: Makes hub-client (the editor, which q2 preview --ui editor also serves) read the git:discarded change message from the change events of the document it shows, announce NOTICE_OWNER_DISCARDED_THIS_FILE in the same aria-live region as the swap notices through a slot of its own in the swap status store, and follow a flip with a new seen. The read-only viewer is not a receiver.
status: todo
depends-on: [gs-9]
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-11"
files: ["hub-client/package.json", "hub-client/src/services/presenceService.ts", "claude-notes/instructions/testing.md", "hub-client/src/services/discardNotice.test.ts", "ts-packages/preview-runtime/src/swapStatus.test.ts", "ts-packages/preview-runtime/src/swapStatus.ts", "hub-client/src/services/discardNotice.ts", "hub-client/src/components/SwapNotices.tsx", "hub-client/changelog.md", "hub-client/src/components/Editor.tsx", "q2-preview-spa/src/PreviewApp.tsx", "ts-packages/quarto-sync-client/src/client.ts", "hub-client/src/services/presenceService.test.ts", "hub-client/src/services/swapConsumers.test.ts", "hub-client/src/components/SwapNotices.test.tsx", "hub-client/src/services/executionChannel.ts", "hub-client/src/services/swapConsumers.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-9](gs-09-shared-notices.md) ·
**Branch:** `gs/11-browser-discard-notice`.

## Goal

The owner's row 2 discard is an Automerge change with the message `git:discarded` ([contract, Discard
marker](../../designs/git-epoch-registry-contract.md#discard-marker), decision AX). hub-client shows one document at a
time, so it runs the contract's receiver recipe on that document's handle and usually shows the single-file form. The
recipe, with `A` from `@automerge/automerge`, which hub-client already depends on (`hub-client/package.json` line 47):

```ts
let seen = A.getHeads(handle.doc());
handle.on('change', ({ doc }) => {
  const r = discardMarkers(doc, seen);   // GS-9
  seen = r.seen;
  for (const h of r.hashes) aggregator.note(handle.documentId, h);
});
```

**The notice region is hub-client's `SwapNotices.tsx`**, mounted in `Editor.tsx` near line 1706. **The preview SPA is
not a receiver** (decision AR). Its own `SwapNotice` component is a different component: `PreviewApp.tsx` renders it
near line 1443 only when `allowEdit`, so the SPA's edit chrome is intentionally not a receiver and this plan does not
touch it. The read-only viewer mounts no notice region at all, because its re-render already shows the deletion. The
editor that `q2 preview --ui editor` serves is the hub-client bundle, so this plan covers it through `SwapNotices.tsx`.

**Where the subscription lives.** The shown document's handle is already tracked in one place:
`hub-client/src/services/presenceService.ts` sets `state.currentHandle` in `setCurrentFile` (near lines 259 to 281) and
in `rebindCurrentFile` (near lines 295 to 310, called by `installSwapConsumers` on a completed swap), and it obtains the
handle with `getFileHandle(path)` from `@quarto/preview-runtime`. The discard watcher binds at those two points, so a
flip moves it. It does not listen for `ephemeral-message` and does not touch the presence broadcast. No
`quarto-sync-client` change is needed: that client already subscribes a `change` handler for every file document
(`client.ts` near lines 1339 and 1367), but it covers every file, which would announce one notice per document, and the
contract has the browser listen only on the document it shows.

## Tests first

Follow `claude-notes/instructions/testing.md`. All use real Automerge documents, with a remote change simulated by
`handle.update((d) => A.merge(d, forked))` where `forked` is `A.change(A.clone(handle.doc()), { message, time }, fn)`.

- `hub-client/src/services/discardNotice.test.ts` (new), with a fake clock and a fake `now`:
  - A marker change that arrives on the bound handle produces `NOTICE_OWNER_DISCARDED_THIS_FILE` once, through
    `onOwnerDiscarded`.
  - A fresh load announces nothing: a handle whose history already holds a marker, bound, then given an ordinary change,
    shows nothing.
  - A burst of three marker changes merged at once (a reconnect) shows one notice.
  - A marker whose `time` is 25 hours behind `now` shows nothing, and one with `time` 0 shows the notice.
  - After a flip (`bind` called with a second handle) a marker on the old handle shows nothing, a marker on the new
    handle shows once, and a marker already in the new handle's history shows nothing.
  - An ordinary change and a change with another message show nothing (the comparison is strict).
- `ts-packages/preview-runtime/src/swapStatus.test.ts`: the slot below is independent of swap notices. A swap notice
  published after a discard does not replace the discard line, a discard line does not wait for an unrelated swap to
  appear, dismissing one leaves the other, and `reset()` clears both.
- hub-client's `presenceService.test.ts` and `swapConsumers.test.ts`: `setCurrentFile` and a completed swap bind the
  watcher to the current handle (a spy on the watcher), and a closed project unbinds it. The function `installSwapConsumers` returns removes both the swap and the discard subscription.
- `SwapNotices.test.tsx`: the discard slot renders inside the same `aria-live` region as the swap notice, with its own
  dismiss button.

See them fail.

## Checklist

- [ ] Re-grep and record in "Notes from the run" where `quarto-sync-client`, hub-client's `presenceService.ts` and
  `executionChannel.ts`, and the preview SPA subscribe to change or ephemeral events today, and confirm that
  `getChangesMetaSince` and `getHeads` import in hub-client from `@automerge/automerge` (the sync client does the same at
  `client.ts` lines 19 and 20). The list above is as of 2026-12-02.
- [ ] `ts-packages/preview-runtime/src/swapStatus.ts`: none of `handle`, `appendToNextNotice`, `dismissNotice`, and
  `reset` fits a discard (`appendToNextNotice` attaches to the next swap batch, so a discard line would linger until an
  unrelated swap, and the single `notice` string is replaced by every swap flush). Add a second slot:
  `showDiscardNotice(text: string): void` and `dismissDiscardNotice(): void` on `SwapStatusStore`, with
  `discardNotice: string | null` and `discardSeq: number` in `SwapStatusSnapshot` (the sequence number makes an
  identical notice announce again, as `noticeSeq` does). `reset()` clears it. The swap flush and `dismissNotice` leave it
  alone.
- [ ] `hub-client/src/services/discardNotice.ts` (new). It exports
  `createDiscardNoticeService(o?: { clock?: { setTimeout: typeof setTimeout; clearTimeout: typeof clearTimeout }; now?: () => number }): { bind(handle: DocHandle<unknown> | null, openDocumentId?: string): void; onOwnerDiscarded(cb: (text: string) => void): () => void; dispose(): void }`
  and a default instance with browser-safe clock wrappers (arrow functions around the globals). `bind` drops the
  previous handle's listener and clears the pending window, then, for a non-null handle, waits for `handle.whenReady()`
  and only then sets `seen = A.getHeads(handle.doc())` and registers the `change` listener (a handle that is not ready
  has no heads to start from, and registering earlier would announce history that loads as a change). The aggregator
  is GS-9's `createDiscardAggregator`, and its `onBatch` formats the text with GS-9's `discardNotice(documentIds,
  openDocumentId)` and calls the subscribers.
- [ ] hub-client `presenceService.ts`: call `discardNotices.bind(handle, handle.documentId)` where `currentHandle` is
  set in `setCurrentFile` and `rebindCurrentFile`, and `bind(null)` where it is cleared (`cleanupPresence` near line 238, the null branches near lines 278 and 281, and
  `_resetForTesting` near line 693), so one function owns the subscription's lifetime. `installSwapConsumers` (`swapConsumers.ts`)
  subscribes `onOwnerDiscarded` and calls `swapStatus.showDiscardNotice(text)`. It returns one unsubscribe today (the
  `subscribeFileReplaced` return, near line 18), so it now returns a function that calls both: the swap subscription's
  and the `onOwnerDiscarded` one. A test asserts that calling it removes both.
- [ ] `hub-client/src/components/SwapNotices.tsx` renders the discard slot inside the same `aria-live` region as the swap
  notice (`data-testid="discard-notice"`, its own dismiss button), so assistive technology announces it the same way.
- [ ] hub-client commits update `hub-client/changelog.md` in a second commit with the first commit's hash
  (`AGENTS.md`).
- [ ] Gate: the package vitest suites (`ts-packages/preview-runtime`, `ts-packages/quarto-git-epochs`), `npm run
  typecheck`, `npm run test:ci` and `npm run build:all` from `hub-client/`. A real hub's marker reaching the embedded
  editor is GS-25a's test; it needs the rebuild chain `cargo xtask build-hub-client-embed`, then `cargo build --bin q2`
  (`AGENTS.md`, "Verifying hub-client changes in `q2 preview --ui editor`").

## Out of scope

The read-only viewer (decision AR), mirror, editor-only, and clone folders (GS-17b), the hub's sender (GS-10), and the
real-hub end-to-end test (GS-25a). There is no ephemeral listener and no change to `presenceService`'s message
handling.

## Notes from the run

(Filled in when the plan runs.)

## Clears

GS-25a waits for this plan together with GS-19a, GS-19b, and GS-24, GS-25b with GS-20a, GS-20b, GS-21, and GS-24, and GS-25c with GS-17b and GS-24.
