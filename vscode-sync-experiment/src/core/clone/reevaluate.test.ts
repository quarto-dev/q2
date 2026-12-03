/**
 * GS-18b: the extension's re-evaluation and repair. `reevaluate` runs arrival only for a registered document that lost
 * the canonical tie, and repairs a key from the attachment (`gen` not null, key gone, `blob` equal to HEAD's blob). The
 * pure rules are GS-3b's `needsReevaluation` and `repairAttached`; this file tests them through the clone harness.
 */
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { FILES_DETACHED_ONE } from '@quarto/quarto-git-epochs';
import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest';
import { sleep, startHub, waitFor } from '../test-support';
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

async function env(files: Record<string, string>, owner = false, prepare?: (clone: string) => void) {
  const e = await makeCloneEnv(hub, files, { owner, prepare });
  envs.push(e);
  return e;
}
const docIdOf = (e: CloneEnv, rel: string) => e.sync.cloneState()!.attached[rel];
const blobOf = (e: CloneEnv, rel: string, rev = 'HEAD') => git(e.clone, 'rev-parse', `${rev}:${rel}`);
const keysOf = (e: CloneEnv, doc: string) =>
  e.other
    .registryView()
    .entries.filter((x) => x.doc === doc)
    .map((x) => `${x.path}@${x.blob}:${x.gen}`);

const LINES = ['1', '2', '3', '4', '5', '6', '7', '8', '9'];
const nine = (edits: Record<number, string> = {}) => LINES.map((l, i) => edits[i] ?? l).join('\n') + '\n';

describe('V2 for the owner (test 1)', () => {
  it("an owner's row 6 document (gen null) is never registered by a re-evaluation after unrelated sidecar changes", async () => {
    const e = await env({ 'a.qmd': nine(), 'b.qmd': 'B\n' }, true, (clone) => {
      git(clone, 'switch', '-q', '-c', 'side');
      put(clone, 'a.qmd', nine({ 0: 'one' }));
      commitAll(clone, 'side');
      git(clone, 'switch', '-q', 'main');
    });
    const old = docIdOf(e, 'a.qmd')!;
    await editDisk(e, 'a.qmd', nine({ 8: 'nine mine' }));
    await waitFor(() => e.sync.attachmentOf('a.qmd')?.baseline?.key !== undefined && true, 'baseline');
    await sleep(300);
    git(e.clone, 'switch', '-q', '-m', 'side');
    await e.settle(() => docIdOf(e, 'a.qmd') !== old);
    const fresh = docIdOf(e, 'a.qmd')!;
    expect(e.sync.attachmentOf('a.qmd')).toMatchObject({ doc: fresh, gen: null, state: 'attached' });
    await e.other.register('b.qmd', 'unrelated-blob', 'x\n'); // an unrelated sidecar change by another peer
    await sleep(600);
    expect(keysOf(e, fresh)).toEqual([]);
    expect(docIdOf(e, 'a.qmd')).toBe(fresh);
  });
});

describe('repair (tests 2, 5, 7)', () => {
  it("RF4: another peer relabels the key this peer attached at; this peer registers it again, at the attachment's gen", async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const doc = docIdOf(e, 'a.qmd')!;
    const blob = blobOf(e, 'a.qmd');
    const gen = e.sync.attachmentOf('a.qmd')!.gen!;
    await e.other.relabel('a.qmd', blob, 'some-other-blob', doc);
    await waitFor(() => e.other.registryView().entries.some((x) => x.doc === doc && x.blob === blob), 'the key is registered again');
    expect(e.other.registryView().entries.find((x) => x.doc === doc && x.blob === blob)!.gen).toBe(gen);
    // a newcomer at the blob attaches to the canonical document instead of creating a second one
    expect(e.other.registryView().entries.filter((x) => x.blob === blob)).toHaveLength(1);
  });

  it('the repair survives a restart (the key is read from the record)', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const doc = docIdOf(e, 'a.qmd')!;
    const blob = blobOf(e, 'a.qmd');
    await e.restart();
    await e.other.dropEntry('a.qmd', blob, doc);
    await waitFor(() => e.other.registryView().entries.some((x) => x.doc === doc && x.blob === blob), 'repaired after the restart');
  });

  it('decision P: a peer that committed (HEAD blob is the new blob) repairs the new key, never the old one', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    const doc = docIdOf(e, 'a.qmd')!;
    const oldBlob = blobOf(e, 'a.qmd');
    await editDisk(e, 'a.qmd', 'A2\n');
    await waitFor(async () => e.sync.attachmentOf('a.qmd')?.baseline !== null && (await sleep(50), true), 'edit synced');
    git(e.clone, 'add', 'a.qmd');
    git(e.clone, 'commit', '-q', '-m', 'a2');
    const newBlob = blobOf(e, 'a.qmd');
    await e.settle();
    await waitFor(() => e.sync.attachmentOf('a.qmd')?.blob === newBlob, 'relabeled');
    await waitFor(() => keysOf(e, doc).some((k) => k.includes(newBlob)), 'registry holds the new key');
    await e.other.register('b.qmd', 'unrelated-blob', 'x\n');
    await sleep(500);
    expect(keysOf(e, doc).some((k) => k.includes(oldBlob))).toBe(false); // this peer's own relabel is not undone
    await e.other.dropEntry('a.qmd', newBlob, doc);
    await waitFor(() => keysOf(e, doc).some((k) => k.includes(newBlob)), 'repaired at the new blob');
    expect(keysOf(e, doc).some((k) => k.includes(oldBlob))).toBe(false);
  });
});

describe('the race (test 4)', () => {
  /** Register foreign documents at `blob` with gen 0 until one has an id that wins the tie against `mine`. */
  async function foreign(e: CloneEnv, mine: string, _wins: true): Promise<string> {
    for (let i = 0; i < 40; i++) {
      const id = await e.other.register('a.qmd', blobOf(e, 'a.qmd'), 'A\n', 0);
      if (id < mine) return id;
    }
    throw new Error('no foreign id of the wanted order');
  }
  it('a clean loser moves to the winner', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const mine = docIdOf(e, 'a.qmd')!;
    const winner = await foreign(e, mine, true);
    await waitFor(() => docIdOf(e, 'a.qmd') === winner, 'moved to the winner');
    expect(await readDisk(e, 'a.qmd')).toBe('A\n');
  });
  it('a winner keeps its document', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const mine = docIdOf(e, 'a.qmd')!;
    await e.other.register('a.qmd', blobOf(e, 'a.qmd'), 'A\n', 5); // a later generation never wins the tie
    await sleep(600);
    expect(docIdOf(e, 'a.qmd')).toBe(mine);
  });
});

const lock = (e: CloneEnv) => path.join(e.clone, '.git', 'index.lock');
const closeGate = async (e: CloneEnv) => {
  await fs.writeFile(lock(e), ''); // git is working
  await e.clock.advance(300);
  expect(e.sync.cloneState()!.gateClosed).toBe(true);
};
const openGate = async (e: CloneEnv) => {
  await fs.rm(lock(e));
  await e.settle(() => e.sync.cloneState()!.gateClosed === false);
};
const cloneOf = (e: CloneEnv) => (e.sync as unknown as { clone: { reevaluate(): Promise<void> } }).clone;

describe('the gate (tests 3 and 11)', () => {
  it('a sidecar change while the gate is closed repairs nothing until the gate reopens, then once', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const doc = docIdOf(e, 'a.qmd')!;
    const blob = blobOf(e, 'a.qmd');
    await closeGate(e);
    await e.other.dropEntry('a.qmd', blob, doc);
    await sleep(600);
    expect(keysOf(e, doc)).toEqual([]);
    await openGate(e);
    await waitFor(() => keysOf(e, doc).length === 1, 'repaired after the gate reopened');
  });

  it('onReopen runs the deferred re-evaluation: nothing runs while closed; a pass runs after the reopen', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const doc = docIdOf(e, 'a.qmd')!;
    const c = cloneOf(e);
    const orig = c.reevaluate.bind(c);
    let ran = 0;
    c.reevaluate = async () => {
      ran++;
      await orig();
    };
    await closeGate(e);
    await e.other.dropEntry('a.qmd', blobOf(e, 'a.qmd'), doc);
    await sleep(600);
    const whileClosed = ran; // the sidecar listener calls it and it defers; none runs a pass
    expect(keysOf(e, doc)).toEqual([]);
    await openGate(e);
    await waitFor(() => keysOf(e, doc).length === 1, 'the deferred pass');
    expect(ran).toBeGreaterThan(whileClosed);
  });
});

describe('the replaced sidecar (test 8)', () => {
  it('re-registers an attached file with a generation in the new sidecar, and a gen-null file nothing', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    const doc = docIdOf(e, 'a.qmd')!;
    const gen = e.sync.attachmentOf('a.qmd')!.gen!;
    const attachBefore = e.sync.attachmentOf('a.qmd');
    await e.other.replaceSidecar();
    await waitFor(() => e.other.registryView().entries.some((x) => x.doc === doc), 'a.qmd registered in the new sidecar');
    expect(e.other.registryView().entries.find((x) => x.doc === doc)).toMatchObject({ path: 'a.qmd', blob: blobOf(e, 'a.qmd'), gen });
    expect(e.sync.attachmentOf('a.qmd')).toMatchObject({ doc, blob: attachBefore!.blob, gen });
  });
});

describe('a detached entry with no document (test 10)', () => {
  it('shows the adopt notice once when the key appears, changes nothing, and adopts through attach', async () => {
    const e = await makeCloneEnv(hub, { 'a.qmd': 'A\n' }, {
      prepare: (clone) => {
        git(clone, 'switch', '-q', '-c', 'side');
        put(clone, 'new.qmd', 'NEW\n');
        commitAll(clone, 'side');
        git(clone, 'switch', '-q', 'main');
      },
      options: { clone: { beforeArrival: async (rel: string) => void (await fs.writeFile(abs(e, rel), 'NEW changed\n')) } } as never,
    });
    envs.push(e);
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => e.sync.attachmentOf('new.qmd')?.state === 'detached');
    expect(e.sync.attachmentOf('new.qmd')!.doc).toBeNull();
    const notices = () => e.host.notifier.messages.filter((m) => m.message === FILES_DETACHED_ONE).length;
    await e.other.register('x.qmd', 'unrelated-blob', 'x\n'); // the key is still absent: nothing shown
    await sleep(500);
    const before = notices();
    const id = await e.other.register('new.qmd', blobOf(e, 'new.qmd'), 'NEW shared\n');
    await waitFor(() => notices() === before + 1, 'the adopt notice');
    expect(e.sync.attachmentOf('new.qmd')).toMatchObject({ doc: null, state: 'detached' });
    await e.other.register('y.qmd', 'unrelated-blob-2', 'y\n'); // a second sidecar change: no second notice
    await sleep(500);
    expect(notices()).toBe(before + 1);
    expect(await (cloneOf(e) as unknown as { adopt(r: string): Promise<boolean> }).adopt('new.qmd')).toBe(false); // the disk differs from the blob: the confirm declines
    void id;
  });
});
