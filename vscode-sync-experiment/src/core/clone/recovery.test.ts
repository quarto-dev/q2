/**
 * GS-12d tests 1 to 4, 6, and 9: `resolvePending`, `recentHeads`, the look-back inside `reconcile` (suspect files, plain
 * reconcile only), the 50-change bound, `restore` with an unusable baseline, and when `suspect` clears. Unit level over
 * `Reconciler`, `Attachments`, and real `Repo` handles; the kill-and-restart cases are in `kill-restart.test.ts`.
 */
import * as fs from 'node:fs/promises';
import { next as A } from '@automerge/automerge';
import { decodeHeads, Repo, updateText, type DocHandle } from '@automerge/automerge-repo/slim';
import { baselineKey } from '@quarto/quarto-git-epochs/baseline';
import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import type { FileDoc } from '../create-folder';
import { tempDir } from '../test-support';
import { ensureWasm } from '../wasm';
import { Attachments, type AttachHost, type Pair } from './attachments';
import type { DiskContent } from './clone-sync';
import { lookBack, recentHeads, resolvePending } from './recovery';
import { Reconciler, type ReconcileHost } from './reconcile';
import { RecordQueue } from './record';

const key = (s: string) => baselineKey(Buffer.from(s, 'utf8'), false);
const textDisk = (text: string): DiskContent => ({ kind: 'text', text, key: text });

let dir: string;
let repo: Repo;
let disk: Map<string, DiskContent>;
let records: RecordQueue;
let atts: Attachments;
let rec: Reconciler;
let logs: string[];

const textOf = (rel: string) => (disk.get(rel) as { text: string }).text;
const mk = (text: string): DocHandle<FileDoc> => repo.create<FileDoc>({ text } as FileDoc);
const setText = (h: DocHandle<FileDoc>, t: string) => h.change((d) => updateText(d as never, ['text'], t));
const docText = (h: DocHandle<FileDoc>) => (h.doc() as { text: string }).text;

function build() {
  const attachHost: AttachHost = {
    sendMoved: () => {},
    untrack: () => {},
    track: () => {},
    handleOf: () => undefined,
    readDisk: async (rel) => disk.get(rel) ?? null,
    markBufferStale: () => {},
    noteDiskRewritten: () => {},
    hasBuffer: () => false,
    isDeciding: () => false,
  };
  const host: ReconcileHost = {
    readDisk: (rel) => Promise.resolve(disk.get(rel) ?? null),
    writeDoc: async (rel, doc) => void disk.set(rel, textDisk((doc as { text: string }).text)),
    isBound: () => false,
    backstop: () => false,
    staleBlob: () => false,
    requestDecision: () => {},
    noteDiskRewritten: () => {},
  };
  records = new RecordQueue(dir, () => ({ head: 'h', clean: false, files: atts.toRecord() }), () => {});
  atts = new Attachments(attachHost, records, host);
  rec = new Reconciler({ attachments: atts, host, gateClosed: () => false, log: (l) => void logs.push(l) });
}

async function attached(rel: string, text: string): Promise<DocHandle<FileDoc>> {
  const h = mk(text);
  disk.set(rel, textDisk(text));
  await atts.attach(rel, h, { blob: 'b', gen: 1, write: false });
  return h;
}

beforeAll(ensureWasm);
beforeEach(async () => {
  dir = await tempDir('gs12d-');
  repo = new Repo({});
  disk = new Map();
  logs = [];
  build();
});
afterEach(async () => {
  await repo.shutdown().catch(() => {});
  await fs.rm(dir, { recursive: true, force: true });
});

const pair = (k: string, h = ['x'] as never): Pair => ({ key: k, heads: h });

describe('1. resolvePending: the restart table', () => {
  const base = pair('B');
  const pend = pair('P');
  it('disk equals pending and usable: the write landed', () => {
    expect(resolvePending({ baseline: base, pending: pend }, 'P', () => true)).toEqual({ baseline: pend, suspect: false });
  });
  it('disk equals pending but not usable: no usable baseline, suspect (decision BJ)', () => {
    expect(resolvePending({ baseline: base, pending: pend }, 'P', () => false)).toEqual({ baseline: null, suspect: true });
  });
  it('disk equals the baseline: the write never happened', () => {
    expect(resolvePending({ baseline: base, pending: pend }, 'B', () => true)).toEqual({ baseline: base, suspect: false });
  });
  it('disk equals neither: drop pending, keep the baseline, suspect', () => {
    expect(resolvePending({ baseline: base, pending: pend }, 'Z', () => true)).toEqual({ baseline: base, suspect: true });
  });
  it('an absent disk: drop pending, keep the baseline, suspect', () => {
    expect(resolvePending({ baseline: base, pending: pend }, null, () => true)).toEqual({ baseline: base, suspect: true });
  });
  it('no pending: the baseline unchanged', () => {
    expect(resolvePending({ baseline: base, pending: null }, 'anything', () => false)).toEqual({ baseline: base, suspect: false });
  });
});

describe('2. recentHeads', () => {
  it('equals the heads of a replay of each prefix, with concurrent branches; the first entry is the current heads', () => {
    const h = mk('abc');
    const h0 = h.heads();
    setText(h, 'abcX');
    h.changeAt(h0, (d) => updateText(d as never, ['text'], 'Yabc')); // a concurrent branch
    setText(h, h.doc()!['text' as never] + '!');
    const all = A.getAllChanges(h.doc() as never);
    const states = recentHeads(h, 1000);
    expect(states[0]).toEqual(h.heads());
    expect(states).toHaveLength(all.length);
    for (let i = 0; i < all.length; i++) {
      const replay = A.applyChanges(A.init(), all.slice(0, all.length - i))[0];
      expect([...decodeHeads(states[i]!)].sort()).toEqual([...A.getHeads(replay)].sort());
    }
  });
  it('n larger than the history returns the whole history; n smaller returns n + 1 states', () => {
    const h = mk('a');
    for (let i = 0; i < 5; i++) setText(h, `a${i}`);
    const total = recentHeads(h, 1000).length;
    expect(recentHeads(h, 3)).toHaveLength(4);
    expect(recentHeads(h, total + 10)).toHaveLength(total);
  });
  it('lookBack finds the first matching state, and null when none', () => {
    const h = mk('abc');
    setText(h, 'abcX');
    const o = { limit: 50, budgetMs: 2000, log: () => {} };
    expect(lookBack(h, textDisk('abc'), o)).not.toBeNull();
    expect(lookBack(h, textDisk('nope'), o)).toBeNull();
  });
});

/** A document "abc" whose disk edit "abcX" was merged (a clean run), then the disk is written back to "abc". */
async function revertedScenario() {
  const h = await attached('a.qmd', 'abc');
  disk.set('a.qmd', textDisk('abcX'));
  expect((await rec.reconcile('a.qmd')).outcome).toBe('merged');
  expect(docText(h)).toBe('abcX');
  disk.set('a.qmd', textDisk('abc')); // an owner's `git stash`
  return h;
}

describe('3. the look-back runs only for a suspect file, and only for a plain reconcile', () => {
  it('steady state: the revert merges at the baseline as a deletion (regression P2)', async () => {
    const h = await revertedScenario();
    await rec.reconcile('a.qmd');
    expect(docText(h)).toBe('abc');
    expect(textOf('a.qmd')).toBe('abc');
  });

  it('suspect: the look-back matches the earlier state, merges nothing, and step 6 writes the document back; suspect then clears', async () => {
    const h = await revertedScenario();
    atts.get('a.qmd')!.suspect = true;
    await rec.reconcile('a.qmd');
    expect(docText(h)).toBe('abcX');
    expect(textOf('a.qmd')).toBe('abcX');
    expect(atts.get('a.qmd')!.suspect).toBe(false);
    // a second revert in the same run is a deletion
    disk.set('a.qmd', textDisk('abc'));
    await rec.reconcile('a.qmd');
    expect(docText(h)).toBe('abc');
  });

  it('3b. a mergeDisk with a message skips the look-back and leaves suspect set', async () => {
    const h = await revertedScenario();
    atts.get('a.qmd')!.suspect = true;
    const r = await rec.mergeDisk('a.qmd', { message: 'discard' });
    expect(r.outcome).toBe('merged');
    expect(docText(h)).toBe('abc');
    expect(atts.get('a.qmd')!.suspect).toBe(true);
    const changes = A.getChangesMetaSince(h.doc() as never, []);
    expect(changes[changes.length - 1]!.message).toBe('discard');
    await rec.reconcile('a.qmd'); // the document and the disk both say "abc": no stale write
    expect(textOf('a.qmd')).toBe('abc');
    expect(docText(h)).toBe('abc');
    expect(atts.get('a.qmd')!.suspect).toBe(false);
  });
});

describe('4. the look-back bound is 50 changes', () => {
  async function stack() {
    const h = await attached('a.qmd', 't0');
    for (let i = 1; i <= 60; i++) setText(h, `t${i}`);
    atts.get('a.qmd')!.suspect = true;
    return h;
  }
  it('an earlier state 50 changes back is found', async () => {
    const h = await stack();
    disk.set('a.qmd', textDisk('t10')); // 60 - 50
    const r = await rec.reconcile('a.qmd');
    expect(r.outcome).not.toBe('merged');
    expect(docText(h)).toBe('t60');
  });
  it('one at 51 is not: the disk merges at the baseline', async () => {
    const h = await stack();
    disk.set('a.qmd', textDisk('t9'));
    const r = await rec.reconcile('a.qmd');
    expect(r.outcome).toBe('merged');
    expect(docText(h)).not.toBe('t60');
  });
});

describe('6. restore with a baseline whose heads are in no document', () => {
  it('the baseline is null after restore', async () => {
    const h = mk('abc');
    const other = mk('zzz');
    disk.set('a.qmd', textDisk('abc'));
    await atts.restore(
      'a.qmd',
      { doc: h.documentId, blob: 'b', gen: 1, state: 'attached', baseline: { key: key('abc'), heads: other.heads() }, pending: null },
      h,
      { diskKey: key('abc'), clean: true },
    );
    expect(atts.get('a.qmd')!.baseline).toBeNull();
    expect(atts.get('a.qmd')!.handle).toBe(h);
  });
});

describe('9. when suspect clears', () => {
  it('restore sets it from clean; a plain reconcile clears it; a decision-called mergeDisk does not; attach and detach clear it', async () => {
    const h = mk('abc');
    disk.set('a.qmd', textDisk('abc'));
    const entry = { doc: h.documentId, blob: 'b', gen: 1, state: 'attached' as const, baseline: { key: key('abc'), heads: h.heads() }, pending: null };
    await atts.restore('a.qmd', entry, h, { diskKey: key('abc'), clean: true });
    expect(atts.get('a.qmd')!.suspect).toBe(false);
    await atts.restore('a.qmd', entry, h, { diskKey: key('abc'), clean: false });
    expect(atts.get('a.qmd')!.suspect).toBe(true);
    await rec.mergeDisk('a.qmd');
    expect(atts.get('a.qmd')!.suspect).toBe(true);
    await rec.reconcile('a.qmd');
    expect(atts.get('a.qmd')!.suspect).toBe(false);
    atts.get('a.qmd')!.suspect = true;
    await atts.detach('a.qmd');
    expect(atts.get('a.qmd')!.suspect).toBe(false);
    atts.get('a.qmd')!.suspect = true;
    await atts.attach('a.qmd', h, { blob: 'b', gen: 1, write: false });
    expect(atts.get('a.qmd')!.suspect).toBe(false);
  });
});
