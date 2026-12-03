/** GS-18c part 2: the shrinker reduces a long failing scenario to the shortest that still fails, and the result replays. */
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { cleanupGitTempDirs } from '../git-fixtures';
import { startHub } from '../../test-support';
import { ensureWasm } from '../../wasm';
import { generate } from './generate';
import { runGenerated } from './run';
import { groupUnits, shrink } from './shrink';

let hub: TestHub;
beforeAll(async () => {
  await ensureWasm();
  hub = await startHub();
});
afterAll(async () => {
  await hub.stop();
  cleanupGitTempDirs();
});

// A test-only invariant: fails once two tokens have been added. The shortest scenario that fails adds exactly two.
const extra = (_s: unknown, ctx: { inserted: string[] }) => (ctx.inserted.length >= 2 ? [{ invariant: 99, message: 'two tokens added' }] : []);
const fails = async (c: Parameters<typeof runGenerated>[1]) => {
  const r = await runGenerated(hub, c, { extra, conformance: true, noIdempotence: true });
  return r.status === 'violation' && r.violations.some((v) => v.invariant === 99);
};

describe('shrink', () => {
  it('reduces a long failing scenario to the shortest one that still fails, and the result fails the same way', async () => {
    const sc = generate(3, { length: 16, restarts: false });
    expect(await fails(sc)).toBe(true);
    const small = await shrink(sc, fails);
    const body = small.steps.slice(small.setup);
    expect(body.length).toBeLessThan(sc.steps.length - (sc.setup ?? 0));
    expect(body.length).toBeLessThanOrEqual(6); // two token steps (an edit can be two steps) and the settle
    expect(await fails(small)).toBe(true);
    // minimal: dropping any one model event (a unit of steps) stops the failure
    const units = groupUnits(body);
    for (let i = 0; i < units.length; i++) {
      const cand = { ...small, steps: [...small.steps.slice(0, small.setup!), ...units.filter((_, j) => j !== i).flat()] };
      expect(await fails(cand), `event ${i} was not needed`).toBe(false);
    }
  }, 300_000);
});
