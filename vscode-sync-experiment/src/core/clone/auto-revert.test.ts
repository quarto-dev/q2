/**
 * GS-13c-2c: the experimental `autoRevertDiscardedBuffers` setting. With it on, a stale dirty buffer is reverted
 * through `BufferHost.revertBuffer` after its binding exists (the revert's change event re-pairs, GS-13c-2b); with it
 * off, only `NOTICE_REVERT_BUFFER` shows. Real git in temp repositories, fakes for the editor.
 */
import { formatNotice, NOTICE_REVERT_BUFFER } from '@quarto/quarto-git-epochs';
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
async function env(files: Record<string, string>, autoRevert: boolean | undefined, prepare?: (clone: string) => void) {
  const e = await makeCloneEnv(hub, files, { prepare, options: autoRevert === undefined ? undefined : { autoRevertDiscardedBuffers: autoRevert } });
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
const revertNotices = (e: CloneEnv) => e.host.notifier.messages.filter((m) => m.message === formatNotice(NOTICE_REVERT_BUFFER, { path: 'a.qmd' })).length;
const cloneOf = (e: CloneEnv) => (e.sync as unknown as { clone: { markBufferStale(rel: string): void } }).clone;

async function dirtyBuffer(e: CloneEnv, typed = 'A typed\n') {
  const a = abs(e, 'a.qmd');
  e.host.buffers.open(a, 'A\n');
  await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
  e.host.buffers.type(a, typed);
  await waitFor(() => e.sync.docText('a.qmd') === typed, 'typing in the doc');
  return a;
}

describe('the setting is off (default)', () => {
  it('leaves a stale dirty buffer alone, shows the notice, and never calls revertBuffer', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, undefined, sideBranch({ 'a.qmd': 'A side\n' }));
    const a = await dirtyBuffer(e);
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => e.decided());
    await sleep(200);
    expect(e.host.buffers.revertCalls).toEqual([]);
    expect(e.host.buffers.getText(a)).toBe('A typed\n');
    expect(e.host.buffers.isDirty(a)).toBe(true);
    expect(revertNotices(e)).toBe(1);
    expect(att(e, 'a.qmd').bufferStale).toBe(true);
  });
});

describe('the setting is on', () => {
  it('queues the revert in markBufferStale and runs it after the binding exists; the revert re-pairs the file', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, true, sideBranch({ 'a.qmd': 'A side\n' }));
    const a = await dirtyBuffer(e);
    const clone = cloneOf(e);
    const real = clone.markBufferStale.bind(clone);
    const callsRightAfterMark: number[] = [];
    clone.markBufferStale = (rel: string) => {
      real(rel);
      callsRightAfterMark.push(e.host.buffers.revertCalls.length);
    };
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => e.host.buffers.revertCalls.length > 0);
    await e.settle(() => !att(e, 'a.qmd').bufferStale);
    expect(callsRightAfterMark.length).toBeGreaterThan(0);
    expect(callsRightAfterMark.every((n) => n === 0)).toBe(true); // queued, never called inside markBufferStale
    expect(e.host.buffers.revertCalls).toEqual([a]);
    expect(e.host.buffers.revertBound).toEqual([true]); // the binding existed when the revert ran
    expect(e.host.buffers.isDirty(a)).toBe(false);
    expect(e.host.buffers.getText(a)).toBe(e.sync.docText('a.qmd')); // the buffer shows the document, the typing is gone
    expect(e.host.buffers.getText(a)).not.toBe('A typed\n');
    // after the re-pair the binding is live again
    e.host.buffers.type(a, 'after revert\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'after revert\n', 'live typing');
  });

  it('a path that is stale at a second call of the same decision is queued and reverted once', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, true, sideBranch({ 'a.qmd': 'A side\n' }));
    await dirtyBuffer(e);
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => e.host.buffers.revertCalls.length > 0);
    cloneOf(e).markBufferStale('a.qmd'); // not stale any more, or already queued: no second revert
    await sleep(300);
    expect(e.host.buffers.revertCalls).toHaveLength(1);
  });

  it('the bind-time path: a restored dirty buffer is reverted right after its binding is created', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' }, true, sideBranch({ 'a.qmd': 'A side\n' }));
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => e.decided());
    const a = abs(e, 'a.qmd');
    e.host.buffers.dirty.add(a);
    e.host.buffers.open(a, 'A typed\n');
    await waitFor(() => e.host.buffers.revertCalls.length > 0, 'the revert');
    expect(e.host.buffers.revertCalls).toEqual([a]);
    expect(e.host.buffers.revertBound).toEqual([true]);
    await e.settle(() => !att(e, 'a.qmd').bufferStale);
    expect(e.host.buffers.getText(a)).toBe(e.sync.docText('a.qmd'));
  });
});
