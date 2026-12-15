import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DocumentId, StorageAdapterInterface } from '@automerge/automerge-repo';

const harness = vi.hoisted(() => ({
  repos: [] as Array<{
    flush: ReturnType<typeof vi.fn<() => Promise<void>>>;
    import: ReturnType<typeof vi.fn>;
    handles: Record<string, { heads: () => string[] }>;
  }>,
  adapters: [] as Array<{
    whenIdle: ReturnType<typeof vi.fn<() => Promise<void>>>;
  }>,
}));

vi.mock('@automerge/automerge-repo-network-websocket', () => ({
  BrowserWebSocketClientAdapter: vi.fn(function (this: unknown) {
    Object.assign(this as Record<string, unknown>, { disconnect: vi.fn() });
    return this;
  }),
}));

vi.mock('@automerge/automerge-repo', async (importOriginal) => {
  const original = await importOriginal<typeof import('@automerge/automerge-repo')>();
  return { ...original, Repo: vi.fn() };
});

vi.mock('./ephemeralStorage', () => ({
  repoStorageAdapter: vi.fn(() => {
    const adapter = {
      whenIdle: vi.fn<() => Promise<void>>().mockResolvedValue(undefined),
    };
    harness.adapters.push(adapter);
    return adapter;
  }),
}));
vi.mock('../utils/routing', () => ({ resolveSyncServerUrl: vi.fn((url: string) => url) }));
vi.mock('./authService', () => ({ fetchAuthMe: vi.fn() }));

import { Repo } from '@automerge/automerge-repo';
import { repoStorageAdapter } from './ephemeralStorage';
import * as projectSetService from './projectSetService';

function deferred<T = void>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

let nextDocument = 0;

function createHandle() {
  nextDocument++;
  const documentId = `collection-${nextDocument}` as DocumentId;
  return {
    documentId,
    state: 'ready',
    doc: () => ({ projects: {}, version: 1 }),
    heads: () => [] as string[],
    on: vi.fn(),
    off: vi.fn(),
    change: vi.fn(),
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.useFakeTimers();
  harness.repos.length = 0;
  harness.adapters.length = 0;
  nextDocument = 0;

  vi.mocked(Repo).mockImplementation(function (this: unknown) {
    const repo = {
      peerId: `peer-${harness.repos.length + 1}`,
      peers: [],
      flush: vi.fn<() => Promise<void>>().mockResolvedValue(undefined),
      handles: {},
      import: vi.fn(() => createHandle()),
      find: vi.fn(() => Promise.resolve(createHandle())),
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
  projectSetService._resetForTesting();
  vi.clearAllTimers();
  vi.useRealTimers();
});

describe('projectSetService.flush', () => {
  it('flushes each unique server Repo with its retained adapter in barrier order', async () => {
    await projectSetService.createCollection('ws://one');
    await projectSetService.createCollection('ws://one');
    await projectSetService.createCollection('ws://two');
    expect(Repo).toHaveBeenCalledTimes(2);
    expect(repoStorageAdapter).toHaveBeenCalledTimes(2);
    const events: string[][] = [[], []];
    for (const [index, adapter] of harness.adapters.entries()) {
      adapter.whenIdle.mockImplementation(async () => {
        events[index]!.push('storage.whenIdle');
      });
      harness.repos[index]!.flush.mockImplementation(async () => {
        events[index]!.push('Repo.flush');
      });
    }
    vi.mocked(repoStorageAdapter).mockClear();

    await projectSetService.flush();

    expect(events).toEqual([
      ['storage.whenIdle', 'Repo.flush', 'storage.whenIdle'],
      ['storage.whenIdle', 'Repo.flush', 'storage.whenIdle'],
    ]);
    expect(harness.repos[0]!.flush).toHaveBeenCalledOnce();
    expect(harness.repos[1]!.flush).toHaveBeenCalledOnce();
    expect(repoStorageAdapter).not.toHaveBeenCalled();
  });

  it('awaits every server barrier before rejecting with a failure', async () => {
    await projectSetService.createCollection('ws://one');
    await projectSetService.createCollection('ws://two');
    const failure = new Error('first server failed');
    harness.repos[0]!.flush.mockRejectedValue(failure);
    const secondIdle = deferred();
    const secondEntered = deferred();
    harness.adapters[1]!.whenIdle
      .mockResolvedValueOnce(undefined)
      .mockImplementationOnce(() => {
        secondEntered.resolve();
        return secondIdle.promise;
      });
    let settled = false;

    const flushing = projectSetService.flush();
    const rejection = flushing.catch((error: unknown) => error);
    void flushing.then(
      () => {
        settled = true;
      },
      () => {
        settled = true;
      },
    );
    await secondEntered.promise;

    expect(harness.repos[0]!.flush).toHaveBeenCalledOnce();
    expect(harness.repos[1]!.flush).toHaveBeenCalledOnce();
    expect(settled).toBe(false);
    secondIdle.resolve();
    expect(await rejection).toBe(failure);
    expect(harness.adapters[0]!.whenIdle).toHaveBeenCalledOnce();
    expect(harness.adapters[1]!.whenIdle).toHaveBeenCalledTimes(2);
  });

  it('repeats a teardown flush until collection heads stabilize', async () => {
    await projectSetService.createCollection('ws://one');
    const repo = harness.repos[0]!;
    const handle = createHandle();
    repo.handles[handle.documentId] = handle;
    let heads = ['before'];
    handle.heads = () => heads;
    let flushes = 0;
    repo.flush.mockImplementation(async () => {
      if (flushes++ === 0) heads = ['after'];
    });

    await projectSetService.flush(true);

    expect(repo.flush).toHaveBeenCalledTimes(2);
    expect(harness.adapters[0]!.whenIdle).toHaveBeenCalledTimes(4);
  });

  it('still flushes a server whose adapter has no whenIdle', async () => {
    vi.mocked(repoStorageAdapter).mockReturnValueOnce({} as StorageAdapterInterface);
    await projectSetService.createCollection('ws://one');

    await projectSetService.flush();

    expect(harness.repos[0]!.flush).toHaveBeenCalledOnce();
  });
});
