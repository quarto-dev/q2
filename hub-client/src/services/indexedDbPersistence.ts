import { IndexedDBStorageAdapter } from '@automerge/automerge-repo-storage-indexeddb';
import type {
  AnyDocumentId,
  Chunk,
  DocHandle,
  Repo,
  StorageAdapterInterface,
  StorageKey,
} from '@automerge/automerge-repo';

export type PersistenceOperation = 'load' | 'save' | 'remove' | 'removeRange' | 'flush' | 'close';

export interface PersistenceFailure {
  operation: PersistenceOperation;
  error: unknown;
  key?: StorageKey;
}

type PersistenceListener = () => void;

export class PersistenceReporter {
  #failure: PersistenceFailure | null = null;
  readonly #listeners = new Set<PersistenceListener>();

  getSnapshot = (): PersistenceFailure | null => this.#failure;

  subscribe = (listener: PersistenceListener): (() => void) => {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  };

  report(failure: PersistenceFailure): void {
    this.#failure = failure;
    for (const listener of this.#listeners) listener();
  }

  clear(): void {
    if (this.#failure === null) return;
    this.#failure = null;
    for (const listener of this.#listeners) listener();
  }
}

export const persistenceReporter = new PersistenceReporter();

export interface TrackedStorageAdapter extends StorageAdapterInterface {
  whenIdle(): Promise<void>;
}

class TrackingStorageAdapter implements TrackedStorageAdapter {
  readonly #pending = new Set<Promise<void>>();
  readonly #inner: StorageAdapterInterface;
  readonly #reporter: PersistenceReporter;
  #failures: unknown[] = [];

  constructor(inner: StorageAdapterInterface, reporter: PersistenceReporter) {
    this.#inner = inner;
    this.#reporter = reporter;
  }

  load(key: StorageKey): Promise<Uint8Array | undefined> {
    return this.#track('load', key, () => this.#inner.load(key));
  }

  loadRange(key: StorageKey): Promise<Chunk[]> {
    return this.#track('load', key, () => this.#inner.loadRange(key));
  }

  save(key: StorageKey, data: Uint8Array): Promise<void> {
    return this.#track('save', key, () => this.#inner.save(key, data));
  }

  remove(key: StorageKey): Promise<void> {
    return this.#track('remove', key, () => this.#inner.remove(key));
  }

  removeRange(key: StorageKey): Promise<void> {
    return this.#track('removeRange', key, () => this.#inner.removeRange(key));
  }

  async whenIdle(): Promise<void> {
    while (this.#pending.size > 0) {
      await Promise.all([...this.#pending]);
    }
    if (this.#failures.length === 0) return;
    throw new AggregateError([...this.#failures], 'IndexedDB persistence operations failed');
  }

  async close(): Promise<void> {
    await this.whenIdle();
    try {
      await this.#inner.close?.();
    } catch (error) {
      this.#reporter.report({ operation: 'close', error });
      throw error;
    }
  }

  #track<T>(operation: PersistenceOperation, key: StorageKey, run: () => Promise<T>): Promise<T> {
    const result = Promise.resolve().then(run);
    let tracked: Promise<void>;
    tracked = result
      .then(
        () => {},
        (error: unknown) => {
          this.#failures.push(error);
          this.#reporter.report({ operation, error, key });
        },
      )
      .finally(() => {
        this.#pending.delete(tracked);
      });
    this.#pending.add(tracked);
    return result;
  }
}

export function trackStorageAdapter(
  adapter: StorageAdapterInterface,
  reporter: PersistenceReporter = persistenceReporter,
): TrackedStorageAdapter {
  return new TrackingStorageAdapter(adapter, reporter);
}

export function createIndexedDbPersistenceAdapter(options: {
  database?: string;
  store?: string;
  reporter?: PersistenceReporter;
} = {}): TrackedStorageAdapter {
  if (typeof globalThis.indexedDB === 'undefined') {
    throw new Error('IndexedDB is unavailable; local projects cannot be opened safely');
  }
  return trackStorageAdapter(
    new IndexedDBStorageAdapter(options.database, options.store),
    options.reporter,
  );
}

export async function findPersistedDocument<T>(
  repo: Repo,
  documentId: AnyDocumentId,
  reporter: PersistenceReporter = persistenceReporter,
): Promise<DocHandle<T>> {
  try {
    return await repo.find<T>(documentId);
  } catch (error) {
    reporter.report({ operation: 'load', error, key: [String(documentId)] });
    throw error;
  }
}
