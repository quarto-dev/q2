/**
 * GS-18c: generated scenarios through the real clone harness. The fixed seed list runs with no kill injection; the
 * larger sweeps are by environment variable and never in CI:
 *   GE18C_SEEDS=<n>        n more seeds starting after the fixed list's largest, or `a-b` for a range
 *   GE18C_LENGTH=<n>       events per scenario (default: the fixed list's length)
 *   GE18C_KILLS=1          the kill sweep (part 2): every step boundary and write hook of each sequence
 * A failing run prints the shrunk scenario as JSON.
 */
import { appendFileSync } from 'node:fs';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { cleanupGitTempDirs } from '../git-fixtures';
import { startHub } from '../../test-support';
import { ensureWasm } from '../../wasm';
import { stepKind, type Scenario } from '../scenario-runner';
import { generate, type GenerateOptions } from './generate';
import { killSweep } from './kills';
import { runGenerated, type RunResult } from './run';
import { shrink } from './shrink';
import seedList from './seeds.json';

let hub: TestHub;
beforeAll(async () => {
  await ensureWasm();
  hub = await startHub();
});
afterAll(async () => {
  await hub.stop();
  cleanupGitTempDirs();
});

const LENGTH = Number(process.env.GE18C_LENGTH ?? seedList.length);
const genOpts = (seed: number): GenerateOptions => ({ length: LENGTH, files: seed % 2 === 0 ? 2 : 1 });

async function runAndShrink(seed: number): Promise<{ r: RunResult; sc: Scenario; shrunk?: Scenario }> {
  const sc = generate(seed, genOpts(seed));
  const r = await runGenerated(hub, sc);
  if (r.status !== 'violation' || process.env.GE18C_NOSHRINK) return { r, sc };
  const first = r.violations[0]!.invariant;
  const shrunk = await shrink(sc, async (c) => {
    const x = await runGenerated(hub, c, { conformance: r.violations[0]!.invariant !== 0 ? false : true });
    return x.status === 'violation' && x.violations.some((v) => v.invariant === first);
  });
  return { r, sc, shrunk };
}

/** The save order of each save step, in step order: part of the repro, since the invariants must hold in both (GS-28c). */
const saveOrders = (sc: Scenario) =>
  sc.steps.flatMap((st, i) => {
    const k = stepKind(st);
    return k === 'bufferSave' || k === 'bufferOverwrite' ? [`${i}:${(st as Record<string, { order?: string }>)[k]!.order ?? 'default'}`] : [];
  });
const report = (seed: number, r: RunResult, shrunk?: Scenario, sc?: Scenario) =>
  `seed ${seed}: ${r.status} ${JSON.stringify(r.violations)} at step ${r.at}` +
  (sc ? `\nsave orders (step:order): ${saveOrders(sc).join(' ') || 'no save steps'}` : '') +
  (shrunk ? `\nshrunk scenario (its save steps carry their order):\n${JSON.stringify(shrunk.steps.slice(shrunk.setup ?? 0))}` : '');

const perSequenceMs = 60_000;

describe('the fixed seed list', () => {
  for (const seed of seedList.seeds) {
    it(`seed ${seed} keeps every invariant and conforms to the model`, async () => {
      const { r, sc, shrunk } = await runAndShrink(seed);
      expect(r.status, report(seed, r, shrunk, sc)).toBe('ok');
      expect(r.settles).toBeGreaterThan(0);
    }, perSequenceMs * 3);
  }
});

const sweep = process.env.GE18C_SEEDS;
if (sweep) {
  const last = Math.max(...seedList.seeds);
  const [from, to] = sweep.includes('-') ? sweep.split('-').map(Number) : [last + 1, last + Number(sweep)];
  describe(`sweep ${from}..${to}`, () => {
    for (let seed = from!; seed <= to!; seed++) {
      it(`seed ${seed}`, async () => {
        const { r, sc, shrunk } = await runAndShrink(seed);
        if (process.env.GE18C_LOG) appendFileSync(process.env.GE18C_LOG, `${seed} ${r.status} ${JSON.stringify(r.violations).slice(0, 200)}\n`);
        if (r.status === 'invalid') return; // real git refused a step the model allowed; reported, not a failure
        expect(r.status, report(seed, r, shrunk, sc)).toBe('ok');
      }, perSequenceMs * 10);
    }
  });
}

if (process.env.GE18C_KILLS) {
  describe('the kill sweep', () => {
    for (const seed of seedList.seeds) {
      it(`seed ${seed}: every kill point ends with the no-kill tokens`, async () => {
        const out = await killSweep(hub, generate(seed, genOpts(seed)));
        for (const a of out.allowlisted) console.log(`allowlisted ${a}`);
        expect(out.failures, JSON.stringify(out.failures)).toEqual([]);
      }, perSequenceMs * 40);
    }
  });
}
