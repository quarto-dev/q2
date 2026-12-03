import { describe, expect, it } from 'vitest';
import { baselineKey, diskEqSynced } from './baseline.js';
import { readJson } from './fixture-io.js';

interface KeyRow {
  id: string;
  kind: 'text' | 'binary';
  text?: string;
  hex?: string;
  expected: string;
}

interface BaselineRow {
  id: string;
  kind: 'text' | 'binary';
  disk: string;
  checkpointHash: string;
  expected: { diskEqSynced: boolean };
}

const bytesOf = (kind: string, text: string | undefined, hex: string | undefined): Buffer =>
  kind === 'binary' ? Buffer.from(hex ?? '', 'hex') : Buffer.from(text ?? '', 'utf8');

describe('baselineKey (fixtures/decision-tables/baseline-key.json)', () => {
  const rows: KeyRow[] = readJson('decision-tables/baseline-key.json');
  it('has rows', () => expect(rows.length).toBeGreaterThan(0));
  for (const row of rows) {
    it(row.id, () => {
      expect(baselineKey(bytesOf(row.kind, row.text, row.hex), row.kind === 'binary')).toBe(row.expected);
    });
  }
});

describe('diskEqSynced (fixtures/decision-tables/baseline.json)', () => {
  const rows: BaselineRow[] = readJson('decision-tables/baseline.json');
  it('has rows', () => expect(rows.length).toBeGreaterThan(0));
  for (const row of rows) {
    it(row.id, () => {
      const disk = bytesOf(row.kind, row.disk, row.disk);
      expect(diskEqSynced(disk, row.checkpointHash, row.kind === 'binary')).toBe(row.expected.diskEqSynced);
    });
  }
});
