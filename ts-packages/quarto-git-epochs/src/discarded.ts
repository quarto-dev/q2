/**
 * The owner's discard marker as a receiver reads it: the Automerge change message `git:discarded` on the owner's
 * row 2 merge (decision AX). Pure and browser-safe. Senders and display code are other plans.
 */
import * as A from '@automerge/automerge';
import { formatNotice } from './notices.js';
import {
  NOTICE_OWNER_DISCARDED,
  NOTICE_OWNER_DISCARDED_ONE,
  NOTICE_OWNER_DISCARDED_THIS_FILE,
} from './notices.js';
import { DISCARD_CHANGE_MESSAGE } from './vocabulary.js';

/** A marker older than this, by its `time`, is history and is never announced (decision AY). */
export const DISCARD_MAX_AGE_MS = 24 * 60 * 60 * 1000;

const KEY_CAP = 1000;

/** `time` is an Automerge change time in Unix seconds. 0, null, and undefined count as fresh. */
export function fresh(time: number | null | undefined, nowMs: number): boolean {
  if (!time) return true;
  return nowMs - time * 1000 <= DISCARD_MAX_AGE_MS;
}

/**
 * The fresh discard markers in the changes that `doc` gained since `seen`, and the heads to pass next time.
 * Never throws: a `seen` the document does not contain gives no hashes.
 */
export function discardMarkers(
  doc: A.Doc<unknown>,
  seen: A.Heads,
  nowMs: number = Date.now(),
): { hashes: string[]; seen: A.Heads } {
  const heads = A.getHeads(doc);
  try {
    if (!A.hasHeads(doc, seen)) return { hashes: [], seen: heads };
    const hashes = A.getChangesMetaSince(doc, seen)
      .filter((c) => c.message === DISCARD_CHANGE_MESSAGE && fresh(c.time, nowMs))
      .map((c) => c.hash);
    return { hashes, seen: heads };
  } catch {
    return { hashes: [], seen: heads };
  }
}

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
  quietMs?: number;
  clock: { setTimeout: typeof setTimeout; clearTimeout: typeof clearTimeout };
}): DiscardAggregator {
  const quietMs = o.quietMs ?? 300;
  const keys = new Set<string>();
  let pending: string[] = [];
  let timer: ReturnType<typeof setTimeout> | undefined;
  let disposed = false;

  const fire = (): void => {
    timer = undefined;
    const documentIds = pending;
    pending = [];
    if (documentIds.length > 0) o.onBatch({ documentIds });
  };

  return {
    note(documentId, changeHash) {
      if (disposed) return;
      const key = `${documentId}\0${changeHash}`;
      if (keys.has(key)) return;
      keys.add(key);
      if (keys.size > KEY_CAP) keys.delete(keys.values().next().value as string);
      if (!pending.includes(documentId)) pending.push(documentId);
      if (timer !== undefined) o.clock.clearTimeout(timer);
      timer = o.clock.setTimeout(fire, quietMs);
    },
    dispose() {
      disposed = true;
      if (timer !== undefined) o.clock.clearTimeout(timer);
      timer = undefined;
      pending = [];
    },
  };
}

/** The text for a batch: one document that is the open one, one other document, or several. */
export function discardNotice(documentIds: readonly string[], openDocumentId?: string): string {
  if (documentIds.length >= 2) return formatNotice(NOTICE_OWNER_DISCARDED, { n: documentIds.length });
  if (documentIds.length === 1 && openDocumentId !== undefined && documentIds[0] === openDocumentId) {
    return NOTICE_OWNER_DISCARDED_THIS_FILE;
  }
  return NOTICE_OWNER_DISCARDED_ONE;
}
