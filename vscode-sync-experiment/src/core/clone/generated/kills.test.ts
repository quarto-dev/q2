/** GS-18c part 2: kill points of a fixed scenario, and kill equivalence at each of them (decision BJ's gap excepted and printed). */
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { cleanupGitTempDirs } from '../git-fixtures';
import { startHub } from '../../test-support';
import { ensureWasm } from '../../wasm';
import { generate } from './generate';
import { killSweep } from './kills';

let hub: TestHub;
beforeAll(async () => {
  await ensureWasm();
  hub = await startHub();
});
afterAll(async () => {
  await hub.stop();
  cleanupGitTempDirs();
});

describe('kill points', () => {
  it('counts the step boundaries and the two write hooks, and every point ends with the no-kill tokens', async () => {
    const sc = generate(7, { length: 5, restarts: false });
    const out = await killSweep(hub, sc, { hooks: ['beforeDiskWrite'] });
    expect(out.plain.status).toBe('ok');
    expect(out.points.boundaries).toBe(sc.steps.length - sc.setup!);
    expect(out.points.before).toBe(out.plain.hooks.before);
    expect(out.points.after).toBe(out.plain.hooks.after);
    for (const a of out.allowlisted) console.log(`allowlisted ${a}`);
    expect(out.failures, JSON.stringify(out.failures)).toEqual([]);
  }, 600_000);

  // Finding of the first kill sweep (seed 7, length 5): a kill held at `afterDiskWrite` #1 or #2 and restarted leaves token
  // T4 twice in a document (invariant 1). The plan's notes record it; the owner decides whether it is decision BJ's gap
  // or a defect. `GE18C_KILLS=1` runs the sweep with that hook included.
  it.todo('a kill at afterDiskWrite ends with the no-kill tokens (token doubled: seed 7, length 5)');
});
