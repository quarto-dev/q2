import { describe, expect, it } from 'vitest';
import { decide, plainCommits, type DecideInput } from './decide.js';
import { readJson } from './fixture-io.js';
import { EVENTS } from './vocabulary.js';

describe('decide: decide.json rows', () => {
  const rows: any[] = readJson('decision-tables/decide.json');
  for (const r of rows) {
    it(r.id, () => {
      const input: DecideInput = {
        peer: r.peer,
        role: r.role,
        policy: r.policy ?? undefined,
        jj: r.jj ?? undefined,
        blobChanged: r.blobChanged,
        plainCommits: r.plainCommits,
        diskEqSynced: r.diskEqSynced,
        diskEqBlob: r.diskEqBlob,
        stayDetached: r.stayDetached ?? false,
      };
      const out = decide(input);
      if (r.expected.row === '-') {
        expect(out).toBeNull();
        return;
      }
      expect(out).not.toBeNull();
      expect(String(out!.row)).toBe(r.expected.row);
      expect(out!.action).toBe(r.expected.action);
      expect(out!.event).toBe(r.expected.event);
      expect(out!.arriveIfCanonicalElsewhere).toBe(r.expected.arriveIfCanonicalElsewhere);
      if (out!.event !== undefined) expect(EVENTS).toContain(out!.event);
    });
  }
});

describe('decide: stayDetached is checked before any row', () => {
  const base: DecideInput = {
    peer: 'extension', role: 'clone', blobChanged: false, plainCommits: false,
    diskEqSynced: false, diskEqBlob: true, stayDetached: true,
  };
  it('is not a candidate even when the disk differs from the synced key', () => {
    expect(decide(base)).toBeNull();
  });
  it('a clean detached file at a second decision stays quiet', () => {
    expect(decide({ ...base, diskEqSynced: true })).toBeNull();
    expect(decide({ ...base, diskEqSynced: true })).toBeNull();
  });
});

describe('plainCommits', () => {
  const rows: any[] = readJson('decision-tables/plain-commits.json');
  for (const r of rows) it(r.id, () => expect(plainCommits(r.reflog)).toBe(r.expected));
  it('null is false', () => expect(plainCommits(null)).toBe(false));
});
