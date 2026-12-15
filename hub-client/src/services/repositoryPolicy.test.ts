/** @vitest-environment jsdom */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  adapter: vi.fn(),
}));

vi.mock('./ephemeralStorage', () => ({
  repoStorageAdapter: () => mocks.adapter(),
}));

import { LOCAL_EDITOR_SYNC_SERVER, repositoryConnectionPolicy } from './repositoryPolicy';

beforeEach(() => {
  vi.clearAllMocks();
  mocks.adapter.mockImplementation(() => ({ id: Symbol('adapter') }));
});

afterEach(() => {
  vi.unstubAllEnvs();
});

describe('repositoryConnectionPolicy', () => {
  it('forces fresh IndexedDB adapters, no network, and the local sentinel', () => {
    vi.stubEnv('VITE_LOCAL_EDITOR', '1');
    vi.stubEnv('VITE_PREVIEW_EMBED', '0');
    vi.stubEnv('VITE_EPHEMERAL_STORAGE', '1');

    const first = repositoryConnectionPolicy('wss://remote.example');
    const second = repositoryConnectionPolicy('wss://remote.example');

    expect(first).toMatchObject({
      syncServer: LOCAL_EDITOR_SYNC_SERVER,
      resolvedSyncServer: LOCAL_EDITOR_SYNC_SERVER,
      storage: 'indexeddb',
      network: 'none',
      storageAdapter: first.storageAdapter,
    });
    expect(first.storageAdapter).not.toBe(second.storageAdapter);
    expect(mocks.adapter).toHaveBeenCalledTimes(2);
  });

  it('preserves hub server, WebSocket, and IndexedDB behavior', () => {
    const policy = repositoryConnectionPolicy('wss://sync.example');

    expect(policy).toMatchObject({
      syncServer: 'wss://sync.example',
      resolvedSyncServer: 'wss://sync.example',
      storage: 'indexeddb',
      network: 'websocket',
    });
  });

  it('preserves ephemeral preview memory storage', () => {
    vi.stubEnv('VITE_PREVIEW_EMBED', '1');
    vi.stubEnv('VITE_EPHEMERAL_STORAGE', '1');

    expect(repositoryConnectionPolicy('/ws')).toMatchObject({
      syncServer: '/ws',
      resolvedSyncServer: 'ws://localhost:3000/ws',
      storage: 'memory',
      network: 'websocket',
    });
  });
});
