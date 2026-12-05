/**
 * GS-28c: the order of a save's two events. VS Code 1.101.2 fires the save event before the file watcher's event on
 * macOS and on Windows (GS-28 measured 20 of 20 on each), so `FakeBufferHost.save` defaults to `save-event-first`;
 * `watcher-first` stays an explicit option. The contract's rules hold in both orders, so each case below runs twice and
 * names the order it ran in. They freeze the index stat (as `backstop.test.ts` does) so only the backstop can notice a
 * rewrite.
 */
import type { NodeGitProbe } from '@quarto/quarto-git-epochs/probe';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { cleanupGitTempDirs } from './git-fixtures';
import { abs, git, makeCloneEnv, readDisk, type CloneEnv } from './clone-harness';
import { sleep, waitFor, startHub, FakeBufferHost, type FakeWatcher } from '../test-support';
import { ensureWasm } from '../wasm';
import type { SyncOptions } from '../project-sync';

let hub: TestHub;
const envs: CloneEnv[] = [];
beforeAll(async () => {
  await ensureWasm();
  hub = await startHub();
});
afterAll(() => hub.stop());
afterEach(async () => {
  for (const e of envs.splice(0)) await e.stop();
  cleanupGitTempDirs();
});

function frozenIndexProbe(real: NodeGitProbe): NodeGitProbe {
  let first: ReturnType<NodeGitProbe['cheapState']>['index'] | undefined;
  return new Proxy(real, {
    get(target, key) {
      if (key === 'cheapState') {
        return () => {
          const s = target.cheapState();
          if (first === undefined) first = s.index;
          return { ...s, index: first };
        };
      }
      const v = Reflect.get(target, key);
      return typeof v === 'function' ? v.bind(target) : v;
    },
  });
}
const FROZEN: SyncOptions = { clone: { gitProbe: frozenIndexProbe } } as SyncOptions;
type Internals = { gate: { requestDecision(): void } };
const spyGate = (e: CloneEnv) => vi.spyOn((e.sync as unknown as { clone: Internals }).clone.gate, 'requestDecision');

async function setup() {
  const e = await makeCloneEnv(hub, { 'a.qmd': 'A\n' }, { options: FROZEN });
  envs.push(e);
  const a = abs(e, 'a.qmd');
  e.host.buffers.open(a, 'A\n');
  await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
  return { e, a };
}

describe('the fake host save order', () => {
  it('defaults to the save event first, as VS Code does on macOS and Windows', async () => {
    const buffers = new FakeBufferHost();
    const log: string[] = [];
    buffers.onSave(() => log.push('save'));
    buffers.watcher = { fire: () => log.push('watcher') } as unknown as FakeWatcher;
    const dir = (await import('node:fs')).mkdtempSync((await import('node:os')).tmpdir() + '/gs28c-');
    const p = dir + '/x.qmd';
    buffers.open(p, 'x\n');
    await buffers.save(p);
    await buffers.save(p, { order: 'watcher-first' });
    expect(log).toEqual(['save', 'watcher', 'watcher', 'save']);
  });
});

for (const order of ['save-event-first', 'watcher-first'] as const) {
  describe(`a save, ${order}`, () => {
    it('a clean save of typed text requests no decision and the baseline holds the saved text', async () => {
      const { e, a } = await setup();
      const spy = spyGate(e);
      e.host.buffers.type(a, 'A typed\n');
      await e.host.buffers.save(a, { order });
      await sleep(200);
      await e.settle();
      expect(spy).not.toHaveBeenCalled();
      expect(await readDisk(e, 'a.qmd')).toBe('A typed\n');
      expect(e.sync.attachmentOf('a.qmd')!.baselineText).toBe('A typed\n');
      expect(e.sync.cloneState()!.detached).not.toContain('a.qmd');
    });

    it('a save right after a git rewrite and the buffer reload requests the rewrite once and no more', async () => {
      const { e, a } = await setup();
      e.host.buffers.type(a, 'A typed\n');
      await e.host.buffers.save(a, { order });
      await sleep(100);
      const spy = spyGate(e);
      git(e.clone, 'restore', 'a.qmd');
      e.host.watcher.fire('change', a);
      e.host.buffers.reloadClean(a, 'A\n');
      await waitFor(() => spy.mock.calls.length >= 1, 'the decision request');
      e.host.buffers.type(a, 'A again\n');
      await e.host.buffers.save(a, { order });
      await sleep(200);
      await e.settle();
      expect(spy).toHaveBeenCalledTimes(1);
      expect(await readDisk(e, 'a.qmd')).toBe('A again\n');
    });
  });
}
