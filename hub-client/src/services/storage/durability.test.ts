import 'fake-indexeddb/auto';
import { IDBFactory } from 'fake-indexeddb';
import { openDB } from 'idb';
import type { IDBPDatabase } from 'idb';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  addProject,
  deleteProject,
  deleteProjectByIndexDocId,
  getProjectByIndexDocId,
  importData,
  listProjects,
  touchProject,
  updateProject,
} from '../projectStorage';
import {
  clearProjectSetPointer,
  getCollectionPointers,
  setCollectionPointers,
  setProjectSetPointer,
} from '../projectSetStorage';
import {
  getUserIdentity,
  resetUserIdentity,
  updateUserColor,
  updateUserName,
} from '../userSettings';
import { reconcileIntoConnectedProjectSet } from '../projectSetReconciler';
import * as projectSetService from '../projectSetService';
import { persistenceReporter } from '../indexedDbPersistence';
import { getDb, resetDbPromise } from './db';
import * as storageIndex from './index';
import { CURRENT_SCHEMA_VERSION, migratePointerToCollections } from './migrations';
import { getSchemaVersion, runMigrations } from './migrationRunner';
import { DB_NAME, STORES } from './types';
import type { ProjectEntry } from '@quarto/preview-renderer/types/project';

vi.mock('../projectSetService', () => ({
  isConnected: vi.fn(),
  listProjects: vi.fn(),
  addProjectsBulk: vi.fn(),
  getRootTombstones: vi.fn(),
}));

vi.mock('./index', async (importOriginal) => {
  const actual = await importOriginal<typeof import('./index')>();
  return { ...actual, getDb: vi.fn(actual.getDb) };
});

function observeTransactionRejections(db: IDBPDatabase): void {
  const transaction = db.transaction.bind(db);
  vi.spyOn(db, 'transaction').mockImplementation((storeNames, mode, options) => {
    const tx = transaction(storeNames, mode, options);
    void tx.done.catch(() => {});
    return tx;
  });
}

function holdReadwriteTransaction(db: IDBPDatabase): {
  requested: Promise<void>;
  release: () => void;
} {
  let release!: () => void;
  let markRequested!: () => void;
  const gate = new Promise<void>((resolve) => { release = resolve; });
  const requested = new Promise<void>((resolve) => { markRequested = resolve; });
  const transaction = db.transaction.bind(db);
  let held = false;
  vi.spyOn(db, 'transaction').mockImplementation((storeNames, mode, options) => {
    const tx = transaction(storeNames, mode, options);
    if (mode !== 'readwrite' || held) return tx;
    held = true;
    return new Proxy(tx, {
      get(target, property) {
        if (property === 'done') {
          markRequested();
          return target.done.then(() => gate);
        }
        const value = Reflect.get(target, property, target) as unknown;
        return typeof value === 'function' ? value.bind(target) : value;
      },
    });
  });
  return { requested, release };
}

function abortWrite(method: 'put' | 'delete', successfulRequest = 1): void {
  const original = IDBObjectStore.prototype[method];
  let requestCount = 0;
  const implementation = function (this: IDBObjectStore, ...args: unknown[]): IDBRequest {
    const request = Reflect.apply(original, this, args) as IDBRequest;
    requestCount += 1;
    if (requestCount === successfulRequest) {
      request.addEventListener('success', () => request.transaction!.abort(), { once: true });
    }
    return request;
  };
  vi.spyOn(IDBObjectStore.prototype, method).mockImplementation(implementation as typeof original);
}

async function reopenDatabase(): Promise<void> {
  (await getDb()).close();
  resetDbPromise();
}

function exportedProject(indexDocId: string): string {
  return JSON.stringify({
    schemaVersion: CURRENT_SCHEMA_VERSION,
    exportedAt: '2026-01-01T00:00:00.000Z',
    projects: [{
      id: 'imported-id',
      indexDocId,
      syncServer: '/ws',
      description: 'Imported',
      createdAt: '2026-01-01T00:00:00.000Z',
      lastAccessed: '2026-01-01T00:00:00.000Z',
    }],
  });
}

beforeEach(() => {
  Object.defineProperty(globalThis, 'indexedDB', {
    value: new IDBFactory(),
    configurable: true,
    writable: true,
  });
  resetDbPromise();
  persistenceReporter.clear();
  vi.mocked(storageIndex.getDb).mockImplementation(getDb);
  vi.mocked(projectSetService.isConnected).mockReset().mockReturnValue(true);
  vi.mocked(projectSetService.listProjects).mockReset().mockReturnValue([]);
  vi.mocked(projectSetService.addProjectsBulk).mockReset().mockReturnValue(1);
  vi.mocked(projectSetService.getRootTombstones).mockReset().mockReturnValue({});
});

afterEach(async () => {
  vi.restoreAllMocks();
  const db = await getDb().catch(() => null);
  db?.close();
  resetDbPromise();
  persistenceReporter.clear();
  vi.unstubAllGlobals();
});

describe('real IndexedDB consumers', () => {
  it('preserves project index ordering and keys across reopen', async () => {
    const oldest = await addProject('automerge:a', '/ws', 'Oldest');
    const newest = await addProject('automerge:b', '/ws', 'Newest');
    const middle = await addProject('automerge:c', '/ws', 'Middle');
    await updateProject({ ...oldest, lastAccessed: '2026-01-01T00:00:00.000Z' });
    await updateProject({ ...newest, lastAccessed: '2026-01-03T00:00:00.000Z' });
    await updateProject({ ...middle, lastAccessed: '2026-01-02T00:00:00.000Z' });

    await reopenDatabase();

    expect((await listProjects()).map((project) => project.id)).toEqual([
      newest.id,
      middle.id,
      oldest.id,
    ]);
    const db = await getDb();
    const key = await db.transaction(STORES.PROJECTS, 'readonly')
      .objectStore(STORES.PROJECTS)
      .index('indexDocId')
      .getKey('automerge:a');
    expect(key).toBe(oldest.id);
  });

  it('preserves pointer arrays and identity across reopen', async () => {
    await setProjectSetPointer('automerge:root', '/ws');
    await setCollectionPointers([
      { projectSetDocId: 'automerge:team', syncServer: '/ws' },
      { projectSetDocId: 'automerge:root', syncServer: '/ws' },
    ]);
    const identity = await getUserIdentity();
    await updateUserName('Durable Name');
    await updateUserColor('#a1b2c3');

    await reopenDatabase();

    expect((await getCollectionPointers()).map((pointer) => pointer.projectSetDocId)).toEqual([
      'automerge:root',
      'automerge:team',
    ]);
    expect(await getUserIdentity()).toMatchObject({
      userId: identity.userId,
      userName: 'Durable Name',
      userColor: '#a1b2c3',
    });
  });

  it('purges tombstone-losing projects through the real database', async () => {
    const stale = await addProject('automerge:stale', '/ws', 'Stale');
    const fresh = await addProject('automerge:fresh', '/ws', 'Fresh');
    await updateProject({ ...stale, lastAccessed: '2026-01-01T00:00:00.000Z' });
    await updateProject({ ...fresh, lastAccessed: '2026-01-03T00:00:00.000Z' });
    vi.mocked(projectSetService.getRootTombstones).mockReturnValue({
      stale: '2026-01-02T00:00:00.000Z',
      fresh: '2026-01-02T00:00:00.000Z',
    });

    expect(await reconcileIntoConnectedProjectSet()).toBe(1);

    expect(await getProjectByIndexDocId('automerge:stale')).toBeUndefined();
    expect(await getProjectByIndexDocId('automerge:fresh')).toMatchObject({ id: fresh.id });
    expect(projectSetService.addProjectsBulk).toHaveBeenCalledWith([
      expect.objectContaining({ indexDocId: 'automerge:fresh' }),
    ]);
  });

  it('upgrades an existing project database without replacing its records', async () => {
    const project: ProjectEntry = {
      id: 'existing-project',
      indexDocId: 'automerge:existing',
      syncServer: '/ws',
      description: 'Existing',
      createdAt: '2026-01-01T00:00:00.000Z',
      lastAccessed: '2026-01-01T00:00:00.000Z',
    };
    const oldDb = await openDB(DB_NAME, 1, {
      upgrade(db) {
        const store = db.createObjectStore(STORES.PROJECTS, { keyPath: 'id' });
        store.createIndex('indexDocId', 'indexDocId', { unique: true });
        store.createIndex('lastAccessed', 'lastAccessed');
      },
    });
    await oldDb.put(STORES.PROJECTS, project);
    oldDb.close();
    resetDbPromise();

    const db = await getDb();

    expect(db.objectStoreNames.contains(STORES.USER_SETTINGS)).toBe(true);
    expect(db.objectStoreNames.contains(STORES.PROJECT_SET)).toBe(true);
    expect(db.objectStoreNames.contains(STORES.BRANCH_METADATA)).toBe(true);
    expect(db.objectStoreNames.contains(STORES.BRANCH_DOCUMENTS)).toBe(true);
    expect(await getSchemaVersion(db)).toBe(CURRENT_SCHEMA_VERSION);
    expect(await getProjectByIndexDocId(project.indexDocId)).toEqual(project);
    const identity = await getUserIdentity();
    await reopenDatabase();
    expect((await getUserIdentity()).userId).toBe(identity.userId);
  });

  it('adds branch stores to a current database without replacing any existing store or record', async () => {
    const project: ProjectEntry = {
      id: 'existing-project',
      indexDocId: 'automerge:existing',
      syncServer: '/ws',
      description: 'Existing',
      createdAt: '2026-01-01T00:00:00.000Z',
      lastAccessed: '2026-01-01T00:00:00.000Z',
    };
    const identity = {
      key: 'identity',
      userId: 'existing-user',
      userName: 'Existing User',
      userColor: '#a1b2c3',
      createdAt: '2026-01-01T00:00:00.000Z',
      updatedAt: '2026-01-01T00:00:00.000Z',
    };
    const pointer = {
      key: 'collections',
      collections: [{ projectSetDocId: 'automerge:root', syncServer: '/ws' }],
    };
    const oldDb = await openDB(DB_NAME, 4, {
      upgrade(db) {
        const projects = db.createObjectStore(STORES.PROJECTS, { keyPath: 'id' });
        projects.createIndex('indexDocId', 'indexDocId', { unique: true });
        projects.createIndex('lastAccessed', 'lastAccessed');
        db.createObjectStore(STORES.META, { keyPath: 'key' });
        db.createObjectStore(STORES.USER_SETTINGS, { keyPath: 'key' });
        db.createObjectStore(STORES.PROJECT_SET, { keyPath: 'key' });
      },
    });
    await oldDb.put(STORES.PROJECTS, project);
    await oldDb.put(STORES.USER_SETTINGS, identity);
    await oldDb.put(STORES.PROJECT_SET, pointer);
    await oldDb.put(STORES.META, { key: 'schema', version: 5, migrationsApplied: [] });
    oldDb.close();
    resetDbPromise();

    const db = await getDb();

    expect(Array.from(db.objectStoreNames)).toEqual(expect.arrayContaining([
      STORES.META,
      STORES.PROJECTS,
      STORES.USER_SETTINGS,
      STORES.PROJECT_SET,
      STORES.BRANCH_METADATA,
      STORES.BRANCH_DOCUMENTS,
    ]));
    expect(await db.get(STORES.PROJECTS, project.id)).toEqual(project);
    expect(await db.get(STORES.USER_SETTINGS, 'identity')).toEqual(identity);
    expect(await db.get(STORES.PROJECT_SET, 'collections')).toEqual(pointer);
    expect(await getSchemaVersion(db)).toBe(CURRENT_SCHEMA_VERSION);
  });
});

describe('readwrite transaction completion', () => {
  it('does not resolve a project write before its transaction completes', async () => {
    const realDb = await getDb();
    const db = {
      put: realDb.put.bind(realDb),
      transaction: realDb.transaction.bind(realDb),
    } as IDBPDatabase;
    vi.mocked(storageIndex.getDb).mockResolvedValueOnce(db);
    const transaction = holdReadwriteTransaction(db);

    const write = addProject('automerge:committed', '/ws', 'Committed');
    const first = await Promise.race([
      write.then(() => 'write' as const),
      transaction.requested.then(() => 'transaction' as const),
    ]);

    expect(first).toBe('transaction');
    transaction.release();
    await write;
  });

  it.each([
    'addProject',
    'updateProject',
    'touchProject',
    'importData',
    'setProjectSetPointer',
    'setCollectionPointers',
    'updateUserName',
    'updateUserColor',
    'resetUserIdentity',
  ] as const)('%s rejects and reports when its transaction aborts after the request succeeds', async (operation) => {
    const project = await addProject('automerge:existing', '/ws', 'Existing');
    await setProjectSetPointer('automerge:root', '/ws');
    observeTransactionRejections(await getDb());
    abortWrite('put');

    const writes = {
      addProject: () => addProject('automerge:new', '/ws', 'New'),
      updateProject: () => updateProject({ ...project, description: 'Updated' }),
      touchProject: () => touchProject(project.id),
      importData: () => importData(exportedProject('automerge:imported')),
      setProjectSetPointer: () => setProjectSetPointer('automerge:new-root', '/ws'),
      setCollectionPointers: () => setCollectionPointers([
        { projectSetDocId: 'automerge:team', syncServer: '/ws' },
      ]),
      updateUserName: () => updateUserName('Updated Name'),
      updateUserColor: () => updateUserColor('#a1b2c3'),
      resetUserIdentity: () => resetUserIdentity(),
    };

    await expect(writes[operation]()).rejects.toMatchObject({ name: 'AbortError' });
    expect(persistenceReporter.getSnapshot()).toMatchObject({
      operation: 'save',
      error: expect.objectContaining({ name: 'AbortError' }),
    });
  });

  it.each(['deleteProject', 'clearProjectSetPointer'] as const)('%s waits for deletion commit and reports aborts', async (operation) => {
    const project = await addProject('automerge:existing', '/ws', 'Existing');
    await setProjectSetPointer('automerge:root', '/ws');
    observeTransactionRejections(await getDb());
    abortWrite('delete');

    const result = operation === 'deleteProject'
      ? deleteProject(project.id)
      : clearProjectSetPointer();

    await expect(result).rejects.toMatchObject({ name: 'AbortError' });
    expect(persistenceReporter.getSnapshot()).toMatchObject({
      operation: 'remove',
      error: expect.objectContaining({ name: 'AbortError' }),
    });
  });

  it('rolls back transactional duplicate deletion and reports the failed commit', async () => {
    await addProject('automerge:duplicate', '/ws', 'Prefixed');
    await addProject('duplicate', '/ws', 'Unprefixed');
    observeTransactionRejections(await getDb());
    abortWrite('delete', 2);

    await expect(deleteProjectByIndexDocId('automerge:duplicate')).rejects.toMatchObject({
      name: 'AbortError',
    });

    expect(await listProjects()).toHaveLength(2);
    expect(persistenceReporter.getSnapshot()).toMatchObject({
      operation: 'remove',
      error: expect.objectContaining({ name: 'AbortError' }),
    });
  });

  it('fails a pointer migration whose write request succeeds but whose transaction aborts', async () => {
    const db = await openDB('migration-abort', 1, {
      upgrade(database) {
        database.createObjectStore(STORES.META, { keyPath: 'key' });
        database.createObjectStore(STORES.PROJECT_SET, { keyPath: 'key' });
      },
    });
    await db.put(STORES.META, { key: 'schema', version: 4, migrationsApplied: [] });
    await db.put(STORES.PROJECT_SET, {
      key: 'projectSet',
      projectSetDocId: 'automerge:legacy',
      syncServer: '/ws',
    });
    observeTransactionRejections(db);
    abortWrite('put');

    await expect(migratePointerToCollections(db)).rejects.toMatchObject({ name: 'AbortError' });
    expect(await db.get(STORES.PROJECT_SET, 'collections')).toBeUndefined();
    expect(persistenceReporter.getSnapshot()).toMatchObject({ operation: 'save' });
    db.close();
  });

  it('does not record a failed schema migration as successful', async () => {
    const db = await openDB('migration-runner-abort', 1, {
      upgrade(database) {
        database.createObjectStore(STORES.META, { keyPath: 'key' });
        database.createObjectStore(STORES.PROJECT_SET, { keyPath: 'key' });
      },
    });
    await db.put(STORES.META, { key: 'schema', version: 4, migrationsApplied: [] });
    await db.put(STORES.PROJECT_SET, {
      key: 'projectSet',
      projectSetDocId: 'automerge:legacy',
      syncServer: '/ws',
    });
    observeTransactionRejections(db);
    abortWrite('put');

    await expect(runMigrations(db)).rejects.toMatchObject({
      name: 'MigrationFailedError',
      version: 5,
      cause: expect.objectContaining({ name: 'AbortError' }),
    });

    expect(await db.get(STORES.PROJECT_SET, 'collections')).toBeUndefined();
    expect(await db.get(STORES.META, 'schema')).toMatchObject({
      version: 4,
      lastMigrationError: { version: 5 },
    });
    db.close();
  });
});

describe('failed database operations', () => {
  it('propagates schema metadata read failures instead of returning the baseline version', async () => {
    const db = await openDB('schema-read-failure', 1, {
      upgrade(database) {
        database.createObjectStore(STORES.META, { keyPath: 'key' });
      },
    });
    const error = new DOMException('Read denied', 'SecurityError');
    vi.spyOn(db, 'get').mockRejectedValueOnce(error);

    await expect(getSchemaVersion(db)).rejects.toBe(error);
    db.close();
  });

  it('rejects when IndexedDB is unavailable', async () => {
    vi.stubGlobal('indexedDB', undefined);
    resetDbPromise();

    await expect(getDb()).rejects.toThrow();
  });
});
