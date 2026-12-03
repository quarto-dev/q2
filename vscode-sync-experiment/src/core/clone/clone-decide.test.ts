/**
 * GS-13a: the clone peer decides each candidate file once with the pure `decide` (rows 1 to 6) against its attachment,
 * and every arrival ends in `attach()` after a disk guard (decisions AQ, AU, BF, BN, BQ). Real `git` in temp
 * repositories against a registry on a test hub; the manual clock drives the controller.
 */
import * as fs from 'node:fs/promises';
import { Repo } from '@automerge/automerge-repo/slim';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest';
import { cleanupGitTempDirs, commitAll, put } from './git-fixtures';
import { abs, git, makeCloneEnv, readDisk, type CloneEnv } from './clone-harness';
import { readRecord } from './record';
import { emptyBatch, type PointerBatch, type PointerWriter } from './pointer-writer';
import type { SyncOptions } from '../project-sync';
import { startHub, waitFor } from '../test-support';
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
  for (const h of ownHubs.splice(0)) await h.stop();
  cleanupGitTempDirs();
});
const ownHubs: TestHub[] = [];
/**
 * A request for a document nobody holds stays pending on the hub and reaches every peer that connects later, which
 * breaks `other.flush()`. A test that waits out an unavailable canonical document therefore takes its own hub.
 */
async function ghostEnv(files: Record<string, string>, prepare?: (clone: string, origin: string) => void | Promise<void>, options?: SyncOptions) {
  const h = await startHub();
  ownHubs.push(h);
  const e = await makeCloneEnv(h, files, { prepare, options });
  envs.push(e);
  return e;
}
async function env(files: Record<string, string>, prepare?: (clone: string, origin: string) => void | Promise<void>, options?: SyncOptions) {
  const e = await makeCloneEnv(hub, files, { prepare, options });
  envs.push(e);
  return e;
}
const docIdOf = (e: CloneEnv, rel: string) => e.sync.cloneState()!.attached[rel];
const blobOf = (e: CloneEnv, rel: string, rev = 'HEAD') => git(e.clone, 'rev-parse', `${rev}:${rel}`);
const rows = (e: CloneEnv) => e.sync.cloneState()!.lastRows;
const noticeCount = (e: CloneEnv) => e.host.notifier.messages.length;
/** `side` holds `changes` committed on top of main; the clone ends on main. */
const sideBranch = (changes: Record<string, string>) => (clone: string) => {
  git(clone, 'switch', '-q', '-c', 'side');
  for (const [rel, text] of Object.entries(changes)) put(clone, rel, text);
  commitAll(clone, 'side');
  git(clone, 'switch', '-q', 'main');
};
/** One more decision with nothing new in it (an empty commit on main). */
async function anotherDecision(e: CloneEnv) {
  git(e.clone, 'commit', '-q', '--allow-empty', '-m', 'tick');
  await e.settle();
}

describe('V5: git switch -c with an unsaved buffer', () => {
  it('keeps the file on the same doc, retires nothing, and decides no row for it', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    const a = abs(e, 'a.qmd');
    const docA = docIdOf(e, 'a.qmd');
    e.host.buffers.open(a, 'A\n');
    await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
    e.host.buffers.type(a, 'A unsaved\n'); // autosave off: the doc has it, the disk does not
    await waitFor(() => e.sync.docText('a.qmd') === 'A unsaved\n', 'edit in doc');
    expect(await readDisk(e, 'a.qmd')).toBe('A\n');
    git(e.clone, 'switch', '-q', '-c', 'topic');
    // `switch -c` leaves HEAD's sha alone, so wait for the decision itself: it reports a row for every tree path
    await e.settle(() => 'a.qmd' in rows(e));
    expect(docIdOf(e, 'a.qmd')).toBe(docA);
    expect(e.sync.registryView().retired).toEqual([]);
    expect(e.sync.docText('a.qmd')).toBe('A unsaved\n');
    // the blob is unchanged and the disk still equals the baseline: not a candidate; neither is an untouched file
    expect(rows(e)).toMatchObject({ 'a.qmd': '-', 'b.qmd': '-' });
    expect(noticeCount(e)).toBe(0);
  });
});

describe('lastRows', () => {
  it('reads 5 for a changed blob with a clean disk and 6 for a changed blob with a dirty disk', async () => {
    const e = await env({ 'a.qmd': 'one\ntwo\nthree\n', 'c.qmd': 'one\ntwo\nthree\n' }, sideBranch({ 'a.qmd': 'ONE\ntwo\nthree\n', 'c.qmd': 'ONE\ntwo\nthree\n' }));
    git(e.clone, 'switch', '-q', 'side');
    await fs.writeFile(abs(e, 'c.qmd'), 'one\ntwo\nDIRTY\n'); // before the quiet window ends: the disk equals neither the baseline nor the blob
    await e.settle();
    expect(rows(e)['a.qmd']).toBe(5);
    expect(rows(e)['c.qmd']).toBe(6);
  });
});

describe('a detached file (decision BN)', () => {
  async function detachedEnv() {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    const doc = docIdOf(e, 'a.qmd')!;
    await e.other.edit(doc, 'A live\n');
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'A live\n', 'the live edit on disk');
    git(e.clone, 'reset', '-q', '--hard');
    await e.settle(() => e.sync.attachmentOf('a.qmd')?.state === 'detached');
    return { e, doc };
  }

  it('is not a candidate while its blob is unchanged: no second notice, the document untouched', async () => {
    const { e, doc } = await detachedEnv();
    expect(e.sync.cloneState()!.detached).toEqual(['a.qmd']);
    await anotherDecision(e);
    const afterFirst = noticeCount(e);
    expect(rows(e)['a.qmd']).toBe('-');
    await anotherDecision(e);
    expect(rows(e)['a.qmd']).toBe('-');
    expect(noticeCount(e)).toBe(afterFirst);
    expect(e.sync.attachmentOf('a.qmd')).toMatchObject({ doc, state: 'detached' });
  });

  it("does not relabel the shared document at the peer's own commit of the file", async () => {
    const { e, doc } = await detachedEnv();
    const registered = e.sync.registryView().entries.filter((x) => x.path === 'a.qmd').map((x) => `${x.blob}:${x.doc}`);
    put(e.clone, 'a.qmd', 'A committed while detached\n');
    commitAll(e.clone, 'commit a');
    await e.settle();
    expect([3, 4]).not.toContain(rows(e)['a.qmd']);
    expect(rows(e)['a.qmd']).toBe(5);
    expect(e.sync.registryView().entries.filter((x) => x.path === 'a.qmd' && x.doc === doc && `${x.blob}` === blobOf(e, 'a.qmd'))).toEqual([]);
    expect(registered.length).toBeGreaterThan(0);
  });
});

describe('a failed or skipped action keeps its attachment (decision AU)', () => {
  it('decides the file again at the next decision, as row 5, not row 2', async () => {
    let failing = false;
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' }, (clone) => {
      sideBranch({ 'b.qmd': 'B side\n' })(clone);
      git(clone, 'switch', '-q', '-c', 'side2', 'side');
      git(clone, 'switch', '-q', 'main');
    }, {
      clone: {
        beforeReadDisk: async (rel) => {
          if (failing && rel === 'b.qmd') throw new Error('injected read failure');
        },
      },
    });
    const oldBlob = blobOf(e, 'b.qmd');
    failing = true;
    git(e.clone, 'switch', '-q', 'side');
    await e.settle();
    expect((await readRecord(e.clone))!.files['b.qmd']!.blob).toBe(oldBlob);
    expect(e.sync.lastDropped()).toEqual(new Set(['b.qmd']));
    failing = false;
    git(e.clone, 'switch', '-q', 'side2');
    await e.settle();
    expect(rows(e)['b.qmd']).toBe(5);
    expect(e.sync.attachmentOf('b.qmd')!.blob).toBe(blobOf(e, 'b.qmd', 'side'));
  });
});

describe('a relabel never applies to a detached file with a changed blob (decision BN)', () => {
  for (const row of [3, 4] as const) {
    it(`row ${row} outcome takes the arrive path instead`, async () => {
      let override = false;
      const e = await env({ 'a.qmd': 'A\n' }, sideBranch({ 'a.qmd': 'A side\n' }), {
        clone: {
          rowOverride: (rel, computed) => (override && rel === 'a.qmd' && computed ? { row, action: 'relabel', event: 'moved-forward' } : computed),
        },
      });
      await e.other.edit(docIdOf(e, 'a.qmd')!, 'A live\n');
      await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'A live\n', 'the live edit on disk');
      git(e.clone, 'reset', '-q', '--hard');
      await e.settle(() => e.sync.attachmentOf('a.qmd')?.state === 'detached');
      const before = e.sync.registryView().entries.length;
      override = true;
      git(e.clone, 'switch', '-q', 'side');
      await e.settle();
      expect(e.sync.attachmentOf('a.qmd')!.gen).not.toBeNull(); // the arrive path attached it again: not a relabel with gen null
      expect(e.sync.registryView().entries.some((x) => x.path === 'a.qmd' && x.blob === blobOf(e, 'a.qmd') && x.doc === docIdOf(e, 'a.qmd'))).toBe(true);
      expect(e.sync.registryView().entries.length).toBeGreaterThanOrEqual(before);
    });
  }
});

describe('the dropped set', () => {
  it('holds exactly the paths whose disk read, blob read, or attach failed, and a later decision acts on all three', async () => {
    const fail = { disk: false, cat: false, attach: false };
    const blobBy = { b: '' };
    const e = await env(
      { 'a.qmd': 'A\n', 'b.qmd': 'B\n', 'c.qmd': 'C\n', 'd.qmd': 'D\n' },
      sideBranch({ 'a.qmd': 'A2\n', 'b.qmd': 'B2\n', 'c.qmd': 'C2\n', 'd.qmd': 'D2\n' }),
      {
        clone: {
          beforeReadDisk: async (rel) => {
            if (fail.disk && rel === 'a.qmd') throw new Error('disk');
          },
          beforeAttach: async (rel) => {
            if (fail.attach && rel === 'c.qmd') throw new Error('attach');
          },
          gitProbe: (real) => ({
            ...real,
            catBlobs: async (ids: string[]) => {
              if (fail.cat && ids.includes(blobBy.b)) throw new Error('cat');
              return real.catBlobs(ids);
            },
          }),
        },
      },
    );
    blobBy.b = blobOf(e, 'b.qmd', 'side');
    const old = Object.fromEntries(['a', 'b', 'c', 'd'].map((n) => [n, blobOf(e, `${n}.qmd`)]));
    fail.disk = fail.cat = fail.attach = true;
    git(e.clone, 'switch', '-q', 'side');
    await e.settle();
    expect([...e.sync.lastDropped()].sort()).toEqual(['a.qmd', 'b.qmd', 'c.qmd']);
    const rec = (await readRecord(e.clone))!.files;
    for (const n of ['a', 'b', 'c']) expect(rec[`${n}.qmd`]!.blob).toBe(old[n]);
    expect(rec['d.qmd']!.blob).toBe(blobOf(e, 'd.qmd', 'side'));
    fail.disk = fail.cat = fail.attach = false;
    git(e.clone, 'switch', '-q', '-c', 'side3');
    await e.settle();
    expect(e.sync.lastDropped().size).toBe(0);
    for (const n of ['a', 'b', 'c']) expect(e.sync.attachmentOf(`${n}.qmd`)!.blob).toBe(blobOf(e, `${n}.qmd`, 'side'));
  });
});

describe('arrival ends in attach (decision AU)', () => {
  it('Create, Attach, and Join each leave a full attachment, and the next decision reports no row for them', async () => {
    const e = await env(
      { 'a.qmd': 'A\n', 'j.qmd': 'J\n', 'k.qmd': 'K\n' },
      sideBranch({ 'new.qmd': 'NEW\n', 'j.qmd': 'J side\n', 'k.qmd': 'K side\n' }),
    );
    const j = await e.other.register('j.qmd', blobOf(e, 'j.qmd', 'side'), 'J shared\n');
    const k = await e.other.register('k.qmd', blobOf(e, 'k.qmd', 'side'), 'K side\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === j) && e.sync.registryView().entries.some((x) => x.doc === k), 'registrations');
    git(e.clone, 'switch', '-q', 'side');
    await e.settle();
    for (const rel of ['new.qmd', 'j.qmd', 'k.qmd']) {
      expect(e.sync.attachmentOf(rel)).toMatchObject({ doc: docIdOf(e, rel), blob: blobOf(e, rel), state: 'attached' });
      expect(e.sync.attachmentOf(rel)!.gen).not.toBeNull();
      expect(e.sync.attachmentOf(rel)!.baseline).not.toBeNull();
    }
    expect(docIdOf(e, 'j.qmd')).toBe(j);
    expect(docIdOf(e, 'k.qmd')).toBe(k);
    expect(await readDisk(e, 'j.qmd')).toBe('J shared\n');
    await anotherDecision(e);
    expect(rows(e)).toMatchObject({ 'new.qmd': '-', 'j.qmd': '-', 'k.qmd': '-' });
  });

  it('wait-5s-then-create: an unavailable canonical document waits the real window, then creates and attaches', async () => {
    const e = await ghostEnv({ 'a.qmd': 'A\n' }, sideBranch({ 'a.qmd': 'A side\n' }));
    const ghost = new Repo({}).create<{ text: string }>({ text: 'ghost' }).documentId;
    await e.other.registerExisting('a.qmd', blobOf(e, 'a.qmd', 'side'), ghost, 5);
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === ghost), 'registration');
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(undefined);
    expect(docIdOf(e, 'a.qmd')).not.toBe(ghost);
    expect(e.sync.attachmentOf('a.qmd')).toMatchObject({ blob: blobOf(e, 'a.qmd'), state: 'attached' });
    expect(e.sync.docText('a.qmd')).toBe('A side\n');
  }, 15_000);

  it('fork-then-attach: a document live under another path is forked', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' }, sideBranch({ 'a.qmd': 'A side\n' }));
    await e.other.registerExisting('a.qmd', blobOf(e, 'a.qmd', 'side'), docIdOf(e, 'b.qmd')!, 7);
    await waitFor(() => e.sync.registryView().entries.some((x) => x.path === 'a.qmd' && x.gen === 7), 'registration');
    git(e.clone, 'switch', '-q', 'side');
    await e.settle();
    expect(docIdOf(e, 'a.qmd')).not.toBe(docIdOf(e, 'b.qmd'));
    expect(e.sync.attachmentOf('a.qmd')).toMatchObject({ blob: blobOf(e, 'a.qmd'), state: 'attached' });
  });
});

describe('the disk guard (decision AQ)', () => {
  it('(a) a Join whose disk changed after the case was chosen takes the row 6 action and keeps the changed text', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch({ 'n.qmd': 'N side\n' }), {
      clone: { beforeArrival: async (rel) => void (await fs.writeFile(abs(e, rel), 'N changed under the guard\n')) },
    });
    const shared = await e.other.register('n.qmd', blobOf(e, 'n.qmd', 'side'), 'N shared\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === shared), 'registration');
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => e.sync.attachmentOf('n.qmd')?.state === 'detached');
    expect(e.sync.attachmentOf('n.qmd')).toMatchObject({ doc: shared, state: 'detached', blob: blobOf(e, 'n.qmd') });
    expect(await readDisk(e, 'n.qmd')).toBe('N changed under the guard\n');
    await waitFor(() => noticeCount(e) === 1, 'the detached notice');
  });

  it('(b) a Create whose disk changed makes no document and records a detached entry with no document', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch({ 'new.qmd': 'NEW\n' }), {
      clone: { beforeArrival: async (rel) => void (await fs.writeFile(abs(e, rel), 'NEW changed\n')) },
    });
    const before = e.sync.registryView().entries.length;
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => e.sync.attachmentOf('new.qmd')?.state === 'detached');
    expect(e.sync.attachmentOf('new.qmd')).toMatchObject({ doc: null, state: 'detached', gen: null, blob: blobOf(e, 'new.qmd') });
    expect(e.sync.registryView().entries.length).toBe(before);
    expect(e.sync.cloneState()!.attached['new.qmd']).toBeUndefined();
    expect(await readDisk(e, 'new.qmd')).toBe('NEW changed\n');
  });

  it('(c) the wait-5s window ends the same way as (b)', async () => {
    const e = await ghostEnv({ 'a.qmd': 'A\n' }, sideBranch({ 'n.qmd': 'N side\n' }), {
      clone: { beforeArrival: async (rel) => void (await fs.writeFile(abs(e, rel), 'N changed\n')) },
    });
    const ghost = new Repo({}).create<{ text: string }>({ text: 'ghost' }).documentId;
    await e.other.registerExisting('n.qmd', blobOf(e, 'n.qmd', 'side'), ghost, 5);
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === ghost), 'registration');
    const before = e.sync.registryView().entries.length;
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => e.sync.attachmentOf('n.qmd')?.state === 'detached');
    expect(e.sync.attachmentOf('n.qmd')).toMatchObject({ doc: null, state: 'detached', gen: null });
    expect(e.sync.registryView().entries.length).toBe(before);
    expect(await readDisk(e, 'n.qmd')).toBe('N changed\n');
  }, 15_000);
});

describe('row 6 with no attachment (decision BQ)', () => {
  /** `x.qmd` is new on `side`; the disk is dirtied after the switch and before the quiet window ends. */
  async function toSideDirty() {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch({ 'x.qmd': 'X side\n' }));
    return e;
  }
  async function switchAndDirty(e: CloneEnv) {
    git(e.clone, 'switch', '-q', 'side');
    await fs.writeFile(abs(e, 'x.qmd'), 'X dirty\n');
    await e.settle();
  }
  it('(a) a canonical document at HEAD blob: a detached entry with that doc, the disk untouched, one notice', async () => {
    const e = await toSideDirty();
    const shared = await e.other.register('x.qmd', blobOf(e, 'x.qmd', 'side'), 'X shared\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === shared), 'registration');
    await switchAndDirty(e);
    expect(e.sync.attachmentOf('x.qmd')).toMatchObject({ doc: shared, state: 'detached', blob: blobOf(e, 'x.qmd') });
    expect(e.sync.attachmentOf('x.qmd')!.gen).toBeNull();
    expect(await readDisk(e, 'x.qmd')).toBe('X dirty\n');
    await waitFor(() => noticeCount(e) === 1, 'the detached notice');
    await anotherDecision(e);
    await anotherDecision(e);
    expect(rows(e)['x.qmd']).toBe('-');
    expect(noticeCount(e)).toBe(1);
  });

  it('(b) nothing registered at HEAD blob: a detached entry with doc null, the disk untouched, one notice', async () => {
    const e = await toSideDirty();
    await switchAndDirty(e);
    expect(e.sync.attachmentOf('x.qmd')).toMatchObject({ doc: null, state: 'detached', gen: null, baseline: null, blob: blobOf(e, 'x.qmd') });
    expect(await readDisk(e, 'x.qmd')).toBe('X dirty\n');
    await waitFor(() => noticeCount(e) === 1, 'the detached notice');
    await anotherDecision(e);
    await anotherDecision(e);
    expect(rows(e)['x.qmd']).toBe('-');
    expect(noticeCount(e)).toBe(1);
  });
});

/** A pointer writer that keeps every batch it is given. */
function capturing(): { writer: PointerWriter; batches: PointerBatch[] } {
  const batches: PointerBatch[] = [];
  return { batches, writer: { applyDecision: async (b) => void batches.push(structuredClone(b)) } };
}
async function withPointer(files: Record<string, string>, prepare: (clone: string) => void) {
  const cap = capturing();
  const e = await makeCloneEnv(hub, files, { prepare, pointer: cap.writer });
  envs.push(e);
  return { e, cap };
}
const lastBatch = (cap: { batches: PointerBatch[] }) => cap.batches.at(-1) ?? emptyBatch();

describe('the pointer batch (decision AU)', () => {
  it('a Create with no history: one flip and one addition', async () => {
    const { e, cap } = await withPointer({ 'a.qmd': 'A\n' }, sideBranch({ 'new.qmd': 'NEW\n' }));
    git(e.clone, 'switch', '-q', 'side');
    await e.settle();
    const b = lastBatch(cap);
    expect(b.flips).toEqual([{ path: 'new.qmd', docId: docIdOf(e, 'new.qmd') }]);
    expect(b.additions).toEqual(['new.qmd']);
    expect(b.resets).toEqual([]);
  });

  it('a Join: one flip, no addition', async () => {
    const { e, cap } = await withPointer({ 'a.qmd': 'A\n' }, sideBranch({ 'a.qmd': 'A side\n' }));
    const shared = await e.other.register('a.qmd', blobOf(e, 'a.qmd', 'side'), 'A shared\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === shared), 'registration');
    git(e.clone, 'switch', '-q', 'side');
    await e.settle();
    expect(lastBatch(cap)).toMatchObject({ flips: [{ path: 'a.qmd', docId: shared }], additions: [], removals: [], relists: [] });
  });

  it('a relabel (row 3): an empty batch', async () => {
    const { e, cap } = await withPointer({ 'a.qmd': 'A\n' }, () => {});
    const before = cap.batches.length;
    put(e.clone, 'a.qmd', 'A committed\n');
    commitAll(e.clone, 'c');
    await e.settle(() => e.sync.attachmentOf('a.qmd')?.blob === blobOf(e, 'a.qmd'));
    expect(cap.batches.slice(before).every((b) => b.flips.length + b.additions.length + b.removals.length + b.relists.length === 0)).toBe(true);
  });

  it('a removal and a return after it: one removal, then one relist', async () => {
    const { e, cap } = await withPointer({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' }, () => {});
    git(e.clone, 'rm', '-q', 'b.qmd');
    git(e.clone, 'commit', '-q', '-m', 'rm b');
    await e.settle();
    await waitFor(() => e.sync.attachmentOf('b.qmd')?.state === 'removed', 'the removal');
    expect(lastBatch(cap).removals).toEqual(['b.qmd']);
    git(e.clone, 'revert', '--no-edit', 'HEAD');
    await e.settle(() => e.sync.attachmentOf('b.qmd')?.state === 'attached');
    expect(lastBatch(cap).relists).toEqual([{ path: 'b.qmd', docId: docIdOf(e, 'b.qmd') }]);
  });
});

describe('removals (decision AU)', () => {
  it('marks a path git removed, and the pointer batch carries the removal', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    git(e.clone, 'rm', '-q', 'b.qmd');
    git(e.clone, 'commit', '-q', '-m', 'rm b');
    await e.settle();
    await waitFor(() => e.sync.attachmentOf('b.qmd')?.state === 'removed', 'the removal');
    expect(e.sync.attachmentOf('a.qmd')!.state).toBe('attached');
  });
});

describe('createDoc builds from the disk text', () => {
  it('a Create arrival for a file whose buffer is open and dirty gives a document equal to the disk text, not the buffer', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch({ 'new.qmd': 'NEW\n' }));
    git(e.clone, 'switch', '-q', 'side');
    const p = abs(e, 'new.qmd');
    e.host.buffers.open(p, 'NEW\n');
    e.host.buffers.type(p, 'NEW typed, unsaved\n'); // before the quiet window ends
    await e.settle(() => 'new.qmd' in rows(e) && e.sync.attachmentOf('new.qmd') !== undefined);
    expect(e.sync.docText('new.qmd')).toBe('NEW\n');
    expect(await readDisk(e, 'new.qmd')).toBe('NEW\n');
  });
});

describe('the case-collision branch of enact', () => {
  it('advances the blob only and writes no registry entry; the next ordinary sync requests no decision', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch({ 'a.qmd': 'A side\n' }));
    const other = await e.other.register('A.qmd', 'f'.repeat(40), 'upper\n'); // a registry-only path that collides with a.qmd
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === other), 'registration');
    const entries = e.sync.registryView().entries.length;
    const before = e.sync.attachmentOf('a.qmd')!;
    git(e.clone, 'switch', '-q', 'side');
    await e.settle();
    const a = e.sync.attachmentOf('a.qmd')!;
    expect(a.blob).toBe(blobOf(e, 'a.qmd'));
    expect(a).toMatchObject({ gen: before.gen, state: before.state, doc: before.doc });
    expect(e.sync.registryView().entries.length).toBe(entries);
    expect((e.sync as unknown as { clone: { decisionRequests: string[] } }).clone.decisionRequests).toEqual([]);
  });
});
