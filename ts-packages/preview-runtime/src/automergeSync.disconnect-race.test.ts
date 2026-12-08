import { beforeEach, describe, expect, it, vi } from 'vitest';

const harness = vi.hoisted(() => ({
  createSyncClient: vi.fn(),
  clients: [] as unknown[],
  repos: [] as unknown[],
  transports: [] as unknown[],
}));

vi.mock('@quarto/quarto-sync-client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@quarto/quarto-sync-client')>()),
  createSyncClient: harness.createSyncClient,
}));

vi.mock('./wasmRenderer', () => ({
  vfsAddFile: vi.fn(),
  vfsAddBinaryFile: vi.fn(),
  vfsRemoveFile: vi.fn(),
  vfsClear: vi.fn(),
  initWasm: vi.fn(),
  isWasmReady: vi.fn(() => true),
}));

import {
  _resetForTesting,
  connect,
  createNewProject,
  disconnect,
  getRepo,
  isConnected,
} from './automergeSync';
import { initWasm, vfsClear } from './wasmRenderer';

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

function createClientStub() {
  const openResources = () => {
    harness.repos.push({});
    harness.transports.push({});
  };
  return {
    connect: vi.fn(async () => {
      openResources();
      return [];
    }),
    createNewProject: vi.fn(async () => {
      openResources();
      return { indexDocId: 'created-index', files: [] };
    }),
    disconnect: vi.fn(async () => {}),
    getRepo: vi.fn(() => harness.repos.at(-1) ?? null),
  };
}

let clientStub: ReturnType<typeof createClientStub>;

beforeEach(() => {
  _resetForTesting();
  vi.clearAllMocks();
  harness.clients.length = 0;
  harness.repos.length = 0;
  harness.transports.length = 0;
  clientStub = createClientStub();
  harness.createSyncClient.mockImplementation(() => {
    harness.clients.push(clientStub);
    return clientStub;
  });
  vi.mocked(initWasm).mockResolvedValue(undefined);
});

describe('automergeSync disconnect during WASM initialization', () => {
  it('invalidates connect before its late continuation creates a client, repo, or transport', async () => {
    const initialized = deferred<void>();
    vi.mocked(initWasm).mockReturnValue(initialized.promise);
    const pending = connect('ws://hub', 'index-doc');
    const rejection = expect(pending).rejects.toMatchObject({ name: 'AbortError' });

    await disconnect();
    initialized.resolve();
    await rejection;

    expect(harness.createSyncClient).not.toHaveBeenCalled();
    expect(harness.clients).toHaveLength(0);
    expect(harness.repos).toHaveLength(0);
    expect(harness.transports).toHaveLength(0);
    expect(getRepo()).toBeNull();
    expect(isConnected()).toBe(false);
    expect(vfsClear).toHaveBeenCalledTimes(1);
  });

  it('invalidates project creation before its late continuation creates a client, repo, or transport', async () => {
    const initialized = deferred<void>();
    vi.mocked(initWasm).mockReturnValue(initialized.promise);
    const pending = createNewProject({ syncServer: 'ws://hub', files: [] });
    const rejection = expect(pending).rejects.toMatchObject({ name: 'AbortError' });

    await disconnect();
    initialized.resolve();
    await rejection;

    expect(harness.createSyncClient).not.toHaveBeenCalled();
    expect(harness.clients).toHaveLength(0);
    expect(harness.repos).toHaveLength(0);
    expect(harness.transports).toHaveLength(0);
    expect(getRepo()).toBeNull();
    expect(isConnected()).toBe(false);
    expect(vfsClear).toHaveBeenCalledTimes(1);
  });

  it('connects normally when disconnect does not invalidate initialization', async () => {
    const files = await connect('ws://hub', 'index-doc', 'author', 'Alice', '#123456');

    expect(files).toEqual([]);
    expect(initWasm).toHaveBeenCalledTimes(1);
    expect(harness.createSyncClient).toHaveBeenCalledTimes(1);
    expect(clientStub.connect).toHaveBeenCalledWith(
      'ws://hub',
      'index-doc',
      'author',
      'Alice',
      '#123456',
      {},
    );
    expect(harness.repos).toHaveLength(1);
    expect(harness.transports).toHaveLength(1);
  });

  it('creates a project normally when disconnect does not invalidate initialization', async () => {
    const result = await createNewProject({ syncServer: 'ws://hub', files: [] });

    expect(result).toEqual({ indexDocId: 'created-index', files: [] });
    expect(initWasm).toHaveBeenCalledTimes(1);
    expect(harness.createSyncClient).toHaveBeenCalledTimes(1);
    expect(clientStub.createNewProject).toHaveBeenCalledWith(
      { syncServer: 'ws://hub', files: [] },
      undefined,
      undefined,
      undefined,
      undefined,
    );
    expect(harness.repos).toHaveLength(1);
    expect(harness.transports).toHaveLength(1);
  });
});
