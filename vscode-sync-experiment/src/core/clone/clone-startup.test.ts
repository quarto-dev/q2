/**
 * GS-16: the startup restores the attachments from the version 2 record, then runs the one decision against it.
 * Real git, a real hub, fakes for the editor (`makeCloneEnv`).
 */
import * as fs from 'node:fs/promises';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { sleep, startHub, waitFor } from '../test-support';
import { ensureWasm } from '../wasm';
import { abs, git, makeCloneEnv, readDisk, type CloneEnv, type EnvOptions } from './clone-harness';
import { Attachments } from './attachments';
import { CloneSync } from './clone-sync';
import { CloneGate } from './gate';
import { cleanupGitTempDirs, commitAll } from './git-fixtures';
import { readRecord, writeRecord } from './record';

let hub: TestHub;
const envs: CloneEnv[] = [];
beforeAll(async () => {
  await ensureWasm();
  hub = await startHub();
});
afterAll(() => hub.stop());
afterEach(async () => {
  vi.restoreAllMocks();
  for (const e of envs.splice(0)) await e.stop();
  cleanupGitTempDirs();
});
async function env(files: Record<string, string>, o: EnvOptions = {}) {
  const e = await makeCloneEnv(hub, files, o);
  envs.push(e);
  return e;
}
const rows = (e: CloneEnv) => e.sync.cloneState()!.lastRows;
const att = (e: CloneEnv, rel: string) => e.sync.attachmentOf(rel)!;
const record = async (e: CloneEnv) => (await readRecord(e.clone))!;
const blobAt = (e: CloneEnv, rel: string) => git(e.clone, 'rev-parse', `HEAD:${rel}`);

describe('no record', () => {
  it('as the owner: a dirty file is row 6 (a document from the disk, the disk untouched), a clean file is row 5', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' }, { owner: true, noStart: true });
    await fs.writeFile(abs(e, 'a.qmd'), 'A uncommitted\n');
    await e.sync.start();
    expect(rows(e)).toMatchObject({ 'a.qmd': 6, 'b.qmd': 5 });
    expect(e.sync.docText('a.qmd')).toBe('A uncommitted\n');
    expect(await readDisk(e, 'a.qmd')).toBe('A uncommitted\n');
    expect(e.sync.docText('b.qmd')).toBe('B\n');
  });

  it('as a clone peer: a dirty file takes the row 6 action (detach and ask, the disk untouched)', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' }, { noStart: true });
    await fs.writeFile(abs(e, 'a.qmd'), 'A uncommitted\n');
    await e.sync.start();
    expect(rows(e)).toMatchObject({ 'a.qmd': 6, 'b.qmd': 5 });
    expect(e.sync.cloneState()!.detached).toEqual(['a.qmd']);
    expect(await readDisk(e, 'a.qmd')).toBe('A uncommitted\n');
    const rec = await record(e);
    expect(rec.files['a.qmd']).toMatchObject({ state: 'detached', blob: blobAt(e, 'a.qmd') });
  });

  it.each([
    ['a version 1 record', JSON.stringify({ version: 1, head: 'x', blobs: {}, detached: [] })],
    ['a corrupt record', '{ not json'],
  ])('%s reads as no record', async (_n, body) => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' }, { noStart: true });
    await fs.mkdir(abs(e, '.quarto-hub'), { recursive: true });
    await fs.writeFile(abs(e, '.quarto-hub/git-epochs.json'), body);
    await fs.writeFile(abs(e, 'a.qmd'), 'A uncommitted\n');
    await e.sync.start();
    expect(rows(e)).toMatchObject({ 'a.qmd': 6, 'b.qmd': 5 });
    expect(await readDisk(e, 'a.qmd')).toBe('A uncommitted\n');
    expect((await record(e)).files['b.qmd']).toBeTruthy();
  });
});

describe('the record', () => {
  it('holds each file’s doc, blob, gen, state, and baseline, and a restart reads them back', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    await e.sync.dispose();
    const before = await record(e);
    expect(before.clean).toBe(true);
    for (const rel of ['a.qmd', 'b.qmd']) {
      expect(before.files[rel]).toMatchObject({ state: 'attached', blob: blobAt(e, rel), pending: null });
      expect(before.files[rel]!.doc).toBeTruthy();
      expect(before.files[rel]!.baseline).toBeTruthy();
    }
    await e.restart();
    expect(att(e, 'a.qmd')).toMatchObject({ doc: before.files['a.qmd']!.doc, suspect: false });
    expect(att(e, 'a.qmd').baseline!.key).toBe(before.files['a.qmd']!.baseline!.key);
    expect(rows(e)).toEqual({ 'a.qmd': '-', 'b.qmd': '-' });
  });

  it('a baseline whose heads are missing from the history is dropped for that file only', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    const restored: Record<string, boolean> = {};
    const orig = Attachments.prototype.restore;
    vi.spyOn(Attachments.prototype, 'restore').mockImplementation(async function (this: Attachments, rel, ...rest) {
      await orig.call(this, rel, ...rest);
      restored[rel] = this.get(rel)!.baseline !== null;
    });
    await e.restart(async () => {
      const rec = await record(e);
      rec.files['a.qmd']!.baseline = { key: rec.files['a.qmd']!.baseline!.key, heads: ['2SNwpsFtVPtbvCXLpzWdfKYtiYuF'] };
      await writeRecord(e.clone, rec);
    });
    expect(restored).toEqual({ 'a.qmd': false, 'b.qmd': true });
  });

  it('writes clean: false at the start with every old entry unchanged', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    await e.sync.dispose();
    const before = await record(e);
    await e.restart();
    const after = await record(e);
    expect(after.clean).toBe(false);
    expect(after.files).toEqual(before.files);
  });

  it('restores a detached entry with no document (decision BQ) without a load, and keeps it', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    await e.restart(async () => {
      const rec = await record(e);
      rec.files['a.qmd'] = { doc: null, blob: blobAt(e, 'a.qmd'), gen: null, state: 'detached', baseline: null, pending: null };
      await writeRecord(e.clone, rec);
    });
    expect(att(e, 'a.qmd')).toMatchObject({ doc: null, state: 'detached' });
    expect((att(e, 'a.qmd') as { handle?: unknown }).handle).toBeUndefined();
    expect(rows(e)['a.qmd']).toBe('-');
    expect(e.host.notifier.messages).toEqual([]);
    expect((await record(e)).files['a.qmd']).toMatchObject({ doc: null, state: 'detached' });
  });

  it('a start over 20 files writes the record a small constant number of times', async () => {
    const files: Record<string, string> = {};
    for (let i = 0; i < 20; i++) files[`f${i}.qmd`] = `F${i}\n`;
    const e = await env(files, { noStart: true });
    await e.sync.start();
    const clone = (e.sync as unknown as { clone: CloneSync }).clone;
    expect(clone.recordWrites()).toBeLessThanOrEqual(6);
    expect(Object.keys((await record(e)).files)).toHaveLength(20);
  });
});

describe('the order', () => {
  it('loads every recorded document, decides once, then starts the gate', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    await e.sync.dispose();
    const calls: string[] = [];
    const wrap = (proto: object, name: string, tag: string) => {
      const orig = (proto as Record<string, (...a: unknown[]) => unknown>)[name]!;
      (vi.spyOn(proto as Record<string, never>, name as never) as unknown as { mockImplementation(f: unknown): void }).mockImplementation(function (this: unknown, ...a: unknown[]) {
        calls.push(tag);
        return orig.apply(this, a);
      });
    };
    wrap(CloneSync.prototype, 'loadCanonical', 'load');
    wrap(CloneSync.prototype, 'decide', 'decide');
    wrap(CloneSync.prototype, 'reconcile', 'reconcile');
    wrap(CloneGate.prototype, 'start', 'gate');
    await e.restart();
    expect(calls.filter((c) => c === 'decide')).toHaveLength(1);
    const d = calls.indexOf('decide');
    expect(calls.slice(0, d).filter((c) => c === 'load')).toHaveLength(2);
    expect(calls.indexOf('gate')).toBeGreaterThan(d);
    for (let i = 0; i < calls.length; i++) if (calls[i] === 'reconcile') expect(i).toBeLessThan(calls.indexOf('gate'));
  });
});

describe('offline git', () => {
  it('an offline reset --hard with an unchanged HEAD is row 2: the file detaches and the document keeps the live edit', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const doc = e.sync.cloneState()!.attached['a.qmd']!;
    await e.other.edit(doc, 'A live\n');
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'A live\n', 'live edit on disk');
    await e.sync.dispose();
    git(e.clone, 'reset', '-q', '--hard');
    await e.restart();
    expect(rows(e)['a.qmd']).toBe(2);
    expect(e.sync.cloneState()!.detached).toEqual(['a.qmd']);
    expect(e.sync.docText('a.qmd')).toBe('A live\n');
  });

  it('an offline commit with the reflog intact is row 3: relabeled, the same document, the record holds the new blob', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const doc = e.sync.cloneState()!.attached['a.qmd']!;
    await e.sync.dispose();
    await fs.writeFile(abs(e, 'a.qmd'), 'A offline\n');
    commitAll(e.clone, 'offline');
    await e.restart();
    expect(rows(e)['a.qmd']).toBe(3);
    expect(e.sync.cloneState()!.attached['a.qmd']).toBe(doc);
    expect((await record(e)).files['a.qmd']!.blob).toBe(blobAt(e, 'a.qmd'));
    await waitFor(() => e.sync.docText('a.qmd') === 'A offline\n', 'the document follows the disk');
  });

  it('an offline commit whose reflog is gone is row 5 (no reflog evidence, so no relabel)', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const doc = e.sync.cloneState()!.attached['a.qmd']!;
    await e.sync.dispose();
    await fs.writeFile(abs(e, 'a.qmd'), 'A offline\n');
    commitAll(e.clone, 'offline');
    await fs.writeFile(abs(e, '.git/logs/HEAD'), '');
    await e.restart();
    expect(rows(e)['a.qmd']).toBe(5);
    expect(e.sync.cloneState()!.attached['a.qmd']).not.toBe(doc);
  });
});

describe('a dirty buffer at startup', () => {
  it('a detached file’s restored buffer is inert from birth and is not refilled', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const a = abs(e, 'a.qmd');
    e.host.buffers.open(a, 'A\n');
    await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
    e.host.buffers.type(a, 'A typed\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'A typed\n', 'typing in the doc');
    await e.restart(async () => {
      const rec = await record(e);
      rec.files['a.qmd']!.state = 'detached';
      rec.files['a.qmd']!.baseline = null;
      await writeRecord(e.clone, rec);
    });
    await sleep(200);
    expect(e.host.buffers.getText(a)).toBe('A typed\n');
    expect(e.host.buffers.isDirty(a)).toBe(true);
    expect(e.sync.attachmentOf('a.qmd')!.state).toBe('detached');
  });
});
