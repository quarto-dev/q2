/**
 * GS-12b tests 1 to 6: `pairBound`, the baseline of a bound file at a save and at an unbind. These assert the
 * baseline's key and heads (usable, advanced, not advanced, dropped) and nothing about merges; the no-doubling
 * end-to-end cases belong to GS-12c.
 */
import { baselineKey } from '@quarto/quarto-git-epochs/baseline';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest';
import { NoBuffers } from '../../headless/peer';
import { findDoc } from '../repo';
import { sleep, startHub, waitFor } from '../test-support';
import type { TextDoc } from '../text-binding';
import { ensureWasm } from '../wasm';
import { usableBaseline } from './baseline';
import type { Attachment } from './attachments';
import { abs, editDisk, git, makeCloneEnv, readDisk, type CloneEnv } from './clone-harness';
import { cleanupGitTempDirs, commitAll, put } from './git-fixtures';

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
async function env(files: Record<string, string>, options?: import('../project-sync').SyncOptions, prepare?: (clone: string) => void) {
  const e = await makeCloneEnv(hub, files, { options, prepare });
  envs.push(e);
  return e;
}
/** The live attachment, with its handle (`attachmentOf` omits it, and `usableBaseline` needs it). */
const att = (e: CloneEnv, rel: string): Attachment => (e.sync as unknown as { clone: { attachments: { get(r: string): Attachment } } }).clone.attachments.get(rel);
const heads = (a: Attachment) => JSON.stringify(a.baseline?.heads);
const docIdOf = (e: CloneEnv, rel: string) => e.sync.cloneState()!.attached[rel];
async function openBound(e: CloneEnv, rel: string, text: string) {
  const a = abs(e, rel);
  e.host.buffers.open(a, text);
  await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
  return a;
}

describe('pairBound: save', () => {
  it('1. type, remote edit, save: the baseline pairs the saved text with the mirror heads, not the document heads (RF2)', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const a = await openBound(e, 'a.qmd', 'A\n');
    const handle = att(e, 'a.qmd').handle!;
    const text = () => (handle.doc() as TextDoc).text;
    e.host.buffers.type(a, 'A typed\n');
    const h1 = JSON.stringify(handle.heads());
    expect(text()).toBe('A typed\n');
    e.host.buffers.deferApply(a);
    await e.other.edit(docIdOf(e, 'a.qmd')!, 'A typed\nremote\n');
    await waitFor(() => text() === 'A typed\nremote\n', 'the remote edit in the document');
    const h2 = JSON.stringify(handle.heads());
    expect(h1).not.toBe(h2);
    expect(e.host.buffers.getText(a)).toBe('A typed\n');
    await e.host.buffers.save(a);
    await waitFor(() => att(e, 'a.qmd').baseline?.key === key('A typed\n'), 'the baseline to advance');
    expect(usableBaseline(att(e, 'a.qmd'))).toBe(true);
    expect(heads(att(e, 'a.qmd'))).toBe(h1);
    await e.host.buffers.releaseDeferred(a);
    await waitFor(() => e.host.buffers.getText(a) === 'A typed\nremote\n', 'the buffer to take the remote text');
    expect(att(e, 'a.qmd').baseline?.key).toBe(key('A typed\n'));
    expect(heads(att(e, 'a.qmd'))).toBe(h1);
  });

  it('2. the mirror differs from the saved text: the baseline does not advance (decision V), then advances at the next save', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const a = await openBound(e, 'a.qmd', 'A\n');
    const before = { key: att(e, 'a.qmd').baseline!.key, heads: heads(att(e, 'a.qmd')) };
    expect(before.key).toBe(key('A\n'));
    e.host.buffers.holdApply(a);
    await e.other.edit(docIdOf(e, 'a.qmd')!, 'A\nremote\n');
    await waitFor(() => e.host.buffers.getText(a) === 'A\nremote\n', 'the buffer to take the remote text (the mirror is held back)');
    await e.host.buffers.save(a);
    await sleep(300);
    expect(att(e, 'a.qmd').baseline!.key).toBe(before.key);
    expect(heads(att(e, 'a.qmd'))).toBe(before.heads);
    await e.host.buffers.releaseApply(a);
    await e.host.buffers.save(a);
    await waitFor(() => att(e, 'a.qmd').baseline?.key === key('A\nremote\n'), 'the baseline to advance');
    expect(usableBaseline(att(e, 'a.qmd'))).toBe(true);
    expect(heads(att(e, 'a.qmd'))).toBe(JSON.stringify(att(e, 'a.qmd').handle!.heads()));
  });
});

describe('pairBound: unbind', () => {
  it('3. an equal disk: the baseline becomes (key(disk), mirror heads)', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const a = await openBound(e, 'a.qmd', 'A\n');
    e.host.buffers.type(a, 'A typed\n');
    const h1 = JSON.stringify(att(e, 'a.qmd').handle!.heads());
    await editDisk(e, 'a.qmd', 'A typed\n'); // a save with no save event
    e.host.buffers.close(a);
    await waitFor(() => att(e, 'a.qmd').baseline?.key === key('A typed\n'), 'the baseline to advance at the unbind');
    expect(usableBaseline(att(e, 'a.qmd'))).toBe(true);
    expect(heads(att(e, 'a.qmd'))).toBe(h1);
  });

  it('4a. the disk differs from the baseline: pairBound drops the baseline (decision BI), and the unbind\'s reconcile falls back to the current state', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const a = await openBound(e, 'a.qmd', 'A\n');
    e.host.buffers.type(a, 'A typed\n');
    await editDisk(e, 'a.qmd', 'other\n');
    e.host.buffers.close(a);
    // GS-12c: the baseline is null after pairBound, then the ordinary reconcile merges the disk at the current state (with a warning) and pairs it
    await waitFor(() => att(e, 'a.qmd').baseline?.key === key('other\n'), 'the fallback merge to pair the disk');
    expect(await readDisk(e, 'a.qmd')).toBe('other\n');
    expect(e.sync.docText('a.qmd')).toBe('other\n');
  });

  it('4b. the disk equals the baseline (a "Don\'t Save" close): the baseline is kept (decision BI) and the unbind\'s reconcile writes the document to the disk', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const a = await openBound(e, 'a.qmd', 'A\n');
    const before = { key: att(e, 'a.qmd').baseline!.key, heads: heads(att(e, 'a.qmd')) };
    expect(before.key).toBe(key('A\n'));
    e.host.buffers.type(a, 'A typed\n'); // never saved
    e.host.buffers.close(a);
    // pairBound keeps the baseline (disk equals it); the reconcile then writes the document (the typing is in it), so no text is deleted
    await waitFor(() => att(e, 'a.qmd').baseline?.key === key('A typed\n'), 'the reconcile to write the document');
    expect(await readDisk(e, 'a.qmd')).toBe('A typed\n');
    expect(usableBaseline(att(e, 'a.qmd'))).toBe(true);
  });

  it('5. a swap during the unbind: the new attachment keeps the baseline attach set', async () => {
    let armed = false;
    let reached!: () => void;
    const reachedP = new Promise<void>((r) => (reached = r));
    let release!: () => void;
    const releaseP = new Promise<void>((r) => (release = r));
    const e = await env(
      { 'a.qmd': 'A\n' },
      {
        clone: {
          beforeReadDisk: async () => {
            if (!armed) return;
            armed = false; // one shot: the unbind's read
            reached();
            await releaseP;
          },
        },
      },
      (clone) => {
        git(clone, 'switch', '-q', '-c', 'side');
        put(clone, 'a.qmd', 'A2\n');
        commitAll(clone, 'a2');
        git(clone, 'switch', '-q', 'main');
      },
    );
    const a = await openBound(e, 'a.qmd', 'A\n');
    const side = git(e.clone, 'rev-parse', 'side:a.qmd');
    const other = await e.other.register('a.qmd', side, 'A2 shared\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === other), 'registration');
    e.host.buffers.type(a, 'A typed\n'); // unsaved: the disk still equals the baseline, so git can switch
    armed = true;
    e.host.buffers.close(a);
    await reachedP; // the unbind's disk read is pending
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => docIdOf(e, 'a.qmd') === other);
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'A2 shared\n', 'the join write');
    const fresh = att(e, 'a.qmd');
    const expected = { key: fresh.baseline?.key, heads: heads(fresh) };
    expect(expected.key).toBe(key('A2 shared\n'));
    release();
    await sleep(300);
    expect(att(e, 'a.qmd')).toBe(fresh);
    expect(att(e, 'a.qmd').doc).toBe(other);
    expect(att(e, 'a.qmd').baseline?.key).toBe(expected.key);
    expect(heads(att(e, 'a.qmd'))).toBe(expected.heads);
    const handle = await findDoc<TextDoc>(e.other.repo, other);
    expect((handle.doc() as TextDoc).text).toBe('A2 shared\n');
  });
});

describe('headless host', () => {
  it('6. NoBuffers.onSave exists', () => {
    const b = new NoBuffers();
    expect(typeof b.onSave).toBe('function');
    expect(b.onSave()).toBeUndefined();
  });
});
