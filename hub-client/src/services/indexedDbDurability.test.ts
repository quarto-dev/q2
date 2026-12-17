import 'fake-indexeddb/auto';
import { IDBFactory } from 'fake-indexeddb';
import { Repo } from '@automerge/automerge-repo';
import type { DocumentId } from '@automerge/automerge-repo';
import { createSyncClient } from '@quarto/quarto-sync-client';
import type {
  IndexDocument,
  SyncClient,
  SyncClientCallbacks,
  TextDocumentContent,
} from '@quarto/quarto-sync-client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ImportOutcome } from '../pandoc/importService';
import { commitImport } from './importStorage';
import {
  createIndexedDbPersistenceAdapter,
  PersistenceReporter,
  type TrackedStorageAdapter,
} from './indexedDbPersistence';
import { reportLocalFlush } from './localDurability';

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
const adapters: TrackedStorageAdapter[] = [];

function localClient(database: string) {
  const reporter = new PersistenceReporter();
  const storageAdapter = createIndexedDbPersistenceAdapter({ database, reporter });
  const client = createSyncClient(callbacks());
  clients.push(client);
  adapters.push(storageAdapter);
  return { client, reporter, storageAdapter };
}

async function readTexts(
  database: string,
  indexDocId: string,
  paths: string[],
): Promise<Record<string, string>> {
  const repo = new Repo({
    network: [],
    storage: createIndexedDbPersistenceAdapter({ database }),
  });
  try {
    const index = await repo.find<IndexDocument>(indexDocId as DocumentId);
    const result: Record<string, string> = {};
    for (const path of paths) {
      const documentId = index.doc()?.files[path];
      if (!documentId) throw new Error(`Missing ${path}`);
      const file = await repo.find<TextDocumentContent>(documentId);
      const text = file.doc()?.text;
      if (typeof text !== 'string') throw new Error(`Missing text for ${path}`);
      result[path] = text;
    }
    return result;
  } finally {
    await repo.shutdown();
  }
}

beforeEach(() => {
  Object.defineProperty(globalThis, 'indexedDB', {
    value: new IDBFactory(),
    configurable: true,
    writable: true,
  });
});

afterEach(async () => {
  for (const client of clients.splice(0).reverse()) {
    if (client.getRepo()) await client.disconnect();
  }
  for (const adapter of adapters.splice(0)) {
    await adapter.close();
  }
  vi.unstubAllGlobals();
});

describe('real IndexedDB durability boundaries', () => {
  it('preserves create, save, import, and disconnect results on immediate reopen', async () => {
    const database = 'real-durability-boundaries';
    const { client, reporter, storageAdapter } = localClient(database);
    const created = await client.createNewProject({
      syncServer: 'local://browser',
      files: [{ path: 'main.qmd', content: 'created\n', contentType: 'text' }],
      storageAdapter,
      network: 'none',
    });
    expect(await readTexts(database, created.indexDocId, ['main.qmd'])).toEqual({
      'main.qmd': 'created\n',
    });

    client.updateFileContent('main.qmd', 'saved\n');
    await reportLocalFlush(() => client.flush(), reporter);
    expect(await readTexts(database, created.indexDocId, ['main.qmd'])).toEqual({
      'main.qmd': 'saved\n',
    });

    const outcome: Extract<ImportOutcome, { ok: true }> = {
      ok: true,
      qmd: '# Imported\n',
      media: [],
      diagnostics: [],
    };
    const imported = await commitImport(outcome, 'imported.qmd', {
      createBinaryFile: client.createBinaryFile,
      createFileIfAbsent: client.createFileIfAbsent,
      deleteFile: client.deleteFile,
      indexedDocId: (path) => client.getIndexHandle()?.doc()?.files[path],
      flush: () => reportLocalFlush(() => client.flush(), reporter),
    });
    expect(imported).toMatchObject({ ok: true });
    expect(await readTexts(database, created.indexDocId, ['imported.qmd'])).toEqual({
      'imported.qmd': '# Imported\n',
    });

    client.updateFileContent('main.qmd', 'disconnected\n');
    await reportLocalFlush(async () => {
      await client.disconnect({ flush: true });
    }, reporter);
    expect(await readTexts(database, created.indexDocId, ['main.qmd', 'imported.qmd'])).toEqual({
      'main.qmd': 'disconnected\n',
      'imported.qmd': '# Imported\n',
    });

    const reopened = localClient(database);
    await reopened.client.connect(
      'local://browser',
      created.indexDocId,
      undefined,
      undefined,
      undefined,
      { storageAdapter: reopened.storageAdapter, network: 'none' },
    );
    expect(reopened.client.getFileContent('main.qmd')).toBe('disconnected\n');
    expect(reopened.client.getFileContent('imported.qmd')).toBe('# Imported\n');
    expect(reporter.getSnapshot()).toBeNull();
  });
});
