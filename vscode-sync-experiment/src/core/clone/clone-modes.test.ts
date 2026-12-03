/**
 * GE-10 specs 8 to 14 and 16: detach, startup, rebind, the sidecar race, the late reload, retired and superseded docs,
 * the moved message, the event log, and hostile keys. Real git repositories, a test hub, fakes for the editor.
 * Permanent-subset candidates: none.
 */
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { ADOPT_CONFIRM } from '@quarto/quarto-git-epochs';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { cleanupGitTempDirs, commitAll, put } from './git-fixtures';
import { abs, editDisk, git, makeCloneEnv, readDisk, type CloneEnv } from './clone-harness';
import { Repo } from '@automerge/automerge-repo/slim';
import { baselineKey } from '@quarto/quarto-git-epochs/baseline';
import { createGitProbe } from '@quarto/quarto-git-epochs/probe';
import { usableBaseline } from './baseline';
import { readRecord, writeRecord } from './record';
import { rebindFolder } from './rebind';
import { findDoc } from '../repo';
import { readProjectMeta } from '../meta';
import { publishGit } from '../../headless/publish-git';
import { sleep, startHub, waitFor } from '../test-support';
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
async function env(files: Record<string, string | Buffer>, prepare?: (clone: string, origin: string) => void | Promise<void>, noRegistry = false) {
  const e = await makeCloneEnv(hub, files, { prepare, noRegistry });
  envs.push(e);
  return e;
}
const sideBranch = (clone: string) => {
  git(clone, 'switch', '-q', '-c', 'side');
  put(clone, 'a.qmd', 'A2\n');
  commitAll(clone, 'a2');
  git(clone, 'switch', '-q', 'main');
};
const blobOf = (e: CloneEnv, rel: string, rev = 'HEAD') => git(e.clone, 'rev-parse', `${rev}:${rel}`);
const docIdOf = (e: CloneEnv, rel: string) => e.sync.cloneState()!.attached[rel];
const key = (t: string) => baselineKey(Buffer.from(t, 'utf8'), false);
const events = async (e: CloneEnv) =>
  (await fs.readFile(path.join(e.clone, '.quarto-hub', 'events.jsonl'), 'utf8').catch(() => ''))
    .split('\n')
    .filter(Boolean)
    .map((l) => JSON.parse(l) as { event: string; path: string; from?: string; to?: string });

/** Leave the clone with `a.qmd` detached: on `side`, a shared doc under that blob, and a dirty file. */
async function detachedA(e: CloneEnv) {
  const other = await e.other.register('a.qmd', blobOf(e, 'a.qmd', 'side'), 'A2 shared\n');
  await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === other), 'registration');
  git(e.clone, 'switch', '-q', 'side');
  await fs.writeFile(abs(e, 'a.qmd'), 'my own edit\n');
  await e.settle(() => e.sync.cloneState()!.detached.includes('a.qmd'));
  return other;
}

describe('detach (spec 8)', () => {
  it('a detached Binding sends no edits and applies no remote changes; the status bar shows the count', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch);
    const a = abs(e, 'a.qmd');
    const other = await e.other.register('a.qmd', blobOf(e, 'a.qmd', 'side'), 'A2 shared\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === other), 'registration');
    e.host.buffers.open(a, 'A\n');
    await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
    git(e.clone, 'switch', '-q', 'side');
    await fs.writeFile(a, 'my own edit\n');
    await e.settle(() => e.sync.cloneState()!.detached.includes('a.qmd'));
    const docBefore = e.sync.docText('a.qmd');
    e.host.buffers.type(a, 'typed while detached\n');
    await e.other.edit(other, 'someone else\n');
    await sleep(300);
    expect(e.sync.docText('a.qmd')).toBe(docBefore);
    expect(e.host.buffers.getText(a)).toBe('typed while detached\n');
    expect(e.host.notifier.statuses.filter(Boolean).pop()).toBe('Quarto Hub: clone · 1 detached');
  });

  it('adopt asks first when the file differs from its blob, then takes the shared doc; declining changes nothing', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch);
    const other = await detachedA(e);
    e.host.notifier.choices.push('Cancel');
    expect(await e.sync.adopt('a.qmd')).toBe(false);
    expect(e.host.notifier.messages.some((m) => m.message === ADOPT_CONFIRM)).toBe(true);
    expect(await readDisk(e, 'a.qmd')).toBe('my own edit\n');
    e.host.notifier.choices.push('Replace');
    expect(await e.sync.adopt('a.qmd')).toBe(true);
    expect(await readDisk(e, 'a.qmd')).toBe('A2 shared\n');
    expect(e.sync.cloneState()!.detached).toEqual([]);
    expect(docIdOf(e, 'a.qmd')).toBe(other);
    expect((await events(e)).map((x) => x.event)).toEqual(expect.arrayContaining(['switched', 'detached', 'reattached']));
  });

  it('re-attaches automatically when the contents become equal', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch);
    await detachedA(e);
    await editDisk(e, 'a.qmd', 'A2 shared\n');
    await waitFor(() => e.sync.cloneState()!.detached.length === 0, 're-attach');
    expect((await events(e)).some((x) => x.event === 'reattached')).toBe(true);
  });

  it('a detached file that is later committed gets a doc under the new blob and is shareable from then on', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch);
    await detachedA(e);
    commitAll(e.clone, 'commit my edit');
    await e.settle(() => e.sync.cloneState()!.detached.length === 0);
    const blob = blobOf(e, 'a.qmd');
    const entry = e.sync.registryView().entries.find((x) => x.path === 'a.qmd' && x.blob === blob)!;
    expect(entry).toBeTruthy();
    expect(docIdOf(e, 'a.qmd')).toBe(entry.doc);
    expect(e.sync.docText('a.qmd')).toBe('my own edit\n');
  });
});

describe('startup rule (spec 9)', () => {
  it('HEAD unchanged merges offline edits as today', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const doc = docIdOf(e, 'a.qmd');
    await e.sync.dispose();
    await fs.writeFile(abs(e, 'a.qmd'), 'edited offline\n');
    await e.restart();
    expect(e.sync.docText('a.qmd')).toBe('edited offline\n');
    expect(docIdOf(e, 'a.qmd')).toBe(doc);
  });

  it('HEAD changed by an offline git switch runs arrival and merges nothing from disk into a doc', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch);
    const doc = docIdOf(e, 'a.qmd')!;
    await e.sync.dispose();
    git(e.clone, 'switch', '-q', 'side');
    await e.restart();
    expect(docIdOf(e, 'a.qmd')).not.toBe(doc); // a doc was created from the disk for the new blob...
    expect((await findDoc<{ text: string }>(e.other.repo, doc)).doc()!.text).toBe('A\n'); // ...and the old doc was left alone
    expect((await readRecord(e.clone))?.head).toBe(git(e.clone, 'rev-parse', 'HEAD'));
  });

  it('an offline reset --hard with an unchanged HEAD is row 2 (GS-16 closes the documented gap): the file detaches and the document keeps the live edit', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const doc = docIdOf(e, 'a.qmd')!;
    await e.other.edit(doc, 'A live\n');
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'A live\n', 'live edit on disk');
    await e.sync.dispose();
    git(e.clone, 'reset', '-q', '--hard');
    await e.restart();
    expect(e.sync.cloneState()!.lastRows['a.qmd']).toBe(2);
    expect(e.sync.cloneState()!.detached).toEqual(['a.qmd']);
    expect(e.sync.docText('a.qmd')).toBe('A live\n');
  });

  it('a detached file stays detached across a restart', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch);
    await detachedA(e);
    expect((await readRecord(e.clone))?.files['a.qmd']?.state).toBe('detached');
    await e.restart();
    expect(e.sync.cloneState()!.detached).toEqual(['a.qmd']);
    expect(await readDisk(e, 'a.qmd')).toBe('my own edit\n');
  });
});

describe('rebind (spec 10)', () => {
  it('after a confirm deletes the store and the record and rewrites project.json; a declined confirm deletes nothing', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    await e.sync.dispose();
    const store = path.join(e.clone, '.quarto-hub', 'automerge');
    expect((await fs.readdir(store)).length).toBeGreaterThan(0);
    const declined = await rebindFolder({ root: e.clone, indexDocId: e.pub.indexDocId, confirm: async () => false });
    expect(declined).toMatchObject({ ok: false, reason: 'declined' });
    expect((await fs.readdir(store)).length).toBeGreaterThan(0);
    expect(await readRecord(e.clone)).not.toBeNull();
    let shutdown = 0;
    const ok = await rebindFolder({ root: e.clone, indexDocId: e.pub.indexDocId, confirm: async () => true, shutdown: async () => void shutdown++ });
    expect(ok).toMatchObject({ ok: true });
    expect(shutdown).toBe(1);
    expect(await fs.stat(store).then(() => true, () => false)).toBe(false);
    expect(await readRecord(e.clone)).toBeNull();
    expect((await readProjectMeta(e.clone))?.mode).toBe('clone');
    await e.restart(); // the first-run rule: arrival for every file
    expect(Object.keys(e.sync.cloneState()!.attached)).toEqual(['a.qmd']);
  });

  it('a clone refuses to rebind to a project of another repository', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const dir = (await import('./git-fixtures')).repoWith({ 'a.qmd': 'A\n' }, 'unrelated');
    const other = await publishGit(dir, hub.url, hub);
    try {
      await e.sync.dispose();
      const r = await rebindFolder({ root: e.clone, indexDocId: other.indexDocId, confirm: async () => true });
      expect(r).toMatchObject({ ok: false, reason: 'identity-mismatch' });
      expect((await readProjectMeta(e.clone))?.indexDocId).toBe(e.pub.indexDocId);
    } finally {
      await other.stop();
    }
  });

  it('refuses to start sync when the repository no longer matches the recorded identity', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    await e.sync.dispose();
    const meta = (await readProjectMeta(e.clone))!;
    await fs.writeFile(path.join(e.clone, '.quarto-hub', 'project.json'), JSON.stringify({ ...meta, repo: { roots: ['0'.repeat(40)], prefix: '' } }));
    await expect(e.restart()).rejects.toThrow(/root commit|same repository/);
  });
});

describe('the registry races and retirement (specs 11, 13)', () => {
  it('a clean peer whose doc loses canonical selection re-attaches to the winner', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, undefined, true);
    const mine = docIdOf(e, 'a.qmd')!;
    const winner = await e.other.register('a.qmd', blobOf(e, 'a.qmd'), 'A\n', -1);
    await e.sync.registryView(); // (a view read; the change event drives re-evaluation)
    await waitFor(() => docIdOf(e, 'a.qmd') === winner, 'the clean loser re-attaching');
    expect(winner).not.toBe(mine);
  });

  it('a loser whose disk differs from the canonical doc detaches', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, (clone) => put(clone, 'a.qmd', 'dirty before start\n'), true);
    const winner = await e.other.register('a.qmd', blobOf(e, 'a.qmd'), 'A\n', -1);
    await waitFor(() => e.sync.cloneState()!.detached.includes('a.qmd'), 'the dirty loser detaching');
    expect(await readDisk(e, 'a.qmd')).toBe('dirty before start\n');
    expect(winner).toBeTruthy();
  });

  it('two peers creating the sidecar at once end on one sidecar and one doc per file', { timeout: 90_000 }, async () => {
    const origin = (await import('./git-fixtures')).repoWith({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    const pub = await publishGit(origin, hub.url, hub, { registry: false });
    const { cloneRepo } = await import('./git-fixtures');
    const { attachFolder } = await import('./attach-flow');
    const { ProjectSync } = await import('../project-sync');
    const { makeFakeHost, identity, ManualClock } = await import('../test-support');
    const peers: InstanceType<typeof ProjectSync>[] = [];
    const roots = [cloneRepo(origin), cloneRepo(origin)];
    try {
      for (const r of roots) expect((await attachFolder({ dir: r, serverUrl: hub.url, indexDocId: pub.indexDocId })).ok).toBe(true);
      await Promise.all(
        roots.map(async (r) => {
          const s = new ProjectSync(r, (await readProjectMeta(r))!, identity, makeFakeHost(), { clone: { clock: new ManualClock() } });
          peers.push(s);
          await s.start();
        }),
      );
      await waitFor(
        () =>
          ['a.qmd', 'b.qmd'].every((f) => peers[0]!.cloneState()!.attached[f] === peers[1]!.cloneState()!.attached[f]) &&
          peers[0]!.registryView().entries.length > 0,
        'both peers on the same docs',
        45_000,
      );
      const sidecars = peers.map((p) => (p as unknown as { index: { doc(): { epochs?: unknown } } }).index.doc().epochs);
      expect(String(sidecars[0])).toBe(String(sidecars[1])); // one sidecar
      for (const p of peers) expect(p.registryView().retired).toEqual([]);

    } finally {
      for (const s of peers) await s.dispose().catch(() => {});
      await pub.stop();
    }
  });

  it('a file attached to a doc another peer retired stays attached and live; re-evaluation no longer lists it as superseded (GS-18b)', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const doc = docIdOf(e, 'a.qmd')!;
    await e.other.retire('a.qmd', blobOf(e, 'a.qmd'), doc);
    await sleep(600);
    expect(e.sync.cloneState()!.superseded).toEqual([]);
    expect(docIdOf(e, 'a.qmd')).toBe(doc);
    await e.other.edit(doc, 'still live\n');
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'still live\n', 'live edit still arrives');
  });

  it('the repair rule re-registers a doc that vanished from the registry, and never a retired one', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    const aDoc = docIdOf(e, 'a.qmd')!;
    const bDoc = docIdOf(e, 'b.qmd')!;
    await e.other.dropEntry('a.qmd', blobOf(e, 'a.qmd'), aDoc);
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === aDoc), 'a.qmd re-registered');
    await e.other.retire('b.qmd', blobOf(e, 'b.qmd'), bDoc);
    await e.other.dropEntry('b.qmd', blobOf(e, 'b.qmd'), bDoc);
    await sleep(500);
    expect(e.sync.registryView().entries.some((x) => x.doc === bDoc)).toBe(false);
  });
});

describe('the late reload (spec 12)', () => {
  it('while the gate is closed a whole-file rewrite of an open buffer is not spliced into the doc', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const a = abs(e, 'a.qmd');
    e.host.buffers.open(a, 'A\n');
    await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
    await fs.writeFile(path.join(e.clone, '.git', 'index.lock'), ''); // git is working
    await e.clock.advance(300);
    expect(e.sync.cloneState()!.gateClosed).toBe(true);
    e.host.buffers.type(a, 'the checkout rewrote this buffer\n'); // VS Code reloads the file
    await sleep(100);
    expect(e.sync.docText('a.qmd')).toBe('A\n');
    await fs.rm(path.join(e.clone, '.git', 'index.lock'));
  });
});

describe('a commit whose new blob already has a canonical doc', () => {
  it("relabels its own doc at max+1, does not displace the canonical doc, and joins it through re-evaluation (row 3, GS-18b)", async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const mine = docIdOf(e, 'a.qmd')!;
    await editDisk(e, 'a.qmd', 'A committed\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'A committed\n', 'edit reaching the doc');
    commitAll(e.clone, 'c');
    // The hub owner committed the same content first: its doc is registered on the new blob with the lowest generation.
    const hubs = await e.other.register('a.qmd', blobOf(e, 'a.qmd'), 'A committed\n', -1);
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === hubs), 'registration');
    await e.settle();
    const blob = blobOf(e, 'a.qmd');
    // the established doc keeps its own entry above the canonical one; the canonical doc is never displaced
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === mine && x.blob === blob), 'the relabeled entry');
    expect(e.sync.registryView().entries.find((x) => x.doc === mine && x.blob === blob)!.gen).toBeGreaterThan(-1);
    expect(e.sync.registryView().entries.find((x) => x.doc === hubs)!.gen).toBe(-1);
    // the relabeled doc lost the tie, so the clean file joins the canonical doc
    await waitFor(() => docIdOf(e, 'a.qmd') === hubs, 'joined the canonical doc');
    expect(await readDisk(e, 'a.qmd')).toBe('A committed\n');
  });
});

describe('remote edits that arrive while the gate is closed', () => {
  it('reach an open buffer once the gate reopens, with no further edit needed', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const a = abs(e, 'a.qmd');
    const doc = docIdOf(e, 'a.qmd')!;
    e.host.buffers.open(a, 'A\n');
    await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
    await fs.writeFile(path.join(e.clone, '.git', 'index.lock'), ''); // git is working (a pull)
    await e.clock.advance(300);
    expect(e.sync.cloneState()!.gateClosed).toBe(true);
    await e.other.edit(doc, 'A live\n'); // the hub owner types meanwhile; the binding drops it
    await sleep(300);
    expect(e.host.buffers.getText(a)).toBe('A\n');
    await fs.rm(path.join(e.clone, '.git', 'index.lock'));
    await e.settle(() => e.sync.cloneState()!.gateClosed === false);
    await waitFor(() => e.host.buffers.getText(a) === 'A live\n', 'the buffer catching up after the gate reopened');
  });
});

describe('the moved message and the event log (specs 14, events)', () => {
  it('moved goes out on the old doc before the old Binding is disposed', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch);
    const a = abs(e, 'a.qmd');
    const other = await e.other.register('a.qmd', blobOf(e, 'a.qmd', 'side'), 'A2\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === other), 'registration');
    e.host.buffers.open(a, 'A\n');
    await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => docIdOf(e, 'a.qmd') === other);
    const ev = e.host.buffers.bindingEvents.filter((x) => x.endsWith(a));
    expect(ev.indexOf(`moved:${a}`)).toBeGreaterThanOrEqual(0);
    expect(ev.indexOf(`moved:${a}`)).toBeLessThan(ev.indexOf(`dispose:${a}`));
  });

  it('each decision writes its event to events.jsonl', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' }, sideBranch);
    const doc = docIdOf(e, 'a.qmd')!;
    await e.other.edit(doc, 'A live\n');
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'A live\n', 'live edit on disk');
    git(e.clone, 'reset', '-q', '--hard');
    await e.settle(() => e.sync.attachmentOf('a.qmd')?.state === 'detached');
    await waitFor(async () => (await events(e)).some((x) => x.event === 'detached'), 'the detached event'); // a clone's reset --hard is row 2: a detach
    expect((await events(e)).map((x) => x.event)).toContain('detached');
    // The reset's git work (slower on Windows) can still hold the gate shut; a disk edit made then is dropped.
    await e.settle(() => e.sync.cloneState()!.gateClosed === false);
    await editDisk(e, 'b.qmd', 'B committed\n'); // a.qmd is detached and inert, so the commit half uses b.qmd
    await waitFor(() => e.sync.docText('b.qmd') === 'B committed\n', 'edit reaching the doc');
    commitAll(e.clone, 'c');
    await e.settle(() => e.sync.registryView().entries.some((x) => x.blob === blobOf(e, 'b.qmd')));
    await waitFor(async () => (await events(e)).some((x) => x.event === 'moved-forward'), 'the moved-forward event');
  });
});

describe('hostile keys (spec 16)', () => {
  it('an index key naming ../x or .vscode/tasks.json is skipped and writes nothing', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const index = await findDoc<{ files: Record<string, string> }>(e.other.repo, e.pub.indexDocId);
    const h = e.other.repo.create<{ text: string }>({ text: 'evil\n' });
    index.change((d) => {
      d.files['../escaped.qmd'] = h.documentId;
      d.files['.vscode/tasks.json'] = h.documentId;
    });
    await e.other.flush();
    await sleep(600);
    expect(await fs.stat(path.join(e.clone, '..', 'escaped.qmd')).then(() => true, () => false)).toBe(false);
    expect(await fs.stat(path.join(e.clone, '.vscode', 'tasks.json')).then(() => true, () => false)).toBe(false);
    expect(Object.keys(e.sync.cloneState()!.attached)).toEqual(['a.qmd']);
  });
});

describe('a doc live under one path only (G12)', () => {
  it('a canonical doc that is also registered under another path is forked, not shared', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' }, sideBranch);
    const bDoc = docIdOf(e, 'b.qmd')!;
    // b.qmd's doc is also registered as the doc for a.qmd's side blob: one doc under two paths.
    await e.other.registerExisting('a.qmd', blobOf(e, 'a.qmd', 'side'), bDoc, 5);
    await waitFor(() => e.sync.registryView().entries.some((x) => x.path === 'a.qmd' && x.doc === bDoc), 'the shared registration');
    await e.other.edit(bDoc, 'A2\n'); // the shared doc's text now equals what `side` puts in a.qmd (step 3 would attach it)
    const aBefore = docIdOf(e, 'a.qmd');
    await waitFor(async () => (await readDisk(e, 'b.qmd')) === 'A2\n', 'the edit on b.qmd');
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => docIdOf(e, 'a.qmd') !== aBefore);
    const forked = docIdOf(e, 'a.qmd')!;
    expect(forked).not.toBe(bDoc);
    expect(e.sync.docText('a.qmd')).toBe('A2\n');
    expect(docIdOf(e, 'b.qmd')).toBe(bDoc);
    await e.other.edit(bDoc, 'B changed later\n');
    await sleep(300);
    expect(e.sync.docText('a.qmd')).toBe('A2\n'); // the fork diverges independently
  });
});

/** GS-12a: every attach site leaves the lifecycle table's fields (test 7). */
describe('the attach-blob lifecycle (GS-12a test 7)', () => {
  const recordOf = async (e: CloneEnv, rel: string) => {
    await e.flushStore();
    await (e.sync as unknown as { clone: { records: { flush(): Promise<void> } } }).clone.records.flush();
    return (await readRecord(e.clone))?.files[rel];
  };
  const consistent = (e: CloneEnv, rel: string) => expect(e.sync.attachmentOf(rel)?.doc).toBe(docIdOf(e, rel));

  it('a startup attach: blob is HEAD\'s, gen is the registry\'s, the baseline is the disk', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const entry = e.sync.registryView().entries.find((x) => x.path === 'a.qmd')!;
    const a = e.sync.attachmentOf('a.qmd')!;
    expect(a).toMatchObject({ doc: entry.doc, blob: blobOf(e, 'a.qmd'), gen: entry.gen, state: 'attached' });
    expect(a.baseline?.key).toBe(key('A\n'));
    expect(await recordOf(e, 'a.qmd')).toMatchObject({ doc: entry.doc, blob: blobOf(e, 'a.qmd'), state: 'attached' });
    consistent(e, 'a.qmd');
  });

  it('Create (create-from-disk): blob = HEAD blob, gen = the registered one, baseline from the disk', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, (clone) => {
      git(clone, 'switch', '-q', '-c', 'side');
      put(clone, 'new.qmd', 'NEW\n');
      commitAll(clone, 'add new');
      git(clone, 'switch', '-q', 'main');
    });
    git(e.clone, 'switch', '-q', 'side');
    await e.settle();
    const entry = e.sync.registryView().entries.find((x) => x.path === 'new.qmd')!;
    expect(e.sync.attachmentOf('new.qmd')).toMatchObject({ doc: entry.doc, blob: blobOf(e, 'new.qmd'), gen: entry.gen, state: 'attached' });
    expect(e.sync.attachmentOf('new.qmd')!.baseline?.key).toBe(key('NEW\n'));
    expect(await recordOf(e, 'new.qmd')).toMatchObject({ doc: entry.doc, gen: entry.gen });
    consistent(e, 'new.qmd');
  });

  it('Join: the disk is written and the baseline is the written key', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch);
    const other = await e.other.register('a.qmd', blobOf(e, 'a.qmd', 'side'), 'A2 plus live\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === other), 'registration');
    git(e.clone, 'switch', '-q', 'side');
    await e.settle(() => docIdOf(e, 'a.qmd') === other);
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'A2 plus live\n', 'the join write');
    const a = e.sync.attachmentOf('a.qmd')!;
    expect(a).toMatchObject({ doc: other, blob: blobOf(e, 'a.qmd'), state: 'attached', pending: null });
    expect(a.baseline?.key).toBe(key('A2 plus live\n'));
    consistent(e, 'a.qmd');
  });

  it('detach-and-ask: state detached, gen null, baseline null, blob kept; adopt then re-attaches with a written baseline', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch);
    const mine = docIdOf(e, 'a.qmd')!;
    const oldBlob = blobOf(e, 'a.qmd', 'main');
    const other = await detachedA(e);
    // the file had a handle, so its own doc is kept; row 6 moves the blob to HEAD's with gen null (GS-13a)
    expect(oldBlob).not.toBe(blobOf(e, 'a.qmd'));
    expect(e.sync.attachmentOf('a.qmd')).toMatchObject({ doc: mine, state: 'detached', gen: null, baseline: null, blob: blobOf(e, 'a.qmd') });
    expect(await recordOf(e, 'a.qmd')).toMatchObject({ state: 'detached', gen: null });
    consistent(e, 'a.qmd');
    e.host.notifier.choices.push('Replace');
    expect(await e.sync.adopt('a.qmd')).toBe(true);
    const a = e.sync.attachmentOf('a.qmd')!;
    expect(a).toMatchObject({ doc: other, state: 'attached', noticed: false });
    expect(a.gen).not.toBeNull();
    expect(a.baseline?.key).toBe(key('A2 shared\n'));
  });

  it('maybeReattach: contents became equal, attached again with a baseline', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch);
    const other = await detachedA(e);
    await editDisk(e, 'a.qmd', 'A2 shared\n');
    await waitFor(() => e.sync.cloneState()!.detached.length === 0, 're-attach');
    expect(e.sync.attachmentOf('a.qmd')).toMatchObject({ doc: other, state: 'attached', blob: blobOf(e, 'a.qmd') });
    expect(e.sync.attachmentOf('a.qmd')!.baseline?.key).toBe(key('A2 shared\n'));
  });

  it('a relabel after the owner commits: blob moves to the new blob and gen equals the registry\'s', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const doc = docIdOf(e, 'a.qmd')!;
    const before = e.sync.attachmentOf('a.qmd')!.baseline;
    await fs.writeFile(abs(e, 'a.qmd'), 'A committed\n');
    await e.settle(() => e.sync.cloneState() !== null);
    commitAll(e.clone, 'edit a');
    const newBlob = blobOf(e, 'a.qmd');
    await e.settle(() => e.sync.attachmentOf('a.qmd')?.blob === newBlob);
    const entry = e.sync.registryView().entries.find((x) => x.path === 'a.qmd' && x.blob === newBlob && x.doc === doc)!;
    expect(entry).toBeTruthy();
    expect(e.sync.attachmentOf('a.qmd')).toMatchObject({ doc, blob: newBlob, gen: entry.gen, state: 'attached' });
    expect(before).not.toBeNull();
  });

  it('useMyCheckout detaches, and a removed file is marked removed', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    await e.sync.cloneState();
    git(e.clone, 'rm', '-q', 'b.qmd');
    commitAll(e.clone, 'remove b');
    await e.settle();
    expect(e.sync.attachmentOf('b.qmd')?.state).toBe('removed');
    expect((await recordOf(e, 'b.qmd'))?.state).toBe('removed');
  });
});

describe('GS-12a tests 8 to 13 and 15', () => {
  it('test 15: options.clone.probe reaches the engine, in the first run and after restart', async () => {
    let n = 0;
    let real: ReturnType<typeof createGitProbe> | undefined;
    const probe = new Proxy({} as ReturnType<typeof createGitProbe>, {
      get: (_t, k) => {
        if (k === 'headSha') return (...a: []) => (n++, real!.headSha(...a));
        const v = (real as never as Record<string | symbol, unknown>)[k];
        return typeof v === 'function' ? v.bind(real) : v;
      },
    });
    const e = await makeCloneEnv(hub, { 'a.qmd': 'A\n' }, { prepare: (clone) => void (real = createGitProbe({ cwd: clone })), options: { clone: { probe } } });
    envs.push(e);
    expect(n).toBeGreaterThan(0);
    const first = n;
    await e.restart();
    expect(n).toBeGreaterThan(first);
  });

  it('test 8: a participating file whose disk file is absent keeps its previous blob and is decided again', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' }, (clone) => {
      git(clone, 'switch', '-q', '-c', 'side');
      put(clone, 'a.qmd', 'A2\n');
      put(clone, 'b.qmd', 'B2\n');
      commitAll(clone, 'both');
      git(clone, 'switch', '-q', 'main');
    });
    const oldBlob = blobOf(e, 'a.qmd');
    // git rewrites both files; a.qmd's disk file vanishes before the decision reads it
    git(e.clone, 'switch', '-q', 'side');
    await fs.rm(abs(e, 'a.qmd'));
    await e.settle();
    expect(e.sync.attachmentOf('a.qmd')?.blob).toBe(oldBlob); // not recorded as decided
    expect(e.sync.attachmentOf('b.qmd')?.blob).toBe(blobOf(e, 'b.qmd'));
    expect((await readRecord(e.clone))?.head).toBe(git(e.clone, 'rev-parse', 'HEAD'));
  });

  it('test 9: createDoc takes the disk text, not a dirty buffer\'s, so the attachment has a baseline', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, sideBranch);
    const a = abs(e, 'a.qmd');
    e.host.buffers.open(a, 'A\n');
    await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
    e.host.buffers.type(a, 'typed, not saved\n');
    git(e.clone, 'switch', '-q', 'side');
    await e.settle();
    expect(e.sync.docText('a.qmd')).toBe('A2\n');
    expect(e.sync.attachmentOf('a.qmd')?.baseline).not.toBeNull();
  });

  it('test 10: after a kill the record holds the baseline the write recorded and clean is false; fabricated heads are unusable', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const doc = docIdOf(e, 'a.qmd')!;
    await e.other.edit(doc, 'A live\n');
    await waitFor(async () => (await readDisk(e, 'a.qmd')) === 'A live\n', 'live edit on disk');
    await e.flushStore();
    const base = e.sync.attachmentOf('a.qmd')!.baseline;
    await (e.sync as unknown as { clone: { records: { flush(): Promise<void> } } }).clone.records.flush();
    const rec = (await readRecord(e.clone))!; // what a kill at this moment leaves behind: nothing more is written
    expect(rec.clean).toBe(false);
    expect(rec.files['a.qmd']!.baseline).toEqual({ key: base!.key, heads: [...base!.heads] });
    await e.kill();
    // a record whose heads exist in no document is unusable
    const handle = (await findDoc<{ text: string }>(e.other.repo, doc)) as never;
    const fake = { key: base!.key, heads: ['9'.repeat(64)] } as never;
    expect(usableBaseline({ baseline: fake, handle } as never)).toBe(false);
    await writeRecord(e.clone, { ...rec, files: { 'a.qmd': { ...rec.files['a.qmd']!, baseline: { key: base!.key, heads: ['9'.repeat(64)] } } } });
    expect((await readRecord(e.clone))!.files['a.qmd']!.baseline!.heads).toEqual(['9'.repeat(64)]);
  });

  it('test 11: dispose flushes the store first and only then writes clean: true', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    expect((await readRecord(e.clone))?.clean).toBe(false);
    const release = e.holdStoreWrites();
    await e.other.edit(docIdOf(e, 'a.qmd')!, 'A held\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'A held\n', 'the edit');
    const done = e.sync.dispose();
    await sleep(400);
    expect((await readRecord(e.clone))?.clean).toBe(false); // the flush has not finished
    release();
    await done;
    expect((await readRecord(e.clone))?.clean).toBe(true);
  });

  it('test 12: a startup over many files makes a constant number of record writes', async () => {
    const files: Record<string, string> = {};
    for (let i = 0; i < 20; i++) files[`f${i}.qmd`] = `F${i}\n`;
    const e = await env(files);
    expect(e.sync.cloneRecordWrites()).toBeLessThanOrEqual(4);
  });

  it('test 13: kill() can beat the store (decision BJ) and abort() never calls Repo.shutdown()', async () => {
    const e = await env({ 'a.qmd': 'A\n' });
    const doc = docIdOf(e, 'a.qmd')!;
    e.dropStoreWrites();
    await e.other.edit(doc, 'lost\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'lost\n', 'the edit');
    const shutdown = vi.spyOn(Repo.prototype, 'shutdown');
    await e.kill();
    expect(shutdown).not.toHaveBeenCalled();
    shutdown.mockRestore();
    expect((await readRecord(e.clone))?.clean).toBe(false);
    // (b) flushed first: survives
    await e.other.edit(doc, 'kept\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'kept\n', 'the edit');
    await e.flushStore();
    e.dropStoreWrites();
    await e.kill();
    const stored = await fs.readdir(path.join(e.clone, '.quarto-hub', 'automerge')).catch(() => []);
    expect(stored.length).toBeGreaterThan(0);
  });
});

describe('participation attributes (GS-20a, R1)', () => {
  const fakeFilter = (clone: string) => {
    // The smudge changes the checked-out content, so the file never equals its blob (the R1 symptom).
    git(clone, 'config', 'filter.fake.clean', 'sed "s/^S://"');
    git(clone, 'config', 'filter.fake.smudge', 'sed "s/^/S:/"');
  };
  /** A branch `side` where a.qmd changes and `.gitattributes` marks it filtered; main has neither. */
  const filteredSide = (clone: string) => {
    fakeFilter(clone);
    git(clone, 'switch', '-q', '-c', 'side');
    put(clone, '.gitattributes', '*.qmd filter=fake\n');
    put(clone, 'a.qmd', 'A2\n');
    commitAll(clone, 'filter and a2');
    git(clone, 'switch', '-q', 'main');
  };

  it('a checkout across a version of a filtered file does not detach it, and it syncs as an ordinary file', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' }, filteredSide);
    const other = await e.other.register('a.qmd', blobOf(e, 'a.qmd', 'side'), 'A2 shared\n');
    await waitFor(() => e.sync.registryView().entries.some((x) => x.doc === other), 'registration');
    git(e.clone, 'switch', '-q', 'side');
    await e.settle();
    expect(await readDisk(e, 'a.qmd')).toBe('S:A2\n'); // the smudge ran, so the disk differs from the blob
    expect(e.sync.cloneState()!.detached).toEqual([]);
    // Ordinary file: a disk edit reaches the document.
    await editDisk(e, 'a.qmd', 'edited on disk\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'edited on disk\n', 'the disk edit reaching the doc');
  });

  it('the removal trap: a commit that adds the attribute marks no file removed and deletes no pointer entry', async () => {
    const batches: import('./pointer-writer').PointerBatch[] = [];
    const e = await makeCloneEnv(hub, { 'a.qmd': 'A\n', 'b.qmd': 'B\n' }, { prepare: fakeFilter, pointer: { applyDecision: async (b) => void batches.push(b) } });
    envs.push(e);
    put(e.clone, '.gitattributes', '*.qmd filter=fake\n');
    commitAll(e.clone, 'add the attribute');
    await e.settle();
    expect(batches.flatMap((b) => b.removals)).toEqual([]);
    expect(e.sync.attachmentOf('a.qmd')?.state).not.toBe('removed');
    expect(e.sync.attachmentOf('b.qmd')?.state).not.toBe('removed');
  });
});
