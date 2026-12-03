import { describe, expect, it } from 'vitest';
import { readJson } from './fixture-io.js';
import { isValidEntry, startupInputs, type RecordV2 } from './startup.js';

function toRecord(rec: any): RecordV2 | null {
  if (rec === null || rec === 'v1') return null;
  const checks: Record<string, { headsKnown: boolean }> = {};
  const files: RecordV2['files'] = {};
  for (const [p, e] of Object.entries<any>(rec.files)) {
    if (e.baseline) checks[p] = { headsKnown: e.baseline.headsKnown };
    files[p] = {
      doc: e.doc,
      blob: e.blob,
      gen: e.gen,
      state: e.state,
      baseline: e.baseline ? { key: e.baseline.key, heads: ['h1'] } : null,
      pending: null,
    };
  }
  (toRecord as any).checks = checks;
  return { head: rec.head, clean: true, files };
}

describe('startupInputs: startup-decide.json rows', () => {
  const rows: any[] = readJson('decision-tables/startup-decide.json');
  for (const r of rows) {
    it(r.id, () => {
      const record = toRecord(r.record);
      const checks = record ? (toRecord as any).checks : {};
      const out = startupInputs(record, r.blobs, checks);
      expect(out.recordedHead).toBe(record ? record.head : null);
      expect(out.files).toEqual(r.expected);
    });
  }
});

describe('isValidEntry', () => {
  const ok = { doc: 'd', blob: 'b', gen: 0, state: 'attached', baseline: null, pending: null };
  it('accepts an attached entry', () => expect(isValidEntry(ok)).toBe(true));
  it('accepts a detached entry with a null doc', () => {
    expect(isValidEntry({ ...ok, doc: null, state: 'detached', gen: null })).toBe(true);
  });
  it('rejects attached or removed with a null or missing doc', () => {
    for (const state of ['attached', 'removed']) {
      expect(isValidEntry({ ...ok, state, doc: null })).toBe(false);
      const { doc: _d, ...noDoc } = ok;
      expect(isValidEntry({ ...noDoc, state })).toBe(false);
    }
  });
  it('rejects non-objects and bad shapes', () => {
    expect(isValidEntry(null)).toBe(false);
    expect(isValidEntry('x')).toBe(false);
    expect(isValidEntry({ ...ok, state: 'weird' })).toBe(false);
    expect(isValidEntry({ ...ok, baseline: { key: 1, heads: [] } })).toBe(false);
  });
});
