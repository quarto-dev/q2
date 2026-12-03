/**
 * GS-12c tests 10 (the own-write event), 11 (the no-doubling cases of the bound save, F-94), 12 (the stale-blob guard,
 * decision BF), and the rejected-read rule of `decide`: end to end through `ProjectSync` with `makeCloneEnv` and real
 * git. The unit cases over `Reconciler` are in `reconcile.test.ts`.
 */
import * as fs from 'node:fs/promises';
import { baselineKey } from '@quarto/quarto-git-epochs/baseline';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest';
import { sleep, startHub, waitFor } from '../test-support';
import { ensureWasm } from '../wasm';
import type { Attachment } from './attachments';
import { abs, editDisk, git, makeCloneEnv, readDisk, type CloneEnv } from './clone-harness';
import { cleanupGitTempDirs, commitAll, put } from './git-fixtures';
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

const key = (t: string) => baselineKey(Buffer.from(t, 'utf8'), false);
async function env(files: Record<string, string>, options?: SyncOptions, prepare?: (clone: string) => void) {
  const e = await makeCloneEnv(hub, files, { options, prepare });
  envs.push(e);
  return e;
}
type CloneInternals = { attachments: { get(r: string): Attachment }; decisionRequests: string[] };
const internals = (e: CloneEnv) => (e.sync as unknown as { clone: CloneInternals }).clone;
const att = (e: CloneEnv, rel: string) => internals(e).attachments.get(rel);
const docIdOf = (e: CloneEnv, rel: string) => e.sync.cloneState()!.attached[rel]!;
async function openBound(e: CloneEnv, rel: string, text: string) {
  const a = abs(e, rel);
  e.host.buffers.open(a, text);
  await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
  return a;
}
const sideBranch = (clone: string) => {
  git(clone, 'switch', '-q', '-c', 'side');
  put(clone, 'a.qmd', 'A2\n');
  commitAll(clone, 'a2');
  git(clone, 'switch', '-q', 'main');
};

describe('11. the no-doubling cases of the bound save (F-94)', () => {
  it('(a) type, remote edit, save, close the tab, then a disk event: the text is neither doubled nor reverted', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const a = await openBound(e, 'a.qmd', 'A\n');
    e.host.buffers.type(a, 'A typed\n');
    e.host.buffers.deferApply(a);
    await e.other.edit(docIdOf(e, 'a.qmd'), 'A typed\nremote\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'A typed\nremote\n', 'the remote edit in the document');
    await e.host.buffers.save(a); // the disk holds the typed text, without the remote edit
    await waitFor(() => att(e, 'a.qmd').baseline?.key === key('A typed\n'), 'the baseline to pair the saved text');
    e.host.buffers.close(a);
    // the unbind's reconcile: the disk equals the baseline, the document moved on: the document is written, nothing is merged twice
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'A typed\nremote\n', 'the document to reach the disk');
    e.host.watcher.fire('change', abs(e, 'a.qmd'));
    await sleep(300);
    expect(e.sync.docText('a.qmd')).toBe('A typed\nremote\n');
    expect(await readDisk(e, 'a.qmd')).toBe('A typed\nremote\n');
    expect(att(e, 'a.qmd').baseline?.key).toBe(key('A typed\nremote\n'));
  });

  it('(b) type, remote edit, a tab closed with nothing saved: the unbind leaves the text undoubled', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const a = await openBound(e, 'a.qmd', 'A\n');
    e.host.buffers.type(a, 'A typed\n');
    e.host.buffers.deferApply(a);
    await e.other.edit(docIdOf(e, 'a.qmd'), 'A typed\nremote\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'A typed\nremote\n', 'the remote edit in the document');
    e.host.buffers.close(a);
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'A typed\nremote\n', 'the document to reach the disk');
    expect(e.sync.docText('a.qmd')).toBe('A typed\nremote\n');
  });
});

describe('10. the own-write event, derived from the baseline', () => {
  it('a reconcile write is recognized as the peer\'s own, and the gate stays open', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    await e.other.edit(docIdOf(e, 'a.qmd'), 'A\nremote\n');
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'A\nremote\n', 'the remote edit on the disk');
    e.host.watcher.fire('change', abs(e, 'a.qmd')); // the write's own event
    await e.clock.advance(300);
    await sleep(100);
    expect(e.sync.cloneState()!.gateClosed).toBe(false);
    expect(att(e, 'a.qmd').baseline?.key).toBe(key('A\nremote\n'));
    expect(att(e, 'a.qmd').pending).toBeNull();
  });

  it('useMyCheckout\'s write (the file is detached first) does not close the gate and merges nothing', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, undefined, sideBranch);
    const side = git(e.clone, 'rev-parse', 'side:a.qmd');
    const other = await e.other.register('a.qmd', side, 'A2 shared\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === other), 'registration');
    git(e.clone, 'switch', '-q', 'side');
    await fs.writeFile(abs(e, 'a.qmd'), 'my own edit\n');
    await e.settle(() => e.sync.cloneState()!.detached.includes('a.qmd'));
    const docBefore = e.sync.docText('a.qmd');
    await (e.sync as unknown as { clone: { useMyCheckout(r: string): Promise<void> } }).clone.useMyCheckout('a.qmd');
    e.host.watcher.fire('change', abs(e, 'a.qmd'));
    await e.clock.advance(300);
    await sleep(100);
    expect(e.sync.cloneState()!.gateClosed).toBe(false);
    expect(e.sync.docText('a.qmd')).toBe(docBefore);
  });
});

describe('12. the stale-blob guard (decision BF)', () => {
  it('a decision that could not read the file drops it; git\'s rewrite then requests a decision and is not merged into the old document', async () => {
    let armed = false;
    const e = await env(
      { 'a.qmd': 'A\n' },
      {
        clone: {
          beforeReadDisk: async (rel) => {
            if (armed && rel === 'a.qmd') throw new Error('EBUSY (test)');
          },
        },
      },
      sideBranch,
    );
    const oldBlob = att(e, 'a.qmd').blob;
    const baseline = att(e, 'a.qmd').baseline;
    expect(baseline?.key).toBe(key('A\n'));
    const side = git(e.clone, 'rev-parse', 'side:a.qmd');
    const other = await e.other.register('a.qmd', side, 'A2\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === other), 'registration');
    armed = true;
    git(e.clone, 'switch', '-q', 'side'); // git rewrites the file to A2
    await e.settle();
    armed = false;
    // the read failure dropped the file: not attached anew, the attachment keeps the old blob, the document is untouched
    expect(att(e, 'a.qmd').blob).toBe(oldBlob);
    expect(docIdOf(e, 'a.qmd')).not.toBe(other);
    expect(await readDisk(e, 'a.qmd')).toBe('A2\n');
    // an ordinary reconcile (a disk event) requests a decision instead of merging git's text as an author edit
    const before = e.sync.docText('a.qmd');
    editEvent(e);
    await waitFor(() => internals(e).decisionRequests.includes('a.qmd'), 'the decision request');
    expect(e.sync.docText('a.qmd')).toBe(before);
    expect(await readDisk(e, 'a.qmd')).toBe('A2\n');
    expect(att(e, 'a.qmd').baseline).toEqual(baseline);
  });

  it('a file whose attachment blob equals HEAD\'s blob reconciles normally', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    await editDisk(e, 'a.qmd', 'A\nlocal\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'A\nlocal\n', 'the disk edit to reach the document');
    expect(internals(e).decisionRequests).toEqual([]);
  });
});

function editEvent(e: CloneEnv) {
  e.host.watcher.fire('change', abs(e, 'a.qmd'));
}
