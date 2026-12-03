import { describe, expect, it } from 'vitest';
import { readJson } from '../fixture-io.js';
import { enabled, type ModelEvent } from './events.js';
import { explore, formatCounterexample, type Counterexample } from './explore.js';
import { checkInvariants, checkIdempotent } from './invariants.js';
import {
  type ModelState,
  type Rules,
  type Registry,
  decisionFor,
  initialState,
  merge3,
  nextGeneration,
  relabelEntries,
  run,
  settle,
  startupFor,
  arrivalFor,
  withDisk,
  withDoc,
  withRegistry,
} from './state.js';

const ON: Rules = { stayDetached: true, staleBlobGuard: true, noRelabelDetached: true };
const DEPTH = Number(process.env.GS_MODEL_DEPTH ?? '4');

const ev = (t: ModelEvent['t'], f = 0): ModelEvent => ({ t, f }) as ModelEvent;
const tokensOf = (s: ModelState, f: number): string[] => s.docs[s.files[f].att!.doc!];
const count = (s: ModelState, f: number, tok: string) => tokensOf(s, f).filter((t) => t === tok).length;

describe('merge3 (decision BU)', () => {
  it('a token the disk deleted leaves the document', () => {
    expect(merge3(['A', 'B'], ['A'], ['A', 'B', 'C'])).toEqual({ doc: ['A', 'C'], removed: ['B'] });
  });
  it('a token the disk added joins the document once', () => {
    expect(merge3(['A'], ['A', 'N'], ['A']).doc).toEqual(['A', 'N']);
  });
  it('a token in both the disk and the document is not doubled', () => {
    expect(merge3(['A'], ['A', 'N'], ['A', 'N']).doc).toEqual(['A', 'N']);
  });
});

describe('model unit tests, one per rule', () => {
  it('the doubled re-pair ends with the token once', () => {
    let s = initialState('owner', ON);
    s = run(s, [ev('diskEdit'), ev('stash'), ev('collab'), ev('stashPop'), ev('settle')]);
    s = run(s, [ev('bufOpen'), ev('bufType'), ev('overwrite'), ev('settle')]);
    for (const t of new Set(tokensOf(s, 0))) expect(count(s, 0, t)).toBe(1);
    expect(checkInvariants(s)).toEqual([]);
  });

  it('a dropped file and a settle with ordinary sync between two decisions merges nothing', () => {
    let s = initialState('owner', ON);
    s = run(s, [ev('absent'), ev('switch'), ev('settle'), ev('return'), ev('settle')]);
    expect(s.mergedWhileDropped).toBe(false);
    expect(checkInvariants(s)).toEqual([]);
  });

  it('a clean detached file shows no second notice at a second decision', () => {
    let s = initialState('clone', ON);
    s = run(s, [ev('collab'), ev('settle'), ev('restore'), ev('settle')]);
    expect(s.files[0].att!.state).toBe('detached');
    expect(s.notices.detached).toBe(1);
    s = settle({ ...s, requested: true });
    expect(s.notices.detached).toBe(1);
  });

  it('a row 6 with nothing registered records a doc: null detached entry and stays quiet', () => {
    let s = initialState('clone', ON);
    s = withRegistry(s, []);
    s = run(s, [ev('diskEdit'), ev('commit'), ev('switch'), ev('diskEdit'), ev('settle')]);
    const att = s.files[0].att!;
    expect(att.state).toBe('detached');
    expect(att.doc).toBeNull();
    expect(s.notices.detached).toBe(1);
    s = settle({ ...s, requested: true });
    s = settle(s);
    expect(s.notices.detached).toBe(1);
  });

  it('after the registry gains the key the adopt notice appears once and doc stays null', () => {
    let s = initialState('clone', ON);
    s = withRegistry(s, []);
    s = run(s, [ev('diskEdit'), ev('commit'), ev('switch'), ev('diskEdit'), ev('settle')]);
    s = run(s, [ev('peerRegister'), ev('settle')]);
    expect(s.notices.adopt).toBe(1);
    expect(s.files[0].att!.doc).toBeNull();
    s = settle({ ...s, requested: true });
    expect(s.notices.adopt).toBe(1);
    expect(s.files[0].att!.doc).toBeNull();
  });

  it('a relabel never applies to a document that another peer holds at its old blob', () => {
    let s = initialState('owner', ON);
    s = run(s, [ev('peerHold'), ev('diskEdit'), ev('commit'), ev('settle')]);
    expect(s.relabeledHeld).toBe(false);
    expect(checkInvariants(s)).toEqual([]);
  });
});

describe('the generation rule agrees with the fixtures', () => {
  const rows: any[] = [
    ...readJson('decision-tables/registry.json').filter((r: any) => r.op === 'moveForward'),
    ...readJson('decision-tables/registry-attach.json').filter((r: any) => r.op === 'relabel'),
  ];
  const toReg = (es: any[]): Registry => es.map((e) => ({ f: 0, blob: Number(e.blob.slice(1)), doc: e.doc, gen: e.gen }));
  const sortR = (r: Registry) => [...r].sort((a, b) => `${a.blob}${a.doc}`.localeCompare(`${b.blob}${b.doc}`));
  it('covers the rows it claims to', () => expect(rows.length).toBe(7));
  for (const r of rows) {
    it(r.id, () => {
      const a = r.args;
      const out = relabelEntries(toReg(r.entries), 0, Number(a.oldBlob.slice(1)), Number(a.newBlob.slice(1)), a.doc);
      expect(sortR(out.entries)).toEqual(sortR(toReg(r.expected.entries)));
      if (r.expected.registeredGeneration !== undefined) expect(out.gen).toBe(r.expected.registeredGeneration);
    });
  }
  it('nextGeneration is max plus one over the path', () => {
    expect(nextGeneration(toReg([{ blob: 'b1', doc: 'x', gen: 4 }]), 0)).toBe(5);
    expect(nextGeneration([], 0)).toBe(0);
  });
});

describe('fixture agreement', () => {
  const decideRows: any[] = readJson('decision-tables/decide.json');
  const inexpressible = new Map<string, string>();
  for (const r of decideRows) {
    if (r.peer !== 'extension') inexpressible.set(r.id, 'the model drives the extension peer only');
    else if (r.jj) inexpressible.set(r.id, 'colocated jj is not modeled');
    else if (r.policy === 'ReadOnly') inexpressible.set(r.id, 'ReadOnly policy is not modeled');
  }
  for (const r of decideRows) {
    if (inexpressible.has(r.id)) {
      it.skip(`decide ${r.id}: ${inexpressible.get(r.id)}`, () => {});
      continue;
    }
    it(`decide ${r.id}`, () => {
      const out = decisionFor(r);
      if (r.expected.row === '-') expect(out).toBeNull();
      else {
        expect(String(out?.row)).toBe(r.expected.row);
        expect(out?.action).toBe(r.expected.action);
      }
    });
  }

  const arrivalRows: any[] = readJson('decision-tables/arrival-cases.json');
  for (const r of arrivalRows) {
    const why =
      r.peer !== 'extension' ? 'hub peer' : r.kind !== 'text' ? 'binary files are not modeled' : r.policy === 'ReadOnly' ? 'ReadOnly policy' : r.attached !== 'none' ? 'already attached' : r.canonicalUnavailable || r.liveUnderOtherPath || r.caseCollision ? 'environment condition not modeled' : null;
    if (why) {
      it.skip(`arrival ${r.id}: ${why}`, () => {});
      continue;
    }
    it(`arrival ${r.id}`, () => {
      const out = arrivalFor(r.role, r.disk, r.doc);
      expect(out.case).toBe(r.expected.case);
      expect(out.action).toBe(r.expected.action);
    });
  }

  const startRows: any[] = readJson('decision-tables/startup-decide.json');
  for (const r of startRows) {
    it(`startup ${r.id}`, () => {
      const out = startupFor(r.record, r.head, r.blobs);
      for (const [p, e] of Object.entries<any>(r.expected)) expect(out.files[p]).toEqual(e);
    });
  }
});

describe('the exhaustive search', () => {
  const show = (cs: Counterexample[]) => cs.map(formatCounterexample).join('\n');

  it('with the contract old behavior switched on, finds counterexamples to invariants 4 and 7', { timeout: 600_000 }, () => {
    const off: Rules = { stayDetached: false, staleBlobGuard: false, noRelabelDetached: true };
    const res = explore({ role: 'clone', rules: off, depth: 4, invariants: [4, 7], stopWhenAllFound: true });
    const seen = new Set(res.counterexamples.map((c) => c.invariant));
    console.info(`old-behavior search: ${res.visited} states\n${show(res.counterexamples)}`);
    expect(seen.has(4)).toBe(true);
    expect(seen.has(7)).toBe(true);
  });

  for (const role of ['owner', 'clone'] as const) {
    it(`with the rules on, finds no counterexample (${role}, depth ${DEPTH})`, { timeout: 1_800_000 }, () => {
      const res = explore({ role, rules: ON, depth: DEPTH, invariants: [1, 2, 4, 5, 7] });
      console.info(`exhaustive search ${role}: ${res.visited} states visited at depth ${DEPTH}`);
      expect(show(res.counterexamples)).toBe('');
      expect(res.visited).toBeGreaterThan(100);
    });
  }

  it('enabled() never offers a settle while the process is dead', () => {
    const s = run(initialState('owner', ON), [ev('kill')]);
    expect(enabled(s).some((e) => e.t === 'settle')).toBe(false);
    expect(enabled(s).some((e) => e.t === 'restart')).toBe(true);
  });

  it('the idempotence check holds on a quiet state', () => {
    const s = settle(initialState('owner', ON));
    expect(checkIdempotent(s)).toEqual([]);
    expect(withDisk(withDoc(s, 0, ['x']), 0, ['x']).files[0].disk).toEqual(['x']);
  });
});
