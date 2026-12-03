/**
 * GS-13c-2a: the inert bind hook, `bufferStale`, and the dirty-buffer rule (decisions AA, AC, AU, BD). A binding is
 * inert when its attachment is detached or `bufferStale`; a dirty buffer that git rewrote is never refilled and shows
 * `NOTICE_REVERT_BUFFER` once per decision. Real git in temp repositories, fakes for the editor.
 */
import * as fs from 'node:fs/promises';
import { NOTICE_REVERT_BUFFER } from '@quarto/quarto-git-epochs';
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
const blobOf = (e: CloneEnv, rel: string, rev = 'HEAD') => git(e.clone, 'rev-parse', `${rev}:${rel}`);
const docIdOf = (e: CloneEnv, rel: string) => e.sync.cloneState()!.attached[rel];
const att = (e: CloneEnv, rel: string) => e.sync.attachmentOf(rel)!;
const revertNotices = (e: CloneEnv) => e.host.notifier.messages.filter((m) => m.message === NOTICE_REVERT_BUFFER).length;

/** A bound buffer on a.qmd holding unsaved typing (the doc has it too, the disk does not). */
async function dirtyBuffer(e: CloneEnv, typed = 'A typed\n') {
  const a = abs(e, 'a.qmd');
  e.host.buffers.open(a, 'A\n');
  await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
  e.host.buffers.type(a, typed);
  await waitFor(() => e.sync.docText('a.qmd') === typed, 'typing in the doc');
  return a;
}

describe('a detach leaves the buffer alone (pinning)', () => {
  it('keeps the buffer text and dirty flag, and applies no document change to it', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch({ 'a.qmd': 'A2\n' }));
    const other = await e.other.register('a.qmd', blobOf(e, 'a.qmd', 'side'), 'A2 shared\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === other), 'registration');
    const a = abs(e, 'a.qmd');
    e.host.buffers.open(a, 'A\n');
    await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
    git(e.clone, 'switch', '-q', 'side');
    await fs.writeFile(a, 'my own edit\n');
    await e.settle(() => e.sync.cloneState()!.detached.includes('a.qmd'));
    e.host.buffers.type(a, 'typed while detached\n');
    await e.other.edit(other, 'someone else\n');
    await sleep(300);
    expect(e.host.buffers.getText(a)).toBe('typed while detached\n');
    expect(e.host.buffers.isDirty(a)).toBe(true);
  });
});

describe('the dirty-buffer rule', () => {
  it('(a) same document, row 5: a dirty buffer is not refilled, the notice shows once, the typing reaches neither document', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch({ 'a.qmd': 'A side\n' }));
    const a = await dirtyBuffer(e);
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => e.decided());
    await sleep(200);
    expect(e.host.buffers.getText(a)).toBe('A typed\n');
    expect(e.host.buffers.isDirty(a)).toBe(true);
    expect(revertNotices(e)).toBe(1);
    expect(e.sync.docText('a.qmd')).not.toBe('A typed\n');
    expect(att(e, 'a.qmd').bufferStale).toBe(true);
    e.host.buffers.type(a, 'A typed more\n');
    await sleep(100);
    expect(e.sync.docText('a.qmd')).not.toBe('A typed more\n');
  });

  it('(b) moved document: the new binding is inert from birth, the buffer is not refilled, the notice shows once', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch({ 'a.qmd': 'A side\n' }));
    const other = await e.other.register('a.qmd', blobOf(e, 'a.qmd', 'side'), 'A side shared\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === other), 'registration');
    const a = await dirtyBuffer(e);
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => docIdOf(e, 'a.qmd') === other);
    await sleep(200);
    expect(e.host.buffers.getText(a)).toBe('A typed\n');
    expect(e.host.buffers.isDirty(a)).toBe(true);
    expect(revertNotices(e)).toBe(1);
    expect(e.sync.docText('a.qmd')).toBe('A side shared\n');
    e.host.buffers.type(a, 'A typed more\n');
    await sleep(100);
    expect(e.sync.docText('a.qmd')).toBe('A side shared\n');
  });
});

describe('inertness survives', () => {
  it('a gate reopen: reconcileOpenBuffers leaves a stale buffer untouched', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch({ 'a.qmd': 'A side\n' }));
    const a = await dirtyBuffer(e);
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => e.decided());
    await waitFor(() => att(e, 'a.qmd').bufferStale, 'bufferStale');
    (e.sync as unknown as { clone: { h: { reconcileOpenBuffers(): void } } }).clone.h.reconcileOpenBuffers();
    await sleep(100);
    expect(e.host.buffers.getText(a)).toBe('A typed\n');
  });
});

describe('inertness is derived', () => {
  it('a reattach (setInert(false)) does not refill a stale buffer', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch({ 'a.qmd': 'A side\n' }));
    const a = await dirtyBuffer(e);
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => e.decided());
    await waitFor(() => att(e, 'a.qmd').bufferStale, 'bufferStale');
    (e.sync as unknown as { clone: { h: { setInert(rel: string, inert: boolean): void } } }).clone.h.setInert('a.qmd', false);
    await sleep(100);
    expect(e.host.buffers.getText(a)).toBe('A typed\n');
  });

  it('shows NOTICE_REVERT_BUFFER once per decision however many actions meet the buffer', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch({ 'a.qmd': 'A side\n' }));
    await dirtyBuffer(e);
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => e.decided());
    const clone = (e.sync as unknown as { clone: { markBufferStale(rel: string): void } }).clone;
    clone.markBufferStale('a.qmd'); // a second action in the same decision finds bufferStale already true
    await sleep(100);
    expect(revertNotices(e)).toBe(1);
  });
});

describe('the bind-time rule (decision BD)', () => {
  it('a dirty buffer opened after a rewrite is inert at birth with one notice; one on an untouched file is live with none', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' }, sideBranch({ 'a.qmd': 'A side\n' }));
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => e.decided());
    const a = abs(e, 'a.qmd');
    const b = abs(e, 'b.qmd');
    // VS Code restores dirty buffers after the reload: the open event, with unsaved text
    e.host.buffers.dirty.add(a);
    e.host.buffers.open(a, 'A typed\n');
    e.host.buffers.dirty.add(b);
    e.host.buffers.open(b, 'B typed\n');
    await waitFor(() => e.host.buffers.bindings.has(a) && e.host.buffers.bindings.has(b), 'the bindings');
    await sleep(200);
    expect(e.host.buffers.getText(a)).toBe('A typed\n');
    expect(revertNotices(e)).toBe(1);
    expect(att(e, 'a.qmd').bufferStale).toBe(true);
    expect(att(e, 'b.qmd').bufferStale).toBe(false);
    e.host.buffers.type(b, 'B typed more\n');
    await waitFor(() => e.sync.docText('b.qmd') === 'B typed more\n', 'live typing on b');
  });
});
