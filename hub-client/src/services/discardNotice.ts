/**
 * The owner's discard marker as the editor receives it (GS-11, decision AX). hub-client shows one document at a time,
 * so it runs the contract's receiver recipe on that document's handle only: `presenceService` binds the handle it
 * shows here, and a flip moves the binding. The read-only viewer is not a receiver.
 *
 * `bind` waits for `whenReady()` before taking the starting heads: a handle that is not ready has no heads yet, and
 * registering earlier would announce history that loads as a change.
 */
import { next as A } from '@automerge/automerge';
import type { DocHandle, DocHandleChangePayload } from '@automerge/automerge-repo';
import { createDiscardAggregator, discardMarkers, discardNotice, type DiscardAggregator } from '@quarto/quarto-git-epochs';

type Clock = { setTimeout: typeof setTimeout; clearTimeout: typeof clearTimeout };

// Arrow wrappers, not the bare globals: `clock.setTimeout(...)` makes the clock `this`, and a browser's
// `window.setTimeout` throws "Illegal invocation" then.
const BROWSER_SAFE_CLOCK: Clock = {
  setTimeout: ((handler: () => void, ms?: number) => setTimeout(handler, ms)) as typeof setTimeout,
  clearTimeout: ((id: Parameters<typeof clearTimeout>[0]) => clearTimeout(id)) as typeof clearTimeout,
};

export interface DiscardNoticeService {
  /** Watch `handle` (the document the editor shows); `null` stops watching. Drops the previous binding. */
  bind(handle: DocHandle<unknown> | null, openDocumentId?: string): void;
  /** Subscribe to the notice text of each batch of owner discards. Returns the unsubscribe. */
  onOwnerDiscarded(cb: (text: string) => void): () => void;
  dispose(): void;
}

export function createDiscardNoticeService(o: { clock?: Clock; now?: () => number } = {}): DiscardNoticeService {
  const clock = o.clock ?? BROWSER_SAFE_CLOCK;
  const now = o.now ?? (() => Date.now());
  const subscribers = new Set<(text: string) => void>();

  let generation = 0;
  let detach: (() => void) | undefined;
  let aggregator: DiscardAggregator | undefined;
  let openId: string | undefined;

  function newAggregator(): DiscardAggregator {
    return createDiscardAggregator({
      clock,
      onBatch: (batch) => {
        const text = discardNotice(batch.documentIds, openId);
        for (const cb of [...subscribers]) cb(text);
      },
    });
  }

  function unbind(): void {
    generation++;
    detach?.();
    detach = undefined;
    aggregator?.dispose(); // clears the pending window; the key memory goes with it
    aggregator = undefined;
  }

  return {
    bind(handle, openDocumentId) {
      unbind();
      openId = openDocumentId;
      if (!handle) return;
      const mine = generation;
      const agg = newAggregator();
      aggregator = agg;
      void handle.whenReady().then(() => {
        if (mine !== generation) return; // rebound or unbound while loading
        const initial = handle.doc();
        if (!initial) return;
        let seen = A.getHeads(initial);
        const onChange = ({ doc }: DocHandleChangePayload<unknown>) => {
          const r = discardMarkers(doc as Parameters<typeof discardMarkers>[0], seen, now());
          seen = r.seen;
          for (const h of r.hashes) agg.note(handle.documentId, h);
        };
        handle.on('change', onChange);
        detach = () => handle.off('change', onChange);
      });
    },

    onOwnerDiscarded(cb) {
      subscribers.add(cb);
      return () => {
        subscribers.delete(cb);
      };
    },

    dispose() {
      unbind();
      subscribers.clear();
    },
  };
}

/** The editor's one instance, bound by `presenceService` and read by `installSwapConsumers`. */
export const discardNotices = createDiscardNoticeService();
