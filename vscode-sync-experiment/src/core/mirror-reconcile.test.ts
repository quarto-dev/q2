/**
 * GS-12e: mirror mode runs on the same `Attachments` store and `Reconciler` as clone mode (decision AZ), so the
 * extension has one disk-to-document merge path. A mirror's attachments are mode-neutral: `blob` and `gen` null and,
 * by decision BV, no baseline ever; every disk merge is `merge-at-current`.
 */
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import type { DocumentId } from '@automerge/automerge-repo';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import type { IndexDocument } from '@quarto/quarto-automerge-schema';
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { createProjectFolder } from './create-folder';
import { readProjectMeta } from './meta';
import { ProjectSync } from './project-sync';
import { Seeder, identity, makeFakeHost, readText, sleep, startHub, tempDir, waitFor, type FakeHost } from './test-support';
import { ensureWasm } from './wasm';

let hub: TestHub;
let parent: string;
let seeder: Seeder;
let host: FakeHost;
let syncs: ProjectSync[];

beforeAll(async () => {
  await ensureWasm();
  hub = await startHub();
});
afterAll(async () => {
  await hub.stop();
});
beforeEach(async () => {
  parent = await tempDir();
  seeder = new Seeder(hub);
  host = makeFakeHost();
  syncs = [];
});
afterEach(async () => {
  for (const s of syncs) await s.dispose().catch(() => {});
  await seeder.stop();
  await fs.rm(parent, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

const PNG = new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3]);

async function hubIndex(id: string): Promise<IndexDocument> {
  const h = await hub.repo.find<IndexDocument>(`automerge:${id}` as never);
  return h.doc() as IndexDocument;
}
async function hubDoc(docId: string): Promise<{ text?: string; content?: Uint8Array; hash?: string } | undefined> {
  const h = await hub.repo.find<{ text?: string; content?: Uint8Array; hash?: string }>(docId as DocumentId);
  return h.doc();
}
async function hubText(docId: string): Promise<string | undefined> {
  return (await hubDoc(docId))?.text;
}
async function startSync(id: string): Promise<{ sync: ProjectSync; root: string }> {
  const root = await createProjectFolder(id, parent, host.log, { syncServer: hub.url });
  const meta = await readProjectMeta(root);
  if (!meta) throw new Error('no project.json');
  const sync = new ProjectSync(root, meta, identity, host);
  syncs.push(sync);
  await sync.start();
  return { sync, root };
}
async function events(root: string): Promise<{ event: string; path: string }[]> {
  const text = (await readText(path.join(root, '.quarto-hub', 'events.jsonl'))) ?? '';
  return text
    .split('\n')
    .filter(Boolean)
    .map((l) => JSON.parse(l));
}

describe('mirror mode on the Reconciler (GS-12e)', () => {
  // Test 1, as far as decision BV allows: a mirror has no baseline, so it cannot fork at an older state. What it
  // guarantees is that a disk edit reaches the document with the document's other text intact, and that the disk is
  // not rewritten under the user.
  it('merges a disk edit into the document at its current state and leaves the disk alone', async () => {
    const id = await seeder.create({ 'a.qmd': 'A\nline two\n' });
    const { root } = await startSync(id);
    const abs = path.join(root, 'a.qmd');
    await fs.writeFile(abs, 'A\nline two\nuser line\n');
    host.watcher.fire('change', abs);
    await waitFor(async () => (await hubText((await hubIndex(id)).files['a.qmd']!)) === 'A\nline two\nuser line\n', 'the disk edit on the hub');
    expect(await readText(abs)).toBe('A\nline two\nuser line\n');
  });

  it('a hub edit is written to the disk, never reverted by a merge of the older disk text', async () => {
    const id = await seeder.create({ 'a.qmd': 'A\n' });
    const { root } = await startSync(id);
    const h = await seeder.repo.find<{ text: string }>(`automerge:${seeder.index.doc()!.files['a.qmd']}` as never);
    h.change((d) => {
      d.text = 'A\nremote\n';
    });
    await waitFor(async () => (await readText(path.join(root, 'a.qmd'))) === 'A\nremote\n', 'the remote edit on the disk');
    await sleep(200);
    expect(await hubText((await hubIndex(id)).files['a.qmd']!)).toBe('A\nremote\n');
  });

  it('a mirror attachment has no blob, no generation, and no baseline, and the mirror writes no record', async () => {
    const id = await seeder.create({ 'a.qmd': 'A\n', 'img.png': PNG });
    const { sync, root } = await startSync(id);
    const check = (): void => {
      for (const rel of ['a.qmd', 'img.png']) {
        const a = sync.attachmentOf(rel);
        expect(a, rel).toBeDefined();
        expect(a).toMatchObject({ blob: null, gen: null, baseline: null, state: 'attached' });
      }
    };
    check(); // after attach
    const abs = path.join(root, 'a.qmd');
    host.watcher.fire('change', abs); // a skipped-equal pass
    await sleep(100);
    check();
    const h = await seeder.repo.find<{ text: string }>(`automerge:${seeder.index.doc()!.files['a.qmd']}` as never);
    h.change((d) => {
      d.text = 'A2\n';
    });
    await waitFor(async () => (await readText(abs)) === 'A2\n', 'the step 6 write'); // a step 6 write
    check();
    await expect(fs.stat(path.join(root, '.quarto-hub', 'git-epochs.json'))).rejects.toThrow();
  });

  it('a binary disk event replaces the document content (decision BS)', async () => {
    const id = await seeder.create({ 'img.png': PNG });
    const { root } = await startSync(id);
    const abs = path.join(root, 'img.png');
    const next = new Uint8Array([...PNG, 7, 7]);
    await fs.writeFile(abs, next);
    host.watcher.fire('change', abs);
    await waitFor(
      async () => Buffer.from((await hubDoc((await hubIndex(id)).files['img.png']!))?.content ?? []).equals(Buffer.from(next)),
      'the new bytes on the hub',
    );
    expect(Buffer.from((await hubDoc((await hubIndex(id)).files['img.png']!))!.content!)).toEqual(Buffer.from(next));
    expect(new Uint8Array(await fs.readFile(abs))).toEqual(next);
  });

  it('a binary disk event with unchanged bytes produces no document change (5a)', async () => {
    const id = await seeder.create({ 'img.png': PNG });
    const { root } = await startSync(id);
    const abs = path.join(root, 'img.png');
    const docId = (await hubIndex(id)).files['img.png']!;
    await sleep(300); // the startup pass is done; the seeded bytes equal the disk's, so it changed nothing
    const h = await hub.repo.find<unknown>(docId as DocumentId);
    const before = JSON.stringify(h.heads());
    await fs.utimes(abs, new Date(), new Date(Date.now() + 5000)); // a new modification time, the same bytes
    host.watcher.fire('change', abs);
    await sleep(400);
    expect(JSON.stringify(h.heads())).toBe(before);
  });

  it('a mirror with an open buffer that saves, closes, then gets a disk event does not double (8)', async () => {
    const id = await seeder.create({ 'a.qmd': 'A\n' });
    const root = await createProjectFolder(id, parent, host.log, { syncServer: hub.url });
    const abs = path.join(root, 'a.qmd');
    host.buffers.open(abs, 'A\n');
    const meta = (await readProjectMeta(root))!;
    const sync = new ProjectSync(root, meta, identity, host);
    syncs.push(sync);
    await sync.start();
    expect(host.buffers.bindings.has(abs)).toBe(true);
    const docId = (await hubIndex(id)).files['a.qmd']!;

    host.buffers.type(abs, 'A typed\n');
    await waitFor(async () => (await hubText(docId)) === 'A typed\n', 'the typing on the hub');
    const h = await seeder.repo.find<{ text: string }>(`automerge:${docId}` as never);
    h.change((d) => {
      d.text = 'A typed\nremote\n';
    });
    await waitFor(() => host.buffers.getText(abs) === 'A typed\nremote\n', 'the remote edit in the buffer');

    await host.buffers.save(abs);
    host.buffers.close(abs);
    await sleep(100);
    const saved = (await readText(abs))!;
    await fs.writeFile(abs, saved + 'ext\n');
    host.watcher.fire('change', abs);
    await waitFor(async () => (await hubText(docId)) === 'A typed\nremote\next\n', 'the external edit on the hub');
    await sleep(200);
    expect(await hubText(docId)).toBe('A typed\nremote\next\n');
    expect(sync.attachmentOf('a.qmd')?.baseline).toBeNull();
  });

  it('logs edited-offline from the startup merge result, and not for a live disk edit (9)', async () => {
    const id = await seeder.create({ 'a.qmd': 'A\n', 'live.qmd': 'L\n' });
    const root = await createProjectFolder(id, parent, host.log, { syncServer: hub.url });
    await fs.writeFile(path.join(root, 'a.qmd'), 'A offline\n');
    const sync = new ProjectSync(root, (await readProjectMeta(root))!, identity, host);
    syncs.push(sync);
    await sync.start();
    expect(await events(root)).toContainEqual(expect.objectContaining({ event: 'edited-offline', path: 'a.qmd' }));
    const live = path.join(root, 'live.qmd');
    await fs.writeFile(live, 'L live\n');
    host.watcher.fire('change', live);
    await waitFor(async () => (await hubText((await hubIndex(id)).files['live.qmd']!)) === 'L live\n', 'the live edit on the hub');
    expect((await events(root)).filter((e) => e.event === 'edited-offline' && e.path === 'live.qmd')).toEqual([]);
  });

  it('project-sync.ts no longer holds the four old merge and write functions (7)', async () => {
    const src = await fs.readFile(path.join(__dirname, 'project-sync.ts'), 'utf8');
    for (const name of ['mergeDiskIntoDoc', 'onDocChange', 'onDiskChange']) expect(src, name).not.toContain(name);
    expect(src).not.toMatch(/\bwriteDoc\(rel: string, doc: FileDoc\)\s*:\s*Promise<void>\s*\{\s*await writeFileDoc/);
    expect(src).not.toMatch(/private async writeDoc\b/);
  });
});
