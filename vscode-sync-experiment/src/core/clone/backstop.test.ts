/**
 * GS-13b: the disk-event backstop (decision S, F-1). Every test here freezes the index stat the controller reads
 * (`frozenIndexProbe`), so the index trigger of GS-20b never closes the gate and only the backstop can notice a
 * `git restore`. The restore tests in `restore-backstop.test.ts` run with the real index trigger.
 */
import type { NodeGitProbe } from '@quarto/quarto-git-epochs/probe';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { cleanupGitTempDirs } from './git-fixtures';
import { abs, editDisk, git, makeCloneEnv, readDisk, type CloneEnv } from './clone-harness';
import { sleep, startHub, waitFor } from '../test-support';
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

/** The real probe, except that `cheapState().index` is the first value it ever returned: the index looks unchanged. */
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

type Internals = { gate: { requestDecision(): void }; decisionRequests: string[] };
const internals = (e: CloneEnv) => (e.sync as unknown as { clone: Internals }).clone;
/** Counts the calls that reach `CloneGate.requestDecision`. */
function spyGate(e: CloneEnv) {
  return vi.spyOn(internals(e).gate, 'requestDecision');
}
async function env(files: Record<string, string>, options: SyncOptions = FROZEN) {
  const e = await makeCloneEnv(hub, files, { options });
  envs.push(e);
  return e;
}
async function openBound(e: CloneEnv, rel: string, text: string) {
  const a = abs(e, rel);
  e.host.buffers.open(a, text);
  await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
  return a;
}
/** Quiet window past the decision, with the manual clock. */
async function afterDecision(e: CloneEnv) {
  await e.settle();
  await e.clock.advance(1_000);
  await e.settle();
}

describe('the backstop with the index stat disabled', () => {
  it('git restore on an unbound synced file detaches it and the document keeps the edit', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    await editDisk(e, 'a.qmd', 'A edited\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'A edited\n', 'the edit to sync');
    git(e.clone, 'restore', 'a.qmd');
    e.host.watcher.fire('change', abs(e, 'a.qmd'));
    await e.settle(() => e.sync.cloneState()!.detached.includes('a.qmd'));
    await afterDecision(e);
    expect(await readDisk(e, 'a.qmd')).toBe('A\n');
    expect(e.sync.cloneState()!.detached).toContain('a.qmd');
    expect(e.sync.docText('a.qmd')).toBe('A edited\n');
  });

  it('git restore over a bound clean buffer requests a decision and the reload is not merged', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const a = await openBound(e, 'a.qmd', 'A\n');
    e.host.buffers.type(a, 'A edited\n');
    await e.host.buffers.save(a);
    await waitFor(() => e.sync.docText('a.qmd') === 'A edited\n', 'the edit to sync');
    await waitFor(() => e.sync.attachmentOf('a.qmd')?.baselineText === 'A edited\n', 'the save to pair the baseline');
    const spy = spyGate(e);
    git(e.clone, 'restore', 'a.qmd');
    e.host.watcher.fire('change', abs(e, 'a.qmd'));
    await waitFor(() => spy.mock.calls.length === 1, 'the decision request');
    await afterDecision(e);
    expect(spy).toHaveBeenCalledTimes(1);
    expect(e.sync.docText('a.qmd')).toBe('A edited\n');
  });

  it('a collaborator undoing an edit (the extension writes the blob text itself) requests no decision', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    await editDisk(e, 'a.qmd', 'A edited\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'A edited\n', 'the edit to sync');
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'A edited\n', 'the disk');
    const spy = spyGate(e);
    const id = e.sync.cloneState()!.attached['a.qmd']!;
    await e.other.edit(id, 'A\n'); // the blob's text again
    await waitFor(() => e.sync.docText('a.qmd') === 'A\n', 'the undo to arrive');
    e.host.watcher.fire('change', abs(e, 'a.qmd')); // the echo of the extension's own write
    await sleep(100);
    await e.settle();
    expect(spy).not.toHaveBeenCalled();
    expect(await readDisk(e, 'a.qmd')).toBe('A\n');
    expect(e.sync.cloneState()!.detached).not.toContain('a.qmd');
  });
});

describe('a save of the blob text from a bound buffer is not a restore', () => {
  for (const order of ['watcher-first', 'save-event-first'] as const) {
    it(`${order}: typing back to HEAD's text and saving requests no decision and the baseline holds the blob text`, async () => {
      const e = await env({ 'a.qmd': 'A\n' });
      const a = await openBound(e, 'a.qmd', 'A\n');
      e.host.buffers.type(a, 'A typed\n');
      await e.host.buffers.save(a, { order });
      await sleep(100);
      const spy = spyGate(e);
      e.host.buffers.type(a, 'A\n');
      await e.host.buffers.save(a, { order });
      await sleep(200);
      await e.settle();
      expect(spy).not.toHaveBeenCalled();
      expect(e.sync.cloneState()!.detached).not.toContain('a.qmd');
      const att = e.sync.attachmentOf('a.qmd')!;
      expect(att.baselineText).toBe('A\n');
    });

    it(`${order}: git restore over the bound buffer requests exactly one decision`, async () => {
      const e = await env({ 'a.qmd': 'A\n' });
      const a = await openBound(e, 'a.qmd', 'A\n');
      e.host.buffers.type(a, 'A typed\n');
      await e.host.buffers.save(a, { order });
      await sleep(100);
      const spy = spyGate(e);
      git(e.clone, 'restore', 'a.qmd');
      e.host.watcher.fire('change', abs(e, 'a.qmd'));
      await waitFor(() => spy.mock.calls.length >= 1, 'the decision request');
      await sleep(100);
      expect(spy).toHaveBeenCalledTimes(1);
    });
  }
});

describe('the per-file latch', () => {
  it('two backstop hits before a decision request it once; after the decision a third hit requests again', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    await editDisk(e, 'a.qmd', 'A edited\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'A edited\n', 'the edit to sync');
    const spy = spyGate(e);
    git(e.clone, 'restore', 'a.qmd');
    e.host.watcher.fire('change', abs(e, 'a.qmd'));
    await waitFor(() => spy.mock.calls.length === 1, 'the first request');
    e.host.watcher.fire('change', abs(e, 'a.qmd'));
    await sleep(100);
    expect(spy).toHaveBeenCalledTimes(1);
    expect(e.sync.docText('a.qmd')).toBe('A edited\n'); // both skipped the merge
    await afterDecision(e);
    // the decision detached the file; a re-attached file would be hit again. Drive the latch directly.
    const clone = internals(e) as unknown as { requestDecision(rel?: string): void };
    clone.requestDecision('b.qmd');
    clone.requestDecision('b.qmd');
    expect(spy).toHaveBeenCalledTimes(2);
    await afterDecision(e);
    clone.requestDecision('b.qmd');
    expect(spy).toHaveBeenCalledTimes(3);
  });

  it('a request closes the gate and a decision runs after the quiet window', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const clone = internals(e) as unknown as { requestDecision(rel?: string): void };
    const before = e.sync.cloneState()!;
    clone.requestDecision();
    expect(e.sync.cloneState()!.gateClosed).toBe(true);
    await e.settle();
    expect(e.sync.cloneState()!.gateClosed).toBe(false);
    expect(before.head).toBe(e.sync.cloneState()!.head);
  });
});

describe('skip-worktree and sparse checkout', () => {
  it('a sparse-checkout round trip deletes nothing in the document and the returning file is not row 2', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' }, {});
    const idB = e.sync.cloneState()!.attached['b.qmd']!;
    git(e.clone, 'sparse-checkout', 'set', '--no-cone', '/a.qmd');
    e.host.watcher.fire('delete', abs(e, 'b.qmd'));
    await e.settle();
    await sleep(100);
    expect(await readDisk(e, 'b.qmd')).toBeNull();
    expect(e.sync.cloneState()!.attached['b.qmd']).toBe(idB);
    expect(e.sync.docText('b.qmd')).toBe('B\n');
    git(e.clone, 'sparse-checkout', 'disable');
    e.host.watcher.fire('create', abs(e, 'b.qmd'));
    await afterDecision(e);
    expect(await readDisk(e, 'b.qmd')).toBe('B\n');
    expect(e.sync.cloneState()!.attached['b.qmd']).toBe(idB);
    expect(e.sync.cloneState()!.detached).not.toContain('b.qmd');
  });

  it('a watcher delete of a skip-worktree file leaves the attachment alone (the gate stays open: index stat frozen)', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    const idB = e.sync.cloneState()!.attached['b.qmd']!;
    git(e.clone, 'update-index', '--skip-worktree', 'b.qmd');
    const fsp = await import('node:fs/promises');
    await fsp.rm(abs(e, 'b.qmd'));
    e.host.watcher.fire('delete', abs(e, 'b.qmd'));
    await sleep(200);
    expect(e.sync.cloneState()!.attached['b.qmd']).toBe(idB);
    expect(e.sync.docText('b.qmd')).toBe('B\n');
  });
});
