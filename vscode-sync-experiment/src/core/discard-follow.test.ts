/**
 * GS-17b: every follower surface (mirror, editor-only, clone peer) reads the `git:discarded` change message on every
 * tracked document and shows one aggregate notice; the owner role shows nothing. The sender is a headless peer that
 * edits the document with the marker as the change message.
 */
import * as fs from 'node:fs/promises';
import {
  DISCARD_CHANGE_MESSAGE,
  NOTICE_OWNER_DISCARDED,
  NOTICE_OWNER_DISCARDED_ONE,
  formatNotice,
} from '@quarto/quarto-git-epochs';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { createProjectFolder } from './create-folder';
import { HeadlessOwner } from '../headless/owner';
import { readProjectMeta, writeProjectMeta } from './meta';
import { ProjectSync, type SyncOptions } from './project-sync';
import { cleanupGitTempDirs, commitAll, git, put } from './clone/git-fixtures';
import { makeCloneEnv, type CloneEnv } from './clone/clone-harness';
import { FakeGitProbe, ManualClock, identity, makeFakeHost, sleep, startHub, tempDir, waitFor, type FakeHost } from './test-support';
import { ensureWasm } from './wasm';

let hub: TestHub;
let parent: string;
let host: FakeHost;
let owner: HeadlessOwner;
const syncs: ProjectSync[] = [];
const envs: CloneEnv[] = [];
const extras: HeadlessOwner[] = [];

beforeAll(async () => {
  await ensureWasm();
  hub = await startHub();
});
afterAll(() => hub.stop());
beforeEach(async () => {
  parent = await tempDir('gs17b-');
  host = makeFakeHost();
});
afterEach(async () => {
  for (const s of syncs.splice(0)) await s.dispose().catch(() => {});
  for (const e of envs.splice(0)) await e.stop();
  for (const o of extras.splice(0)) await o.stop();
  await owner?.stop();
  cleanupGitTempDirs();
  await fs.rm(parent, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

const MARK = { message: DISCARD_CHANGE_MESSAGE };
const notices = (h: FakeHost = host) => h.notifier.messages.filter((m) => m.level === 'info').map((m) => m.message);
const settle = () => sleep(900); // longer than the aggregator's 300 ms quiet period

async function mirrorOf(files: Record<string, string>, options: SyncOptions = {}) {
  owner = await HeadlessOwner.create(hub, files);
  const root = await createProjectFolder(owner.indexDocId, parent, host.log, { syncServer: hub.url });
  const meta = (await readProjectMeta(root))!;
  const sync = new ProjectSync(root, meta, identity, host, options);
  syncs.push(sync);
  await sync.start();
  return { root, sync };
}

async function editorOnlyOf(files: Record<string, string>) {
  owner = await HeadlessOwner.create(hub, files);
  const root = await createProjectFolder(owner.indexDocId, parent, host.log, { syncServer: hub.url });
  const meta = { ...(await readProjectMeta(root))!, mode: 'editor-only' as const };
  await writeProjectMeta(root, meta);
  const clock = new ManualClock();
  const sync = new ProjectSync(root, meta, identity, host, { clock, gate: { probe: new FakeGitProbe(clock), clock } });
  syncs.push(sync);
  await sync.start();
  return { root, sync, clock };
}

describe('mirror follower', () => {
  it('shows one aggregate notice for markers on several documents, including an unopened one', async () => {
    const { sync } = await mirrorOf({ 'a.qmd': 'A\n', 'b.qmd': 'B\n', 'c.png': 'x' });
    expect(sync.discardWatched().length).toBe(3);
    owner.editText('a.qmd', '', MARK);
    owner.editText('b.qmd', '', MARK);
    owner.editText('c.png', '', MARK);
    await owner.flush();
    await waitFor(() => notices().length === 1, 'the aggregate notice');
    await settle();
    expect(notices()).toEqual([formatNotice(NOTICE_OWNER_DISCARDED, { n: 3 })]);
  });

  it('one document gives the one-file notice', async () => {
    await mirrorOf({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    owner.editText('a.qmd', '', MARK);
    await owner.flush();
    await waitFor(() => notices().length === 1, 'the notice');
    expect(notices()).toEqual([NOTICE_OWNER_DISCARDED_ONE]);
  });

  it('an ordinary change and a change with another message show nothing', async () => {
    await mirrorOf({ 'a.qmd': 'A\n' });
    owner.editText('a.qmd', 'A2\n');
    owner.editText('a.qmd', 'A3\n', { message: 'something else' });
    await owner.flush();
    await settle();
    expect(notices()).toEqual([]);
  });

  it('a fresh load with a marker already in history announces nothing, now or on the next ordinary change', async () => {
    owner = await HeadlessOwner.create(hub, { 'a.qmd': 'A\n' });
    owner.editText('a.qmd', '', MARK);
    await owner.flush();
    const root = await createProjectFolder(owner.indexDocId, parent, host.log, { syncServer: hub.url });
    const sync = new ProjectSync(root, (await readProjectMeta(root))!, identity, host);
    syncs.push(sync);
    await sync.start();
    await settle();
    owner.editText('a.qmd', 'A2\n');
    await owner.flush();
    await settle();
    expect(notices()).toEqual([]);
  });

  it('a marker 25 hours old shows nothing, and one with time 0 shows the notice', async () => {
    await mirrorOf({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    owner.editText('a.qmd', '', { ...MARK, time: Math.floor(Date.now() / 1000) - 25 * 3600 });
    await owner.flush();
    await settle();
    expect(notices()).toEqual([]);
    owner.editText('b.qmd', '', { ...MARK, time: 0 });
    await owner.flush();
    await waitFor(() => notices().length === 1, 'the time-0 notice');
  });

  it('after a flip the recipe is on the new handle: the old handle is not watched, the new history is not announced', async () => {
    const { sync } = await mirrorOf({ 'a.qmd': 'A\n' });
    const oldDoc = owner.docIdOf('a.qmd')!;
    const newDoc = owner.createDocFor('a.qmd', 'A2\n');
    owner.editText('a.qmd', 'A2x\n'); // an ordinary edit on the old doc
    owner.flipPath('a.qmd', newDoc);
    await owner.flush();
    await waitFor(() => !sync.discardWatched().includes(oldDoc) && sync.discardWatched().includes(newDoc), 'the recipe on the new doc');
    expect(notices().filter((n) => n.includes('discard'))).toEqual([]);
    owner.editText('a.qmd', '', MARK); // now on the new doc
    await owner.flush();
    await waitFor(() => notices().includes(NOTICE_OWNER_DISCARDED_ONE), 'the notice from the new doc');
  });

  it('a project disposed with a batch pending shows nothing', async () => {
    const { sync } = await mirrorOf({ 'a.qmd': 'A\n' });
    owner.editText('a.qmd', '', MARK);
    await owner.flush();
    await sleep(100); // received, inside the quiet period
    await sync.dispose();
    await settle();
    expect(notices()).toEqual([]);
  });
});

describe('editor-only follower', () => {
  it('shows the aggregate notice', async () => {
    const { clock } = await editorOnlyOf({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    owner.editText('a.qmd', '', MARK);
    owner.editText('b.qmd', '', MARK);
    await owner.flush();
    // the manual clock drives the aggregator's quiet period here
    await waitFor(async () => (await clock.advance(300), notices().length === 1), 'the notice');
    expect(notices()).toEqual([formatNotice(NOTICE_OWNER_DISCARDED, { n: 2 })]);
  });
});

describe('clone peer and owner role', () => {
  async function sender(e: CloneEnv) {
    const o = await HeadlessOwner.open(hub, e.pub.indexDocId);
    extras.push(o);
    return o;
  }
  async function env(files: Record<string, string>, owner: boolean) {
    const e = await makeCloneEnv(hub, files, { owner });
    envs.push(e);
    return e;
  }

  it('a clone peer shows the notice', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, false);
    const o = await sender(e);
    o.editText('a.qmd', '', MARK);
    await o.flush();
    await waitFor(() => notices(e.host).length === 1, 'the notice');
    expect(notices(e.host)).toEqual([NOTICE_OWNER_DISCARDED_ONE]);
  });

  it('a marker on a detached file adds nothing, and a batch with no counted document shows nothing', async () => {
    const e = await makeCloneEnv(hub, { 'a.qmd': 'A\n' }, {
      prepare: (clone) => {
        git(clone, 'switch', '-q', '-c', 'side');
        put(clone, 'a.qmd', 'A2\n');
        commitAll(clone, 'a2');
        git(clone, 'switch', '-q', 'main');
      },
    });
    envs.push(e);
    const blob = git(e.clone, 'rev-parse', 'side:a.qmd');
    const shared = await e.other.register('a.qmd', blob, 'A2 shared\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === shared), 'registration');
    git(e.clone, 'switch', '-q', 'side');
    await fs.writeFile(`${e.clone}/a.qmd`, 'my own edit\n');
    await e.settle(() => e.sync.cloneState()!.detached.includes('a.qmd'));
    expect(e.sync.attachmentOf('a.qmd')?.state).toBe('detached');
    const o = await sender(e);
    o.editText('a.qmd', '', MARK);
    await o.flush();
    await settle();
    expect(notices(e.host)).toEqual([]);
  });

  it('the owner role installs no recipe and shows nothing', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, true);
    expect(e.sync.discardWatched()).toEqual([]);
    const o = await sender(e);
    o.editText('a.qmd', '', MARK);
    await o.flush();
    await settle();
    expect(notices(e.host)).toEqual([]);
  });
});
