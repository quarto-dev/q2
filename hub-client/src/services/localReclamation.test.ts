import 'fake-indexeddb/auto';
import { IDBFactory } from 'fake-indexeddb';
import { Repo } from '@automerge/automerge-repo';
import type { DocumentId } from '@automerge/automerge-repo';
import { IndexedDBStorageAdapter } from '@automerge/automerge-repo-storage-indexeddb';
import { next as A } from '@automerge/automerge';
import {
  createSyncClient,
  flushRepoWithStorage,
} from '@quarto/quarto-sync-client';
import type {
  BinaryDocumentContent,
  IndexDocument,
  ProjectSetDocument,
  SyncClient,
  SyncClientCallbacks,
} from '@quarto/quarto-sync-client';
import {
  projectSetKey,
  removeProjectFromSet,
} from '@quarto/quarto-automerge-schema';
import type { ProjectSetEntry } from '@quarto/quarto-automerge-schema';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  createIndexedDbPersistenceAdapter,
  persistenceReporter,
  PersistenceReporter,
  type TrackedStorageAdapter,
} from './indexedDbPersistence';
import { reclaimLocalFile, reclaimLocalProject } from './localReclamation';
import * as branchService from './branchService';
import * as projectSetService from './projectSetService';
import { addProject, getProjectByIndexDocId } from './projectStorage';
import {
  getCollectionPointers,
  setCollectionPointers,
} from './projectSetStorage';
import { getDb, resetDbPromise } from './storage/db';
import { STORES } from './storage/types';

function callbacks(): SyncClientCallbacks {
  return {
    onFileAdded: vi.fn(),
    onFileChanged: vi.fn(),
    onFileRemoved: vi.fn(),
    onConnectionChange: vi.fn(),
    onError: vi.fn(),
  };
}

const clients: SyncClient[] = [];
const adapters: Array<TrackedStorageAdapter | IndexedDBStorageAdapter> = [];

function trackedAdapter(reporter = new PersistenceReporter()): TrackedStorageAdapter {
  const adapter = createIndexedDbPersistenceAdapter({ reporter });
  adapters.push(adapter);
  return adapter;
}

function rawAdapter(): IndexedDBStorageAdapter {
  const adapter = new IndexedDBStorageAdapter();
  adapters.push(adapter);
  return adapter;
}

async function createProject(paths: string[] = ['main.qmd']) {
  const reporter = new PersistenceReporter();
  const storageAdapter = trackedAdapter(reporter);
  const client = createSyncClient(callbacks());
  clients.push(client);
  const created = await client.createNewProject({
    syncServer: 'local://browser',
    files: paths.map((path) => ({ path, content: `${path}\n`, contentType: 'text' as const })),
    storageAdapter,
    network: 'none',
  });
  return { client, created, reporter, storageAdapter };
}

function createCapture(
  client: SyncClient,
  path: string | null,
  prefixed = false,
): string {
  const repo = client.getRepo();
  const index = client.getIndexHandle();
  if (!repo || !index) throw new Error('Project is not connected');
  const capture = repo.create<BinaryDocumentContent>();
  capture.change((doc) => {
    doc.content = new Uint8Array([1, 2, 3]);
    doc.mimeType = 'application/x-engine-capture+gzip';
    doc.hash = 'capture';
  });
  if (path !== null) {
    index.change((doc) => {
      if (!doc.captures) doc.captures = {};
      doc.captures[path] = {
        captureDocId: `${prefixed ? 'automerge:' : ''}${capture.documentId}`,
        state: 'idle',
      };
    });
  }
  return capture.documentId;
}

async function createStoredIndex(
  files: Record<string, string>,
  captures: IndexDocument['captures'] = {},
): Promise<string> {
  const storage = rawAdapter();
  const repo = new Repo({ network: [], storage });
  const handle = repo.create<IndexDocument>();
  handle.change((doc) => {
    doc.files = files;
    doc.captures = captures;
    doc.version = 3;
  });
  await repo.flush();
  await repo.removeFromCache(handle.documentId);
  return handle.documentId;
}

function projectEntry(indexDocId: string): ProjectSetEntry {
  const now = new Date().toISOString();
  return {
    indexDocId,
    syncServer: 'local://browser',
    description: 'Project',
    addedAt: now,
    lastAccessed: now,
  };
}

async function createStoredProjectSet(indexDocId: string): Promise<string> {
  const storage = rawAdapter();
  const repo = new Repo({ network: [], storage });
  const handle = repo.create<ProjectSetDocument>();
  handle.change((doc) => {
    doc.projects = { [projectSetKey(indexDocId)]: projectEntry(indexDocId) };
    doc.version = 1;
  });
  await repo.flush();
  await repo.removeFromCache(handle.documentId);
  return handle.documentId;
}

async function storedChunks(documentId: string) {
  const fresh = new IndexedDBStorageAdapter();
  try {
    return await fresh.loadRange([documentId]);
  } finally {
    await fresh.close();
  }
}

async function expectStored(documentIds: string[], expected: boolean): Promise<void> {
  for (const documentId of documentIds) {
    expect((await storedChunks(documentId)).length > 0, documentId).toBe(expected);
  }
}

async function seedBranches(documentId: string): Promise<void> {
  const db = await getDb();
  const tx = db.transaction([STORES.BRANCH_METADATA, STORES.BRANCH_DOCUMENTS], 'readwrite');
  const branch = { id: 'branch-1', name: 'Branch', createdAt: 1 };
  tx.objectStore(STORES.BRANCH_METADATA).put({ docId: documentId, branches: [branch] });
  tx.objectStore(STORES.BRANCH_DOCUMENTS).put(
    A.save(A.from({ text: 'branch' })),
    [documentId, branch.id],
  );
  await tx.done;
}

async function storedBranchKeys(documentId: string): Promise<IDBValidKey[]> {
  const db = await getDb();
  const keys = await db.getAllKeys(STORES.BRANCH_DOCUMENTS);
  return keys.filter((key) => Array.isArray(key) && key[0] === documentId);
}

beforeEach(() => {
  Object.defineProperty(globalThis, 'indexedDB', {
    value: new IDBFactory(),
    configurable: true,
    writable: true,
  });
  vi.stubEnv('VITE_LOCAL_EDITOR', '1');
  resetDbPromise();
  branchService._resetForTesting({ keepStorage: true });
  persistenceReporter.clear();
});

afterEach(async () => {
  for (const client of clients.splice(0).reverse()) {
    if (client.getRepo()) await client.disconnect();
  }
  for (const adapter of adapters.splice(0).reverse()) {
    await adapter.close().catch(() => {});
  }
  branchService._resetForTesting({ keepStorage: true });
  resetDbPromise();
  persistenceReporter.clear();
  vi.restoreAllMocks();
  vi.unstubAllEnvs();
});

describe('local file reclamation', () => {
  it('reclaims only the deleted file and capture, including prefixed IDs, and removes branches', async () => {
    const project = await createProject(['main.qmd', 'keep.qmd']);
    const index = project.client.getIndexHandle()!;
    const fileId = index.doc()!.files['main.qmd']!;
    const keepId = index.doc()!.files['keep.qmd']!;
    const captureId = createCapture(project.client, 'main.qmd', true);
    await seedBranches(fileId);

    const result = await reclaimLocalFile({
      client: project.client,
      storageAdapter: project.storageAdapter,
      path: 'main.qmd',
      reporter: project.reporter,
    });
    await project.client.flush();

    expect(result.reclaimedDocumentIds).toEqual([fileId, captureId].sort());
    await expectStored([fileId, captureId], false);
    await expectStored([project.created.indexDocId, keepId], true);
    expect(index.doc()?.files['main.qmd']).toBeUndefined();
    expect(index.doc()?.captures?.['main.qmd']).toBeUndefined();
    expect(await storedBranchKeys(fileId)).toEqual([]);
    expect(project.reporter.getSnapshot()).toBeNull();
  });

  it('uses one full storage enumeration for each durable graph pass', async () => {
    const project = await createProject(['main.qmd', 'keep.qmd']);
    createCapture(project.client, 'main.qmd');
    const loadRange = vi.spyOn(project.storageAdapter, 'loadRange');

    await reclaimLocalFile({
      client: project.client,
      storageAdapter: project.storageAdapter,
      path: 'main.qmd',
      reporter: project.reporter,
    });

    expect(loadRange.mock.calls.map(([key]) => key)).toEqual([[], []]);
  });

  it('preserves file IDs shared with non-open indexes and captures shared only by sidecars', async () => {
    const project = await createProject(['main.qmd', 'other.qmd']);
    const index = project.client.getIndexHandle()!;
    const fileId = index.doc()!.files['main.qmd']!;
    const captureId = createCapture(project.client, 'main.qmd');
    const otherIndexId = await createStoredIndex(
      { 'shared.qmd': fileId },
      { 'shared.qmd': { captureDocId: `automerge:${captureId}`, state: 'idle' } },
    );
    await seedBranches(fileId);

    const result = await reclaimLocalFile({
      client: project.client,
      storageAdapter: project.storageAdapter,
      path: 'main.qmd',
      reporter: project.reporter,
    });
    await project.client.flush();

    expect(result.reclaimedDocumentIds).toEqual([]);
    await expectStored([fileId, captureId, otherIndexId], true);
    expect(await storedBranchKeys(fileId)).toHaveLength(1);
  });

  it('honors a durable reference introduced after the initial snapshot', async () => {
    const project = await createProject();
    const fileId = project.client.getIndexHandle()!.doc()!.files['main.qmd']!;
    const captureId = createCapture(project.client, 'main.qmd');
    const otherIndexId = await createStoredIndex({});
    const originalLoadRange = project.storageAdapter.loadRange.bind(project.storageAdapter);
    let injected = false;
    vi.spyOn(project.storageAdapter, 'loadRange').mockImplementation(async (key) => {
      if (!injected && key.length === 0) {
        injected = true;
        const storage = rawAdapter();
        const repo = new Repo({ network: [], storage });
        const other = await repo.find<IndexDocument>(otherIndexId as DocumentId);
        other.change((doc) => {
          doc.files['late.qmd'] = fileId;
        });
        await repo.flush();
      }
      return originalLoadRange(key);
    });

    const result = await reclaimLocalFile({
      client: project.client,
      storageAdapter: project.storageAdapter,
      path: 'main.qmd',
      reporter: project.reporter,
    });

    expect(injected).toBe(true);
    expect(result.reclaimedDocumentIds).toEqual([captureId]);
    await expectStored([fileId], true);
    await expectStored([captureId], false);
  });

  it('rechecks references after reading the durable graph before deleting bytes', async () => {
    const project = await createProject();
    const fileId = project.client.getIndexHandle()!.doc()!.files['main.qmd']!;
    const otherIndexId = await createStoredIndex({});
    const originalLoadRange = project.storageAdapter.loadRange.bind(project.storageAdapter);
    let injected = false;
    vi.spyOn(project.storageAdapter, 'loadRange').mockImplementation(async (key) => {
      const chunks = await originalLoadRange(key);
      if (!injected && key.length === 0) {
        injected = true;
        const storage = rawAdapter();
        const repo = new Repo({ network: [], storage });
        const other = await repo.find<IndexDocument>(otherIndexId as DocumentId);
        other.change((doc) => {
          doc.files['late.qmd'] = fileId;
        });
        await repo.flush();
      }
      return chunks;
    });

    const result = await reclaimLocalFile({
      client: project.client,
      storageAdapter: project.storageAdapter,
      path: 'main.qmd',
      reporter: project.reporter,
    });

    expect(injected).toBe(true);
    expect(result.reclaimedDocumentIds).toEqual([]);
    await expectStored([fileId, otherIndexId], true);
  });

  it('attempts no byte or branch reclamation when the flush barrier fails', async () => {
    const project = await createProject();
    const fileId = project.client.getIndexHandle()!.doc()!.files['main.qmd']!;
    const captureId = createCapture(project.client, 'main.qmd');
    await seedBranches(fileId);
    await project.client.flush();
    const failure = new Error('flush failed');
    vi.spyOn(project.client, 'flush').mockRejectedValueOnce(failure);
    const removeRange = vi.spyOn(project.storageAdapter, 'removeRange');

    await expect(reclaimLocalFile({
      client: project.client,
      storageAdapter: project.storageAdapter,
      path: 'main.qmd',
      reporter: project.reporter,
    })).rejects.toBe(failure);

    expect(removeRange).not.toHaveBeenCalled();
    await expectStored([fileId, captureId], true);
    expect(await storedBranchKeys(fileId)).toHaveLength(1);
    expect(project.reporter.getSnapshot()).toMatchObject({ operation: 'flush', error: failure });
    await project.client.flush();
  });

  it('aborts on undecodable durable documents instead of treating them as reference-free', async () => {
    const project = await createProject();
    const fileId = project.client.getIndexHandle()!.doc()!.files['main.qmd']!;
    const captureId = createCapture(project.client, 'main.qmd');
    const malformedRepo = new Repo({ network: [] });
    const malformedId = malformedRepo.create().documentId;
    await project.storageAdapter.save([malformedId, 'snapshot', 'bad'], new Uint8Array([1, 2, 3]));
    const removeRange = vi.spyOn(project.storageAdapter, 'removeRange');

    await expect(reclaimLocalFile({
      client: project.client,
      storageAdapter: project.storageAdapter,
      path: 'main.qmd',
      reporter: project.reporter,
    })).rejects.toThrow();

    expect(removeRange).not.toHaveBeenCalled();
    await expectStored([fileId, captureId], true);
    expect(project.reporter.getSnapshot()).toMatchObject({ operation: 'load' });
  });

  it('aborts when an enumerated stored document has no readable snapshot or increments', async () => {
    const project = await createProject();
    const fileId = project.client.getIndexHandle()!.doc()!.files['main.qmd']!;
    const captureId = createCapture(project.client, 'main.qmd');
    const unavailableRepo = new Repo({ network: [] });
    const unavailableId = unavailableRepo.create().documentId;
    await project.storageAdapter.save(
      [unavailableId, 'sync-state', 'peer'],
      new Uint8Array([1]),
    );
    const removeRange = vi.spyOn(project.storageAdapter, 'removeRange');

    await expect(reclaimLocalFile({
      client: project.client,
      storageAdapter: project.storageAdapter,
      path: 'main.qmd',
      reporter: project.reporter,
    })).rejects.toThrow('Stored Automerge document is unavailable');

    expect(removeRange).not.toHaveBeenCalled();
    await expectStored([fileId, captureId], true);
    expect(project.reporter.getSnapshot()).toMatchObject({ operation: 'load' });
  });

  it('aborts on malformed durable document shapes', async () => {
    const project = await createProject();
    const fileId = project.client.getIndexHandle()!.doc()!.files['main.qmd']!;
    const storage = rawAdapter();
    const repo = new Repo({ network: [], storage });
    const malformed = repo.create<{ unexpected: boolean }>();
    malformed.change((doc) => {
      doc.unexpected = true;
    });
    await repo.flush();
    const removeRange = vi.spyOn(project.storageAdapter, 'removeRange');

    await expect(reclaimLocalFile({
      client: project.client,
      storageAdapter: project.storageAdapter,
      path: 'main.qmd',
      reporter: project.reporter,
    })).rejects.toThrow('Malformed stored Automerge document');

    expect(removeRange).not.toHaveBeenCalled();
    await expectStored([fileId, malformed.documentId], true);
  });

  it('aborts on malformed stored document IDs instead of filtering them out', async () => {
    const project = await createProject();
    const fileId = project.client.getIndexHandle()!.doc()!.files['main.qmd']!;
    await project.storageAdapter.save(
      ['not a valid document id', 'snapshot', 'bad'],
      new Uint8Array([1, 2, 3]),
    );
    const removeRange = vi.spyOn(project.storageAdapter, 'removeRange');

    await expect(reclaimLocalFile({
      client: project.client,
      storageAdapter: project.storageAdapter,
      path: 'main.qmd',
      reporter: project.reporter,
    })).rejects.toThrow('Malformed stored Automerge document ID');

    expect(removeRange).not.toHaveBeenCalled();
    await expectStored([fileId], true);
    expect(project.reporter.getSnapshot()).toMatchObject({ operation: 'load' });
  });

  it('leaves recoverable orphan bytes and live branches after a partial removeRange failure', async () => {
    const project = await createProject();
    const fileId = project.client.getIndexHandle()!.doc()!.files['main.qmd']!;
    const captureId = createCapture(project.client, 'main.qmd');
    await seedBranches(fileId);
    const failure = new Error('second range failed');
    const originalRemoveRange = project.storageAdapter.removeRange.bind(project.storageAdapter);
    let calls = 0;
    vi.spyOn(project.storageAdapter, 'removeRange').mockImplementation(async (key) => {
      calls += 1;
      if (calls === 2) throw failure;
      return originalRemoveRange(key);
    });

    await expect(reclaimLocalFile({
      client: project.client,
      storageAdapter: project.storageAdapter,
      path: 'main.qmd',
      reporter: project.reporter,
    })).rejects.toBe(failure);

    const remaining = (await storedChunks(fileId)).length + (await storedChunks(captureId)).length;
    expect(remaining).toBe(1);
    expect(await storedBranchKeys(fileId)).toHaveLength(1);
    expect(project.reporter.getSnapshot()).toMatchObject({ operation: 'removeRange', error: failure });
  });

  it('reports branch transaction failure only after file bytes were reclaimed', async () => {
    const project = await createProject();
    const fileId = project.client.getIndexHandle()!.doc()!.files['main.qmd']!;
    const captureId = createCapture(project.client, 'main.qmd');
    await seedBranches(fileId);
    const originalDelete = IDBObjectStore.prototype.delete;
    vi.spyOn(IDBObjectStore.prototype, 'delete').mockImplementation(function (key) {
      const request = Reflect.apply(originalDelete, this, [key]) as IDBRequest;
      if (this.name === STORES.BRANCH_METADATA && key === fileId) {
        request.addEventListener('success', () => request.transaction?.abort(), { once: true });
      }
      return request;
    });

    await expect(reclaimLocalFile({
      client: project.client,
      storageAdapter: project.storageAdapter,
      path: 'main.qmd',
      reporter: project.reporter,
    })).rejects.toThrow();

    await expectStored([fileId, captureId], false);
    expect(await storedBranchKeys(fileId)).toHaveLength(1);
    expect(project.reporter.getSnapshot()).toMatchObject({ operation: 'remove' });
  });

  it('leaves capture references and all bytes untouched by ordinary deleteFile', async () => {
    const project = await createProject();
    const index = project.client.getIndexHandle()!;
    const fileId = index.doc()!.files['main.qmd']!;
    const captureId = createCapture(project.client, 'main.qmd');

    project.client.deleteFile('main.qmd');
    await project.client.flush();

    expect(index.doc()?.captures?.['main.qmd']?.captureDocId).toBe(captureId);
    await expectStored([fileId, captureId], true);
  });
});

describe('local project reclamation', () => {
  it('removes membership and metadata, preserves tombstones and pointers, and reclaims the closure', async () => {
    const project = await createProject();
    const indexId = project.created.indexDocId;
    const fileId = project.client.getIndexHandle()!.doc()!.files['main.qmd']!;
    const captureId = createCapture(project.client, 'main.qmd');
    const orphanCaptureId = createCapture(project.client, 'orphan.qmd');
    project.client.getIndexHandle()!.change((doc) => {
      delete doc.files['orphan.qmd'];
    });
    await addProject(`automerge:${indexId}`, 'local://browser');
    await seedBranches(fileId);

    const setStorage = rawAdapter();
    const setRepo = new Repo({ network: [], storage: setStorage });
    const setHandle = setRepo.create<ProjectSetDocument>();
    setHandle.change((doc) => {
      doc.projects = { [projectSetKey(indexId)]: projectEntry(`automerge:${indexId}`) };
      doc.version = 1;
    });
    await setRepo.flush();
    await setCollectionPointers([{
      projectSetDocId: setHandle.documentId,
      syncServer: 'local://browser',
    }]);
    vi.spyOn(projectSetService, 'listCollections').mockReturnValue([{
      docId: setHandle.documentId,
      syncServer: 'local://browser',
      entries: [projectEntry(indexId)],
      isRoot: true,
    }]);
    vi.spyOn(projectSetService, 'removeProjectFromCollection').mockImplementation((_id, target) => {
      setHandle.change((doc) => removeProjectFromSet(doc, target));
    });
    vi.spyOn(projectSetService, 'flush').mockImplementation(() =>
      flushRepoWithStorage(setRepo, setStorage));

    const result = await reclaimLocalProject({
      client: project.client,
      indexDocId: indexId,
      storageAdapter: project.storageAdapter,
      reporter: project.reporter,
    });
    await project.client.flush();
    await setRepo.flush();

    expect(result.reclaimedDocumentIds).toEqual(
      [indexId, fileId, captureId, orphanCaptureId].sort(),
    );
    await expectStored([indexId, fileId, captureId, orphanCaptureId], false);
    await expectStored([setHandle.documentId], true);
    expect(setHandle.doc()?.projects).toEqual({});
    expect(setHandle.doc()?.tombstones?.[projectSetKey(indexId)]).toEqual(expect.any(String));
    expect(await getProjectByIndexDocId(indexId)).toBeUndefined();
    expect(await getProjectByIndexDocId(`automerge:${indexId}`)).toBeUndefined();
    expect(await getCollectionPointers()).toEqual([{
      projectSetDocId: setHandle.documentId,
      syncServer: 'local://browser',
    }]);
    expect(await storedBranchKeys(fileId)).toEqual([]);
  });

  it('cleans reclaimed branch records in one transaction with bounded cursors', async () => {
    const project = await createProject(['one.qmd', 'two.qmd']);
    const files = project.client.getIndexHandle()!.doc()!.files;
    const fileIds = [files['one.qmd']!, files['two.qmd']!];
    const retainedDocId = 'retained-document';
    for (const documentId of [...fileIds, retainedDocId]) await seedBranches(documentId);
    const db = await getDb();
    let branchWriteTransactions = 0;
    const transaction = db.transaction.bind(db);
    vi.spyOn(db, 'transaction').mockImplementation((storeNames, mode, options) => {
      if (mode === 'readwrite' && Array.isArray(storeNames) &&
          storeNames.includes(STORES.BRANCH_METADATA) &&
          storeNames.includes(STORES.BRANCH_DOCUMENTS)) {
        branchWriteTransactions += 1;
      }
      return transaction(storeNames, mode, options);
    });
    const branchCursorRanges: unknown[] = [];
    const openCursor = IDBObjectStore.prototype.openCursor;
    vi.spyOn(IDBObjectStore.prototype, 'openCursor').mockImplementation(function (
      this: IDBObjectStore,
      ...args: Parameters<IDBObjectStore['openCursor']>
    ) {
      if (this.name === STORES.BRANCH_DOCUMENTS) branchCursorRanges.push(args[0]);
      return Reflect.apply(openCursor, this, args) as ReturnType<IDBObjectStore['openCursor']>;
    });

    await reclaimLocalProject({
      client: project.client,
      indexDocId: project.created.indexDocId,
      storageAdapter: project.storageAdapter,
      reporter: project.reporter,
    });

    expect(branchWriteTransactions).toBe(1);
    expect(branchCursorRanges.every((range) => range instanceof IDBKeyRange)).toBe(true);
    const ranges = branchCursorRanges as IDBKeyRange[];
    expect(ranges.map((range) => (range.lower as string[])[0]).sort()).toEqual([...fileIds].sort());
    expect(ranges.map((range) => (range.upper as string[])[0]).sort()).toEqual([...fileIds].sort());
    for (const documentId of fileIds) expect(await storedBranchKeys(documentId)).toEqual([]);
    expect(await storedBranchKeys(retainedDocId)).toHaveLength(1);
  });

  it('reclaims a closed project from its durable index snapshot', async () => {
    const project = await createProject();
    const indexId = project.created.indexDocId;
    const fileId = project.client.getIndexHandle()!.doc()!.files['main.qmd']!;
    const captureId = createCapture(project.client, 'main.qmd');
    await project.client.disconnect({ flush: true });

    const result = await reclaimLocalProject({
      indexDocId: `automerge:${indexId}`,
      storageAdapter: project.storageAdapter,
      reporter: project.reporter,
    });

    expect(result.reclaimedDocumentIds).toEqual([indexId, fileId, captureId].sort());
    await expectStored([indexId, fileId, captureId], false);
  });

  it('attempts no byte reclamation when the project-set flush fails', async () => {
    const project = await createProject();
    const indexId = project.created.indexDocId;
    const fileId = project.client.getIndexHandle()!.doc()!.files['main.qmd']!;
    const captureId = createCapture(project.client, 'main.qmd');
    await project.client.flush();
    await seedBranches(fileId);
    const failure = new Error('project-set flush failed');
    vi.spyOn(projectSetService, 'flush').mockRejectedValueOnce(failure);
    const removeRange = vi.spyOn(project.storageAdapter, 'removeRange');

    await expect(reclaimLocalProject({
      client: project.client,
      indexDocId: indexId,
      storageAdapter: project.storageAdapter,
      reporter: project.reporter,
    })).rejects.toBe(failure);

    expect(removeRange).not.toHaveBeenCalled();
    await expectStored([indexId, fileId, captureId], true);
    expect(await storedBranchKeys(fileId)).toHaveLength(1);
    expect(project.reporter.getSnapshot()).toMatchObject({ operation: 'flush', error: failure });
  });

  it('keeps the entire closure live when another stored index references the target index', async () => {
    const project = await createProject();
    const indexId = project.created.indexDocId;
    const fileId = project.client.getIndexHandle()!.doc()!.files['main.qmd']!;
    const captureId = createCapture(project.client, 'main.qmd');
    const otherIndexId = await createStoredIndex({ 'project-alias.qmd': indexId });
    await seedBranches(fileId);

    const result = await reclaimLocalProject({
      client: project.client,
      indexDocId: indexId,
      storageAdapter: project.storageAdapter,
      reporter: project.reporter,
    });
    await project.client.flush();

    expect(result.reclaimedDocumentIds).toEqual([]);
    await expectStored([indexId, fileId, captureId, otherIndexId], true);
    expect(await storedBranchKeys(fileId)).toHaveLength(1);
  });

  it('keeps the closure live when a non-open project set still has membership', async () => {
    const project = await createProject();
    const indexId = project.created.indexDocId;
    const fileId = project.client.getIndexHandle()!.doc()!.files['main.qmd']!;
    const captureId = createCapture(project.client, 'main.qmd');
    const setId = await createStoredProjectSet(`automerge:${indexId}`);

    const result = await reclaimLocalProject({
      client: project.client,
      indexDocId: indexId,
      storageAdapter: project.storageAdapter,
      reporter: project.reporter,
    });
    await project.client.flush();

    expect(result.reclaimedDocumentIds).toEqual([]);
    await expectStored([indexId, fileId, captureId, setId], true);
  });
});
