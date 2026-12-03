/**
 * GS-12c test 16 (decision BB): the write cost of the version 2 record, measured, with a budget. If this fails the
 * budget, stop: the append-only journal is a design change, not something to improvise.
 */
import * as fs from 'node:fs/promises';
import { Repo, type DocHandle } from '@automerge/automerge-repo/slim';
import type { RecordEntry, RecordV2 } from '@quarto/quarto-git-epochs';
import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import type { FileDoc } from '../create-folder';
import { tempDir } from '../test-support';
import { ensureWasm } from '../wasm';
import { Attachments, type AttachHost } from './attachments';
import { RecordQueue, writeRecord } from './record';

const hex = (n: number, seed: number): string => {
  let s = '';
  for (let i = 0; s.length < n; i++) s += ((seed + i) * 2654435761 >>> 0).toString(16).padStart(8, '0');
  return s.slice(0, n);
};
const b58 = (seed: number) => hex(44, seed).replace(/[0OIl]/g, 'x'); // a realistic head length
function bigRecord(n: number): RecordV2 {
  const files: Record<string, RecordEntry> = {};
  for (let i = 0; i < n; i++) {
    files[`docs/section-${i % 97}/file-${i}.qmd`] = {
      doc: b58(i * 3),
      blob: hex(40, i * 5),
      gen: 1,
      state: 'attached',
      baseline: { key: `sha256:${hex(64, i * 7)}`, heads: [b58(i * 11)] as never },
      pending: i === 0 ? { key: `sha256:${hex(64, 9)}`, heads: [b58(13)] as never } : null,
    };
  }
  return { version: 2, head: hex(40, 1), clean: false, files } as RecordV2;
}

let dir: string;
beforeAll(ensureWasm);
beforeEach(async () => (dir = await tempDir('gs12c-cost-')));
afterEach(() => fs.rm(dir, { recursive: true, force: true }));

const sequence = async <T>(n: number, f: () => Promise<T>): Promise<T[]> => {
  const out: T[] = [];
  for (let i = 0; i < n; i++) out.push(await f());
  return out;
};

const ms = async (f: () => Promise<void>): Promise<number> => {
  const t = performance.now();
  await f();
  return performance.now() - t;
};

describe('the record write cost', () => {
  it('one write at N = 1,000 and N = 15,000', async () => {
    const small = bigRecord(1000);
    const large = bigRecord(15000);
    const t1 = await ms(() => writeRecord(dir, small));
    // the best of three: the budget is the cost of the write, not the scheduler noise of a loaded parallel suite
    const t15 = Math.min(...(await sequence(3, () => ms(() => writeRecord(dir, large)))));
    console.log(`record cost: one write at 1,000 files ${t1.toFixed(0)} ms; at 15,000 files ${t15.toFixed(0)} ms`);
    expect(t15).toBeLessThan(250);
  });

  it('200 files reconciled at once at N = 15,000 (two record requests each, coalesced by the queue)', async () => {
    const rec = bigRecord(15000);
    const q = new RecordQueue(dir, () => rec, () => {});
    const t = await ms(async () => {
      await Promise.all(
        Array.from({ length: 200 }, async (_, i) => {
          const e = Object.values(rec.files)[i]!;
          e.pending = { key: `sha256:${hex(64, i)}`, heads: [b58(i)] as never };
          await q.request();
          e.pending = null;
          await q.request();
        }),
      );
    });
    console.log(`record cost: 200 concurrent reconciles at 15,000 files ${t.toFixed(0)} ms (${q.writes} writes)`);
    expect(t).toBeLessThan(5000);
  });

  it('the startup loop: 1,000 attaches with deferPersist then one flush, and the await-each worst case', async () => {
    const repo = new Repo({});
    try {
      const host: AttachHost = {
        sendMoved: () => {},
        untrack: () => {},
        track: () => {},
        handleOf: () => undefined,
        readDisk: async () => null,
        markBufferStale: () => {},
        noteDiskRewritten: () => {},
        hasBuffer: () => false,
        isDeciding: () => false,
      };
      const run = async (deferred: boolean): Promise<number> => {
        let atts!: Attachments;
        const records = new RecordQueue(dir, () => ({ head: 'h', clean: false, files: atts.toRecord() }), () => {});
        atts = new Attachments(host, records, { writeDoc: async () => {}, noteDiskRewritten: () => {} });
        const handles: DocHandle<FileDoc>[] = Array.from({ length: 1000 }, (_, i) => repo.create<FileDoc>({ text: `f${i}\n` } as FileDoc));
        return ms(async () => {
          for (let i = 0; i < 1000; i++) await atts.attach(`f${i}.qmd`, handles[i]!, { blob: hex(40, i), gen: 1, write: false, deferPersist: deferred });
          await records.flush();
        });
      };
      const coalesced = await run(true);
      const each = await run(false);
      console.log(`record cost: 1,000-file startup loop coalesced ${coalesced.toFixed(0)} ms; await-each worst case ${each.toFixed(0)} ms`);
      expect(coalesced).toBeLessThan(5000);
      expect(each).toBeLessThan(15000);
    } finally {
      await repo.shutdown().catch(() => {});
    }
  });
});
