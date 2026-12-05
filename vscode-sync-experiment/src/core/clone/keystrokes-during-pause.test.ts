/**
 * GS-15: keystrokes during the pause (V4) and the owner's row 2 on a bound file (decisions AC, AJ, AX, BG). A bound
 * buffer keeps what the user types while the gate is closed: step 5 of "After a decision" splices it into the document
 * at the mirror's heads. An owner's row 2 merges the disk at the baseline's heads with the discard change message.
 * Real git in temp repositories, fakes for the editor.
 */
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { next as A } from '@automerge/automerge/slim';
import { DISCARD_CHANGE_MESSAGE, formatNotice, NOTICE_REVERT_BUFFER } from '@quarto/quarto-git-epochs';
import { baselineKey } from '@quarto/quarto-git-epochs/baseline';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest';
import { findDoc } from '../repo';
import { sleep, startHub, waitFor } from '../test-support';
import type { TextDoc } from '../text-binding';
import { ensureWasm } from '../wasm';
import { abs, editDisk, git, makeCloneEnv, type CloneEnv } from './clone-harness';
import { cleanupGitTempDirs, commitAll, put } from './git-fixtures';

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
async function env(files: Record<string, string>, o: { owner?: boolean; prepare?: (clone: string) => void } = {}) {
  const e = await makeCloneEnv(hub, files, { owner: o.owner, prepare: o.prepare });
  envs.push(e);
  return e;
}
const sideBranch = (changes: Record<string, string>) => (clone: string) => {
  git(clone, 'switch', '-q', '-c', 'side');
  for (const [rel, text] of Object.entries(changes)) put(clone, rel, text);
  commitAll(clone, 'side');
  git(clone, 'switch', '-q', 'main');
};
const docIdOf = (e: CloneEnv, rel: string) => e.sync.cloneState()!.attached[rel]!;
const att = (e: CloneEnv, rel: string) => e.sync.attachmentOf(rel)!;
const key = (t: string) => baselineKey(Buffer.from(t, 'utf8'), false);
const decisionCount = (e: CloneEnv) => e.sync.cloneState()!.decisions;
const revertNotices = (e: CloneEnv) => e.host.notifier.messages.filter((m) => m.message === formatNotice(NOTICE_REVERT_BUFFER, { path: 'a.qmd' })).length;
const events = async (e: CloneEnv) =>
  (await fs.readFile(path.join(e.clone, '.quarto-hub', 'events.jsonl'), 'utf8').catch(() => ''))
    .split('\n')
    .filter(Boolean)
    .map((l) => JSON.parse(l) as { event: string; path: string });
async function discardChanges(e: CloneEnv, rel: string): Promise<number> {
  const h = await findDoc<TextDoc>(e.other.repo, docIdOf(e, rel));
  return A.getChangesMetaSince(h.doc() as never, []).filter((m) => m.message === DISCARD_CHANGE_MESSAGE).length;
}

async function closeGate(e: CloneEnv) {
  await waitFor(async () => {
    await e.clock.advance(100);
    await sleep(20);
    return e.sync.cloneState()!.gateClosed;
  }, 'the gate to close');
}
async function openBound(e: CloneEnv, rel: string, text: string) {
  const a = abs(e, rel);
  e.host.buffers.open(a, text);
  await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
  // A binding exists before the startup decision has attached the file. A test that then rewrites the work tree makes that first
  // decision see the rewritten disk against the old blob (row 5, no attachment), not the row the test names. Wait for the attach.
  await waitFor(() => e.sync.attachmentOf(rel)?.state === 'attached', 'the file to attach');
  return a;
}
/** Commit b.qmd only, then wait until the gate is closed. */
async function commitB(e: CloneEnv) {
  put(e.clone, 'b.qmd', 'B2\n');
  git(e.clone, 'add', 'b.qmd');
  git(e.clone, 'commit', '-q', '-m', 'b');
  await closeGate(e);
}

describe('V4: typing during the commit quiet window', () => {
  it('keeps keystrokes typed while the gate is closed (row -, a file that is not a candidate)', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    const a = await openBound(e, 'a.qmd', 'A\n');
    await commitB(e);
    e.host.buffers.type(a, 'A typed during quiet window\n');
    await e.settle();
    await waitFor(() => e.sync.docText('a.qmd') === 'A typed during quiet window\n', 'the typing in the document');
    expect(e.host.buffers.getText(a)).toBe('A typed during quiet window\n');
  });

  it('a remote edit during the pause: the splice forks at the mirror, the document holds both', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    const a = await openBound(e, 'a.qmd', 'A\n');
    await commitB(e);
    e.host.buffers.type(a, 'A typed\n');
    await e.other.append(docIdOf(e, 'a.qmd'), 'R\n');
    await e.settle();
    await waitFor(() => e.sync.docText('a.qmd') === 'A typed\nR\n', 'the typing and the remote edit');
    await waitFor(() => e.host.buffers.getText(a) === 'A typed\nR\n', 'the buffer follows');
  });

  it('a clean row 1 reload is spliced into the document and the baseline advances, so a commit and reset --soft is row 4', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, { prepare: sideBranch({ 'a.qmd': 'A side\n' }) });
    const a = await openBound(e, 'a.qmd', 'A\n');
    // `lastRows` already holds a.qmd from the startup arrival, so wait for a decision made after the checkout: `settle` advances the
    // fake clock through the quiet window only while its condition is false.
    const before = decisionCount(e);
    git(e.clone, 'checkout', 'side', '--', 'a.qmd');
    e.host.watcher.fire('change', a);
    e.host.buffers.reloadClean(a, 'A side\n');
    await e.settle(() => decisionCount(e) > before);
    await waitFor(() => e.sync.docText('a.qmd') === 'A side\n', 'the reload in the document');
    await waitFor(() => att(e, 'a.qmd').baseline?.key === key('A side\n'), 'the baseline advanced');
    expect(att(e, 'a.qmd').baseline!.key).toBe(key('A side\n'));
    git(e.clone, 'commit', '-q', '-m', 'take side');
    await e.settle();
    expect(e.sync.cloneState()!.lastRows!['a.qmd']).toBe(3);
    git(e.clone, 'reset', '-q', '--soft', 'HEAD~1');
    await e.settle();
    expect(e.sync.cloneState()!.lastRows!['a.qmd']).toBe(4);
  });

  it('a dirty buffer under a row 5 keeps its typing out of both documents, one notice per decision', async () => {
    const e = await env({ 'a.qmd': 'A\n' }, { prepare: sideBranch({ 'a.qmd': 'A side\n' }) });
    const a = await openBound(e, 'a.qmd', 'A\n');
    const before = decisionCount(e);
    git(e.clone, 'switch', '-q', 'side');
    await closeGate(e);
    e.host.buffers.type(a, 'A typed\n');
    await e.settle(() => decisionCount(e) > before);
    await sleep(200);
    expect(e.host.buffers.getText(a)).toBe('A typed\n');
    expect(e.sync.docText('a.qmd')).not.toContain('typed');
    expect(att(e, 'a.qmd').bufferStale).toBe(true);
    expect(revertNotices(e)).toBe(1);
  });
});

/** A bound owner buffer on a.qmd: saved 'abc S' (the document and the baseline hold it), typed to 'abc S T' (unsaved), then `git stash`. */
async function ownerStash(e: CloneEnv) {
  const a = abs(e, 'a.qmd');
  await editDisk(e, 'a.qmd', 'abc S\n');
  await waitFor(() => e.sync.docText('a.qmd') === 'abc S\n' && att(e, 'a.qmd').baseline?.key === key('abc S\n'), 'S in the document and the baseline');
  e.host.buffers.open(a, 'abc S\n');
  await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
  e.host.buffers.type(a, 'abc S T\n');
  await waitFor(() => e.sync.docText('a.qmd') === 'abc S T\n', 'T in the document');
  git(e.clone, 'stash', '-q');
  e.host.watcher.fire('change', a);
  await e.settle(() => e.sync.cloneState()!.lastRows?.['a.qmd'] === 2);
  return a;
}

describe("an owner's row 2 on a bound file", () => {
  it('merges the disk at the baseline with the discard message: S leaves, T stays, one marked change', async () => {
    const e = await env({ 'a.qmd': 'abc\n' }, { owner: true });
    const a = await ownerStash(e);
    await waitFor(() => e.sync.docText('a.qmd') === 'abc T\n', 'S deleted, T kept');
    expect(await discardChanges(e, 'a.qmd')).toBe(1);
    expect((await events(e)).filter((x) => x.event === 'discarded' && x.path === 'a.qmd')).toHaveLength(1);
    expect(att(e, 'a.qmd').baseline!.key).toBe(key('abc\n'));
    expect(att(e, 'a.qmd').bufferStale).toBe(true); // dirty: the dirty-buffer rule
    expect(e.host.buffers.getText(a)).toBe('abc S T\n');
    expect(revertNotices(e)).toBe(1);
  });

  it('a second decision with the same state is not row 2 again', async () => {
    const e = await env({ 'a.qmd': 'abc\n' }, { owner: true });
    await ownerStash(e);
    await waitFor(() => e.sync.docText('a.qmd') === 'abc T\n', 'S deleted');
    git(e.clone, 'commit', '--allow-empty', '-q', '-m', 'again');
    await e.settle();
    expect(await discardChanges(e, 'a.qmd')).toBe(1);
  });

  it('the doubling scenario: Overwrite ends with T once, and the disk and buffer agree', async () => {
    const e = await env({ 'a.qmd': 'abc\n' }, { owner: true });
    const a = await ownerStash(e);
    await waitFor(() => e.sync.docText('a.qmd') === 'abc T\n', 'S deleted');
    await e.host.buffers.save(a);
    await waitFor(() => !att(e, 'a.qmd').bufferStale, 'leaves inert');
    await waitFor(() => e.sync.docText('a.qmd') === 'abc S T\n', 'the buffer text, once');
    expect(e.host.buffers.getText(a)).toBe('abc S T\n');
    expect(await fs.readFile(a, 'utf8')).toBe('abc S T\n');
    await waitFor(() => att(e, 'a.qmd').baseline?.key === key('abc S T\n'), 'the baseline');
  });

  it('Overwrite keeps a collaborator edit made in the inert window, each text once', async () => {
    const e = await env({ 'a.qmd': 'abc\n' }, { owner: true });
    const a = await ownerStash(e);
    await waitFor(() => e.sync.docText('a.qmd') === 'abc T\n', 'S deleted');
    await e.other.append(docIdOf(e, 'a.qmd'), 'C\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'abc T\nC\n', 'the collaborator edit');
    await e.host.buffers.save(a);
    await waitFor(() => e.sync.docText('a.qmd') === 'abc S T\nC\n' && e.host.buffers.getText(a) === 'abc S T\nC\n', 'both, once');
  });

  it('a clean bound buffer follows the document, with the merged change marked', async () => {
    const e = await env({ 'a.qmd': 'abc\n' }, { owner: true });
    const a = abs(e, 'a.qmd');
    await editDisk(e, 'a.qmd', 'abc S\n');
    await waitFor(() => att(e, 'a.qmd').baseline?.key === key('abc S\n'), 'baseline');
    e.host.buffers.open(a, 'abc S\n');
    await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
    git(e.clone, 'stash', '-q');
    e.host.watcher.fire('change', a);
    e.host.buffers.reloadClean(a, 'abc\n');
    await e.settle(() => e.sync.cloneState()!.lastRows?.['a.qmd'] === 2);
    await waitFor(() => e.sync.docText('a.qmd') === 'abc\n' && e.host.buffers.getText(a) === 'abc\n', 'document and buffer at the blob');
    expect(await discardChanges(e, 'a.qmd')).toBe(1);
    expect(att(e, 'a.qmd').bufferStale).toBe(false);
  });

  it('the popped text after a revert (BG): P in the disk, buffer, and document, nothing twice', async () => {
    const e = await env({ 'a.qmd': 'abc\n' }, { owner: true });
    const a = await ownerStash(e);
    await waitFor(() => e.sync.docText('a.qmd') === 'abc T\n', 'S deleted');
    e.host.buffers.reloadClean(a, 'abc\n'); // the user reverts
    await e.clock.advance(5);
    await waitFor(() => !att(e, 'a.qmd').bufferStale, 'leaves inert');
    git(e.clone, 'stash', 'pop', '-q');
    e.host.watcher.fire('change', a);
    e.host.buffers.reloadClean(a, 'abc S\n');
    await e.settle(() => e.sync.cloneState()!.lastRows?.['a.qmd'] === 1 || e.sync.cloneState()!.lastRows?.['a.qmd'] === 3);
    await waitFor(() => e.sync.docText('a.qmd') === 'abc S\n' && e.host.buffers.getText(a) === 'abc S\n', 'P everywhere');
    await e.host.buffers.save(a);
    await sleep(200);
    expect(e.sync.docText('a.qmd')).toBe('abc S\n');
    expect(await fs.readFile(a, 'utf8')).toBe('abc S\n');
  });
});

describe('who sets the discard message', () => {
  it("a clone's row 2 detach and an owner's row 1 edit carry no discard message", async () => {
    const c = await env({ 'a.qmd': 'abc\n' });
    await editDisk(c, 'a.qmd', 'abc S\n');
    await waitFor(() => c.sync.docText('a.qmd') === 'abc S\n', 'S');
    git(c.clone, 'stash', '-q');
    c.host.watcher.fire('change', abs(c, 'a.qmd'));
    await c.settle(() => c.sync.cloneState()!.lastRows?.['a.qmd'] === 2);
    expect(await discardChanges(c, 'a.qmd')).toBe(0);

    const o = await env({ 'a.qmd': 'abc\n' }, { owner: true });
    await editDisk(o, 'a.qmd', 'abc edit\n');
    await waitFor(() => o.sync.docText('a.qmd') === 'abc edit\n', 'edit');
    await sleep(100);
    expect(await discardChanges(o, 'a.qmd')).toBe(0);
  });
});

describe('GS-28a: a buffer that opens on stale disk text while the gate is closed', () => {
  it('a remote edit arrived, then the buffer opens: the lag is not typing, and the document keeps the remote edit', async () => {
    const e = await env({ 'a.qmd': 'A\n', 'b.qmd': 'B\n' });
    await waitFor(() => e.sync.attachmentOf('a.qmd')?.state === 'attached', 'the file to attach');
    await commitB(e);
    // the collaborator's edit reaches the document; the closed gate keeps it off the disk
    await e.other.append(docIdOf(e, 'a.qmd'), 'R\n');
    await waitFor(() => e.sync.docText('a.qmd') === 'A\nR\n', 'the remote edit in the document');
    // the buffer opens with the disk text, which lacks the remote edit; the binding is born suspended and cannot pull
    const a = abs(e, 'a.qmd');
    e.host.buffers.open(a, 'A\n');
    await waitFor(() => e.host.buffers.bindings.has(a), 'the binding');
    await e.settle();
    await sleep(200);
    expect(e.sync.docText('a.qmd')).toBe('A\nR\n');
    await waitFor(() => e.host.buffers.getText(a) === 'A\nR\n', 'the buffer takes the remote edit');
  });
});
