/**
 * Recovery after an unclean start (GS-12d, decisions AP, AW, BH, BJ; design note
 * `claude-notes/designs/git-epochs-one-attachment-reconcile.md` sections 1.4 and 1.5): the restart table for a persisted
 * write intent, and the recent-state look-back used for a suspect file's plain reconcile. vscode-free.
 */
import { next as A } from '@automerge/automerge';
import { encodeHeads, type DocHandle, type UrlHeads } from '@automerge/automerge-repo/slim';
import type { FileDoc } from '../create-folder';
import type { Pair } from './attachments';
import { diskBaselineKey, docKeyAt } from './baseline';
import type { DiskContent } from './clone-sync';

/**
 * The heads of the current document, then the heads after each of the last `n` changes, newest first (at most n + 1
 * entries). The heads after a prefix of the history are computed from the changes' `deps` (concurrent branches make a
 * last change's hash alone wrong).
 */
export function recentHeads(handle: DocHandle<FileDoc>, n: number): UrlHeads[] {
  const doc = handle.doc();
  if (!doc) return [];
  const metas = A.getChangesMetaSince(doc as never, []);
  const heads = new Set<string>();
  const states: string[][] = [];
  for (const m of metas) {
    for (const d of m.deps) heads.delete(d);
    heads.add(m.hash);
    states.push([...heads].sort());
  }
  return states
    .slice(-(n + 1))
    .reverse()
    .map((s) => encodeHeads(s));
}

/** The first of `recentHeads(handle, limit)` whose text key equals the disk's key, or null. Stops after `budgetMs` (logged). */
export function lookBack(
  handle: DocHandle<FileDoc>,
  disk: DiskContent,
  o: { limit: number; budgetMs: number; log: (l: string) => void; now?: () => number },
): UrlHeads | null {
  const now = o.now ?? Date.now;
  const start = now();
  const want = diskBaselineKey(disk);
  for (const heads of recentHeads(handle, o.limit)) {
    if (now() - start > o.budgetMs) {
      o.log(`look-back: stopped after ${o.budgetMs} ms without a match`);
      return null;
    }
    if (docKeyAt(handle, heads) === want) return heads;
  }
  return null;
}

/** The restart table of design note 1.4. */
export function resolvePending(
  a: { baseline: Pair | null; pending: Pair | null },
  diskKey: string | null,
  usable: (p: Pair) => boolean,
): { baseline: Pair | null; suspect: boolean } {
  const { baseline, pending } = a;
  if (!pending) return { baseline, suspect: false };
  if (diskKey !== null && diskKey === pending.key) {
    if (usable(pending)) return { baseline: pending, suspect: false };
    return { baseline: null, suspect: true }; // decision BJ: the store lost the changes behind `pending`
  }
  if (diskKey !== null && baseline && diskKey === baseline.key) return { baseline, suspect: false };
  return { baseline, suspect: true };
}
