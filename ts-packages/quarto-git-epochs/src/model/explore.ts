/**
 * The exhaustive depth-bounded search. Breadth first with state de-duplication, so the first counterexample found for
 * an invariant is a shortest one. Events count toward the depth, a `settle` as one. After every visited state the
 * search applies one implicit settle (not counted) and checks the invariants on the result, so an event sequence that
 * ends in a dropped or stale file is still seen.
 */
import { enabled } from './events.js';
import { checkIdempotent, checkInvariants, type Violation } from './invariants.js';
import { initialState, path, settle, step, type ModelEvent, type ModelState, type Role, type Rules } from './state.js';

export interface Counterexample {
  invariant: number;
  message: string;
  events: ModelEvent[];
}

export interface ExploreOptions {
  role: Role;
  rules: Rules;
  depth: number;
  invariants: readonly number[];
  /** Stop as soon as every listed invariant has a counterexample. */
  stopWhenAllFound?: boolean;
  /** Keep searching after the first counterexample of an invariant (default: only the shortest per invariant). */
  all?: boolean;
}

export interface ExploreResult {
  visited: number;
  counterexamples: Counterexample[];
}

const SYM = /[TDV]\d+/g;

function serializeFiles(s: ModelState, order: number[]): string {
  const pos = new Map(order.map((f, i) => [f, i]));
  const parts: unknown[] = order.map((f) => {
    const x = s.files[f];
    return [
      x.disk, [`V${x.head.v}`, x.head.t], [`V${x.alt.v}`, x.alt.t],
      x.att && { ...x.att, blob: `V${x.att.blob}` },
      x.buffer, x.mirror, x.dropped, x.stash, x.hidden,
      s.registry.filter((e) => e.f === f).map((e) => [`V${e.blob}`, e.doc, e.gen]),
    ];
  });
  const ids = Object.keys(s.docs);
  parts.push(ids.map((id) => [id, s.docs[id]]));
  parts.push(s.holds.map((h) => [pos.get(h.f), h.doc, `V${h.blob}`]));
  parts.push(s.notices, s.reflog, s.alive, s.requested, s.restartPending);
  parts.push([...s.inserted].sort(), [...s.discarded].sort(), s.mergedWhileDropped, s.relabeledHeld, s.overwrote);
  return JSON.stringify(parts);
}

/** Canonical form: names renamed in order of first use, and the smaller of the two file orders. */
export function stateKey(s: ModelState): string {
  const orders = s.files.length === 2 ? [[0, 1], [1, 0]] : [[0]];
  let best: string | null = null;
  for (const o of orders) {
    const names = new Map<string, string>();
    const k = serializeFiles(s, o).replace(SYM, (m) => {
      let r = names.get(m);
      if (!r) { r = `${m[0]}${names.size}`; names.set(m, r); }
      return r;
    });
    if (best === null || k < best) best = k;
  }
  return best!;
}

function violationsOf(s: ModelState, want: readonly number[]): Violation[] {
  const base = s.alive ? settle(s) : s;
  const out = checkInvariants(base, want);
  if (want.includes(4)) out.push(...checkIdempotent(base));
  return out;
}

export function explore(opts: ExploreOptions): ExploreResult {
  const found = new Map<number, Counterexample>();
  const all: Counterexample[] = [];
  const seen = new Set<string>();
  const init = initialState(opts.role, opts.rules);
  let frontier: { s: ModelState; events: ModelEvent[] }[] = [{ s: init, events: [] }];
  seen.add(stateKey(init));
  let visited = 0;

  const record = (v: Violation, events: ModelEvent[]) => {
    if (!opts.all && found.has(v.invariant)) return;
    const c = { invariant: v.invariant, message: v.message, events };
    found.set(v.invariant, c);
    all.push(c);
  };

  for (let depth = 0; ; depth++) {
    const next: typeof frontier = [];
    for (const { s, events } of frontier) {
      visited++;
      for (const v of violationsOf(s, opts.invariants)) record(v, events);
      if (opts.stopWhenAllFound && opts.invariants.every((i) => found.has(i))) return { visited, counterexamples: all };
      if (depth === opts.depth) continue;
      for (const e of enabled(s)) {
        const n = step(s, e);
        const k = stateKey(n);
        if (seen.has(k)) continue;
        seen.add(k);
        next.push({ s: n, events: [...events, e] });
      }
    }
    if (next.length === 0) break;
    frontier = next;
  }
  return { visited, counterexamples: all };
}

/** The shortest event list as a GS-4 style scenario step list, so a counterexample can seed a regression fixture. */
export function formatCounterexample(c: Counterexample): string {
  const step = (e: ModelEvent): unknown => {
    const p = 'f' in e ? path(e.f) : undefined;
    switch (e.t) {
      case 'commit': return { git: ['commit', '-a', '-m', 'm'] };
      case 'switch': return { git: ['switch', '-'] };
      case 'stash': return { git: ['stash'] };
      case 'stashPop': return { git: ['stash', 'pop'] };
      case 'resetHard': return { git: ['reset', '--hard'] };
      case 'restore': return { git: ['checkout', 'HEAD', '--', p] };
      case 'diskEdit': return { write: { path: p, content: 'edit\n' } };
      case 'absent': return { remove: p };
      default: return { model: e };
    }
  };
  return `invariant ${c.invariant}: ${c.message}\n  ${JSON.stringify(c.events.map(step))}`;
}

