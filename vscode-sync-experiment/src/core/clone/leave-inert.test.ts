/**
 * GS-13c-2b: leaving inert and the re-pair (decisions AJ, BG, AU, AV). A stale buffer that became clean is spliced
 * into the document at the mirror's heads, the buffer follows the document, and the baseline is paired. The disk is
 * never merged at a baseline. Real git in temp repositories, fakes for the editor.
 */
import * as fs from 'node:fs/promises';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest';
import { cleanupGitTempDirs, commitAll, put } from './git-fixtures';
import { abs, git, makeCloneEnv, type CloneEnv } from './clone-harness';
import { sleep, startHub, waitFor } from '../test-support';
import { ensureWasm } from '../wasm';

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
async function env(files: Record<string, string>, prepare?: (clone: string, origin: string) => void | Promise<void>) {
  const e = await makeCloneEnv(hub, files, { prepare });
  envs.push(e);
  return e;
}
const sideBranch = (changes: Record<string, string>) => (clone: string) => {
  git(clone, 'switch', '-q', '-c', 'side');
  for (const [rel, text] of Object.entries(changes)) put(clone, rel, text);
  commitAll(clone, 'side');
  git(clone, 'switch', '-q', 'main');
};
const att = (e: CloneEnv, rel: string) => e.sync.attachmentOf(rel)!;
type CloneInternals = { clone: { h: Record<string, (...a: unknown[]) => unknown>; leaveInertIfClean(rel: string): Promise<void> } };
const internals = (e: CloneEnv) => (e.sync as unknown as CloneInternals).clone;

/** A stale buffer on a.qmd: typed 'A typed' (the doc has it), then a same-document row 5 made it stale. Disk holds 'A side'. */
async function staleBuffer(e: CloneEnv) {
  const a = abs(e, 'a.qmd');
  e.host.buffers.open(a, 'A\n');
  await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
  e.host.buffers.type(a, 'A typed\n');
  await waitFor(() => e.sync.docText('a.qmd') === 'A typed\n', 'typing in the doc');
  git(e.clone, 'switch', '-q', 'side');
  await e.settle(() => e.decided());
  await waitFor(() => att(e, 'a.qmd').bufferStale, 'bufferStale');
  return a;
}
const side = () => sideBranch({ 'a.qmd': 'A side\n' });
const docId = (e: CloneEnv) => e.sync.cloneState()!.attached['a.qmd']!;

describe('leaving inert', () => {
  it('Overwrite (save event): the typing lands once, the buffer and disk agree, the baseline is paired', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, side());
    const a = await staleBuffer(e);
    await e.host.buffers.save(a);
    await waitFor(() => !att(e, 'a.qmd').bufferStale, 'leaves inert');
    await waitFor(() => att(e, 'a.qmd').baseline !== null, 'the baseline');
    expect(e.sync.docText('a.qmd')).toBe('A typed\n');
    expect(e.host.buffers.getText(a)).toBe('A typed\n');
    expect(await fs.readFile(a, 'utf8')).toBe('A typed\n');
  });

  it('a manual revert (change event): the buffer takes the disk text and the document follows', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, side());
    const a = await staleBuffer(e);
    e.host.buffers.reloadClean(a, 'A side\n');
    await e.clock.advance(5); // the change event reaches the binding 2 ms later
    await waitFor(() => !att(e, 'a.qmd').bufferStale, 'leaves inert');
    await waitFor(() => e.sync.docText('a.qmd') === 'A side\n', 'the document follows the revert');
    expect(e.host.buffers.getText(a)).toBe('A side\n');
    expect(await fs.readFile(a, 'utf8')).toBe('A side\n');
  });

  it('Overwrite keeps a collaborator edit made during the inert window, each text once', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, side());
    const a = await staleBuffer(e);
    await e.other.append(docId(e), 'C\n'); // row 5 reset the document to the disk text; a collaborator appends to it
    await waitFor(() => e.sync.docText('a.qmd') === 'A side\nC\n', 'the collaborator edit');
    expect(e.host.buffers.getText(a)).toBe('A typed\n'); // inert: not refilled
    await e.host.buffers.save(a);
    await waitFor(() => e.sync.docText('a.qmd') === 'A typed\nC\n' && e.host.buffers.getText(a) === 'A typed\nC\n', 'both texts, once');
    expect(att(e, 'a.qmd').bufferStale).toBe(false);
  });

  it('a revert keeps a collaborator edit made during the inert window', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, side());
    const a = await staleBuffer(e);
    await e.other.append(docId(e), 'C\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'A side\nC\n', 'the collaborator edit');
    e.host.buffers.reloadClean(a, 'A side\n');
    await e.clock.advance(5); // the change event reaches the binding 2 ms later
    await waitFor(() => e.sync.docText('a.qmd') === 'A side\nC\n', 'the reverted text leaves, C stays');
    await waitFor(() => e.host.buffers.getText(a) === 'A side\nC\n', 'the buffer shows C');
  });

  it('a disk event for a stale, clean file leaves inert', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, side());
    const a = await staleBuffer(e);
    e.host.buffers.dirty.delete(a); // the host reports the buffer clean; no change event reaches the binding
    e.host.watcher.fire('change', a);
    await waitFor(() => !att(e, 'a.qmd').bufferStale, 'leaves inert');
  });

  it('a dirty buffer stays inert on the same triggers', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, side());
    const a = await staleBuffer(e);
    e.host.watcher.fire('change', a);
    await internals(e).leaveInertIfClean('a.qmd');
    await sleep(100);
    expect(att(e, 'a.qmd').bufferStale).toBe(true);
  });

  it('a detached file never leaves inert here', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, side());
    const a = await staleBuffer(e);
    e.host.buffers.dirty.delete(a);
    e.sync['clone']!.attachments.get('a.qmd')!.state = 'detached';
    await internals(e).leaveInertIfClean('a.qmd');
    expect(att(e, 'a.qmd').bufferStale).toBe(true);
  });

  it('the order is splice, then buffer, then pair, and no disk merge', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, side());
    const a = await staleBuffer(e);
    const c = internals(e);
    const calls: string[] = [];
    for (const name of ['spliceBuffer', 'resetBuffer']) {
      const orig = (c.h[name] as (...a: unknown[]) => unknown).bind(c.h);
      c.h[name] = (...args: unknown[]) => (calls.push(name), orig(...args));
    }
    const target = c as unknown as Record<string, (...x: unknown[]) => unknown>;
    for (const name of ['pairBound', 'mergeDisk']) {
      const orig = (target[name] as (...a: unknown[]) => unknown).bind(c);
      target[name] = (...args: unknown[]) => (calls.push(name), orig(...args));
    }
    await e.host.buffers.save(a);
    await waitFor(() => !att(e, 'a.qmd').bufferStale, 'leaves inert');
    await waitFor(() => calls.includes('pairBound'), 'the pair');
    expect(calls.indexOf('spliceBuffer')).toBeGreaterThanOrEqual(0);
    expect(calls.indexOf('spliceBuffer')).toBeLessThan(calls.indexOf('resetBuffer'));
    expect(calls.indexOf('resetBuffer')).toBeLessThan(calls.indexOf('pairBound'));
    expect(calls).not.toContain('mergeDisk');
  });

  it('two calls during a re-pair make one rerun, not two concurrent splices', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, side());
    const a = await staleBuffer(e);
    const c = internals(e);
    let splices = 0;
    const orig = (c.h.spliceBuffer as (...a: unknown[]) => unknown).bind(c.h);
    c.h.spliceBuffer = (...args: unknown[]) => (splices++, orig(...args));
    await fs.writeFile(a, 'A typed\n');
    e.host.buffers.dirty.delete(a);
    await Promise.all([c.leaveInertIfClean('a.qmd'), c.leaveInertIfClean('a.qmd'), c.leaveInertIfClean('a.qmd')]);
    expect(splices).toBe(1);
    expect(e.sync.docText('a.qmd')).toBe('A typed\n');
  });
});
