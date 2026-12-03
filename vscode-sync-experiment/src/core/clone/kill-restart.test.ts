/**
 * GS-12d tests 5, 7, 8, and 10: process kills at each point of the intent write and of a user's edit, restarted on the
 * same folder through `ProjectSync` with real git and a real hub (`makeCloneEnv`). A kill inside a hook is a hook that
 * never resolves followed by `env.kill()`: the abandoned engine stays suspended and `abort()` persists nothing.
 */
import * as fs from 'node:fs/promises';
import { updateText } from '@automerge/automerge-repo/slim';
import { baselineKey } from '@quarto/quarto-git-epochs/baseline';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest';
import { findDoc } from '../repo';
import { sleep, startHub, waitFor } from '../test-support';
import type { TextDoc } from '../text-binding';
import { ensureWasm } from '../wasm';
import type { WriteHooks } from './attachments';
import { abs, editDisk, makeCloneEnv, readDisk, type CloneEnv } from './clone-harness';
import { cleanupGitTempDirs } from './git-fixtures';
import { readRecord } from './record';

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
const never = () => new Promise<void>(() => {});

/** Hooks switchable per test; `ran` resolves once the hook has been entered. */
function hooks() {
  const h: { before?: () => Promise<void>; after?: () => Promise<void> } = {};
  const writeHooks: WriteHooks = {
    beforeDiskWrite: () => (h.before ? h.before() : Promise.resolve()),
    afterDiskWrite: () => (h.after ? h.after() : Promise.resolve()),
  };
  const stopAt = (which: 'before' | 'after') => {
    let signal!: () => void;
    const ran = new Promise<void>((r) => (signal = r));
    h[which] = () => (signal(), never());
    return ran;
  };
  return { h, writeHooks, stopAt };
}

async function env(files: Record<string, string>, writeHooks: WriteHooks) {
  const e = await makeCloneEnv(hub, files, { options: { clone: { writeHooks } } });
  envs.push(e);
  return e;
}
const docId = (e: CloneEnv, rel: string) => e.sync.cloneState()!.attached[rel]!;
const att = (e: CloneEnv, rel: string) => e.sync.attachmentOf(rel)!;

describe('5. kills, each restarting without doubling or losing text', () => {
  it('(a) between the intent and the write: pending is dropped and the text is written once', async () => {
    const { h, writeHooks, stopAt } = hooks();
    const e = await env({ 'a.qmd': 'abc\n' }, writeHooks);
    const ran = stopAt('before');
    await e.other.edit(docId(e, 'a.qmd'), 'abcX\n');
    await ran;
    const rec = await readRecord(e.clone);
    expect(rec!.files['a.qmd']!.pending?.key).toBe(key('abcX\n'));
    expect(await readDisk(e, 'a.qmd')).toBe('abc\n');
    await e.flushStore();
    h.before = undefined;
    await e.kill();
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'abcX\n', 'the restart to write the text');
    expect(e.sync.docText('a.qmd')).toBe('abcX\n');
    expect(att(e, 'a.qmd').pending).toBeNull();
    expect(att(e, 'a.qmd').baseline?.key).toBe(key('abcX\n'));
    expect(att(e, 'a.qmd').diskRewritten).toBe(true); // test 7: the startup reconcile wrote it with no buffer open
  });

  it('(b) between the write and the commit: the restart adopts pending and skips the merge', async () => {
    const { h, writeHooks, stopAt } = hooks();
    const e = await env({ 'a.qmd': 'abc\n' }, writeHooks);
    const ran = stopAt('after');
    await e.other.edit(docId(e, 'a.qmd'), 'abcX\n');
    await ran;
    expect(await readDisk(e, 'a.qmd')).toBe('abcX\n');
    await e.flushStore();
    h.after = undefined;
    await e.kill();
    await sleep(300);
    expect(e.sync.docText('a.qmd')).toBe('abcX\n'); // not 'abcXX\n'
    expect(await readDisk(e, 'a.qmd')).toBe('abcX\n');
    expect(att(e, 'a.qmd').baseline?.key).toBe(key('abcX\n'));
  });

  it("(c) between a user's disk edit and its reconcile: the edit merges once", async () => {
    const { writeHooks } = hooks();
    const e = await env({ 'a.qmd': 'abc\n' }, writeHooks);
    await fs.writeFile(abs(e, 'a.qmd'), 'abc\nedit\n'); // no watcher event: the process died before it reconciled
    await e.flushStore();
    await e.kill();
    await waitFor(() => e.sync.docText('a.qmd') === 'abc\nedit\n', 'the edit to merge');
    await sleep(200);
    expect(e.sync.docText('a.qmd')).toBe('abc\nedit\n');
    expect(await readDisk(e, 'a.qmd')).toBe('abc\nedit\n');
  });

  it('(d) a disk equal to neither key: pending is dropped and the disk text merges once with the remote edit', async () => {
    const { h, writeHooks, stopAt } = hooks();
    const e = await env({ 'a.qmd': 'abc\n' }, writeHooks);
    const ran = stopAt('before');
    // a character-level edit, so the disk edit made against the baseline can merge with it
    const oh = await findDoc<TextDoc>(e.other.repo, docId(e, 'a.qmd'));
    oh.change((d) => updateText(d as never, ['text'], 'REMOTE abc\n'));
    await e.other.flush();
    await ran;
    await fs.writeFile(abs(e, 'a.qmd'), 'abc\nzzz\n');
    await e.flushStore();
    h.before = undefined;
    await e.kill();
    await waitFor(() => e.sync.docText('a.qmd') === 'REMOTE abc\nzzz\n', 'both edits in the document');
    await sleep(200);
    expect(e.sync.docText('a.qmd')).toBe('REMOTE abc\nzzz\n');
    expect(att(e, 'a.qmd').pending).toBeNull();
  });

  it('(e) the kill beats the store: the baseline is null after the restart and no text is lost or doubled', async () => {
    const { h, writeHooks, stopAt } = hooks();
    const e = await env({ 'a.qmd': 'abc\n' }, writeHooks);
    await e.flushStore();
    e.dropStoreWrites();
    const ran = stopAt('after');
    await e.other.edit(docId(e, 'a.qmd'), 'abcX\n');
    await ran;
    h.after = undefined;
    await e.kill();
    // the server delivers the change again
    await waitFor(() => e.sync.docText('a.qmd') === 'abcX\n', 'the document text');
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'abcX\n', 'the disk');
    await sleep(300);
    expect(e.sync.docText('a.qmd')).toBe('abcX\n');
    expect(await readDisk(e, 'a.qmd')).toBe('abcX\n');
  });
});

describe('8. the clean flag', () => {
  /** "abc" with a merged disk edit "abcX", then the disk written back to "abc" while the extension is down. */
  async function reverted() {
    const { writeHooks } = hooks();
    const e = await env({ 'a.qmd': 'abc\n' }, writeHooks);
    await editDisk(e, 'a.qmd', 'abc\nX\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'abc\nX\n' && att(e, 'a.qmd').baseline?.key === key('abc\nX\n'), 'the edit to merge');
    await e.flushStore();
    return e;
  }

  it('a clean record marks nothing suspect: the revert to the commit is row 2 (GS-16), the file detaches and the document keeps the edit', async () => {
    const e = await reverted();
    await e.sync.dispose();
    await fs.writeFile(abs(e, 'a.qmd'), 'abc\n');
    await e.restart();
    expect(att(e, 'a.qmd').suspect).toBe(false);
    expect(e.sync.cloneState()!.lastRows['a.qmd']).toBe(2);
    expect(e.sync.cloneState()!.detached).toEqual(['a.qmd']);
    expect(e.sync.docText('a.qmd')).toBe('abc\nX\n');
  });

  it('a kill marks every restored attachment suspect: the look-back keeps the document and rewrites the disk', async () => {
    const e = await reverted();
    e.sync.abort();
    await fs.writeFile(abs(e, 'a.qmd'), 'abc\n');
    await e.kill();
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'abc\nX\n', 'the document written back');
    expect(e.sync.docText('a.qmd')).toBe('abc\nX\n');
  });

  it('a kill between the flush and the flag leaves clean: false', async () => {
    const { writeHooks } = hooks();
    const e = await env({ 'a.qmd': 'abc\n' }, writeHooks);
    await e.restart(); // the record now says clean: true from dispose, then false again from the new start
    const release = e.holdStoreWrites();
    await e.other.edit(docId(e, 'a.qmd'), 'abcX\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'abcX\n', 'the edit');
    const disposing = e.sync.dispose();
    await sleep(100);
    e.sync.abort();
    release();
    await disposing;
    expect((await readRecord(e.clone))!.clean).toBe(false);
  });
});

describe('10. restore tracks the handle through the host', () => {
  it('a restored file has its document listener and an open buffer binds to the restored handle', async () => {
    const { writeHooks } = hooks();
    const e = await env({ 'a.qmd': 'abc\n' }, writeHooks);
    await e.restart();
    await e.other.edit(docId(e, 'a.qmd'), 'abc\nremote\n');
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'abc\nremote\n', 'the remote edit to reach the disk');
    const a = abs(e, 'a.qmd');
    e.host.buffers.open(a, 'abc\nremote\n');
    await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
  });
});
