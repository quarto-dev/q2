/**
 * GS-17a: the extension owner's column of the decision table. The owner harness (`makeCloneEnv(..., { owner: true })`),
 * row 6 through `attach` (R2: a document from the disk text, unregistered, and the pointer flip), and row 2 as an
 * ordinary edit that carries the `git:discarded` change message.
 */
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { decodeHeads } from '@automerge/automerge-repo/slim';
import { next as A } from '@automerge/automerge/slim';
import { DISCARD_CHANGE_MESSAGE } from '@quarto/quarto-git-epochs';
import { baselineKey } from '@quarto/quarto-git-epochs/baseline';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest';
import { findDoc } from '../repo';
import { startHub, waitFor } from '../test-support';
import type { TextDoc } from '../text-binding';
import { ensureWasm } from '../wasm';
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

const LINES = ['1', '2', '3', '4', '5', '6', '7', '8', '9'];
const nine = (edits: Record<number, string> = {}) => LINES.map((l, i) => edits[i] ?? l).join('\n') + '\n';

async function env(files: Record<string, string>, owner: boolean, prepare?: (clone: string) => void) {
  const e = await makeCloneEnv(hub, files, { owner, prepare });
  envs.push(e);
  return e;
}
/** `side` changes line 1 of a.qmd, and the clone ends on main. */
const sideChangesA = (clone: string) => {
  git(clone, 'switch', '-q', '-c', 'side');
  put(clone, 'a.qmd', nine({ 0: 'one' }));
  commitAll(clone, 'side');
  git(clone, 'switch', '-q', 'main');
};
const docIdOf = (e: CloneEnv, rel: string) => e.sync.cloneState()!.attached[rel];
const events = async (e: CloneEnv) =>
  (await fs.readFile(path.join(e.clone, '.quarto-hub', 'events.jsonl'), 'utf8').catch(() => ''))
    .split('\n')
    .filter(Boolean)
    .map((l) => JSON.parse(l) as { event: string; path: string });
const key = (t: string) => baselineKey(Buffer.from(t, 'utf8'), false);

/** Dirty `a.qmd` (line 9) so the doc holds it, then `git switch -m side`: the merged disk is neither synced nor the blob (row 6). */
async function reachRowSix(e: CloneEnv, bufferText?: string) {
  const mine = nine({ 8: 'nine mine' });
  await editDisk(e, 'a.qmd', mine);
  const doc = docIdOf(e, 'a.qmd')!;
  await waitFor(async () => (await findDoc<TextDoc>(e.other.repo, doc)).doc()?.text === mine, 'the dirty edit in the doc');
  if (bufferText !== undefined) e.host.buffers.open(abs(e, 'a.qmd'), bufferText);
  git(e.clone, 'switch', '-q', '-m', 'side');
  return { mine, doc };
}

describe('the owner harness (test 1)', () => {
  it('an owner env writes the pointer through the real writer; a clone env does not', async () => {
    const o = await env({ 'a.qmd': nine() }, true, sideChangesA);
    expect(o.ownerId).toBeDefined();
    const old = docIdOf(o, 'a.qmd')!;
    await reachRowSix(o);
    await o.settle(() => o.pointerOf('a.qmd') !== old);
    expect(o.pointerOf('a.qmd')).not.toBe(old);

    const c = await env({ 'a.qmd': nine() }, false, sideChangesA);
    const cold = docIdOf(c, 'a.qmd')!;
    await reachRowSix(c);
    await c.settle(() => c.sync.attachmentOf('a.qmd')?.state === 'detached');
    expect(c.pointerOf('a.qmd')).toBe(cold);
  });
});

describe('isOwner (test 2)', () => {
  it('the folder whose ownerId equals the index owner runs the owner column; another folder does not', async () => {
    const o = await env({ 'a.qmd': nine() }, true);
    expect(o.sync.cloneState()!.role).toBe('owner');
    const c = await env({ 'a.qmd': nine() }, false);
    expect(c.sync.cloneState()!.role).toBe('clone');
  });
});

describe('R2, row 6 (test 3)', () => {
  it('creates a document from the disk text, unregistered, flips the pointer, and does not do it twice', async () => {
    const e = await env({ 'a.qmd': nine() }, true, sideChangesA);
    const old = docIdOf(e, 'a.qmd')!;
    const { doc: _d } = await reachRowSix(e);
    await e.settle(() => docIdOf(e, 'a.qmd') !== old && e.sync.cloneState()!.head === git(e.clone, 'rev-parse', 'HEAD'));
    const fresh = docIdOf(e, 'a.qmd')!;
    expect(fresh).not.toBe(old);
    await waitFor(() => e.pointerOf('a.qmd') === fresh, 'the pointer flip');
    const disk = (await readDisk(e, 'a.qmd'))!;
    expect(e.sync.cloneState()!.lastRows['a.qmd']).toBe(6);
    const a = e.sync.attachmentOf('a.qmd')!;
    expect(a).toMatchObject({ doc: fresh, blob: git(e.clone, 'rev-parse', 'HEAD:a.qmd'), gen: null, state: 'attached' });
    expect(a.baseline!.key).toBe(key(disk));
    expect((await findDoc<TextDoc>(e.other.repo, fresh)).doc()!.text).toBe(disk);
    expect(e.other.registryView().entries.some((x) => x.doc === fresh)).toBe(false);
    expect((await events(e)).filter((x) => x.event === 'seeded')).toHaveLength(1);
    // a bare `git add` is no new row
    git(e.clone, 'add', 'a.qmd');
    git(e.clone, 'commit', '-q', '--allow-empty', '-m', 'tick');
    await e.settle();
    expect(docIdOf(e, 'a.qmd')).toBe(fresh);
    expect((await events(e)).filter((x) => x.event === 'seeded')).toHaveLength(1);
  });

  it('takes the disk text, not a dirty editor buffer, and still records the baseline', async () => {
    const e = await env({ 'a.qmd': nine() }, true, sideChangesA);
    const old = docIdOf(e, 'a.qmd')!;
    await reachRowSix(e, 'a buffer text that differs from the disk\n');
    await e.settle(() => docIdOf(e, 'a.qmd') !== old);
    const fresh = docIdOf(e, 'a.qmd')!;
    expect((await findDoc<TextDoc>(e.other.repo, fresh)).doc()!.text).toBe(await readDisk(e, 'a.qmd'));
    expect(e.sync.attachmentOf('a.qmd')!.baseline).not.toBeNull();
  });

  it('a clone peer at the same state creates no document, detaches, and asks', async () => {
    const e = await env({ 'a.qmd': nine() }, false, sideChangesA);
    const old = docIdOf(e, 'a.qmd')!;
    await reachRowSix(e);
    await e.settle(() => e.sync.attachmentOf('a.qmd')?.state === 'detached');
    expect(e.sync.attachmentOf('a.qmd')!.doc).toBe(old);
    expect(e.pointerOf('a.qmd')).toBe(old);
  });
});

describe('row 2 through mergeDisk (tests 4 and 5)', () => {
  it('git stash on a dirty unbound file merges the deletion into the same document with the discard marker', async () => {
    const e = await env({ 'a.qmd': 'abc\n' }, true);
    const doc = docIdOf(e, 'a.qmd')!;
    const h = await findDoc<TextDoc>(e.other.repo, doc);
    await editDisk(e, 'a.qmd', 'abc\nX\n');
    await waitFor(() => h.doc()?.text === 'abc\nX\n', 'the dirty edit in the doc');
    const ordinary = A.getChangesMetaSince(h.doc() as never, [] as never).at(-1)!;
    expect(ordinary.message ?? null).toBeNull();
    const before = h.heads();
    git(e.clone, 'stash', '-q');
    await e.settle(() => h.doc()?.text === 'abc\n');
    expect(docIdOf(e, 'a.qmd')).toBe(doc);
    const metas = A.getChangesMetaSince(h.doc() as never, decodeHeads(before) as never);
    expect(metas).toHaveLength(1);
    expect(metas[0]!.message).toBe(DISCARD_CHANGE_MESSAGE);
    expect(metas[0]!.time).toBeGreaterThan(0);
    expect(await readDisk(e, 'a.qmd')).toBe('abc\n');
    expect((await events(e)).filter((x) => x.event === 'discarded' && x.path === 'a.qmd')).toHaveLength(1);
  });

  it('a stash after a steady-state edit merges the deletion (the document ends at the commit text) with the marker', async () => {
    const e = await env({ 'a.qmd': 'abc\n' }, true);
    const doc = docIdOf(e, 'a.qmd')!;
    const h = await findDoc<TextDoc>(e.other.repo, doc);
    await editDisk(e, 'a.qmd', 'abcX\n');
    await waitFor(() => h.doc()?.text === 'abcX\n', 'the edit merged at row 1');
    const before = h.heads();
    git(e.clone, 'stash', '-q');
    await e.settle(() => h.doc()?.text === 'abc\n');
    const metas = A.getChangesMetaSince(h.doc() as never, decodeHeads(before) as never);
    expect(metas.map((m) => m.message)).toEqual([DISCARD_CHANGE_MESSAGE]);
    await e.settle();
    expect(await readDisk(e, 'a.qmd')).toBe('abc\n'); // never written back over the stash
  });

  it('a clone peer at the same state detaches and writes no marker', async () => {
    const e = await env({ 'a.qmd': 'abc\n' }, false);
    const doc = docIdOf(e, 'a.qmd')!;
    await editDisk(e, 'a.qmd', 'abc\nX\n');
    await waitFor(async () => (await findDoc<TextDoc>(e.other.repo, doc)).doc()?.text === 'abc\nX\n', 'the dirty edit in the doc');
    git(e.clone, 'stash', '-q');
    await e.settle(() => e.sync.attachmentOf('a.qmd')?.state === 'detached');
    expect((await events(e)).filter((x) => x.event === 'discarded')).toHaveLength(0);
  });
});
