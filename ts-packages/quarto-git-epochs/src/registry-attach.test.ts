import * as A from '@automerge/automerge';
import { describe, expect, it } from 'vitest';
import { readJson } from './fixture-io.js';
import { createSidecar, needsReevaluation, readEntries, register, relabel, repairAttached, viewOf, type Entry } from './registry.js';

const build = (entries: Entry[]) => entries.reduce((d, e) => register(d, e), createSidecar());
const sorted = (es: Entry[]) => [...es].sort((a, b) => a.path.localeCompare(b.path) || a.blob.localeCompare(b.blob) || a.doc.localeCompare(b.doc));

describe('registry-attach.json rows', () => {
  const rows: any[] = readJson('decision-tables/registry-attach.json');
  for (const r of rows) {
    it(r.id, () => {
      const d = build(r.entries);
      if (r.op === 'repair') {
        const e = repairAttached(viewOf(d), r.args);
        const after = e ? register(d, e) : d;
        expect(sorted(readEntries(after))).toEqual(sorted(r.expected.entries));
      } else if (r.op === 'needsReevaluation') {
        expect(needsReevaluation(viewOf(d), r.args)).toBe(r.expected);
      } else if (r.op === 'relabel') {
        const out = relabel(d, r.args);
        expect(sorted(readEntries(out.doc))).toEqual(sorted(r.expected.entries));
        expect(out.registeredGen).toBe(r.expected.registeredGeneration);
        expect(out.registeredGen).toBe(r.expected.attachGeneration);
      } else throw new Error(`unknown op ${r.op}`);
    });
  }
});

describe('relabel edges', () => {
  it('equal blobs with an existing entry is a no-op returning its generation', () => {
    const d = build([{ path: 'a.qmd', blob: 'b1', doc: 'docA', gen: 4 }]);
    const out = relabel(d, { path: 'a.qmd', oldBlob: 'b1', newBlob: 'b1', doc: 'docA' });
    expect(out.doc).toBe(d);
    expect(out.registeredGen).toBe(4);
  });
  it('equal blobs with no entry registers at max + 1', () => {
    const d = build([{ path: 'a.qmd', blob: 'b0', doc: 'docB', gen: 4 }]);
    const out = relabel(d, { path: 'a.qmd', oldBlob: 'b1', newBlob: 'b1', doc: 'docA' });
    expect(out.registeredGen).toBe(5);
    expect(A.getHeads(out.doc).length).toBeGreaterThan(0);
  });
});
