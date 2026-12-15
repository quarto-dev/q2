import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ImportOutcome } from '../pandoc/importService';

const mocks = vi.hoisted(() => ({
  local: true,
  flush: vi.fn<() => Promise<void>>(),
  createFileIfAbsent: vi.fn(),
}));

vi.mock('./editorRuntime', () => ({
  resolveEditorRuntime: () => ({ kind: mocks.local ? 'local-editor' : 'hub-unauthenticated' }),
}));

vi.mock('@quarto/preview-runtime', () => ({
  createBinaryFile: vi.fn(),
  createFileIfAbsent: mocks.createFileIfAbsent,
  deleteFile: vi.fn(),
  getIndexHandle: vi.fn(() => null),
  flush: mocks.flush,
  disconnect: vi.fn(),
  getDocInventory: vi.fn(() => []),
}));

import { commitImport, defaultImportStorageDeps } from './importStorage';
import { persistenceReporter } from './indexedDbPersistence';

const outcome: Extract<ImportOutcome, { ok: true }> = {
  ok: true,
  qmd: '# Imported\n',
  media: [],
  diagnostics: [],
};

beforeEach(() => {
  vi.clearAllMocks();
  persistenceReporter.clear();
  mocks.local = true;
  mocks.flush.mockResolvedValue(undefined);
  mocks.createFileIfAbsent.mockResolvedValue({ created: true, docId: 'qmd-1' });
});

afterEach(() => persistenceReporter.clear());

describe('local import storage wiring', () => {
  it('rejects a SyncClient.flush failure and reports it', async () => {
    const failure = new Error('IndexedDB transaction failed');
    mocks.flush.mockRejectedValue(failure);

    await expect(commitImport(outcome, 'index.qmd', defaultImportStorageDeps())).rejects.toBe(failure);

    expect(mocks.createFileIfAbsent).toHaveBeenCalledWith('index.qmd', '# Imported\n');
    expect(persistenceReporter.getSnapshot()).toEqual({ operation: 'flush', error: failure });
  });

  it('adds no persistence barrier to an ordinary hub import', async () => {
    mocks.local = false;
    mocks.flush.mockReturnValue(new Promise<void>(() => {}));

    await expect(commitImport(outcome, 'index.qmd', defaultImportStorageDeps())).resolves.toMatchObject({
      ok: true,
      qmdDocId: 'qmd-1',
    });

    expect(mocks.flush).not.toHaveBeenCalled();
  });
});
