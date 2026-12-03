/**
 * GS-4: the scenario interpreter over the clone harness. Plays every shared scenario that declares `clone` in `peers`
 * (starting with runner-smoke.json) and tests the step dispatcher.
 */
import { readdirSync, readFileSync } from 'node:fs';
import * as path from 'node:path';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { cleanupGitTempDirs } from './git-fixtures';
import { abs } from './clone-harness';
import { registerStep, runScenario, SCENARIOS_DIR, type Scenario } from './scenario-runner';
import { startHub } from '../test-support';
import { ensureWasm } from '../wasm';

let hub: TestHub;
beforeAll(async () => {
  await ensureWasm();
  hub = await startHub();
});
afterAll(async () => {
  await hub.stop();
  cleanupGitTempDirs();
});

const scenarios: Scenario[] = readdirSync(SCENARIOS_DIR)
  .filter((f) => f.endsWith('.json'))
  .map((f) => JSON.parse(readFileSync(path.join(SCENARIOS_DIR, f), 'utf8')) as Scenario)
  .filter((s) => s.peers?.includes('clone'));

const setup = (extra: object[]): Scenario => ({
  id: 'dispatcher-test',
  title: 'dispatcher test',
  peers: ['hub', 'clone'],
  steps: [
    { git: ['init', '-b', 'main'] },
    { git: ['config', 'user.email', 't@example.com'] },
    { git: ['config', 'user.name', 'T'] },
    { git: ['config', 'commit.gpgsign', 'false'] },
    { write: { path: 'a.qmd', content: 'one\n' } },
    { git: ['add', 'a.qmd'] },
    { git: ['commit', '-m', 'base'] },
    ...extra,
  ] as Scenario['steps'],
});

describe('scenario interpreter', () => {
  it('finds at least the smoke scenario', () => {
    expect(scenarios.map((s) => s.id)).toContain('runner-smoke');
  });

  for (const s of scenarios) {
    it(`plays ${s.id}`, async () => {
      await runScenario(hub, s);
    }, 60_000);
  }

  it('fails a step kind with no registered handler, naming the kind', async () => {
    await expect(runScenario(hub, setup([{ frobnicate: true }]))).rejects.toThrow(/step kind "frobnicate" has no registered handler/);
  }, 60_000);

  it('runs a handler registered for its kind', async () => {
    let seen: unknown;
    registerStep('gs4-probe', (step, ctx) => {
      seen = (step as Record<string, unknown>)['gs4-probe'];
      expect(ctx.env.clone).toBeTruthy();
    });
    await runScenario(hub, setup([{ 'gs4-probe': { n: 1 } }]));
    expect(seen).toEqual({ n: 1 });
  }, 60_000);

  it('plays bufferRevert: type, revert, and the buffer, the document, and the disk agree', async () => {
    let buffer: string | null = null;
    registerStep('gs13c1-probe', (_step, ctx) => {
      buffer = ctx.env.host.buffers.getText(abs(ctx.env, 'a.qmd'));
    });
    const s = setup([
      { sync: true },
      { bufferOpen: { path: 'a.qmd' } },
      { bufferType: { path: 'a.qmd', text: 'typed\n' }, expect: { doc: { 'a.qmd': 'typed\n' } } },
      { bufferRevert: { path: 'a.qmd' }, expect: { doc: { 'a.qmd': 'one\n' }, disk: { 'a.qmd': 'one\n' } } },
      { 'gs13c1-probe': true },
    ]);
    await runScenario(hub, s);
    expect(buffer).toBe('one\n');
  }, 60_000);

  it('throws when a kind is registered twice', () => {
    registerStep('gs4-twice', () => {});
    expect(() => registerStep('gs4-twice', () => {})).toThrow(/already registered/);
    expect(() => registerStep('docEdit', () => {})).toThrow(/already registered/);
  });

  it('reports the path and last text when an expectation never settles', async () => {
    const s = setup([{ sync: true, expect: { disk: { 'a.qmd': 'never\n' } } }]);
    await expect(runScenario(hub, s, { expectTimeoutMs: 1500 })).rejects.toThrow(/a\.qmd[\s\S]*one/);
  }, 60_000);
});
