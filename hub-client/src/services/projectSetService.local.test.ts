import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DocumentId } from '@automerge/automerge-repo';

const harness = vi.hoisted(() => ({
  adapters: [] as Array<{ id: number; whenIdle: ReturnType<typeof vi.fn> }>,
  repoOptions: [] as Array<{ network: unknown[]; storage: unknown }>,
  find: vi.fn(),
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
    const adapter = { id: harness.adapters.length, whenIdle: vi.fn(async () => {}) };
    harness.adapters.push(adapter);
    return adapter;
  }),
}));
vi.mock('../utils/routing', () => ({ resolveSyncServerUrl: vi.fn((url: string) => url) }));
vi.mock('./authService', () => ({ fetchAuthMe: vi.fn() }));

import { BrowserWebSocketClientAdapter } from '@automerge/automerge-repo-network-websocket';
import { Repo } from '@automerge/automerge-repo';
import { repoStorageAdapter } from './ephemeralStorage';
import { resolveSyncServerUrl } from '../utils/routing';
import { fetchAuthMe } from './authService';
import { LOCAL_EDITOR_SYNC_SERVER } from './repositoryPolicy';
import * as projectSetService from './projectSetService';

function createHandle(documentId = 'automerge:collection') {
  return {
    documentId: documentId as DocumentId,
    state: 'ready',
    doc: () => ({ projects: {}, version: 1 }),
    heads: () => [],
    on: vi.fn(),
    off: vi.fn(),
    change: vi.fn(),
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.useFakeTimers();
  vi.stubEnv('VITE_LOCAL_EDITOR', '1');
  vi.stubEnv('VITE_PREVIEW_EMBED', '0');
  vi.stubEnv('VITE_EPHEMERAL_STORAGE', '1');
  harness.adapters.length = 0;
  harness.repoOptions.length = 0;
  harness.find.mockResolvedValue(createHandle());

  vi.mocked(Repo).mockImplementation(function (this: unknown, options) {
    harness.repoOptions.push(options as { network: unknown[]; storage: unknown });
    const repo = {
      peerId: 'local-peer',
      peers: [],
      find: harness.find,
      import: vi.fn(() => createHandle('automerge:created')),
      networkSubsystem: { on: vi.fn(), off: vi.fn() },
    };
    Object.assign(this as Record<string, unknown>, repo);
    return this as Repo;
  } as unknown as typeof Repo);
});

afterEach(async () => {
  await projectSetService.disconnect();
  projectSetService._resetForTesting();
  vi.useRealTimers();
  vi.unstubAllEnvs();
});

describe('projectSetService local repository policy', () => {
  it('creates collections on the local sentinel with fresh storage and no WebSocket', async () => {
    const snapshot = await projectSetService.createCollection('wss://remote.example', 'Local');

    expect(snapshot).toBe('automerge:created');
    expect(projectSetService.listCollections()[0]).toMatchObject({
      syncServer: LOCAL_EDITOR_SYNC_SERVER,
    });
    expect(harness.repoOptions).toHaveLength(1);
    expect(harness.repoOptions[0]).toEqual({
      network: [],
      storage: harness.adapters[0],
    });
    expect(repoStorageAdapter).toHaveBeenCalledOnce();
    expect(BrowserWebSocketClientAdapter).not.toHaveBeenCalled();
    expect(resolveSyncServerUrl).not.toHaveBeenCalledWith(LOCAL_EDITOR_SYNC_SERVER);
  });

  it('loads local collections without constructing a WebSocket or resolving the sentinel as one', async () => {
    const snapshot = await projectSetService.connectCollection({
      projectSetDocId: 'automerge:collection',
      syncServer: 'wss://remote.example',
    });

    expect(snapshot.syncServer).toBe(LOCAL_EDITOR_SYNC_SERVER);
    expect(harness.repoOptions[0]?.network).toEqual([]);
    expect(harness.repoOptions[0]?.storage).toBe(harness.adapters[0]);
    expect(BrowserWebSocketClientAdapter).not.toHaveBeenCalled();
    expect(resolveSyncServerUrl).not.toHaveBeenCalled();
  });

  it('uses a new storage adapter for a new repository after teardown', async () => {
    await projectSetService.createCollection('wss://remote.example');
    await projectSetService.disconnect();
    await projectSetService.createCollection('wss://remote.example');

    expect(harness.adapters).toHaveLength(2);
    expect(harness.repoOptions[0]?.storage).toBe(harness.adapters[0]);
    expect(harness.repoOptions[1]?.storage).toBe(harness.adapters[1]);
    expect(harness.repoOptions[0]?.storage).not.toBe(harness.repoOptions[1]?.storage);
  });

  it('does not wait for a peer or classify a missing local document through /auth/me', async () => {
    harness.find.mockRejectedValue(new Error('Document automerge:missing is unavailable'));

    const pending = projectSetService.connectCollection({
      projectSetDocId: 'automerge:missing',
      syncServer: LOCAL_EDITOR_SYNC_SERVER,
    });
    const outcome = pending.catch((error: unknown) => error);
    await vi.runAllTimersAsync();
    expect(await outcome).toMatchObject({ kind: 'unknown' });

    expect(harness.find).toHaveBeenCalledOnce();
    expect(fetchAuthMe).not.toHaveBeenCalled();
    expect(BrowserWebSocketClientAdapter).not.toHaveBeenCalled();
  });
});
