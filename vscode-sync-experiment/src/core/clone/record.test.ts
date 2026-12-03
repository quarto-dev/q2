import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// `rename` goes through this hook so a test can make it fail like Windows does; unset, it is the real one.
const hook = vi.hoisted(() => ({ rename: null as null | ((from: string, to: string) => Promise<void>) }));
vi.mock('node:fs/promises', async (importOriginal) => {
  const real = await importOriginal<typeof import('node:fs/promises')>();
  return { ...real, rename: (from: string, to: string) => (hook.rename ?? real.rename)(from, to) };
});
import { tempDir } from '../test-support';
import { RECORD_FILE, RecordQueue, readRecord, removeRecord, writeRecord } from './record';

let dir: string;
beforeEach(async () => {
  dir = await tempDir('ge10-rec-');
});
afterEach(() => fs.rm(dir, { recursive: true, force: true }));

describe('the persisted record (spec 9)', () => {
  it('round-trips version 2: clean, head, and files with UrlHeads, pending, and state', async () => {
    expect(await readRecord(dir)).toBeNull();
    const files = {
      'z.qmd': { doc: 'd1', blob: 'b1', gen: 2, state: 'attached' as const, baseline: { key: 'k', heads: ['h1'] }, pending: { key: 'k2', heads: ['h2'] } },
      'a.qmd': { doc: null, blob: 'b2', gen: null, state: 'detached' as const, baseline: null, pending: null },
    };
    await writeRecord(dir, { clean: false, head: 'h1', files });
    const r = await readRecord(dir);
    expect(r).toEqual({ version: 2, clean: false, head: 'h1', files });
    expect(Object.keys(r!.files)).toEqual(['a.qmd', 'z.qmd']);
    await writeRecord(dir, { clean: true, head: 'h2', files: {} });
    expect(await readRecord(dir)).toMatchObject({ clean: true, head: 'h2' });
    expect((await fs.readdir(path.join(dir, '.quarto-hub'))).filter((n) => n.endsWith('.tmp'))).toEqual([]);
  });

  it('treats a corrupt, version 1, or foreign-version file as no record, drops corrupt entries, and remove clears it', async () => {
    const f = path.join(dir, '.quarto-hub', RECORD_FILE);
    await fs.mkdir(path.join(dir, '.quarto-hub'));
    await fs.writeFile(f, '{not json');
    expect(await readRecord(dir)).toBeNull();
    await fs.writeFile(f, JSON.stringify({ version: 1, head: 'x', blobs: {}, detached: [] }));
    expect(await readRecord(dir)).toBeNull();
    await fs.writeFile(f, JSON.stringify({ version: 9, clean: true, head: 'x', files: {} }));
    expect(await readRecord(dir)).toBeNull();
    const good = { doc: 'd', blob: 'b', gen: 1, state: 'attached', baseline: null, pending: null };
    await fs.writeFile(
      f,
      JSON.stringify({
        version: 2,
        clean: true,
        head: 'x',
        files: { 'ok.qmd': good, 'nodoc.qmd': { ...good, doc: undefined }, 'attached-null.qmd': { ...good, doc: null }, 'det.qmd': { ...good, doc: null, state: 'detached' } },
      }),
    );
    expect(Object.keys((await readRecord(dir))!.files).sort()).toEqual(['det.qmd', 'ok.qmd']);
    await writeRecord(dir, { clean: false, head: 'h', files: {} });
    await removeRecord(dir);
    expect(await readRecord(dir)).toBeNull();
  });

  it('retries a rename refused with EPERM (a Windows watcher or scanner holding the target), then succeeds', async () => {
    const real = await vi.importActual<typeof import('node:fs/promises')>('node:fs/promises');
    let calls = 0;
    hook.rename = async (from, to) => {
      if (++calls <= 2) throw Object.assign(new Error('operation not permitted'), { code: 'EPERM' });
      return real.rename(from, to);
    };
    try {
      await writeRecord(dir, { clean: false, head: 'h3', files: {} });
    } finally {
      hook.rename = null;
    }
    expect(calls).toBe(3);
    expect((await readRecord(dir))?.head).toBe('h3');
    expect((await fs.readdir(path.join(dir, '.quarto-hub'))).filter((n) => n.endsWith('.tmp'))).toEqual([]);
  });

  it('gives up after repeated EPERM, leaves no temp file, and keeps the old record', async () => {
    await writeRecord(dir, { clean: false, head: 'old', files: {} });
    hook.rename = async () => {
      throw Object.assign(new Error('busy'), { code: 'EBUSY' });
    };
    try {
      await expect(writeRecord(dir, { clean: false, head: 'new', files: {} })).rejects.toMatchObject({ code: 'EBUSY' });
    } finally {
      hook.rename = null;
    }
    expect((await readRecord(dir))?.head).toBe('old');
    expect((await fs.readdir(path.join(dir, '.quarto-hub'))).filter((n) => n.endsWith('.tmp'))).toEqual([]);
  });
});

describe('RecordQueue', () => {
  const snap = (head: () => string) => () => ({ clean: false, head: head(), files: {} });

  it('leaves the later state on disk even when the first write is slow, and request() waits for a write that includes its state', async () => {
    const real = await vi.importActual<typeof import('node:fs/promises')>('node:fs/promises');
    let state = 'first';
    const q = new RecordQueue(dir, snap(() => state), () => {});
    let n = 0;
    hook.rename = async (from, to) => {
      if (n++ === 0) await new Promise((r) => setTimeout(r, 80));
      return real.rename(from, to);
    };
    try {
      const p1 = q.request();
      state = 'second';
      const p2 = q.request();
      await p2;
      expect((await readRecord(dir))?.head).toBe('second');
      await p1;
      expect((await readRecord(dir))?.head).toBe('second');
    } finally {
      hook.rename = null;
    }
  });

  it('coalesces requests that arrive while a write runs, and a null snapshot writes nothing', async () => {
    const q = new RecordQueue(dir, snap(() => 'h'), () => {});
    await Promise.all([q.request(), q.request(), q.request()]);
    expect(q.writes).toBeLessThanOrEqual(2);
    const none = new RecordQueue(dir, () => null, () => {});
    await none.request();
    expect(none.writes).toBe(0);
  });

  it('after kill() request() writes nothing', async () => {
    const q = new RecordQueue(dir, snap(() => 'h'), () => {});
    q.kill();
    await q.request();
    await q.flush();
    expect(q.writes).toBe(0);
    expect(await readRecord(dir)).toBeNull();
  });
});
