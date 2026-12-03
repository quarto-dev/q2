/**
 * GS-14: the decision reconciles every attached unbound file with the ungated option, so an edit by another tool
 * around a commit (no file event) reaches the document, and a remote edit that arrived during the pause reaches the disk.
 */
import * as fs from 'node:fs/promises';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { cleanupGitTempDirs, put } from './git-fixtures';
import { abs, git, makeCloneEnv, readDisk, type CloneEnv } from './clone-harness';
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
  vi.restoreAllMocks();
  for (const e of envs.splice(0)) await e.stop();
  cleanupGitTempDirs();
});
async function env(files: Record<string, string>) {
  const e = await makeCloneEnv(hub, files);
  envs.push(e);
  return e;
}
const docIdOf = (e: CloneEnv, rel: string) => e.sync.cloneState()!.attached[rel]!;

async function commitB(e: CloneEnv, text: string) {
  put(e.clone, 'b.qmd', text);
  git(e.clone, 'add', 'b.qmd');
  git(e.clone, 'commit', '-q', '-m', 'b only');
}
async function waitDecided(e: CloneEnv) {
  await waitFor(async () => {
    await e.clock.advance(100);
    await sleep(20);
    const s = e.sync.cloneState()!;
    return !s.gateClosed && 'b.qmd' in s.lastRows;
  }, 'the decision');
  await e.settle();
}

describe('the decision reconciles every attached unbound file (V3)', () => {
  it('a tool edit with no file event reaches the document, and a later remote edit leaves it on disk', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    const docA = docIdOf(e, 'a.qmd');
    await fs.writeFile(abs(e, 'a.qmd'), 'A tool edit\n'); // no watcher event
    await commitB(e, 'B2\n');
    await waitDecided(e);
    expect(docIdOf(e, 'a.qmd')).toBe(docA);
    expect(e.sync.docText('a.qmd')).toBe('A tool edit\n');
    await e.other.edit(docA, `${e.sync.docText('a.qmd')}remote line\n`);
    await waitFor(() => e.sync.docText('a.qmd')?.includes('remote line'), 'the remote edit');
    await sleep(300);
    expect(await readDisk(e, 'a.qmd')).toContain('A tool edit');
  });

  it('the decision calls reconcile ungated once for each attached file', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    const clone = (e.sync as unknown as { clone: { reconcile: (rel: string, o?: { ungated?: boolean }) => Promise<unknown> } }).clone;
    const spy = vi.spyOn(clone, 'reconcile');
    await commitB(e, 'B2\n');
    await waitDecided(e);
    const ungated = spy.mock.calls.filter(([, o]) => o?.ungated).map(([rel]) => rel).sort();
    expect(ungated).toEqual(['a.qmd', 'b.qmd']);
  });

  it('a file with no working copy is skipped and its document text is unchanged', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    await fs.rm(abs(e, 'a.qmd'));
    await commitB(e, 'B2\n');
    await waitDecided(e);
    expect(e.sync.docText('a.qmd')).toBe('A\n');
  });

  it('the ungated pass writes no record for untouched files', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    const clone = (e.sync as unknown as { clone: { reconcileAll(d: ReadonlySet<string>): Promise<void>; recordWrites(): number } }).clone;
    const before = clone.recordWrites();
    await clone.reconcileAll(new Set());
    expect(clone.recordWrites()).toBe(before);
  });
});
