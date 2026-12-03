import { describe, expect, it } from 'vitest';
import { arrivalCase } from './arrival.js';
import { readJson } from './fixture-io.js';

describe('arrivalCase: arrival-cases.json rows', () => {
  const rows: any[] = readJson('decision-tables/arrival-cases.json');
  for (const r of rows) {
    it(r.id, () => {
      const { id: _id, expected, ...raw } = r;
      const input = Object.fromEntries(Object.entries(raw).filter(([, v]) => v !== null));
      const out = arrivalCase(input as any);
      expect(out.case).toBe(expected.case);
      expect(out.action).toBe(expected.action);
      expect(out.event).toBe(expected.event);
    });
  }
});
