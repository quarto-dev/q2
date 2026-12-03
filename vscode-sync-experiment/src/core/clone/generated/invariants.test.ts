/** GS-18c: each invariant detects its violation on a hand-built snapshot, and a good snapshot passes all of them. */
import { describe, expect, it } from 'vitest';
import { check, checkIdempotent, killEquivalent, type Ctx, type FileSnap, type Snapshot } from './invariants';

const file = (o: Partial<FileSnap> = {}): FileSnap => ({
  rel: 'f0.qmd', state: 'attached', doc: 'T0\nT4\n', disk: 'T0\nT4\n', buffer: null, dirty: false, baseline: '"k"', git: ['T0\n'], ...o,
});
const snap = (o: Partial<Snapshot> = {}, f: Partial<FileSnap> = {}): Snapshot => ({
  files: [file(f)], docs: [], notices: [], discardMarkers: 0, discardEvents: 0, dropped: [], decisions: 1, registry: '[]', ...o,
});
const ctx = (o: Partial<Ctx> = {}): Ctx => ({ inserted: ['T4'], excused: [], owner: false, ...o });
const only = (vs: { invariant: number }[]) => [...new Set(vs.map((v) => v.invariant))];

describe('invariants detect their violation', () => {
  it('a good snapshot passes every invariant', () => {
    expect(check(snap(), snap(), ctx())).toEqual([]);
    expect(checkIdempotent(snap(), snap())).toEqual([]);
    expect(killEquivalent(['T0', 'T4'], ['T4', 'T0'], [])).toEqual([]);
  });

  it('1: a doubled token', () => {
    expect(only(check(snap({ docs: ['T0\nT4\nT4\n'] }, { doc: 'T0\nT4\nT4\n', disk: 'T0\nT4\nT4\n' }), null, ctx()))).toEqual([1]);
  });
  it('1: a lost token, but not a model-excused one', () => {
    const lost = snap({}, { doc: 'T0\n', disk: 'T0\n' });
    expect(only(check(lost, null, ctx()))).toEqual([1]);
    expect(check(lost, null, ctx({ excused: ['T4'] }))).toEqual([]);
    // a token that lives in another document (a retired or other-branch one) is not lost
    expect(check({ ...lost, docs: ['T0\nT4\n'] }, null, ctx())).toEqual([]);
  });
  it('2: disk differs from the document of an attached file with a clean buffer', () => {
    expect(only(check(snap({}, { disk: 'T0\n' }), null, ctx({ inserted: [] })))).toEqual([2]);
    expect(only(check(snap({}, { buffer: 'T0\n' }), null, ctx({ inserted: [] })))).toEqual([2]);
    // a bound file's disk waits for the save: a clean buffer equal to the document is fine while the disk is behind
    expect(check(snap({}, { buffer: 'T0\nT4\n', disk: 'T0\n' }), null, ctx())).toEqual([]);
    expect(check(snap({}, { buffer: 'T0\nT9\n', dirty: true, disk: 'T0\n' }), null, ctx({ inserted: [] }))).toEqual([]); // a dirty buffer is exempt
  });
  it('3: a marker with no event, an event with no marker, and a marker on a clone', () => {
    expect(only(check(snap({ discardMarkers: 1 }), null, ctx({ owner: true })))).toEqual([3]);
    expect(only(check(snap({ discardEvents: 1 }), null, ctx({ owner: true })))).toEqual([3]);
    expect(only(check(snap({ discardMarkers: 1, discardEvents: 1 }), null, ctx({ owner: false })))).toEqual([3]);
    expect(check(snap({ discardMarkers: 1, discardEvents: 1 }), null, ctx({ owner: true }))).toEqual([]);
  });
  it('4: a second decision that changes a document, a baseline, the registry, or shows a notice', () => {
    expect(only(checkIdempotent(snap(), snap({}, { doc: 'T0\n' })))).toEqual([4]);
    expect(only(checkIdempotent(snap(), snap({}, { baseline: '"j"' })))).toEqual([4]);
    expect(only(checkIdempotent(snap(), snap({ registry: '[1]' })))).toEqual([4]);
    expect(only(checkIdempotent(snap(), snap({ notices: ['n'] })))).toEqual([4]);
  });
  it('5: uncommitted disk text that no document held and that is gone now', () => {
    const before = snap({}, { doc: 'T0\n', disk: 'T0\nT4\n' });
    const after = snap({}, { doc: 'T0\n', disk: 'T0\n' });
    expect(only(check(after, before, ctx({ inserted: [] })))).toEqual([5]);
    expect(check(snap({}, { doc: 'T0\nT4\n', disk: 'T0\nT4\n' }), before, ctx({ inserted: [] }))).toEqual([]);
  });
  it('7: ordinary sync merged a file that a decision dropped', () => {
    const before = snap({ dropped: ['f0.qmd'] }, { doc: 'T0\n', disk: null });
    const after = snap({}, { doc: 'T0\nT4\n', disk: 'T0\nT4\n' });
    expect(only(check(after, before, ctx({ inserted: [] })))).toEqual([7]);
    expect(check({ ...after, decisions: 2 }, before, ctx({ inserted: [] }))).toEqual([]); // a decision ran meanwhile
  });
  it('6: tokens differ after a kill; the BJ gap is allowlisted, not asserted', () => {
    expect(killEquivalent(['T0', 'T4'], ['T0'], [])).toMatchObject([{ invariant: 6 }]);
    expect(killEquivalent(['T0', 'T4'], ['T0'], [{ before: '"k"', after: null }])).toMatchObject([{ invariant: 6, allowlisted: 'bj' }]);
  });
});
