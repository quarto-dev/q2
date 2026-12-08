import { afterEach, describe, expect, it, vi } from 'vitest';
import { Repo } from '@automerge/automerge-repo';
import type { DocumentId, StorageAdapterInterface } from '@automerge/automerge-repo';
import type { IndexDocument, TextDocumentContent } from '@quarto/quarto-automerge-schema';
import { createSyncClient } from './client.js';
import type { SyncClient } from './client.js';
import type { SyncClientCallbacks } from './types.js';
import { MemoryStorageAdapter } from './storage-adapter.js';

const sockets = vi.hoisted(() => ({ constructed: 0 }));

vi.mock('./StoppableWebSocketClientAdapter.js', async () => {
  const { NetworkAdapter } = await import('@automerge/automerge-repo');
  class FakeWebSocketAdapter extends NetworkAdapter {
    constructor() {
      super();
      sockets.constructed++;
    }

    isReady(): boolean {
      return true;
    }

    whenReady(): Promise<void> {
      return Promise.resolve();
    }

    connect(): void {}
    send(): void {}
    disconnect(): void {}
  }
  return { StoppableWebSocketClientAdapter: FakeWebSocketAdapter };
});

type IdleStorageAdapter = StorageAdapterInterface & {
  whenIdle: ReturnType<typeof vi.fn<() => Promise<void>>>;
};

function deferred<T = void>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function idleStorage(): IdleStorageAdapter {
  return Object.assign(new MemoryStorageAdapter(), {
    whenIdle: vi.fn<() => Promise<void>>().mockResolvedValue(undefined),
  });
}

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

function client(cbs: SyncClientCallbacks = callbacks()): SyncClient {
  const value = createSyncClient(cbs);
  clients.push(value);
  return value;
}

async function createLocal(
  syncClient: SyncClient,
  storageAdapter: StorageAdapterInterface,
  files = [{ path: 'main.qmd', content: 'before\n', contentType: 'text' as const }],
) {
  return syncClient.createNewProject({
    syncServer: 'local://browser',
    files,
    storageAdapter,
    network: 'none',
  });
}

afterEach(async () => {
  for (const syncClient of clients.splice(0)) {
    await syncClient.disconnect();
  }
  vi.restoreAllMocks();
  sockets.constructed = 0;
});

describe('sync client storage durability', () => {
  it('flush runs idle, Repo.flush, idle and drains a write queued by Repo.flush', async () => {
    const storage = idleStorage();
    const syncClient = client();
    await createLocal(syncClient, storage);
    const repo = syncClient.getRepo()!;
    const events: string[] = [];
    const write = deferred();
    const pending = new Set<Promise<unknown>>();
    let settled = false;

    storage.whenIdle.mockReset().mockImplementation(async () => {
      events.push('storage.whenIdle');
      while (pending.size > 0) await Promise.all([...pending]);
    });
    vi.spyOn(repo, 'flush').mockImplementation(async () => {
      events.push('Repo.flush');
      const queued = write.promise.then(() => storage.save(['late'], new Uint8Array([1])));
      pending.add(queued);
      void queued.finally(() => pending.delete(queued));
    });

    const flushing = syncClient.flush().then(() => {
      settled = true;
    });
    await vi.waitFor(() => expect(storage.whenIdle).toHaveBeenCalledTimes(2));
    expect(events).toEqual(['storage.whenIdle', 'Repo.flush', 'storage.whenIdle']);
    expect(settled).toBe(false);

    write.resolve();
    await flushing;
    expect(settled).toBe(true);
    expect(await storage.load(['late'])).toEqual(new Uint8Array([1]));
  });

  it('flush still calls Repo.flush when the adapter has no whenIdle', async () => {
    const syncClient = client();
    await createLocal(syncClient, new MemoryStorageAdapter());
    const repo = syncClient.getRepo()!;
    const flush = vi.spyOn(repo, 'flush').mockResolvedValue(undefined);

    await syncClient.flush();

    expect(flush).toHaveBeenCalledOnce();
  });

  it('local creation awaits persistence, constructs no WebSocket, and reopens immediately', async () => {
    const storage = idleStorage();
    const firstIdle = deferred();
    storage.whenIdle.mockReturnValueOnce(firstIdle.promise);
    const syncClient = client();
    let returned = false;

    const creating = createLocal(syncClient, storage).then((result) => {
      returned = true;
      return result;
    });
    await vi.waitFor(() => expect(storage.whenIdle).toHaveBeenCalledOnce());
    expect(returned).toBe(false);
    firstIdle.resolve();

    const created = await creating;
    expect(storage.whenIdle).toHaveBeenCalledTimes(2);
    expect(sockets.constructed).toBe(0);

    const reopened = new Repo({ storage });
    const index = await reopened.find<IndexDocument>(`automerge:${created.indexDocId}` as DocumentId);
    const fileId = index.doc()!.files['main.qmd']!;
    const file = await reopened.find<TextDocumentContent>(`automerge:${String(fileId)}` as DocumentId);
    expect(file.doc()!.text).toBe('before\n');
    await reopened.shutdown();
  });

  it('local creation rejects when its persistence barrier fails', async () => {
    const storage = idleStorage();
    const failure = new Error('create flush failed');
    storage.whenIdle.mockRejectedValueOnce(failure);
    const cbs = callbacks();
    const syncClient = client(cbs);

    await expect(createLocal(syncClient, storage)).rejects.toBe(failure);
    expect(cbs.onError).toHaveBeenCalledWith(failure);
    expect(sockets.constructed).toBe(0);
  });

  it('ordinary WebSocket creation gains no persistence barrier', async () => {
    const storage = idleStorage();
    storage.whenIdle.mockReturnValue(new Promise<void>(() => {}));
    const flush = vi.spyOn(Repo.prototype, 'flush');
    const syncClient = client();

    const created = await syncClient.createNewProject({
      syncServer: 'ws://hub.invalid',
      files: [],
      storageAdapter: storage,
    });

    expect(created.indexDocId).toBeTruthy();
    expect(sockets.constructed).toBe(1);
    expect(storage.whenIdle).not.toHaveBeenCalled();
    expect(flush).not.toHaveBeenCalled();
  });

  it('flushing disconnect finishes persistence before teardown and immediate reopen', async () => {
    const storage = idleStorage();
    const syncClient = client();
    const created = await createLocal(syncClient, storage);
    syncClient.updateFileContent('main.qmd', 'after\n');
    const repo = syncClient.getRepo()!;
    const events: string[] = [];
    storage.whenIdle.mockReset().mockImplementation(async () => {
      events.push('storage.whenIdle');
    });
    vi.spyOn(repo, 'flush').mockImplementation(async () => {
      events.push('Repo.flush');
      await Repo.prototype.flush.call(repo);
    });

    await syncClient.disconnect({ flush: true });

    expect(events).toEqual(['storage.whenIdle', 'Repo.flush', 'storage.whenIdle']);
    expect(syncClient.getRepo()).toBeNull();
    const reopened = new Repo({ storage });
    const index = await reopened.find<IndexDocument>(`automerge:${created.indexDocId}` as DocumentId);
    const fileId = index.doc()!.files['main.qmd']!;
    const file = await reopened.find<TextDocumentContent>(`automerge:${String(fileId)}` as DocumentId);
    expect(file.doc()!.text).toBe('after\n');
    await reopened.shutdown();
  });

  it('persists an edit that arrives after Repo.flush before disconnect finishes', async () => {
    const storage = idleStorage();
    const syncClient = client();
    const created = await createLocal(syncClient, storage);
    const repo = syncClient.getRepo()!;
    const originalFlush = Repo.prototype.flush;
    let injected = false;
    vi.spyOn(repo, 'flush').mockImplementation(async () => {
      await originalFlush.call(repo);
      if (!injected) {
        injected = true;
        syncClient.updateFileContent('main.qmd', 'late edit\n');
      }
    });

    await syncClient.disconnect({ flush: true });

    expect(injected).toBe(true);
    const reopened = new Repo({ storage });
    const index = await reopened.find<IndexDocument>(`automerge:${created.indexDocId}` as DocumentId);
    const fileId = index.doc()!.files['main.qmd']!;
    const file = await reopened.find<TextDocumentContent>(`automerge:${String(fileId)}` as DocumentId);
    expect(file.doc()!.text).toBe('late edit\n');
    await reopened.shutdown();
  });

  it.each(['first idle', 'Repo.flush', 'second idle'])(
    'flushing disconnect rejects on %s failure and retains active state',
    async (stage) => {
      const storage = idleStorage();
      const cbs = callbacks();
      const syncClient = client(cbs);
      await createLocal(syncClient, storage);
      const repo = syncClient.getRepo()!;
      const failure = new Error(`${stage} failed`);
      const events: string[] = [];
      let idleCalls = 0;
      storage.whenIdle.mockReset().mockImplementation(async () => {
        idleCalls++;
        events.push('storage.whenIdle');
        if (
          (stage === 'first idle' && idleCalls === 1) ||
          (stage === 'second idle' && idleCalls === 2)
        ) {
          throw failure;
        }
      });
      vi.spyOn(repo, 'flush').mockImplementation(async () => {
        events.push('Repo.flush');
        if (stage === 'Repo.flush') throw failure;
      });
      vi.mocked(cbs.onConnectionChange).mockClear();

      await expect(syncClient.disconnect({ flush: true })).rejects.toBe(failure);

      expect(syncClient.getRepo()).toBe(repo);
      expect(cbs.onConnectionChange).not.toHaveBeenCalled();
      expect(events).toEqual(
        stage === 'first idle'
          ? ['storage.whenIdle']
          : stage === 'Repo.flush'
            ? ['storage.whenIdle', 'Repo.flush']
            : ['storage.whenIdle', 'Repo.flush', 'storage.whenIdle'],
      );
    },
  );
});
