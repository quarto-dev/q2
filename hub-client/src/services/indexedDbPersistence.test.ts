import 'fake-indexeddb/auto';
import { IDBFactory } from 'fake-indexeddb';
import { Repo } from '@automerge/automerge-repo';
import { IndexedDBStorageAdapter } from '@automerge/automerge-repo-storage-indexeddb';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  createIndexedDbPersistenceAdapter,
  findPersistedDocument,
  PersistenceReporter,
  trackStorageAdapter,
} from './indexedDbPersistence';
import { repoStorageAdapter } from './ephemeralStorage';

let databaseCounter = 0;

function databaseName(): string {
  databaseCounter += 1;
  return `persistence-test-${databaseCounter}`;
}

function deferred(): { promise: Promise<void>; resolve: () => void } {
  let resolve!: () => void;
  const promise = new Promise<void>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

beforeEach(() => {
  Object.defineProperty(globalThis, 'indexedDB', {
    value: new IDBFactory(),
    configurable: true,
    writable: true,
  });
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

describe('IndexedDB persistence adapter', () => {
  it('round trips binary project and collection data across a fresh adapter', async () => {
    const database = databaseName();
    const reporter = new PersistenceReporter();
    const adapter = createIndexedDbPersistenceAdapter({ database, reporter });
    const projectSnapshot = new Uint8Array([0, 1, 127, 128, 255]);
    const collectionSnapshot = new Uint8Array([9, 8, 7]);

    await adapter.save(['project', 'snapshot', 'one'], projectSnapshot);
    await adapter.save(['project', 'incremental', 'two'], new Uint8Array([2, 3]));
    await adapter.save(['collection', 'snapshot', 'one'], collectionSnapshot);
    await adapter.whenIdle();

    expect(await adapter.load(['project', 'snapshot', 'one'])).toEqual(projectSnapshot);
    expect(await adapter.loadRange(['project'])).toEqual([
      { key: ['project', 'incremental', 'two'], data: new Uint8Array([2, 3]) },
      { key: ['project', 'snapshot', 'one'], data: projectSnapshot },
    ]);

    await adapter.close();
    const reopened = createIndexedDbPersistenceAdapter({ database, reporter });
    expect(await reopened.load(['project', 'snapshot', 'one'])).toEqual(projectSnapshot);
    expect(await reopened.load(['collection', 'snapshot', 'one'])).toEqual(collectionSnapshot);

    await reopened.remove(['project', 'incremental', 'two']);
    expect(await reopened.load(['project', 'incremental', 'two'])).toBeUndefined();
    expect(await reopened.load(['collection', 'snapshot', 'one'])).toEqual(collectionSnapshot);

    await reopened.removeRange(['project']);
    expect(await reopened.loadRange(['project'])).toEqual([]);
    expect(await reopened.loadRange(['collection'])).toEqual([
      { key: ['collection', 'snapshot', 'one'], data: collectionSnapshot },
    ]);
    await reopened.close();
  });

  it('keeps whenIdle pending until writes queued during the drain finish', async () => {
    const database = databaseName();
    const inner = new IndexedDBStorageAdapter(database);
    const firstGate = deferred();
    const secondGate = deferred();
    const save = inner.save.bind(inner);
    let calls = 0;
    vi.spyOn(inner, 'save').mockImplementation(async (key, data) => {
      calls += 1;
      if (calls === 1) await firstGate.promise;
      if (calls === 2) await secondGate.promise;
      await save(key, data);
    });
    const adapter = trackStorageAdapter(inner, new PersistenceReporter());

    const first = adapter.save(['project', 'snapshot', 'one'], new Uint8Array([1]));
    let idle = false;
    const idlePromise = adapter.whenIdle().then(() => {
      idle = true;
    });
    const second = adapter.save(['project', 'snapshot', 'two'], new Uint8Array([2]));

    await Promise.resolve();
    expect(idle).toBe(false);
    firstGate.resolve();
    await Promise.resolve();
    expect(idle).toBe(false);
    secondGate.resolve();

    await Promise.all([first, second, idlePromise]);
    expect(await adapter.load(['project', 'snapshot', 'two'])).toEqual(new Uint8Array([2]));
    await adapter.close();
  });

  it.each([
    ['load', 'SecurityError'],
    ['save', 'QuotaExceededError'],
    ['remove', 'UnknownError'],
    ['removeRange', 'QuotaExceededError'],
  ] as const)('reports and rejects %s failures without clearing them on later success', async (operation, name) => {
    const database = databaseName();
    const inner = new IndexedDBStorageAdapter(database);
    const reporter = new PersistenceReporter();
    const error = new DOMException(`${operation} failed`, name);
    vi.spyOn(inner, operation).mockRejectedValueOnce(error);
    const adapter = trackStorageAdapter(inner, reporter);

    const key = ['project', 'snapshot', 'one'];
    const result =
      operation === 'load'
        ? adapter.load(key)
        : operation === 'save'
          ? adapter.save(key, new Uint8Array([1]))
          : operation === 'remove'
            ? adapter.remove(key)
            : adapter.removeRange(key);

    await expect(result).rejects.toBe(error);
    await expect(adapter.whenIdle()).rejects.toThrow(AggregateError);
    expect(reporter.getSnapshot()).toMatchObject({ operation, error, key });

    await adapter.save(['unrelated'], new Uint8Array([2]));
    await expect(adapter.whenIdle()).rejects.toThrow(AggregateError);
    expect(reporter.getSnapshot()).toMatchObject({ operation, error, key });
    await adapter.close().catch(() => {});
  });

  it('fails instead of selecting memory storage when IndexedDB is unavailable in local mode', () => {
    vi.stubEnv('VITE_LOCAL_EDITOR', '1');
    vi.stubGlobal('indexedDB', undefined);

    expect(() => repoStorageAdapter()).toThrow();
  });

  it('uses the tracked IndexedDB adapter in local mode', () => {
    vi.stubEnv('VITE_LOCAL_EDITOR', '1');

    const adapter = repoStorageAdapter();

    expect(adapter).toHaveProperty('whenIdle');
  });

  it('reports malformed Automerge bytes loaded through a real Repo', async () => {
    const database = databaseName();
    const reporter = new PersistenceReporter();
    const adapter = createIndexedDbPersistenceAdapter({ database, reporter });
    const seedRepo = new Repo({ network: [] });
    const documentId = seedRepo.create<{ title: string }>().documentId;
    await seedRepo.shutdown();
    await adapter.save([documentId, 'snapshot', 'corrupt'], new Uint8Array([1, 2, 3, 4]));
    const repo = new Repo({ network: [], storage: adapter });
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});

    await expect(findPersistedDocument(repo, documentId, reporter)).rejects.toThrow(
      `Document ${documentId} is unavailable`,
    );

    expect(reporter.getSnapshot()).toMatchObject({
      operation: 'load',
      key: [documentId],
    });
    expect(consoleError).toHaveBeenCalled();
    await repo.shutdown();
  });
});
