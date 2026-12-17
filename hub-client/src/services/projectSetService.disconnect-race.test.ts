import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import type { DocumentId } from '@automerge/automerge-repo';
import type { ProjectSetDocument } from '@quarto/quarto-automerge-schema';

const harness = vi.hoisted(() => ({
  adapters: [] as Array<{ url: string; disconnect: ReturnType<typeof vi.fn> }>,
  repos: [] as Array<{
    find: ReturnType<typeof vi.fn>;
    import: ReturnType<typeof vi.fn>;
  }>,
}));

vi.mock('@automerge/automerge-repo-network-websocket', () => ({
  BrowserWebSocketClientAdapter: vi.fn(function (this: unknown, url: string) {
    const adapter = { url, disconnect: vi.fn() };
    harness.adapters.push(adapter);
    Object.assign(this as Record<string, unknown>, adapter);
    return this;
  }),
}));

vi.mock('@automerge/automerge-repo', async (importOriginal) => {
  const original = await importOriginal<typeof import('@automerge/automerge-repo')>();
  return { ...original, Repo: vi.fn() };
});

vi.mock('./ephemeralStorage', () => ({ repoStorageAdapter: vi.fn(() => undefined) }));
vi.mock('../utils/routing', () => ({ resolveSyncServerUrl: vi.fn((url: string) => url) }));
vi.mock('./authService', () => ({ fetchAuthMe: vi.fn() }));

import { Repo } from '@automerge/automerge-repo';
import { fetchAuthMe } from './authService';
import * as projectSetService from './projectSetService';

const DOC: ProjectSetDocument = { projects: {}, version: 1 };

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function createHandle(docId: string) {
  return {
    documentId: docId as DocumentId,
    state: 'ready',
    doc: () => DOC,
    heads: () => [],
    on: vi.fn(),
    off: vi.fn(),
    change: vi.fn(),
  };
}

let findImpl: () => Promise<ReturnType<typeof createHandle>>;

beforeEach(() => {
  vi.clearAllMocks();
  vi.useFakeTimers();
  Object.defineProperty(navigator, 'onLine', { configurable: true, value: true });
  harness.adapters.length = 0;
  harness.repos.length = 0;
  findImpl = () => Promise.resolve(createHandle('collection-1'));

  vi.mocked(Repo).mockImplementation(function (this: unknown) {
    const repo = {
      peerId: 'peer-1',
      peers: [],
      find: vi.fn(() => findImpl()),
      import: vi.fn(() => createHandle('created-collection')),
      networkSubsystem: {
        on: vi.fn(),
        off: vi.fn(),
        addNetworkAdapter: vi.fn(),
        removeNetworkAdapter: vi.fn(),
      },
    };
    harness.repos.push(repo);
    Object.assign(this as Record<string, unknown>, repo);
    return this as Repo;
  } as unknown as typeof Repo);
});

afterEach(async () => {
  await projectSetService.disconnect();
  vi.useRealTimers();
});

describe('project set disconnect races', () => {
  it('disconnects a pending collection adapter before teardown and rejects its late find', async () => {
    const found = deferred<ReturnType<typeof createHandle>>();
    findImpl = () => found.promise;
    const pending = projectSetService.connectCollection({
      projectSetDocId: 'collection-1',
      syncServer: 'ws://hub',
    });
    const rejection = expect(pending).rejects.toMatchObject({ name: 'AbortError' });
    await vi.waitFor(() => expect(harness.repos[0]?.find).toHaveBeenCalledOnce());

    const events: string[] = [];
    harness.adapters[0].disconnect.mockImplementation(() => events.push('adapter-disconnected'));
    await projectSetService.disconnect().then(() => events.push('teardown-complete'));
    expect(events).toEqual(['adapter-disconnected', 'teardown-complete']);

    found.resolve(createHandle('collection-1'));
    await rejection;

    expect(projectSetService.listCollections()).toEqual([]);
    expect(projectSetService.getProjectSetDebugSnapshot().servers).toEqual([]);
    expect(Repo).toHaveBeenCalledOnce();
    expect(harness.adapters).toHaveLength(1);
  });

  it('stops retry and auth classification when a canceled first lookup fails', async () => {
    const found = deferred<ReturnType<typeof createHandle>>();
    findImpl = () => found.promise;
    const pending = projectSetService.connectCollection({
      projectSetDocId: 'collection-1',
      syncServer: 'ws://hub',
    });
    const rejection = expect(pending).rejects.toMatchObject({ name: 'AbortError' });
    await vi.waitFor(() => expect(harness.repos[0]?.find).toHaveBeenCalledOnce());

    await projectSetService.disconnect();
    found.reject(new Error('Document collection-1 is unavailable'));
    await vi.runAllTimersAsync();
    await rejection;

    expect(harness.repos[0].find).toHaveBeenCalledOnce();
    expect(fetchAuthMe).not.toHaveBeenCalled();
  });

  it('stops auth classification when canceled while waiting for a peer', async () => {
    findImpl = () => Promise.reject(new Error('Document collection-1 is unavailable'));
    const pending = projectSetService.connectCollection({
      projectSetDocId: 'collection-1',
      syncServer: 'ws://hub',
    });
    const rejection = expect(pending).rejects.toMatchObject({ name: 'AbortError' });
    await vi.waitFor(() =>
      expect(harness.repos[0]?.networkSubsystem.on).toHaveBeenCalledTimes(3),
    );

    await projectSetService.disconnect();
    await vi.runAllTimersAsync();
    await rejection;

    expect(harness.repos[0].find).toHaveBeenCalledOnce();
    expect(fetchAuthMe).not.toHaveBeenCalled();
  });

  it('invalidates root connect initialization before it can recreate a repo or transport', async () => {
    const pending = projectSetService.connect('ws://hub', 'collection-1');
    const rejection = expect(pending).rejects.toMatchObject({ name: 'AbortError' });

    await projectSetService.disconnect();
    await rejection;

    expect(Repo).not.toHaveBeenCalled();
    expect(harness.adapters).toHaveLength(0);
    expect(projectSetService.isConnected()).toBe(false);
  });

  it('invalidates root creation before it can recreate a repo or transport', async () => {
    const pending = projectSetService.createProjectSet('ws://hub');
    const rejection = expect(pending).rejects.toMatchObject({ name: 'AbortError' });

    await projectSetService.disconnect();
    await rejection;

    expect(Repo).not.toHaveBeenCalled();
    expect(harness.adapters).toHaveLength(0);
    expect(projectSetService.isConnected()).toBe(false);
  });

  it('stops a canceled batch before later pointers construct repositories or transport', async () => {
    const found = deferred<ReturnType<typeof createHandle>>();
    findImpl = () => found.promise;
    const pending = projectSetService.connectCollections([
      { projectSetDocId: 'collection-1', syncServer: 'ws://hub-1' },
      { projectSetDocId: 'collection-2', syncServer: 'ws://hub-2' },
    ]);
    const rejection = expect(pending).rejects.toMatchObject({ name: 'AbortError' });
    await vi.waitFor(() => expect(harness.repos[0]?.find).toHaveBeenCalledOnce());

    await projectSetService.disconnect();
    found.resolve(createHandle('collection-1'));
    await rejection;

    expect(Repo).toHaveBeenCalledOnce();
    expect(harness.adapters).toHaveLength(1);
    expect(harness.adapters[0].disconnect).toHaveBeenCalledOnce();
    expect(projectSetService.listCollections()).toEqual([]);
  });
});
