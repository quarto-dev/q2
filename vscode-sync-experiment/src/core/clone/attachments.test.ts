/**
 * GS-12a tests 1 to 5 and 14: the `Attachments` store over a stub host (an in-memory disk), real `Repo` handles, and a
 * `RecordQueue` over a temp directory.
 */
import * as fs from 'node:fs/promises';
import { Repo, type DocHandle } from '@automerge/automerge-repo/slim';
import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { baselineKey } from '@quarto/quarto-git-epochs/baseline';
import type { FileDoc } from '../create-folder';
import { tempDir } from '../test-support';
import { ensureWasm } from '../wasm';
import { Attachments, type AttachHost } from './attachments';
import { docKeyAt, docTextAt, usableBaseline } from './baseline';
import type { DiskContent } from './clone-sync';
import { RecordQueue, readRecord } from './record';

const key = (s: string) => baselineKey(Buffer.from(s, 'utf8'), false);

let dir: string;
let repo: Repo;
let disk: Map<string, string>;
let calls: string[];
let records: RecordQueue;
let atts: Attachments;
let writerSawRecord: (() => Promise<void>) | null;
let hasBuffer = false;

beforeAll(ensureWasm);
beforeEach(async () => {
  dir = await tempDir('gs12a-att-');
  repo = new Repo({});
  disk = new Map();
  calls = [];
  hasBuffer = false;
  writerSawRecord = null;
  const host: AttachHost = {
    sendMoved: (rel) => void calls.push(`moved:${rel}`),
    untrack: (rel) => void calls.push(`untrack:${rel}`),
    track: (rel) => void calls.push(`track:${rel}`),
    handleOf: () => undefined,
    readDisk: async (rel): Promise<DiskContent | null> => {
      const t = disk.get(rel);
      return t === undefined ? null : { kind: 'text', text: t, key: t };
    },
    markBufferStale: () => void calls.push('stale'),
    noteDiskRewritten: () => void calls.push('rewritten'),
    hasBuffer: () => hasBuffer,
    isDeciding: () => false,
  };
  records = new RecordQueue(dir, () => ({ head: 'h', clean: false, files: atts.toRecord() }), () => {});
  atts = new Attachments(host, records, {
    writeDoc: async (rel, doc) => {
      await writerSawRecord?.();
      disk.set(rel, (doc as { text: string }).text);
    },
    noteDiskRewritten: () => void calls.push('writer-rewritten'),
  });
});
afterEach(async () => {
  await repo.shutdown().catch(() => {});
  await fs.rm(dir, { recursive: true, force: true });
});

const mk = (text: string): DocHandle<FileDoc> => repo.create<FileDoc>({ text } as FileDoc);

describe('attach (tests 1 to 3)', () => {
  it('write:false pairs a disk that equals the document and leaves baseline null for a differing disk', async () => {
    const h = mk('A\n');
    disk.set('a.qmd', 'A\n');
    await atts.attach('a.qmd', h, { blob: 'b1', gen: 1, write: false });
    const a = atts.get('a.qmd')!;
    expect(a.baseline).toEqual({ key: key('A\n'), heads: h.heads() });
    expect(a.pending).toBeNull();
    expect(a).toMatchObject({ doc: h.documentId, blob: 'b1', gen: 1, state: 'attached', noticed: false });

    const h2 = mk('B\n');
    disk.set('b.qmd', 'different\n');
    await atts.attach('b.qmd', h2, { blob: 'b2', gen: 1, write: false });
    expect(atts.get('b.qmd')!.baseline).toBeNull();
  });

  it('write:true persists pending before the write, then the baseline is the written key and pending is null', async () => {
    const h = mk('W\n');
    let seen: unknown;
    writerSawRecord = async () => {
      seen = (await readRecord(dir))?.files['w.qmd']?.pending;
    };
    await atts.attach('w.qmd', h, { blob: 'b', gen: 2, write: true });
    expect(seen).toEqual({ key: key('W\n'), heads: [...h.heads()] });
    expect(disk.get('w.qmd')).toBe('W\n');
    const a = atts.get('w.qmd')!;
    expect(a.baseline?.key).toBe(key('W\n'));
    expect(a.pending).toBeNull();
    expect(calls).toContain('rewritten'); // no buffer: the disk was rewritten
  });

  it('over an existing attachment replaces it whole', async () => {
    const h1 = mk('one\n');
    disk.set('a.qmd', 'one\n');
    await atts.attach('a.qmd', h1, { blob: 'b1', gen: 1, write: false });
    atts.get('a.qmd')!.noticed = true;
    const h2 = mk('two\n');
    await atts.attach('a.qmd', h2, { blob: 'b2', gen: 5, write: false });
    const a = atts.get('a.qmd')!;
    expect(a).toMatchObject({ doc: h2.documentId, blob: 'b2', gen: 5, baseline: null, pending: null, noticed: false });
    expect(a.handle).toBe(h2);
  });
});

describe('mutators and setBaseline (test 4)', () => {
  it('detach, relabeled, and markRemoved change only the named fields and persist each time', async () => {
    const h = mk('A\n');
    disk.set('a.qmd', 'A\n');
    await atts.attach('a.qmd', h, { blob: 'b1', gen: 1, write: false });
    await atts.relabeled('a.qmd', 'b2', 3);
    expect(atts.get('a.qmd')).toMatchObject({ blob: 'b2', gen: 3, state: 'attached' });
    expect(atts.get('a.qmd')!.baseline).not.toBeNull();
    expect((await readRecord(dir))!.files['a.qmd']).toMatchObject({ blob: 'b2', gen: 3 });
    await atts.detach('a.qmd');
    expect(atts.get('a.qmd')).toMatchObject({ state: 'detached', gen: null, baseline: null, blob: 'b2' });
    expect((await readRecord(dir))!.files['a.qmd']).toMatchObject({ state: 'detached', gen: null, baseline: null });
    await atts.markRemoved('a.qmd');
    expect((await readRecord(dir))!.files['a.qmd']!.state).toBe('removed');
  });

  it('setBaseline refuses heads that are not in the history, and the key matches at current and older heads', async () => {
    const h = mk('A\n');
    disk.set('a.qmd', 'A\n');
    await atts.attach('a.qmd', h, { blob: 'b', gen: 1, write: false });
    await expect(atts.setBaseline('a.qmd', key('A\n'), ['2'.repeat(64)] as never)).rejects.toThrow();
    const old = h.heads();
    h.change((d) => void ((d as { text: string }).text = 'A2\n'));
    expect(docKeyAt(h, h.heads())).toBe(key('A2\n'));
    expect(docKeyAt(h, old)).toBe(key('A\n'));
    expect(docTextAt(h, old)).toBe('A\n');
    await atts.setBaseline('a.qmd', key('A2\n'), h.heads(), 'A2\n');
    expect(atts.get('a.qmd')!.baseline?.key).toBe(key('A2\n'));
    await expect(atts.setBaseline('a.qmd', key('wrong'), h.heads())).rejects.toThrow();
  });

  it('setBaseline is a no-op (no record write) when key and heads equal the baseline and pending is null', async () => {
    const h = mk('A\n');
    disk.set('a.qmd', 'A\n');
    await atts.attach('a.qmd', h, { blob: 'b', gen: 1, write: false });
    await records.flush();
    const n = records.writes;
    await atts.setBaseline('a.qmd', key('A\n'), h.heads());
    await records.flush();
    expect(records.writes).toBe(n);
  });
});

describe('usableBaseline (test 5)', () => {
  it('is false for unknown heads or a key that the text at the heads does not hash to, true after setBaseline', async () => {
    const h = mk('A\n');
    disk.set('a.qmd', 'A\n');
    await atts.attach('a.qmd', h, { blob: 'b', gen: 1, write: false });
    const a = atts.get('a.qmd')!;
    expect(usableBaseline(a)).toBe(true);
    expect(usableBaseline({ ...a, baseline: { key: a.baseline!.key, heads: ['3'.repeat(64)] as never } })).toBe(false);
    expect(usableBaseline({ ...a, baseline: { key: key('other'), heads: a.baseline!.heads } })).toBe(false);
    h.change((d) => void ((d as { text: string }).text = 'A2\n'));
    expect(usableBaseline(a)).toBe(true); // the old heads are still in the history
    await atts.setBaseline('a.qmd', key('A2\n'), h.heads());
    expect(usableBaseline(a)).toBe(true);
  });

  it('keys CRLF and LF text alike, and keys a text file that contains a NUL as text', () => {
    expect(baselineKey(Buffer.from('a\r\nb\r\n'), false)).toBe(baselineKey(Buffer.from('a\nb\n'), false));
    expect(baselineKey(Buffer.from('a\0b\r\n'), false)).toBe(baselineKey(Buffer.from('a\0b\n'), false));
  });
});

describe('detachNoDoc (test 14, decision BQ)', () => {
  it('records a file with nothing to attach to, persists doc: null, and a later attach replaces it', async () => {
    await atts.detachNoDoc('n.qmd', 'blobN');
    const a = atts.get('n.qmd')!;
    expect(a).toMatchObject({ doc: null, state: 'detached', blob: 'blobN', gen: null, baseline: null, pending: null });
    expect(a.handle).toBeUndefined();
    expect(calls.some((c) => c.startsWith('track') || c.startsWith('untrack') || c.startsWith('moved'))).toBe(false);
    await records.flush();
    expect((await readRecord(dir))!.files['n.qmd']).toMatchObject({ doc: null, state: 'detached', blob: 'blobN' });
    expect(atts.toRecord()['n.qmd']!.doc).toBeNull();

    const h = mk('X\n');
    disk.set('n.qmd', 'X\n');
    await atts.attach('n.qmd', h, { blob: 'blobN', gen: 1, write: false });
    expect(atts.get('n.qmd')).toMatchObject({ doc: h.documentId, state: 'attached' });
  });

  it('over an existing attached entry replaces it whole', async () => {
    const h = mk('A\n');
    disk.set('a.qmd', 'A\n');
    await atts.attach('a.qmd', h, { blob: 'b1', gen: 4, write: false });
    await atts.detachNoDoc('a.qmd', 'b9');
    expect(atts.get('a.qmd')).toMatchObject({ doc: null, blob: 'b9', gen: null, baseline: null });
    expect(atts.get('a.qmd')!.handle).toBeUndefined();
  });
});
