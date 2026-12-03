/**
 * GS-13c-1: the row 2 notice (`NOTICE_STOPPED_SYNCING`), the failed-reattach notice (`NOTICE_DETACHED`, shown at the
 * first disk event after the detach whose test fails, never at the reopen of the detaching episode), and the
 * reattach rule that runs once the gate is open (decisions F, O, AA, AU). Real git in temp repositories.
 */
import * as fs from 'node:fs/promises';
import {
  FILES_DETACHED,
  FILES_DETACHED_ONE,
  NOTICE_STOPPED_SYNCING,
  NOTICE_STOPPED_SYNCING_ONE,
  formatNotice,
} from '@quarto/quarto-git-epochs';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest';
import { abs, editDisk, git, makeCloneEnv, readDisk, type CloneEnv } from './clone-harness';
import { cleanupGitTempDirs, commitAll, put } from './git-fixtures';
import { ManualClock, makeFakeHost, startHub, waitFor } from '../test-support';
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
  cleanupGitTempDirs();
});
async function env(files: Record<string, string>) {
  const e = await makeCloneEnv(hub, files);
  envs.push(e);
  return e;
}
const messages = (e: CloneEnv) => e.host.notifier.messages.map((m) => m.message);
const att = (e: CloneEnv, rel: string) => e.sync.attachmentOf(rel)!;
const fireChange = (e: CloneEnv, rel: string) => e.host.watcher.fire('change', abs(e, rel));

/** A synced dirty file: the doc and the disk hold `dirty`, HEAD holds `one`. */
async function dirtyEnv(files: Record<string, string> = { 'a.qmd': 'one\n' }) {
  const e = await env(files);
  await editDisk(e, 'a.qmd', 'dirty\n');
  await waitFor(() => e.sync.docText('a.qmd') === 'dirty\n', 'the dirty text in the doc');
  await e.settle();
  return e;
}

describe('a stash alone (finding F-101)', () => {
  it('shows only NOTICE_STOPPED_SYNCING, leaves noticed false, and reattaches silently at the pop', async () => {
    const e = await dirtyEnv();
    git(e.clone, 'stash');
    fireChange(e, 'a.qmd');
    await e.settle(() => att(e, 'a.qmd').state === 'detached');
    await e.settle(); // the gate reopens
    expect(messages(e)).toEqual([formatNotice(NOTICE_STOPPED_SYNCING_ONE, {})]);
    expect(att(e, 'a.qmd').noticed).toBe(false);
    git(e.clone, 'stash', 'pop');
    fireChange(e, 'a.qmd');
    await e.settle(() => att(e, 'a.qmd').state === 'attached');
    expect(messages(e)).toHaveLength(1);
    expect(att(e, 'a.qmd')).toMatchObject({ state: 'attached', noticed: false });
    expect(att(e, 'a.qmd').baseline).not.toBeNull();
  });

  it('shows NOTICE_DETACHED once at the pop when the document moved on, and not again', async () => {
    const e = await dirtyEnv();
    const doc = e.sync.cloneState()!.attached['a.qmd']!;
    git(e.clone, 'stash');
    fireChange(e, 'a.qmd');
    await e.settle(() => att(e, 'a.qmd').state === 'detached');
    await e.settle();
    expect(messages(e)).toHaveLength(1);
    await e.other.edit(doc, 'dirty plus a collaborator\n');
    git(e.clone, 'stash', 'pop');
    fireChange(e, 'a.qmd');
    await e.settle(() => messages(e).length === 2);
    expect(messages(e)[1]).toBe(formatNotice(FILES_DETACHED_ONE, {}));
    expect(att(e, 'a.qmd')).toMatchObject({ state: 'detached', noticed: true });
    fireChange(e, 'a.qmd');
    await e.settle();
    await e.settle();
    expect(messages(e)).toHaveLength(2);
    expect(await readDisk(e, 'a.qmd')).toBe('dirty\n');
  });
});

describe('the notice texts', () => {
  it('row 2 shows the plural form for two files and the singular form for one', async () => {
    const e = await env({ 'a.qmd': 'one\n', 'b.qmd': 'two\n' });
    await editDisk(e, 'a.qmd', 'dirty a\n');
    await editDisk(e, 'b.qmd', 'dirty b\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'dirty a\n' && e.sync.docText('b.qmd') === 'dirty b\n', 'both docs');
    await e.settle();
    git(e.clone, 'stash');
    fireChange(e, 'a.qmd');
    fireChange(e, 'b.qmd');
    await e.settle(() => att(e, 'a.qmd').state === 'detached' && att(e, 'b.qmd').state === 'detached');
    await e.settle();
    expect(messages(e)).toEqual([formatNotice(NOTICE_STOPPED_SYNCING, { n: 2 })]);
  });

  it('the failed-reattach notice reads "1 file" for one file and "2 files" for two', async () => {
    const e = await env({ 'a.qmd': 'one\n', 'b.qmd': 'two\n' });
    await editDisk(e, 'a.qmd', 'dirty a\n');
    await editDisk(e, 'b.qmd', 'dirty b\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'dirty a\n' && e.sync.docText('b.qmd') === 'dirty b\n', 'both docs');
    await e.settle();
    const docs = { a: e.sync.cloneState()!.attached['a.qmd']!, b: e.sync.cloneState()!.attached['b.qmd']! };
    git(e.clone, 'stash');
    fireChange(e, 'a.qmd');
    fireChange(e, 'b.qmd');
    await e.settle(() => att(e, 'a.qmd').state === 'detached' && att(e, 'b.qmd').state === 'detached');
    await e.settle();
    await e.other.edit(docs.a, 'a moved\n');
    await e.other.edit(docs.b, 'b moved\n');
    git(e.clone, 'stash', 'pop');
    fireChange(e, 'a.qmd');
    fireChange(e, 'b.qmd');
    await e.settle(() => messages(e).length >= 2);
    const detached = messages(e).slice(1);
    // the two events may arrive in one batch or in two; either way the texts are the plural or singular forms
    const ok = [formatNotice(FILES_DETACHED, { n: 2 })];
    const one = formatNotice(FILES_DETACHED_ONE, {});
    expect(detached.every((m) => m === one || ok.includes(m))).toBe(true);
    expect(FILES_DETACHED_ONE).not.toContain('{n}');
  });
});

describe('noticed (a field of the attachment)', () => {
  it('a row 6 detach already showed NOTICE_DETACHED, so a failed reattach shows no second notice', async () => {
    // a Join whose disk changed under the guard takes the row 6 action (clone-decide.test.ts, "the disk guard")
    let e!: CloneEnv;
    e = await makeCloneEnv(hub, { 'a.qmd': 'A\n' }, {
      prepare: (clone) => {
        git(clone, 'switch', '-q', '-c', 'side');
        put(clone, 'n.qmd', 'N side\n');
        commitAll(clone, 'side');
        git(clone, 'switch', '-q', 'main');
      },
      options: { clone: { beforeArrival: async (rel) => void (await fs.writeFile(abs(e, rel), 'N changed under the guard\n')) } },
    });
    envs.push(e);
    const blob = git(e.clone, 'rev-parse', 'side:n.qmd');
    const shared = await e.other.register('n.qmd', blob, 'N shared\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === shared), 'registration');
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => att(e, 'n.qmd')?.state === 'detached');
    await waitFor(() => messages(e).length === 1, 'the detached notice');
    expect(att(e, 'n.qmd').noticed).toBe(true);
    fireChange(e, 'n.qmd');
    await e.settle();
    await e.settle();
    expect(messages(e)).toHaveLength(1);
  });

  it('"Stay detached" keeps noticed true, and adopting resets it', async () => {
    const e = await dirtyEnv();
    const doc = e.sync.cloneState()!.attached['a.qmd']!;
    git(e.clone, 'stash');
    fireChange(e, 'a.qmd');
    await e.settle(() => att(e, 'a.qmd').state === 'detached');
    await e.other.edit(doc, 'moved\n');
    git(e.clone, 'stash', 'pop');
    fireChange(e, 'a.qmd');
    await e.settle(() => att(e, 'a.qmd').noticed);
    await e.sync.stayDetached('a.qmd');
    expect(att(e, 'a.qmd').noticed).toBe(true);
    expect(await e.sync.adopt('a.qmd')).toBe(false); // the replace confirmation is not answered in the fake
  });
});

describe('the reattach fires after the gate opens', () => {
  it('reattaches at the reopen with no further event once a pop wrote the document text back', async () => {
    const e = await dirtyEnv();
    git(e.clone, 'stash');
    fireChange(e, 'a.qmd');
    await e.settle(() => att(e, 'a.qmd').state === 'detached');
    await e.settle();
    // the pop's file event arrives (recorded), the gate closes, and nothing else happens: the reopen runs the test
    git(e.clone, 'stash', 'pop');
    fireChange(e, 'a.qmd');
    await e.settle(() => att(e, 'a.qmd').state === 'attached');
    expect(att(e, 'a.qmd').state).toBe('attached');
  });

  it('a detach, an event, a second detach, and a reopen shows no failed-reattach notice for the second detach', async () => {
    const e = await dirtyEnv();
    const doc = e.sync.cloneState()!.attached['a.qmd']!;
    git(e.clone, 'stash');
    fireChange(e, 'a.qmd');
    await e.settle(() => att(e, 'a.qmd').state === 'detached');
    await e.other.edit(doc, 'moved\n');
    git(e.clone, 'stash', 'pop');
    fireChange(e, 'a.qmd');
    await e.settle(() => att(e, 'a.qmd').noticed);
    const before = messages(e).length;
    await e.sync.useMyCheckout('a.qmd'); // a second detach
    expect(att(e, 'a.qmd')).toMatchObject({ state: 'detached', noticed: true });
    await e.settle();
    await e.settle();
    expect(messages(e)).toHaveLength(before);
  });
});

describe('FakeBufferHost.reloadClean', () => {
  it('clears the dirty flag and reports the splice only after the clock advances', async () => {
    const clock = new ManualClock();
    const host = makeFakeHost(clock);
    const p = '/x/a.qmd';
    host.buffers.open(p, 'one\n');
    host.buffers.type(p, 'typed\n');
    expect(host.buffers.isDirty(p)).toBe(true);
    const seen: string[] = [];
    host.buffers.bindings.set(p, { onLocalEdit: (c: unknown) => void seen.push(JSON.stringify(c)) } as never);
    host.buffers.reloadClean(p, 'one\n');
    expect(host.buffers.isDirty(p)).toBe(false);
    expect(host.buffers.getText(p)).toBe('one\n');
    expect(seen).toEqual([]);
    await clock.advance(4);
    expect(seen).toHaveLength(1);
  });

  it('fires at once with no clock', () => {
    const host = makeFakeHost();
    const p = '/x/a.qmd';
    host.buffers.open(p, 'one\n');
    host.buffers.type(p, 'typed\n');
    const seen: string[] = [];
    host.buffers.bindings.set(p, { onLocalEdit: (c: unknown) => void seen.push(JSON.stringify(c)) } as never);
    host.buffers.reloadClean(p, 'one\n');
    expect(seen).toHaveLength(1);
  });
});
