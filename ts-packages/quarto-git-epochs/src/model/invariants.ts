/**
 * Invariants of the model, checked after a settle. Unique tokens mark every edit, so a token is checked for count and
 * never for position. Invariants 3 (one discard, one notice) and 6 (kill) need the real harness (GS-18c).
 */
import { settle, type ModelState } from './state.js';

export interface Violation {
  invariant: number;
  message: string;
}

const eq = (a: readonly string[], b: readonly string[]) => a.length === b.length && a.every((x, i) => x === b[i]);

export function checkInvariants(s: ModelState, which: readonly number[] = [1, 2, 5, 7]): Violation[] {
  const out: Violation[] = [];
  const want = (n: number) => which.includes(n);
  if (want(1)) {
    for (const [id, toks] of Object.entries(s.docs)) {
      const dup = toks.find((t, i) => toks.indexOf(t) !== i);
      if (dup) out.push({ invariant: 1, message: `token ${dup} appears twice in ${id}` });
    }
    const somewhere = new Set<string>();
    for (const t of Object.values(s.docs).flat()) somewhere.add(t);
    for (const f of s.files) {
      for (const t of [...(Array.isArray(f.disk) ? f.disk : []), ...f.head.t, ...f.alt.t, ...(f.stash ?? []), ...(f.hidden ?? []), ...f.mirror]) somewhere.add(t);
    }
    for (const t of s.inserted) if (!s.discarded.includes(t) && !somewhere.has(t)) out.push({ invariant: 1, message: `token ${t} was lost` });
  }
  if (want(2) && s.alive) {
    s.files.forEach((f, i) => {
      const a = f.att;
      if (!a || a.state !== 'attached' || a.doc === null || !Array.isArray(f.disk) || f.buffer === 'dirty') return;
      if (!eq(f.disk, s.docs[a.doc])) out.push({ invariant: 2, message: `file ${i}: disk ${f.disk} differs from document ${s.docs[a.doc]}` });
      if (f.buffer === 'clean' && !eq(f.mirror, s.docs[a.doc])) out.push({ invariant: 2, message: `file ${i}: buffer mirror differs from document` });
    });
  }
  if (want(5)) {
    if (s.overwrote) out.push({ invariant: 5, message: 'uncommitted disk text that is not in the document was overwritten' });
    if (s.relabeledHeld) out.push({ invariant: 5, message: 'a document another peer holds at its old blob was relabeled' });
  }
  if (want(7) && s.mergedWhileDropped) out.push({ invariant: 7, message: 'ordinary sync merged a file that a decision dropped' });
  return out;
}

/** What a second decision with no new events must leave alone. */
function observable(s: ModelState): string {
  return JSON.stringify({
    docs: s.docs, registry: s.registry, notices: s.notices,
    files: s.files.map((f) => ({ disk: f.disk, att: f.att })),
  });
}

/** Invariant 4: a second decision with no new events changes no document, baseline, or registry entry and shows no new notice. */
export function checkIdempotent(s: ModelState): Violation[] {
  if (!s.alive) return [];
  // Carve-out (open finding, see the plan's notes): a dirty bound buffer keeps the baseline behind the document by
  // design (decision V), so a second decision after a rewrite can read it as row 2 and detach a clone. The contract
  // gates the backstop on the mirror (decision BY) but a disk edit made while bound escapes that gate; GS-18c or the
  // owner decides which side changes. Until then the invariant is checked only without a dirty buffer.
  if (s.files.some((f) => f.buffer === 'dirty')) return [];
  const again = settle({ ...s, requested: true });
  return observable(again) === observable(s) ? [] : [{ invariant: 4, message: 'a second decision with no new events changed the document, a baseline, the registry, or a notice' }];
}
