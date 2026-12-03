import { describe, expect, it } from 'vitest';
import { arrive, normalizeText } from './arrival.js';
import { EVENTS } from './vocabulary.js';

// The rows of the old shared fixture that still describe `arrive` (steps 1, 3, 4, and 5). The extension's startup and
// re-evaluation path (`arriveFile` in clone-sync.ts) still calls `arrive`, so these rows stay as local data when GS-24
// replaces the shared `arrival.json` with the `arrivalCase` rows.
const rows: any[] = [
  {"id":"ext-step1-no-registered-doc","peer":"extension","kind":"text","disk":"S","blob":"B","attached":"none","expected":{"step":"1","action":"create-from-disk","event":"switched"}},
  {"id":"ext-step3-equal-attach","peer":"extension","kind":"text","disk":"T","doc":"T","blob":"B","attached":"none","expected":{"step":"3","action":"attach-silently","event":"switched"}},
  {"id":"ext-step4-clean-join","peer":"extension","kind":"text","disk":"B","doc":"T","blob":"B","attached":"none","expected":{"step":"4","action":"join-with-notice","event":"switched"}},
  {"id":"ext-step5-dirty-detach","peer":"extension","kind":"text","disk":"S","doc":"T","blob":"B","attached":"none","expected":{"step":"5","action":"detach-and-ask","event":"detached"}},
  {"id":"bin-step1-no-registered-doc","peer":"extension","kind":"binary","disk":"S","blob":"B","attached":"none","expected":{"step":"1","action":"create-from-disk","event":"switched"}},
  {"id":"bin-step3-equal-attach","peer":"extension","kind":"binary","disk":"h1","doc":"h1","blob":"h2","attached":"none","expected":{"step":"3","action":"attach-silently","event":"switched"}},
  {"id":"bin-step4-clean-adopt-bytes","peer":"extension","kind":"binary","disk":"h2","doc":"h1","blob":"h2","attached":"none","expected":{"step":"4","action":"join-with-notice","event":"switched"}},
  {"id":"bin-step5-dirty-detach","peer":"extension","kind":"binary","disk":"h3","doc":"h1","blob":"h2","attached":"none","expected":{"step":"5","action":"detach-and-ask","event":"detached"}},
  {"id":"hub-writeback-step1","peer":"hub","policy":"WriteBack","kind":"text","disk":"S","blob":"B","attached":"none","expected":{"step":"1","action":"create-from-disk","event":"flipped"}},
  {"id":"hub-writeback-step3","peer":"hub","policy":"WriteBack","kind":"text","disk":"T","doc":"T","blob":"B","attached":"none","expected":{"step":"3","action":"attach-silently","event":"flipped"}},
  {"id":"hub-writeback-step4-joins","peer":"hub","policy":"WriteBack","kind":"text","disk":"B","doc":"T","blob":"B","attached":"none","expected":{"step":"4","action":"join-and-warn","event":"joined"}},
  {"id":"hub-writeback-step5-seeds","peer":"hub","policy":"WriteBack","kind":"text","disk":"S","doc":"T","blob":"B","attached":"none","expected":{"step":"5","action":"create-from-disk-unregistered","event":"seeded"}},
  {"id":"hub-readonly-equal-attaches","peer":"hub","policy":"ReadOnly","kind":"text","disk":"T","doc":"T","blob":"B","attached":"none","expected":{"step":"3","action":"attach-silently","event":"flipped"}},
  {"id":"hub-readonly-differs-creates","peer":"hub","policy":"ReadOnly","kind":"text","disk":"B","doc":"T","blob":"B","attached":"none","expected":{"step":"4","action":"create-from-disk","event":"seeded"}},
  {"id":"ext-readonly-attach-only-when-equal","peer":"extension","policy":"ReadOnly","kind":"text","disk":"T","doc":"T","blob":"B","attached":"none","expected":{"step":"3","action":"attach-silently","event":"switched"}},
  {"id":"ext-readonly-differs-seeds","peer":"extension","policy":"ReadOnly","kind":"text","disk":"B","doc":"T","blob":"B","attached":"none","expected":{"step":"4","action":"create-from-disk","event":"seeded"}},
  {"id":"ext-canonical-unavailable","peer":"extension","kind":"text","disk":"S","blob":"B","attached":"none","expected":{"step":"1","action":"wait-5s-then-create","event":"switched"},"canonicalUnavailable":true},
  {"id":"ext-fork-doc-live-under-other-path","peer":"extension","kind":"text","disk":"T","doc":"T","blob":"B","attached":"none","expected":{"step":"3","action":"fork-then-attach","event":"switched"},"liveUnderOtherPath":true,"forkSyncs":true},
  {"id":"ext-fork-no-history-fallback","peer":"extension","kind":"text","disk":"T","doc":"T","blob":"B","attached":"none","expected":{"step":"3","action":"create-from-content-no-history","event":"switched"},"liveUnderOtherPath":true,"forkSyncs":false},
  {"id":"ext-case-insensitive-collision","peer":"extension","kind":"text","disk":"S","blob":"B","attached":"none","expected":{"step":"1","action":"ordinary-sync"},"caseCollision":true},
  {"id":"hub-colocated-jj-seeds","peer":"hub","policy":"WriteBack","kind":"text","disk":"S","doc":"T","blob":"B","attached":"none","expected":{"step":"5","action":"create-from-disk-unregistered","event":"seeded"},"jj":true},
  {"id":"hub-colocated-jj-seeds-even-when-clean","peer":"hub","policy":"WriteBack","kind":"text","disk":"T","doc":"T","blob":"B","attached":"none","expected":{"step":"5","action":"create-from-disk-unregistered","event":"seeded"},"jj":true},
  {"id":"ext-colocated-jj-detaches","peer":"extension","kind":"text","disk":"S","doc":"T","blob":"B","attached":"none","expected":{"step":"5","action":"detach-and-ask","event":"detached"},"jj":true},
];

describe('arrive: rows', () => {
  for (const r of rows) {
    it(r.id, () => {
      const { id: _id, expected, ...input } = r;
      const out = arrive(input);
      expect(out.step).toBe(expected.step);
      expect(out.action).toBe(expected.action);
      expect(out.event).toBe(expected.event);
      if (out.event !== undefined) expect(EVENTS).toContain(out.event);
    });
  }
});

describe('arrive: edges', () => {
  const base = { peer: 'extension', kind: 'text', disk: 'S', doc: 'T', blob: 'B', attached: 'none' } as const;
  it('an attached-other doc that nobody retired runs the ordinary steps', () => {
    expect(arrive({ ...base, attached: 'other' }).step).toBe('5');
  });
  it('colocated jj does not change step 1 (there is no doc to detach from)', () => {
    expect(arrive({ ...base, doc: undefined, jj: true }).step).toBe('1');
  });
  it('a hub under ReadOnly with a clean differing doc creates instead of joining, under jj too', () => {
    const out = arrive({ ...base, peer: 'hub', policy: 'ReadOnly', disk: 'B', jj: true });
    expect(out.action).toBe('create-from-disk');
    expect(out.event).toBe('seeded');
  });
});

describe('normalizeText', () => {
  it('turns CRLF and lone CR into LF', () => {
    expect(normalizeText('a\r\nb\rc\n')).toBe('a\nb\nc\n');
  });
});
