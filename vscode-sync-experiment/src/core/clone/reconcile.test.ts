/**
 * GS-12c: `Reconciler` (the one serialized per-file reconcile and its core `mergeDisk`) over stub hosts: an in-memory
 * disk, real `Repo` handles, real `Attachments` and `RecordQueue` on a temp folder. The end-to-end cases of the bound
 * save and the stale-blob guard are in `reconcile-env.test.ts` (they need `makeCloneEnv` and real git).
 */
import { readFileSync } from 'node:fs';
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { next as A } from '@automerge/automerge/slim';
import { Repo, updateText, type DocHandle } from '@automerge/automerge-repo/slim';
import { baselineKey } from '@quarto/quarto-git-epochs/baseline';
import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import type { FileDoc } from '../create-folder';
import { sleep, tempDir } from '../test-support';
import { ensureWasm } from '../wasm';
import { Attachments, isOwnWrite, type AttachHost } from './attachments';
import { diskBaselineKey, docKeyAt } from './baseline';
import type { DiskContent } from './clone-sync';
import { Reconciler, type ReconcileHost } from './reconcile';
import { RecordQueue, readRecord } from './record';

const key = (s: string) => baselineKey(Buffer.from(s, 'utf8'), false);
const bkey = (b: Uint8Array) => baselineKey(b, true);
const textDisk = (text: string): DiskContent => ({ kind: 'text', text, key: text });
const binDisk = (bytes: Uint8Array): DiskContent => ({ kind: 'binary', bytes, key: bkey(bytes) });

let dir: string;
let repo: Repo;
let disk: Map<string, DiskContent>;
let records: RecordQueue;
let atts: Attachments;
let rec: Reconciler;
let gateClosed: boolean;
let bound: Set<string>;
let stale: Set<string>;
let requests: string[];
let rewritten: string[];
let hasBuffer: boolean;
let backstopResult: boolean;
let writeLog: string[];
let writeImpl: ((rel: string, doc: FileDoc) => Promise<void>) | null;
let readImpl: ((rel: string) => Promise<DiskContent | null>) | null;
let logs: string[];

const diskOf = (rel: string) => disk.get(rel);
const textOf = (rel: string) => (disk.get(rel) as { text: string }).text;
const mk = (text: string): DocHandle<FileDoc> => repo.create<FileDoc>({ text } as FileDoc);
const setText = (h: DocHandle<FileDoc>, t: string) => h.change((d) => updateText(d as never, ['text'], t));
const docText = (h: DocHandle<FileDoc>) => (h.doc() as { text: string }).text;

function build(writeHooks?: ConstructorParameters<typeof Attachments>[3]) {
  const attachHost: AttachHost = {
    sendMoved: () => {},
    untrack: () => {},
    track: () => {},
    handleOf: () => undefined,
    readDisk: async (rel) => disk.get(rel) ?? null,
    markBufferStale: () => {},
    noteDiskRewritten: () => {},
    hasBuffer: () => hasBuffer,
    isDeciding: () => false,
  };
  const host: ReconcileHost = {
    readDisk: (rel) => (readImpl ? readImpl(rel) : Promise.resolve(disk.get(rel) ?? null)),
    writeDoc: async (rel, doc) => {
      if (writeImpl) return writeImpl(rel, doc);
      writeLog.push(rel);
      const t = (doc as { text?: string }).text;
      disk.set(rel, t !== undefined ? textDisk(t) : binDisk((doc as { content: Uint8Array }).content));
    },
    isBound: (rel) => bound.has(rel),
    backstop: () => backstopResult,
    staleBlob: (rel) => stale.has(rel),
    requestDecision: (rel) => void requests.push(rel),
    noteDiskRewritten: (rel) => void rewritten.push(rel),
  };
  records = new RecordQueue(dir, () => ({ head: 'h', clean: false, files: atts.toRecord() }), () => {});
  atts = new Attachments(attachHost, records, host, writeHooks);
  rec = new Reconciler({ attachments: atts, host, gateClosed: () => gateClosed, log: (l) => void logs.push(l) });
}

/** Attach `text` to `rel` with the disk equal to it: a baseline at the document's heads. */
async function attached(rel: string, text: string): Promise<DocHandle<FileDoc>> {
  const h = mk(text);
  disk.set(rel, textDisk(text));
  await atts.attach(rel, h, { blob: 'b', gen: 1, write: false });
  return h;
}

beforeAll(ensureWasm);
beforeEach(async () => {
  dir = await tempDir('gs12c-rec-');
  repo = new Repo({});
  disk = new Map();
  gateClosed = false;
  bound = new Set();
  stale = new Set();
  requests = [];
  rewritten = [];
  hasBuffer = false;
  backstopResult = false;
  writeLog = [];
  writeImpl = null;
  readImpl = null;
  logs = [];
  build();
});
afterEach(async () => {
  await repo.shutdown().catch(() => {});
  await fs.rm(dir, { recursive: true, force: true });
});

describe('1. a remote edit survives a disk edit made against the baseline', () => {
  it('merges at the baseline heads, writes the merged text, and pairs the baseline with the written text', async () => {
    const h = await attached('a.qmd', 'hello world\n');
    setText(h, 'REMOTE hello world\n'); // reached the document after the baseline
    disk.set('a.qmd', textDisk('hello world\nlocal\n')); // the user's edit, against the baseline text
    const r = await rec.reconcile('a.qmd');
    expect(r.outcome).toBe('merged');
    expect(docText(h)).toBe('REMOTE hello world\nlocal\n');
    expect(textOf('a.qmd')).toBe('REMOTE hello world\nlocal\n');
    const a = atts.get('a.qmd')!;
    expect(a.baseline).toEqual({ key: key('REMOTE hello world\nlocal\n'), heads: h.heads() });
    expect(a.pending).toBeNull();
  });

  it('a remote edit alone (disk equals the baseline) is written to the disk', async () => {
    const h = await attached('a.qmd', 'A\n');
    setText(h, 'A\nremote\n');
    const r = await rec.reconcile('a.qmd');
    expect(r.outcome).toBe('unchanged');
    expect(textOf('a.qmd')).toBe('A\nremote\n');
    expect(atts.get('a.qmd')!.baseline?.key).toBe(key('A\nremote\n'));
  });
});

describe('2. the write order', () => {
  it('persists pending before writeDoc, then the baseline equals it with pending null; noteDiskRewritten once when no buffer', async () => {
    const h = await attached('a.qmd', 'A\n');
    setText(h, 'A\nremote\n');
    const expected = { key: key('A\nremote\n'), heads: [...h.heads()] };
    let seen: unknown;
    writeImpl = async (rel, doc) => {
      await records.flush();
      seen = (await readRecord(dir))?.files[rel]?.pending;
      disk.set(rel, textDisk((doc as { text: string }).text));
    };
    await rec.reconcile('a.qmd');
    expect(seen).toEqual(expected);
    expect(atts.get('a.qmd')!.baseline).toEqual({ key: expected.key, heads: h.heads() });
    expect(atts.get('a.qmd')!.pending).toBeNull();
    expect(rewritten).toEqual(['a.qmd']);
  });

  it('never calls noteDiskRewritten for a file with an open buffer', async () => {
    const h = await attached('a.qmd', 'A\n');
    hasBuffer = true;
    setText(h, 'A\nremote\n');
    await rec.reconcile('a.qmd');
    expect(rewritten).toEqual([]);
  });

  it('a writeDoc that throws clears pending, keeps the baseline, and the next pass sees the same difference', async () => {
    const h = await attached('a.qmd', 'A\n');
    const before = atts.get('a.qmd')!.baseline;
    setText(h, 'A\nremote\n');
    writeImpl = async () => {
      throw new Error('disk full');
    };
    await rec.reconcile('a.qmd');
    const a = atts.get('a.qmd')!;
    expect(a.pending).toBeNull();
    expect(a.baseline).toEqual(before);
    expect((await readRecord(dir))?.files['a.qmd']?.pending).toBeNull();
    expect(logs.some((l) => l.includes('disk full'))).toBe(true);
    writeImpl = null;
    await rec.reconcile('a.qmd');
    expect(textOf('a.qmd')).toBe('A\nremote\n');
  });

  it('write hooks sit outside the try: a hook that never resolves leaves pending persisted and writeDoc uncalled', async () => {
    build({ beforeDiskWrite: () => new Promise<void>(() => {}) });
    const h = await attached('a.qmd', 'A\n');
    setText(h, 'A\nremote\n');
    void rec.reconcile('a.qmd'); // never resolves: the process was killed inside the hook
    await sleep(100);
    await records.flush();
    expect((await readRecord(dir))?.files['a.qmd']?.pending).toEqual({ key: key('A\nremote\n'), heads: [...h.heads()] });
    expect(writeLog).toEqual([]);
  });

  it('a throwing hook does not clear pending either', async () => {
    build({
      beforeDiskWrite: async () => {
        throw new Error('hook');
      },
    });
    const h = await attached('a.qmd', 'A\n');
    setText(h, 'A\nremote\n');
    await rec.reconcile('a.qmd');
    expect(atts.get('a.qmd')!.pending).not.toBeNull();
    expect(writeLog).toEqual([]);
  });
});

describe('3. skipped-equal', () => {
  it('a disk equal to the document advances the baseline with no write; a second pass makes no record write', async () => {
    const h = await attached('a.qmd', 'abc\n');
    setText(h, 'abcX\n');
    disk.set('a.qmd', textDisk('abcX\n')); // the remote edit is already on the disk
    const r = await rec.reconcile('a.qmd');
    expect(r.outcome).toBe('skipped-equal');
    expect(writeLog).toEqual([]);
    expect(atts.get('a.qmd')!.baseline).toEqual({ key: key('abcX\n'), heads: h.heads() });
    expect(docText(h)).toBe('abcX\n'); // not doubled to abcXX
    await records.flush();
    const n = records.writes;
    await rec.reconcile('a.qmd');
    await records.flush();
    expect(records.writes).toBe(n);
  });
});

describe('4. raw comparison (decision W)', () => {
  it('a CRLF-only edit reaches the document as text, while the keys of the CRLF and LF text are equal', async () => {
    const h = await attached('a.qmd', 'a\nb\n');
    disk.set('a.qmd', textDisk('a\r\nb\r\n'));
    const r = await rec.reconcile('a.qmd');
    expect(r.outcome).toBe('merged');
    expect(docText(h)).toBe('a\r\nb\r\n');
    expect(diskBaselineKey(textDisk('a\r\nb\r\n'))).toBe(diskBaselineKey(textDisk('a\nb\n')));
  });
});

describe('5. a binary document', () => {
  it('is replaced wholesale at the baseline heads, and an unchanged disk returns unchanged by key', async () => {
    const bytes = new Uint8Array([1, 2, 3]);
    const h = repo.create<FileDoc>({ content: bytes, mimeType: 'image/png', hash: bkey(bytes) } as FileDoc);
    disk.set('i.png', binDisk(bytes));
    await atts.attach('i.png', h, { blob: 'b', gen: 1, write: false });
    expect(atts.get('i.png')!.baseline?.key).toBe(bkey(bytes));
    const same = await rec.mergeDisk('i.png');
    expect(same.outcome).toBe('skipped-equal');
    const changes = A.getAllChanges(h.doc() as never).length;

    const next = new Uint8Array([9, 9, 9]);
    disk.set('i.png', binDisk(next));
    const r = await rec.mergeDisk('i.png');
    expect(r.outcome).toBe('merged');
    expect([...(h.doc() as { content: Uint8Array }).content]).toEqual([9, 9, 9]);
    expect(atts.get('i.png')!.baseline?.key).toBe(bkey(next));
    expect(A.getAllChanges(h.doc() as never).length).toBe(changes + 1);

    // a disk with the baseline's bytes, with the document moved on: nothing to merge
    const h2 = repo.create<FileDoc>({ content: bytes, mimeType: 'image/png', hash: bkey(bytes) } as FileDoc);
    disk.set('j.png', binDisk(bytes));
    await atts.attach('j.png', h2, { blob: 'b', gen: 1, write: false });
    h2.change((d) => void ((d as { content: Uint8Array }).content = new Uint8Array([4])));
    const n = A.getAllChanges(h2.doc() as never).length;
    const u = await rec.mergeDisk('j.png');
    expect(u.outcome).toBe('unchanged');
    expect(A.getAllChanges(h2.doc() as never).length).toBe(n);
  });
});

describe('6. no baseline', () => {
  async function noBaseline() {
    const h = mk('doc\n');
    disk.set('a.qmd', textDisk('disk\n'));
    await atts.attach('a.qmd', h, { blob: 'b', gen: 1, write: false });
    expect(atts.get('a.qmd')!.baseline).toBeNull();
    return h;
  }
  it('an ordinary reconcile merges at the current state with a warning', async () => {
    const h = await noBaseline();
    const r = await rec.reconcile('a.qmd');
    expect(r.outcome).toBe('merged-at-current');
    expect(docText(h)).toBe('disk\n');
    expect(logs.some((l) => /no baseline/i.test(l))).toBe(true);
    expect(atts.get('a.qmd')!.baseline?.key).toBe(key('disk\n'));
  });
  it('mergeDisk with the defaults and an ungated reconcile never merge without a baseline', async () => {
    const h = await noBaseline();
    expect((await rec.mergeDisk('a.qmd')).outcome).toBe('no-baseline');
    expect((await rec.reconcile('a.qmd', { ungated: true })).outcome).toBe('no-baseline');
    expect(docText(h)).toBe('doc\n');
    expect(atts.get('a.qmd')!.baseline).toBeNull();
  });
  it("mergeDisk with noBaseline: 'merge-at-current' merges", async () => {
    const h = await noBaseline();
    expect((await rec.mergeDisk('a.qmd', { noBaseline: 'merge-at-current' })).outcome).toBe('merged-at-current');
    expect(docText(h)).toBe('disk\n');
  });
  it('a reconcile that returns before step 1 is inapplicable (bound, detached, absent disk)', async () => {
    await attached('a.qmd', 'A\n');
    bound.add('a.qmd');
    expect((await rec.reconcile('a.qmd')).outcome).toBe('inapplicable');
    bound.clear();
    disk.delete('a.qmd');
    expect((await rec.reconcile('a.qmd')).outcome).toBe('inapplicable');
    expect((await rec.reconcile('nope.qmd')).outcome).toBe('inapplicable');
    await atts.detach('a.qmd');
    expect((await rec.reconcile('a.qmd')).outcome).toBe('inapplicable');
  });
});

describe('7. serialization and coalescing', () => {
  it('ten triggers during a held pass give one rerun, never two passes at once; other files run concurrently', async () => {
    const h = await attached('a.qmd', 'A\n');
    await attached('b.qmd', 'B\n');
    let active = 0;
    let maxActive = 0;
    let reads = 0;
    let release!: () => void;
    const hold = new Promise<void>((r) => (release = r));
    readImpl = async (rel) => {
      if (rel === 'a.qmd') {
        reads++;
        active++;
        maxActive = Math.max(maxActive, active);
        if (reads === 1) await hold;
        active--;
      }
      return disk.get(rel) ?? null;
    };
    disk.set('a.qmd', textDisk('A\nedit\n'));
    const first = rec.reconcile('a.qmd');
    const more = Array.from({ length: 9 }, () => rec.reconcile('a.qmd'));
    // another file is not blocked by the held pass
    disk.set('b.qmd', textDisk('B\nedit\n'));
    expect((await rec.reconcile('b.qmd')).outcome).toBe('merged');
    release();
    await Promise.all([first, ...more]);
    expect(reads).toBe(2); // the held pass and exactly one rerun
    expect(maxActive).toBe(1);
    expect(docText(h)).toBe('A\nedit\n');
  });
});

describe('8. deferred', () => {
  it('a closed gate reads nothing and defers; drainDeferred runs the pass after the reopen', async () => {
    const h = await attached('a.qmd', 'A\n');
    let reads = 0;
    readImpl = async (rel) => {
      reads++;
      return disk.get(rel) ?? null;
    };
    disk.set('a.qmd', textDisk('A\nedit\n'));
    gateClosed = true;
    expect((await rec.reconcile('a.qmd')).outcome).toBe('inapplicable');
    expect(reads).toBe(0);
    expect([...rec.deferred]).toEqual(['a.qmd']);
    gateClosed = false;
    await rec.drainDeferred();
    expect(rec.deferred.size).toBe(0);
    expect(docText(h)).toBe('A\nedit\n');
  });
  it('a gate that closes during the read re-checks and defers; an ungated pass runs with the gate closed', async () => {
    const h = await attached('a.qmd', 'A\n');
    disk.set('a.qmd', textDisk('A\nedit\n'));
    readImpl = async (rel) => {
      gateClosed = true;
      return disk.get(rel) ?? null;
    };
    await rec.reconcile('a.qmd');
    expect([...rec.deferred]).toEqual(['a.qmd']);
    expect(docText(h)).toBe('A\n');
    readImpl = null;
    const r = await rec.reconcile('a.qmd', { ungated: true });
    expect(r.outcome).toBe('merged');
    expect(docText(h)).toBe('A\nedit\n');
  });
});

describe('9. message', () => {
  const changesOf = (h: DocHandle<FileDoc>) => A.getAllChanges(h.doc() as never).map((c) => A.decodeChange(c));
  it('leaves the message and a time on the change, also when changeAt merges at the baseline heads', async () => {
    const h = await attached('a.qmd', 'A\n');
    setText(h, 'REMOTE A\n');
    disk.set('a.qmd', textDisk('A\nlocal\n'));
    const r = await rec.mergeDisk('a.qmd', { message: 'git:discarded', noBaseline: 'skip' });
    expect(r.outcome).toBe('merged');
    const last = changesOf(h).filter((c) => c.message === 'git:discarded');
    expect(last).toHaveLength(1);
    expect(last[0]!.time).toBeGreaterThan(0);
    expect(docText(h)).toBe('REMOTE A\nlocal\n');
  });
  it('a call with no message leaves none', async () => {
    const h = await attached('a.qmd', 'A\n');
    disk.set('a.qmd', textDisk('A\nlocal\n'));
    await rec.mergeDisk('a.qmd');
    expect(changesOf(h).some((c) => c.message)).toBe(false);
  });
  it('mergeDisk never runs the backstop with the defaults; a disk equal to the baseline text is unchanged; a real difference is merged', async () => {
    const h = await attached('a.qmd', 'A\n');
    backstopResult = true;
    disk.set('a.qmd', textDisk('A\nlocal\n'));
    expect((await rec.mergeDisk('a.qmd')).outcome).toBe('merged'); // backstop is off by default
    const base = JSON.stringify(atts.get('a.qmd')!.baseline!.heads);
    // changeAt no-op: the disk equals the text at the baseline's heads while the document moved on
    setText(h, 'A\nlocal\nremote\n');
    disk.set('a.qmd', textDisk('A\nlocal\n'));
    expect((await rec.mergeDisk('a.qmd')).outcome).toBe('unchanged');
    expect(JSON.stringify(atts.get('a.qmd')!.baseline!.heads)).toBe(base);
  });
  it('an ordinary reconcile asks the backstop and stops when it requested a decision', async () => {
    await attached('a.qmd', 'A\n');
    backstopResult = true;
    disk.set('a.qmd', textDisk('A\nlocal\n'));
    expect((await rec.reconcile('a.qmd')).outcome).toBe('backstop');
  });
});

describe('10. own write derived, nothing remembered', () => {
  it('isOwnWrite is true for the baseline key and the pending key only', async () => {
    const h = await attached('a.qmd', 'A\n');
    const a = atts.get('a.qmd')!;
    expect(isOwnWrite(a, key('A\n'))).toBe(true);
    expect(isOwnWrite(a, key('other\n'))).toBe(false);
    a.pending = { key: key('P\n'), heads: h.heads() };
    expect(isOwnWrite(a, key('P\n'))).toBe(true);
    expect(isOwnWrite({ ...a, baseline: null, pending: null }, key('A\n'))).toBe(false);
  });
});

describe('12. the stale-blob guard (unit)', () => {
  it('runs after step 1 (an equal disk pairs and returns, no request) and before the merge', async () => {
    const h = await attached('a.qmd', 'A\n');
    stale.add('a.qmd');
    setText(h, 'A2\n');
    disk.set('a.qmd', textDisk('A2\n'));
    expect((await rec.reconcile('a.qmd')).outcome).toBe('skipped-equal');
    expect(requests).toEqual([]);
    disk.set('a.qmd', textDisk('A2\ngit\n'));
    expect((await rec.reconcile('a.qmd')).outcome).toBe('inapplicable');
    expect(requests).toEqual(['a.qmd']);
    expect(docText(h)).toBe('A2\n');
    expect(textOf('a.qmd')).toBe('A2\ngit\n');
    // mergeDisk has no guard
    expect((await rec.mergeDisk('a.qmd')).outcome).toBe('merged');
  });
});

describe('13. the write-time re-check (decision BO)', () => {
  async function held() {
    const h = await attached('a.qmd', 'A\n');
    setText(h, 'A\nremote\n');
    return h;
  }
  it('(a) a gate that closes between the intent and the write drops pending, defers, and writes once after the reopen', async () => {
    let once = true;
    build({
      beforeDiskWrite: async () => {
        if (once) gateClosed = true;
        once = false;
      },
    });
    await held();
    await rec.reconcile('a.qmd');
    expect(atts.get('a.qmd')!.pending).toBeNull();
    expect((await readRecord(dir))?.files['a.qmd']?.pending).toBeNull();
    expect([...rec.deferred]).toEqual(['a.qmd']);
    expect(writeLog).toEqual([]);
    gateClosed = false;
    await rec.drainDeferred();
    expect(writeLog).toEqual(['a.qmd']);
    expect(textOf('a.qmd')).toBe('A\nremote\n');
  });
  it('(b) a disk that changed after the first read drops pending and defers; the next pass merges it at the baseline', async () => {
    let once = true;
    build({
      beforeDiskWrite: async () => {
        if (once) disk.set('a.qmd', textDisk('A\nuser\n'));
        once = false;
      },
    });
    const h = await held();
    await rec.reconcile('a.qmd');
    expect(atts.get('a.qmd')!.pending).toBeNull();
    expect([...rec.deferred]).toEqual(['a.qmd']);
    expect(writeLog).toEqual([]);
    await rec.drainDeferred();
    expect(docText(h)).toContain('remote');
    expect(docText(h)).toContain('user');
    expect(textOf('a.qmd')).toBe(docText(h));
  });
  it('(c) an ungated pass with the gate closed still writes', async () => {
    build({
      beforeDiskWrite: async () => {
        gateClosed = true;
      },
    });
    await held();
    await rec.reconcile('a.qmd', { ungated: true });
    expect(writeLog).toEqual(['a.qmd']);
  });
});

describe('14. attach(write: true) uses the one intent write', () => {
  it('records pending, then writeDoc, then the baseline, and attachments.ts has one intent-write implementation', async () => {
    const h = mk('W\n');
    let seen: unknown;
    writeImpl = async (rel, doc) => {
      await records.flush();
      seen = (await readRecord(dir))?.files[rel]?.pending;
      disk.set(rel, textDisk((doc as { text: string }).text));
    };
    await atts.attach('w.qmd', h, { blob: 'b', gen: 1, write: true });
    expect(seen).toEqual({ key: key('W\n'), heads: [...h.heads()] });
    expect(atts.get('w.qmd')!.baseline?.key).toBe(key('W\n'));
    expect(atts.get('w.qmd')!.pending).toBeNull();
    const src = readFileSync(path.join(__dirname, 'attachments.ts'), 'utf8');
    expect(src.match(/this\.writer\.writeDoc\(/g)).toHaveLength(1);
    expect(docKeyAt(h, h.heads())).toBe(key('W\n'));
  });
});
