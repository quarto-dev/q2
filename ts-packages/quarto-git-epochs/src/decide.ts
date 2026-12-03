/**
 * The per-file decision (contract: "The table"). Pure: it reads no disk, no registry, no document. The Rust twin is
 * `decide` in the pure core; both read fixtures/decision-tables/decide.json.
 */
import type { EventKind } from './vocabulary.js';

export type DecideAction = 'ordinary-sync' | 'relabel' | 'arrive' | 'detach-notice' | 'create-flip-seeded' | 'detach-ask';

export interface DecideInput {
  peer: 'hub' | 'extension';
  role: 'owner' | 'clone';
  policy?: 'WriteBack' | 'ReadOnly';
  jj?: boolean;
  blobChanged: boolean;
  plainCommits: boolean;
  diskEqSynced: boolean;
  diskEqBlob: boolean;
  /** True when `state === 'detached'` and the blob is unchanged. The hub has no detached state: its rows carry false. */
  stayDetached: boolean;
}

export interface DecideOutput {
  row: 1 | 2 | 3 | 4 | 5 | 6;
  action: DecideAction;
  event?: EventKind;
  arriveIfCanonicalElsewhere?: boolean;
}

/** True when the reflog span is non-empty and every subject starts with `commit:`, `commit (amend):`, or `commit (initial):`. */
export function plainCommits(reflog: readonly string[] | null): boolean {
  if (reflog === null || reflog.length === 0) return false;
  return reflog.every((s) => s.startsWith('commit:') || s.startsWith('commit (amend):') || s.startsWith('commit (initial):'));
}

/** `null` when the file is not a candidate (the fixtures' row `-`). */
export function decide(i: DecideInput): DecideOutput | null {
  if (i.stayDetached) return null;
  if (!i.blobChanged && i.diskEqSynced) return null;
  const clone = i.role === 'clone';
  if (!i.blobChanged) {
    if (i.diskEqBlob) {
      return clone
        ? { row: 2, action: 'detach-notice', event: 'detached' }
        : { row: 2, action: 'ordinary-sync', event: 'discarded' };
    }
    return { row: 1, action: 'ordinary-sync' };
  }
  if (i.plainCommits) return { row: 3, action: 'relabel', event: 'moved-forward' };
  if (i.diskEqSynced) {
    return { row: 4, action: 'relabel', event: 'moved-forward', arriveIfCanonicalElsewhere: i.diskEqBlob };
  }
  const seedOrDetach: DecideOutput['action'] = clone ? 'detach-ask' : 'create-flip-seeded';
  const seedEvent: EventKind = clone ? 'detached' : 'seeded';
  if (i.diskEqBlob) {
    // Under colocated jj arrival is unsupported: row 5 takes the row 6 action (the label stays 5).
    return i.jj ? { row: 5, action: seedOrDetach, event: seedEvent } : { row: 5, action: 'arrive' };
  }
  return { row: 6, action: seedOrDetach, event: seedEvent };
}
