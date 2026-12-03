/**
 * Test-only (GS-18c part 2): kill injection. A kill point is (a) every step boundary of the body, where a `kill` step
 * follows that step (the harness `kill()` aborts the engine without flushing the store and starts a new one, GS-12a),
 * and (b) every call of `writeHooks.beforeDiskWrite` and `afterDiskWrite` (GS-12d), where the held write is killed from
 * outside. What this cannot reach: a kill between two record writes inside one step, and at the n-th write of
 * `RecordQueue`, which exposes only the `writes` counter read between steps (decision BZ; a write-boundary seam
 * belongs to GS-12a). `RunResult.writes` prints that counter so the missing granularity is visible.
 */
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import type { Scenario } from '../scenario-runner';
import { killEquivalent, type Violation } from './invariants';
import { runGenerated, type RunResult } from './run';

export interface KillSweep {
  /** Kill points reached by the no-kill run: step boundaries plus the two hooks' call counts. */
  points: { boundaries: number; before: number; after: number };
  failures: { point: string; violations: Violation[] }[];
  allowlisted: string[];
  plain: RunResult;
}

const tokensOfRun = (r: RunResult) => [...new Set(r.finalTokens)];

export async function killSweep(hub: TestHub, sc: Scenario, o: { hooks?: ('beforeDiskWrite' | 'afterDiskWrite')[] } = {}): Promise<KillSweep> {
  const plain = await runGenerated(hub, sc, { conformance: true });
  const out: KillSweep = { points: { boundaries: 0, before: plain.hooks.before, after: plain.hooks.after }, failures: [], allowlisted: [], plain };
  if (plain.status !== 'ok') {
    out.failures.push({ point: 'no-kill run', violations: plain.violations });
    return out;
  }
  const setup = sc.setup ?? 0;
  const body = sc.steps.slice(setup);
  out.points.boundaries = body.length;
  const judge = (point: string, r: RunResult) => {
    if (r.status === 'invalid') return;
    const vs = r.status === 'violation' ? r.violations : killEquivalent(tokensOfRun(plain), tokensOfRun(r), r.bj);
    const hard = vs.filter((v) => !v.allowlisted);
    if (hard.length) out.failures.push({ point, violations: hard });
    else if (vs.length) out.allowlisted.push(`${sc.id} ${point}: ${vs[0]!.message} (${vs[0]!.allowlisted})`);
  };
  for (let i = 0; i < body.length; i++) {
    if ('kill' in body[i]! || 'restart' in body[i]!) continue;
    const variant: Scenario = { ...sc, steps: [...sc.steps.slice(0, setup + i + 1), { kill: true }, ...sc.steps.slice(setup + i + 1)] };
    judge(`after step ${i}`, await runGenerated(hub, variant, { conformance: false }));
  }
  for (const hook of o.hooks ?? (['beforeDiskWrite', 'afterDiskWrite'] as const)) {
    const n = hook === 'beforeDiskWrite' ? plain.hooks.before : plain.hooks.after;
    for (let k = 1; k <= n; k++) judge(`${hook} #${k}`, await runGenerated(hub, sc, { conformance: false, killAt: { hook, n: k } }));
  }
  return out;
}
