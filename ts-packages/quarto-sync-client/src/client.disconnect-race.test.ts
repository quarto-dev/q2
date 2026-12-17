import { describe, it, expect, vi, beforeEach } from 'vitest';
import type { DocumentId } from '@automerge/automerge-repo';
import type { IndexDocument } from '@quarto/quarto-automerge-schema';
import type { SyncClientCallbacks } from './types.js';

const harness = vi.hoisted(() => ({
  adapters: [] as Array<{ url: string; disconnect: ReturnType<typeof vi.fn> }>,
  repos: [] as Array<{
    find: ReturnType<typeof vi.fn>;
    import: ReturnType<typeof vi.fn>;
    create: ReturnType<typeof vi.fn>;
  }>,
}));

vi.mock('@automerge/automerge', () => ({
  from: vi.fn((value: unknown) => structuredClone(value)),
  save: vi.fn(() => new Uint8Array(0)),
  getBackend: vi.fn(() => ({ setAuthor: vi.fn() })),
  getChangesMetaSince: vi.fn(() => []),
  getHeads: vi.fn(() => []),
  getActorId: vi.fn(() => 'actor'),
}));

vi.mock('@automerge/automerge-repo-storage-indexeddb', () => ({
  IndexedDBStorageAdapter: vi.fn(),
}));

vi.mock('./StoppableWebSocketClientAdapter.js', () => ({
  StoppableWebSocketClientAdapter: vi.fn(function (this: unknown, url: string) {
    const adapter = { url, disconnect: vi.fn() };
    harness.adapters.push(adapter);
    Object.assign(this as Record<string, unknown>, adapter);
    return this;
  }),
}));

vi.mock('@automerge/automerge-repo', async (importOriginal) => {
  const original = await importOriginal<typeof import('@automerge/automerge-repo')>();
  return {
    ...original,
    Repo: vi.fn(),
    generateAutomergeUrl: original.generateAutomergeUrl,
    parseAutomergeUrl: original.parseAutomergeUrl,
  };
});

import { Repo } from '@automerge/automerge-repo';
import { createSyncClient } from './client.js';

const INDEX_DOC: IndexDocument = { files: {}, version: 2, identities: {}, folders: {} };

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function createMockHandle<T>(initialDoc: T) {
  let current = structuredClone(initialDoc);
  return {
    documentId: 'mock-doc-id' as DocumentId,
    doc: () => current,
    change: (fn: (doc: T) => void) => {
      const draft = structuredClone(current);
      fn(draft);
      current = draft;
    },
    update: (fn: (doc: T) => T) => {
      current = fn(structuredClone(current));
    },
    on: vi.fn(),
    off: vi.fn(),
    whenReady: () => Promise.resolve(),
    isReady: () => true,
    heads: () => [],
  };
}

function callbacks(): SyncClientCallbacks {
  return {
    onFileAdded: vi.fn(),
    onFileChanged: vi.fn(),
    onBinaryChanged: vi.fn(),
    onFileRemoved: vi.fn(),
    onFilesChange: vi.fn(),
    onIdentitiesChange: vi.fn(),
    onCapturesChange: vi.fn(),
    onConnectionChange: vi.fn(),
    onFileUnavailable: vi.fn(),
    onError: vi.fn(),
  };
}

let indexHandle = createMockHandle(INDEX_DOC);
let findImpl: () => Promise<typeof indexHandle>;

beforeEach(() => {
  vi.clearAllMocks();
  harness.adapters.length = 0;
  harness.repos.length = 0;
  indexHandle = createMockHandle(INDEX_DOC);
  findImpl = () => Promise.resolve(indexHandle);

  vi.mocked(Repo).mockImplementation(function (this: unknown) {
    const networkSubsystem = { on: vi.fn(), off: vi.fn() };
    const repo = {
      find: vi.fn(() => findImpl()),
      import: vi.fn(() => indexHandle),
      create: vi.fn(() => indexHandle),
      networkSubsystem,
      handles: {},
      peers: [],
    };
    harness.repos.push(repo);
    Object.assign(this as Record<string, unknown>, repo);
    return this as Repo;
  } as unknown as typeof Repo);
});

describe('sync client disconnect races', () => {
  it('invalidates connect before a late continuation constructs a repo or transport', async () => {
    const client = createSyncClient(callbacks());
    const pending = client.connect('ws://hub', 'mock-doc-id');
    const rejection = expect(pending).rejects.toMatchObject({ name: 'AbortError' });

    await client.disconnect();
    await rejection;

    expect(Repo).not.toHaveBeenCalled();
    expect(harness.adapters).toHaveLength(0);
    expect(client.getRepo()).toBeNull();
  });

  it('invalidates create before a late continuation constructs a repo or transport', async () => {
    const client = createSyncClient(callbacks());
    const pending = client.createNewProject({ syncServer: 'ws://hub', files: [] });
    const rejection = expect(pending).rejects.toMatchObject({ name: 'AbortError' });

    await client.disconnect();
    await rejection;

    expect(Repo).not.toHaveBeenCalled();
    expect(harness.adapters).toHaveLength(0);
    expect(client.getRepo()).toBeNull();
  });

  it('disconnects transport before teardown resolves and ignores a late index find', async () => {
    const found = deferred<typeof indexHandle>();
    findImpl = () => found.promise;
    const client = createSyncClient(callbacks());
    const pending = client.connect('ws://hub', 'mock-doc-id');
    const rejection = expect(pending).rejects.toMatchObject({ name: 'AbortError' });
    await vi.waitFor(() => expect(harness.repos[0]?.find).toHaveBeenCalledOnce());

    const events: string[] = [];
    harness.adapters[0].disconnect.mockImplementation(() => events.push('adapter-disconnected'));
    await client.disconnect().then(() => events.push('teardown-complete'));
    expect(events).toEqual(['adapter-disconnected', 'teardown-complete']);

    found.resolve(indexHandle);
    await rejection;

    expect(client.getRepo()).toBeNull();
    expect(client.getIndexHandle()).toBeNull();
    expect(client.isConnected()).toBe(false);
  });

  it('does not republish a file whose readiness continuation crosses teardown', async () => {
    indexHandle = createMockHandle({
      ...INDEX_DOC,
      files: { 'main.qmd': 'file-doc' },
    });
    const fileHandle = createMockHandle({ text: 'late contents' });
    const ready = deferred<void>();
    fileHandle.whenReady = () => ready.promise;
    findImpl = () =>
      harness.repos[0].find.mock.calls.length === 1
        ? Promise.resolve(indexHandle)
        : Promise.resolve(fileHandle);
    const cbs = callbacks();
    const client = createSyncClient(cbs);
    const pending = client.connect('ws://hub', 'mock-doc-id');
    const rejection = expect(pending).rejects.toMatchObject({ name: 'AbortError' });
    await vi.waitFor(() => expect(harness.repos[0]?.find).toHaveBeenCalledTimes(2));

    ready.resolve();
    await Promise.resolve().then(() => client.disconnect());
    await rejection;

    expect(cbs.onFileAdded).not.toHaveBeenCalled();
    expect(client.getFileContent('main.qmd')).toBeNull();
    expect(client.getRepo()).toBeNull();
  });

  it('disconnects transport before teardown resolves and ignores a late author resolution', async () => {
    const author = deferred<string>();
    const resolveAuthorId = vi.fn(() => author.promise);
    const client = createSyncClient(callbacks());
    const pending = client.createNewProject(
      { syncServer: 'ws://hub', files: [] },
      undefined,
      'Alice',
      '#123456',
      resolveAuthorId,
    );
    const rejection = expect(pending).rejects.toMatchObject({ name: 'AbortError' });
    await vi.waitFor(() => expect(resolveAuthorId).toHaveBeenCalledOnce());

    const events: string[] = [];
    harness.adapters[0].disconnect.mockImplementation(() => events.push('adapter-disconnected'));
    await client.disconnect().then(() => events.push('teardown-complete'));
    expect(events).toEqual(['adapter-disconnected', 'teardown-complete']);

    author.resolve('author-1');
    await rejection;

    expect(harness.repos[0].import).not.toHaveBeenCalled();
    expect(client.getRepo()).toBeNull();
    expect(client.getIndexHandle()).toBeNull();
    expect(client.getAuthorId()).toBeNull();
  });

  it('does not let a stale disconnect drain tear down a newer connection', async () => {
    vi.useFakeTimers();
    try {
      const client = createSyncClient(callbacks());
      await client.connect('ws://first', 'first-index');
      const draining = client.disconnect({ drainMs: 1000 });

      await client.connect('ws://second', 'second-index');
      const secondRepo = harness.repos[1];
      expect(client.getRepo()?.find).toBe(secondRepo.find);

      await vi.advanceTimersByTimeAsync(1000);
      await draining;

      expect(client.getRepo()?.find).toBe(secondRepo.find);
      expect(client.getIndexHandle()).toBe(indexHandle);
      expect(harness.adapters[1].disconnect).not.toHaveBeenCalled();
      expect(client.isConnected()).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });

  it('suppresses a cancelled index-change file sync on disconnect', async () => {
    const fileFind = deferred<typeof indexHandle>();
    const cbs = callbacks();
    const client = createSyncClient(cbs);
    await client.connect('ws://first', 'first-index');
    const indexChange = indexHandle.on.mock.calls
      .filter(([event]) => event === 'change')
      .at(-1)?.[1] as () => void;
    findImpl = () => fileFind.promise;
    indexHandle.change((doc) => {
      doc.files = { 'main.qmd': 'file-doc' };
    });
    indexChange();
    await vi.waitFor(() => expect(harness.repos[0].find).toHaveBeenCalledTimes(2));

    await client.disconnect();
    fileFind.resolve(createMockHandle({ text: 'late contents' }));
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();

    expect(cbs.onError).not.toHaveBeenCalled();
    expect(cbs.onFileAdded).not.toHaveBeenCalled();
    expect(client.getFileContent('main.qmd')).toBeNull();
  });

  it('does not publish an index-change file sync from before a same-repo reconnect', async () => {
    const fileFind = deferred<typeof indexHandle>();
    const cbs = callbacks();
    const client = createSyncClient(cbs);
    await client.connect('ws://first', 'first-index');
    const sharedRepo = client.getRepo()!;
    const indexChange = indexHandle.on.mock.calls
      .filter(([event]) => event === 'change')
      .at(-1)?.[1] as () => void;
    findImpl = () => fileFind.promise;
    indexHandle.change((doc) => {
      doc.files = { 'main.qmd': 'file-doc' };
    });
    indexChange();
    await vi.waitFor(() => expect(harness.repos[0].find).toHaveBeenCalledTimes(2));

    fileFind.resolve(createMockHandle({ text: 'stale contents' }));
    await Promise.resolve();
    await Promise.resolve();
    indexHandle = createMockHandle(INDEX_DOC);
    findImpl = () => Promise.resolve(indexHandle);
    await client.connect('ws://second', 'second-index', undefined, undefined, undefined, {
      repo: sharedRepo,
    });
    await Promise.resolve();

    expect(cbs.onError).not.toHaveBeenCalled();
    expect(cbs.onFileAdded).not.toHaveBeenCalled();
    expect(client.getFileContent('main.qmd')).toBeNull();
    expect(client.getRepo()).toBe(sharedRepo);
  });

  it('cancels an in-flight background retry on disconnect', async () => {
    indexHandle = createMockHandle({
      ...INDEX_DOC,
      files: { 'main.qmd': 'file-doc' },
    });
    const retryFind = deferred<typeof indexHandle>();
    findImpl = () => {
      const calls = harness.repos[0].find.mock.calls.length;
      if (calls === 1) return Promise.resolve(indexHandle);
      if (calls === 2) return Promise.reject(new Error('document file-doc is unavailable'));
      return retryFind.promise;
    };
    const cbs = callbacks();
    const client = createSyncClient(cbs);
    vi.useFakeTimers();
    try {
      await client.connect('ws://first', 'first-index');
      const repo = harness.repos[0] as (typeof harness.repos)[number] & {
        networkSubsystem: { on: ReturnType<typeof vi.fn> };
      };
      for (const [event, listener] of repo.networkSubsystem.on.mock.calls) {
        if (event === 'peer') listener({ peerId: 'hub' });
      }
      await vi.advanceTimersByTimeAsync(2000);
      expect(repo.find).toHaveBeenCalledTimes(3);

      await client.disconnect();
      retryFind.resolve(createMockHandle({ text: 'late contents' }));
      await vi.advanceTimersByTimeAsync(0);

      expect(cbs.onFileAdded).not.toHaveBeenCalled();
      expect(cbs.onError).not.toHaveBeenCalled();
      expect(client.getFileContent('main.qmd')).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('does not publish a background retry from before a same-repo reconnect', async () => {
    indexHandle = createMockHandle({
      ...INDEX_DOC,
      files: { 'main.qmd': 'file-doc' },
    });
    const retryFind = deferred<typeof indexHandle>();
    findImpl = () => {
      const calls = harness.repos[0].find.mock.calls.length;
      if (calls === 1) return Promise.resolve(indexHandle);
      if (calls === 2) return Promise.reject(new Error('document file-doc is unavailable'));
      return retryFind.promise;
    };
    const cbs = callbacks();
    const client = createSyncClient(cbs);
    vi.useFakeTimers();
    try {
      await client.connect('ws://first', 'first-index');
      const sharedRepo = client.getRepo()!;
      const repo = sharedRepo as unknown as (typeof harness.repos)[number] & {
        networkSubsystem: { on: ReturnType<typeof vi.fn> };
      };
      for (const [event, listener] of repo.networkSubsystem.on.mock.calls) {
        if (event === 'peer') listener({ peerId: 'hub' });
      }
      await vi.advanceTimersByTimeAsync(2000);
      expect(repo.find).toHaveBeenCalledTimes(3);

      indexHandle = createMockHandle(INDEX_DOC);
      findImpl = () => Promise.resolve(indexHandle);
      await client.connect('ws://second', 'second-index', undefined, undefined, undefined, {
        repo: sharedRepo,
      });
      retryFind.resolve(createMockHandle({ text: 'stale contents' }));
      await vi.advanceTimersByTimeAsync(0);

      expect(cbs.onFileAdded).not.toHaveBeenCalled();
      expect(client.getFileContent('main.qmd')).toBeNull();
      expect(client.getRepo()).toBe(sharedRepo);
    } finally {
      vi.useRealTimers();
    }
  });

  it('does not publish an unavailable result from a superseded retry backoff', async () => {
    indexHandle = createMockHandle({
      ...INDEX_DOC,
      files: { 'main.qmd': 'file-doc' },
    });
    const fileFind = deferred<typeof indexHandle>();
    findImpl = () => {
      if (harness.repos.length > 1) return Promise.resolve(indexHandle);
      return harness.repos[0].find.mock.calls.length === 1
        ? Promise.resolve(indexHandle)
        : fileFind.promise;
    };
    const cbs = callbacks();
    const client = createSyncClient(cbs);
    const firstConnect = client.connect('ws://first', 'first-index', undefined, undefined, undefined, {
      findDocRetry: { attempts: 1, baseDelayMs: 1000 },
    });
    const firstRejection = firstConnect.catch((error: unknown) => error);
    await vi.waitFor(() => expect(harness.repos[0]?.find).toHaveBeenCalledTimes(2));

    const firstRepo = harness.repos[0] as (typeof harness.repos)[number] & {
      networkSubsystem: { on: ReturnType<typeof vi.fn> };
    };
    for (const [event, listener] of firstRepo.networkSubsystem.on.mock.calls) {
      if (event === 'peer') listener({ peerId: 'hub' });
    }

    vi.useFakeTimers();
    try {
      fileFind.reject(new Error('document file-doc is unavailable'));
      await Promise.resolve();

      indexHandle = createMockHandle(INDEX_DOC);
      await client.connect('ws://second', 'second-index');
      const secondRepo = harness.repos[1];

      await vi.advanceTimersByTimeAsync(1000);
      expect(await firstRejection).toMatchObject({ name: 'AbortError' });

      expect(cbs.onFileUnavailable).not.toHaveBeenCalled();
      expect(client.getUnavailableFiles()).toEqual([]);
      expect(client.getRepo()?.find).toBe(secondRepo.find);
    } finally {
      vi.useRealTimers();
    }
  });
});
