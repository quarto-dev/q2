/**
 * Test-only (GS-18c part 2): delta debugging over a scenario's body steps. Dropping a step can make a later step
 * invalid (real git refuses, a file has no document); such a candidate does not fail the same way, so it is not kept.
 * Tokens live inside the steps that add them, so dropping a step drops its token with it.
 */
import { writeFileSync } from 'node:fs';
import * as path from 'node:path';
import { SCENARIOS_DIR, type Scenario } from '../scenario-runner';

/** Splits a body into the steps of one model event each. */
export function groupUnits(steps: Scenario['steps']): Scenario['steps'][] {
  const kind = (st: object) => Object.keys(st).find((k) => k !== 'peer' && k !== 'expect' && k !== 'expectFail')!;
  const gitCmd = (st: object) => ((st as { git?: string[] }).git ?? [])[0];
  const out: Scenario['steps'][] = [];
  for (let i = 0; i < steps.length; i++) {
    const st = steps[i]!;
    const next = steps[i + 1];
    const nextKind = next && kind(next);
    if (gitCmd(st) === 'update-index' && nextKind === 'remove' && steps[i + 2] && kind(steps[i + 2]!) === 'fsEvent') out.push(steps.slice(i, (i += 2) + 1));
    else if (gitCmd(st) === 'update-index' && nextKind === 'git') out.push(steps.slice(i, (i += 1) + 1));
    else if ((kind(st) === 'write' || kind(st) === 'remove') && nextKind === 'fsEvent') out.push(steps.slice(i, (i += 1) + 1));
    else out.push([st]);
  }
  return out;
}

/** `fails(candidate)` is true when the candidate still shows the failure being shrunk (same invariant, status violation). */
export async function shrink(sc: Scenario, fails: (c: Scenario) => Promise<boolean>): Promise<Scenario> {
  const setup = sc.setup ?? 0;
  const head = sc.steps.slice(0, setup);
  // A model event can be several steps (a `write` and the watcher's `fsEvent`; `update-index`, `remove`, and the event):
  // the shrinker drops them together, since half an event is a different scenario (a disk edit no watcher reported).
  const units = groupUnits(sc.steps.slice(setup));
  let body: Scenario['steps'][] = units;
  const make = (b: Scenario['steps'][]): Scenario => ({ ...sc, steps: [...head, ...b.flat()] });
  let n = 2;
  while (body.length >= 2) {
    const size = Math.ceil(body.length / n);
    let reduced = false;
    for (let i = 0; i * size < body.length; i++) {
      const cand = [...body.slice(0, i * size), ...body.slice(i * size + size)];
      if (cand.length && (await fails(make(cand)))) {
        body = cand;
        n = Math.max(n - 1, 2);
        reduced = true;
        break;
      }
    }
    if (!reduced) {
      if (n >= body.length) break;
      n = Math.min(n * 2, body.length);
    }
  }
  // a final one-at-a-time pass
  for (let i = body.length - 1; i >= 0; i--) {
    const cand = [...body.slice(0, i), ...body.slice(i + 1)];
    if (cand.length && (await fails(make(cand)))) body = cand;
  }
  return make(body);
}

/** The manual script's writer: `regression-<seed>.json` in the shared scenario fixtures. */
export function writeRegression(sc: Scenario, seed: number): string {
  const p = path.join(SCENARIOS_DIR, `regression-${seed}.json`);
  writeFileSync(p, JSON.stringify({ ...sc, id: `regression-${seed}` }, null, 2) + '\n');
  return p;
}
