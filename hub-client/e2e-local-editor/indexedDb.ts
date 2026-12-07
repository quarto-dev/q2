import type { Page } from '@playwright/test';

export interface LocalStorageSnapshot {
  automergeKeys: string[];
  hubVersion: number;
  schema: { key: string; version: number };
  projects: Array<{ id: string; indexDocId: string; syncServer: string; description: string }>;
  pointers: Array<{
    key: string;
    projectSetDocId?: string;
    syncServer?: string;
    collections?: Array<{ projectSetDocId: string; syncServer: string }>;
  }>;
  identity: Record<string, unknown> | null;
  branchMetadata: Array<{ docId: string; branches: Array<{ id: string; name: string }> }>;
  branchDocuments: Array<{ key: string; byteLength: number }>;
}

export async function readLocalStorageSnapshot(page: Page): Promise<LocalStorageSnapshot> {
  return page.evaluate(async () => {
    const request = <T>(request: IDBRequest<T>) =>
      new Promise<T>((resolve, reject) => {
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
      });
    const open = (name: string) =>
      new Promise<IDBDatabase>((resolve, reject) => {
        const opening = indexedDB.open(name);
        opening.onsuccess = () => resolve(opening.result);
        opening.onerror = () => reject(opening.error);
      });
    const key = (value: IDBValidKey) => JSON.stringify(value);
    const records = async (db: IDBDatabase, storeName: string) => {
      const transaction = db.transaction(storeName, 'readonly');
      const store = transaction.objectStore(storeName);
      const [keys, values] = await Promise.all([
        request(store.getAllKeys()),
        request(store.getAll()),
      ]);
      return values.map((value, index) => ({ key: key(keys[index]), value }));
    };

    const automerge = await open('automerge');
    const automergeTransaction = automerge.transaction('documents', 'readonly');
    const automergeKeys = (await request(automergeTransaction.objectStore('documents').getAllKeys())).map(key);
    automerge.close();

    const hub = await open('quarto-hub');
    const [projects, pointers, identities, branchMetadata, branchDocuments, schemas] =
      await Promise.all([
        records(hub, 'projects'),
        records(hub, 'projectSet'),
        records(hub, 'userSettings'),
        records(hub, 'branchMetadata'),
        records(hub, 'branchDocuments'),
        records(hub, '_meta'),
      ]);
    const snapshot = {
      automergeKeys,
      hubVersion: hub.version,
      schema: schemas.find((entry) => entry.key === '"schema"')?.value,
      projects: projects.map((entry) => entry.value),
      pointers: pointers.map((entry) => entry.value),
      identity: identities.find((entry) => entry.key === '"identity"')?.value ?? null,
      branchMetadata: branchMetadata.map((entry) => entry.value),
      branchDocuments: branchDocuments.map((entry) => ({
        key: entry.key,
        byteLength: (entry.value as Uint8Array).byteLength,
      })),
    };
    hub.close();
    return snapshot as LocalStorageSnapshot;
  });
}

export function hasAutomergeDocument(snapshot: LocalStorageSnapshot, documentId: string) {
  const bareId = documentId.replace(/^automerge:/, '');
  return snapshot.automergeKeys.some((key) => key.includes(bareId));
}
