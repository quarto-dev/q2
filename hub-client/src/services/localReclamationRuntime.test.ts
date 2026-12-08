import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { SyncClient } from '@quarto/quarto-sync-client';
import type { TrackedStorageAdapter } from './indexedDbPersistence';

const mocks = vi.hoisted(() => ({
  getSyncClient: vi.fn(),
  createIndexedDbPersistenceAdapter: vi.fn(),
  reclaimLocalFile: vi.fn(),
  reclaimLocalProject: vi.fn(),
}));

vi.mock('@quarto/preview-runtime', () => ({
  getSyncClient: mocks.getSyncClient,
}));

vi.mock('./indexedDbPersistence', () => ({
  createIndexedDbPersistenceAdapter: mocks.createIndexedDbPersistenceAdapter,
}));

vi.mock('./localReclamation', () => ({
  reclaimLocalFile: mocks.reclaimLocalFile,
  reclaimLocalProject: mocks.reclaimLocalProject,
}));

import {
  reclaimClosedLocalProject,
  reclaimOpenLocalFile,
} from './localReclamationRuntime';

function adapter(close = vi.fn(async () => {})): TrackedStorageAdapter {
  return { close } as unknown as TrackedStorageAdapter;
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.createIndexedDbPersistenceAdapter.mockImplementation(() => adapter());
  mocks.reclaimLocalFile.mockResolvedValue({ reclaimedDocumentIds: ['file'] });
  mocks.reclaimLocalProject.mockResolvedValue({ reclaimedDocumentIds: ['project'] });
});

describe('reclaimOpenLocalFile', () => {
  it('uses the active client and a fresh default IndexedDB adapter, then closes it', async () => {
    const client = { id: 'active' } as unknown as SyncClient;
    const storageAdapter = adapter();
    mocks.getSyncClient.mockReturnValue(client);
    mocks.createIndexedDbPersistenceAdapter.mockReturnValue(storageAdapter);

    await expect(reclaimOpenLocalFile('notes.qmd')).resolves.toEqual({
      reclaimedDocumentIds: ['file'],
    });

    expect(mocks.createIndexedDbPersistenceAdapter).toHaveBeenCalledWith();
    expect(mocks.reclaimLocalFile).toHaveBeenCalledWith({
      client,
      storageAdapter,
      path: 'notes.qmd',
    });
    expect(storageAdapter.close).toHaveBeenCalledOnce();
    expect(vi.mocked(storageAdapter.close)!.mock.invocationCallOrder[0]).toBeGreaterThan(
      mocks.reclaimLocalFile.mock.invocationCallOrder[0],
    );
  });

  it('does not reuse an adapter between reclamation calls', async () => {
    const first = adapter();
    const second = adapter();
    mocks.getSyncClient.mockReturnValue({} as SyncClient);
    mocks.createIndexedDbPersistenceAdapter
      .mockReturnValueOnce(first)
      .mockReturnValueOnce(second);

    await reclaimOpenLocalFile('first.qmd');
    await reclaimOpenLocalFile('second.qmd');

    expect(mocks.reclaimLocalFile.mock.calls[0][0].storageAdapter).toBe(first);
    expect(mocks.reclaimLocalFile.mock.calls[1][0].storageAdapter).toBe(second);
    expect(first.close).toHaveBeenCalledOnce();
    expect(second.close).toHaveBeenCalledOnce();
  });

  it('rejects before opening an adapter when no client is active', async () => {
    mocks.getSyncClient.mockReturnValue(null);

    await expect(reclaimOpenLocalFile('notes.qmd')).rejects.toThrow(/active.*project/i);
    expect(mocks.createIndexedDbPersistenceAdapter).not.toHaveBeenCalled();
    expect(mocks.reclaimLocalFile).not.toHaveBeenCalled();
  });
});

describe('reclaimClosedLocalProject', () => {
  it('needs no active client and closes its fresh adapter', async () => {
    const storageAdapter = adapter();
    mocks.getSyncClient.mockReturnValue(null);
    mocks.createIndexedDbPersistenceAdapter.mockReturnValue(storageAdapter);

    await reclaimClosedLocalProject('automerge:project');

    expect(mocks.getSyncClient).not.toHaveBeenCalled();
    expect(mocks.reclaimLocalProject).toHaveBeenCalledWith({
      indexDocId: 'automerge:project',
      storageAdapter,
    });
    expect(storageAdapter.close).toHaveBeenCalledOnce();
  });
});

describe('fresh adapter failure handling', () => {
  it('preserves an operation failure and still closes the adapter', async () => {
    const operationError = new Error('reclamation failed');
    const storageAdapter = adapter();
    mocks.getSyncClient.mockReturnValue({} as SyncClient);
    mocks.createIndexedDbPersistenceAdapter.mockReturnValue(storageAdapter);
    mocks.reclaimLocalFile.mockRejectedValue(operationError);

    await expect(reclaimOpenLocalFile('notes.qmd')).rejects.toBe(operationError);
    expect(storageAdapter.close).toHaveBeenCalledOnce();
  });

  it('surfaces a close failure after a successful operation', async () => {
    const closeError = new Error('close failed');
    const storageAdapter = adapter(vi.fn(async () => { throw closeError; }));
    mocks.getSyncClient.mockReturnValue({} as SyncClient);
    mocks.createIndexedDbPersistenceAdapter.mockReturnValue(storageAdapter);

    await expect(reclaimOpenLocalFile('notes.qmd')).rejects.toBe(closeError);
    expect(mocks.reclaimLocalFile).toHaveBeenCalledOnce();
  });

  it('retains both failures when reclamation and close fail', async () => {
    const operationError = new Error('reclamation failed');
    const closeError = new Error('close failed');
    const storageAdapter = adapter(vi.fn(async () => { throw closeError; }));
    mocks.getSyncClient.mockReturnValue({} as SyncClient);
    mocks.createIndexedDbPersistenceAdapter.mockReturnValue(storageAdapter);
    mocks.reclaimLocalFile.mockRejectedValue(operationError);

    const failure = await reclaimOpenLocalFile('notes.qmd').catch((error: unknown) => error);
    expect(failure).toBeInstanceOf(AggregateError);
    expect((failure as AggregateError).errors).toEqual([operationError, closeError]);
  });
});
