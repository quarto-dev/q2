---
title: 'GS-9: Shared package: the discard marker helper, its aggregator, and the new notices'
date: 2026-12-01
description: Adds discarded.ts to ts-packages/quarto-git-epochs (discardMarkers over change metadata, the 24 hour fresh test, the aggregator keyed by document and change hash, the discardNotice text chooser) and the new notice constants (NOTICE_OWNER_DISCARDED and its two small forms, NOTICE_STOPPED_SYNCING, NOTICE_REVERT_BUFFER with its exact text), with tests. No ephemeral parser and no CBOR.
status: done
depends-on: []
lane: C
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-9"
files: ["ts-packages/quarto-git-epochs/src/notices.ts", "ts-packages/quarto-sync-client/src/client.ts", "ts-packages/quarto-git-epochs/src/notice.test.ts", "vscode-sync-experiment/src/core/editor-gate.ts", "vscode-sync-experiment/src/core/editor-only.test.ts", "vscode-sync-experiment/e2e/tests/follower-modes.e2e.ts"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** nothing ·
**Branch:** `gs/9-shared-notices`.

## Goal

Every notice text lives in `ts-packages/quarto-git-epochs/src/notices.ts` and nowhere else. Add the three new notices
of [the contract](../../designs/git-epoch-registry-contract.md#notices), and the pure pieces that turn the owner's
discard marker into a notice. The marker is the Automerge change message `git:discarded` on the owner's row 2 merge
(decision AX, [the contract](../../designs/git-epoch-registry-contract.md#discard-marker)). A receiver reads change
metadata, not an ephemeral message, so this plan has no message type, no parser, and no CBOR. Senders (GS-10, GS-17a)
and display code (GS-11, GS-17b) are later plans.

The package already depends on `@automerge/automerge` (`registry.ts` line 6 imports it as `A`), so the helper needs no
new dependency. `getChangesMetaSince` is exported by that package at the version the repository pins (3.5.0), and
`ts-packages/quarto-sync-client/src/client.ts` line 19 already imports it.

## Tests first

In a new `src/discarded.test.ts` and in `src/notice.test.ts`. Each fails today because the names do not exist.

- `discardMarkers` returns the hash of a change whose message is exactly `git:discarded`. A document built with
  `A.change(doc, { message: DISCARD_CHANGE_MESSAGE, time }, fn)` yields one hash. An ordinary `A.change(doc, fn)` (message
  `null`) yields none, and a message `git:discarded-extra` or `Git:Discarded` yields none (the comparison is strict).
- A fresh load announces nothing: with `seen = A.getHeads(doc)` taken after a marker is already in the history, a later
  ordinary change returns no hash, and the returned `seen` equals the new heads.
- A replayed burst: three marker changes merged into the document at once (`A.merge`) return three hashes from one call.
- `fresh` and the cutoff: a marker 23 hours old is fresh, one 25 hours old is not and `discardMarkers` leaves it out, a
  `time` of `0` and a missing `time` are fresh, and a marker timestamped in the future (clock skew) is fresh.
- A `seen` that the document does not contain does not announce history and does not throw: the call returns no
  hash and `seen` equal to the current heads. Two cases, because the library behaves differently (measured against
  3.5.0): heads of **another** document are valid hashes the document lacks, and `getChangesMetaSince` then returns
  the document's **whole history**, markers included; a malformed head throws a `RangeError`.
- The aggregator, with a fake clock that tests advance (they never sleep): two `note` calls for one document and
  one hash in a window give one batch with one document; the same pair noted again after the batch fired gives no
  second batch (the key is remembered); two hashes on one document give one batch with one document id; hashes on two
  documents inside one window give one batch with two ids; the same two across a window boundary give two batches;
  `dispose` with a pending timer calls nothing.
- `discardNotice`: one document that is the open one gives `NOTICE_OWNER_DISCARDED_THIS_FILE`, one other document gives
  `NOTICE_OWNER_DISCARDED_ONE`, and two or more give `NOTICE_OWNER_DISCARDED` with `{n}` filled in (for example "The
  project owner discarded uncommitted changes to 3 files."). With no open document one file gives the "1 file" form.
- The notice texts are pinned exactly, in `notice.test.ts`: the four owner-discard forms, `NOTICE_STOPPED_SYNCING`, and
  `NOTICE_REVERT_BUFFER` (text below).

## Checklist

- [x] The constant. This plan owns the TypeScript constant: add `export const DISCARD_CHANGE_MESSAGE = 'git:discarded';`
  to `src/vocabulary.ts` (the file exists today and `index.ts` already re-exports it). Do not read, import, or check
  `fixtures/vocabulary.json`: GS-1 owns that file (its `discardChangeMessage` key) and the Rust constant, and may not
  have landed. The cross-language equality test (JSON, Rust, TypeScript) lives in GS-24, where the vocabulary tests
  become exact. `discarded.ts` imports the constant and does not export it a second time. A test here asserts the value
  `'git:discarded'` and that the package index exports it.
- [x] `src/discarded.ts` (browser-safe: no `node:` import). Signatures:

  ```ts
  import * as A from '@automerge/automerge';

  /** A marker older than this, by its `time`, is history and is never announced (decision AY). */
  export const DISCARD_MAX_AGE_MS = 24 * 60 * 60 * 1000;

  /** `time` is an Automerge change time in Unix seconds. 0, null, and undefined count as fresh. */
  export function fresh(time: number | null | undefined, nowMs: number): boolean;

  /**
   * The fresh discard markers in the changes that `doc` gained since `seen`, and the heads to pass next time.
   * Never throws: a `seen` the document does not contain gives no hashes.
   */
  export function discardMarkers(
    doc: A.Doc<unknown>,
    seen: A.Heads,
    nowMs?: number, // default Date.now()
  ): { hashes: string[]; seen: A.Heads };

  export interface DiscardBatch {
    /** Distinct document ids of the batch, in the order first noted. */
    documentIds: string[];
  }

  export interface DiscardAggregator {
    note(documentId: string, changeHash: string): void;
    dispose(): void;
  }

  export function createDiscardAggregator(o: {
    onBatch(batch: DiscardBatch): void;
    quietMs?: number; // default 300
    clock: { setTimeout: typeof setTimeout; clearTimeout: typeof clearTimeout };
  }): DiscardAggregator;

  /** The text for a batch: one document that is the open one, one other document, or several. */
  export function discardNotice(documentIds: readonly string[], openDocumentId?: string): string;
  ```

  `discardMarkers` first checks that the document has every head of `seen` (`A.hasHeads(doc, seen)`, which is `false`
  for another document's heads and throws for a malformed one, so it runs inside a `try`; an empty `seen` is true) and, when one is not, returns `{ hashes: [], seen: A.getHeads(doc) }`; otherwise it
  reads `A.getChangesMetaSince(doc, seen)`, which returns `message`, `time`, and `hash` per change and
  costs about 0.3 ms on a 5,001-change document whatever the delta ([contract, Discard marker](../../designs/git-epoch-registry-contract.md#discard-marker)),
  keeps the changes whose `message === DISCARD_CHANGE_MESSAGE` and `fresh(time, nowMs)`, and returns
  `A.getHeads(doc)` as the new `seen`. The aggregator is push-style, so a consumer owns no timer: `note` restarts the
  quiet timer, which the aggregator creates with the injected `clock` (the shape the swap status store takes, wrapped in
  arrow functions by the caller so a browser does not throw "Illegal invocation"); when the timer fires it calls
  `onBatch` once and clears the batch. Its dedupe keys, `documentId + '\0' + changeHash`, are remembered for the
  aggregator's lifetime, capped at 1,000 keys with the oldest dropped. The 300 ms default is a choice, not a
  measurement: the marker rides on the edit, so the window only joins the markers of one burst.
- [x] `src/notices.ts`: add `NOTICE_OWNER_DISCARDED` ("The project owner discarded uncommitted changes to \{n\} files."),
  `NOTICE_OWNER_DISCARDED_ONE` ("The project owner discarded uncommitted changes to 1 file."),
  `NOTICE_OWNER_DISCARDED_THIS_FILE` ("The project owner discarded uncommitted changes to this file."),
  `NOTICE_STOPPED_SYNCING` ("\{n\} files stopped syncing because you discarded or stashed your changes. They can
  resume when their text matches the shared version again.") and `NOTICE_REVERT_BUFFER`, whose exact text is:

  ```text
  Git replaced {path} while it had unsaved changes, and VS Code will not save over it. Use the File menu's Revert File to keep syncing.
  ```

  Each is a `formatNotice`-compatible template (`{n}` and `{path}` placeholders). **Do not change**
  `GIT_OP_EDITS_DROPPED` or its alias `NOTICE_EDITS_NOT_KEPT` ("Edits made during a git operation were not kept.", the
  text for typing during a pause): editor-only code and tests pin it (`editor-gate.ts` near line 173,
  `editor-only.test.ts` near line 221, `follower-modes.e2e.ts` near line 200, `notice.test.ts` near lines 88 and 112).
  The dirty-buffer rule uses `NOTICE_REVERT_BUFFER`, not that one.
- [x] Export `discarded.ts` from `src/index.ts` (add `export * from './discarded.js';`; `notices.ts` is already
  exported). `DOC_SUPERSEDED` stays until GS-23b.
- [x] Gate: `npx vitest run` and `npm run typecheck` in `ts-packages/quarto-git-epochs`.

## Out of scope

Setting the marker (GS-10 for the hub, GS-17a for an extension owner), reading it on a surface (GS-11 for the browser,
GS-17b for the extension's folders), the clone detach flow that shows `NOTICE_STOPPED_SYNCING` (GS-13c-1), the
dirty-buffer rule that shows `NOTICE_REVERT_BUFFER` (GS-13c-2a), and a singular form of `NOTICE_STOPPED_SYNCING`
(GS-13c-1, which owns the singular forms of the detach notices). The fallback (an ephemeral message with a receive
window) is not built. Its full spec is in git, for the case that GS-17b's live check fails: run `git show
fc2d353f0^:claude-notes/designs/git-epoch-registry-contract.md` (the "Presence messages" and "Discard marker" sections).

## Notes from the run

- Decided: `discardNotice` with no open document and one file gives the "1 file" form; the aggregator ignores `note` after `dispose`.
- Decided: the existing exhaustive constants test in `notice.test.ts` lists the five new constants too.
- Gate: `npx vitest run` (221 tests pass, 13 files) and `npm run typecheck` in `ts-packages/quarto-git-epochs`. No end-to-end run: the plan has no user-visible surface.

## Clears

GS-11 and GS-17b can use the helper and the notices, and GS-13c-1 can use `NOTICE_STOPPED_SYNCING` and
`NOTICE_REVERT_BUFFER`. GS-23a waits for this plan too. GS-10 and GS-17a no longer wait for it (neither shows a notice).
