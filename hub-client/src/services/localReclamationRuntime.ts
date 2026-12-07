import { getSyncClient } from '@quarto/preview-runtime';
import {
  createIndexedDbPersistenceAdapter,
  type TrackedStorageAdapter,
} from './indexedDbPersistence';
import {
  reclaimLocalFile,
  reclaimLocalProject,
  type LocalReclamationResult,
} from './localReclamation';

async function withFreshStorageAdapter(
  operation: (storageAdapter: TrackedStorageAdapter) => Promise<LocalReclamationResult>,
): Promise<LocalReclamationResult> {
  const storageAdapter = createIndexedDbPersistenceAdapter();
  let result: LocalReclamationResult | undefined;
  let operationError: unknown;
  let operationFailed = false;
  try {
    result = await operation(storageAdapter);
  } catch (error) {
    operationFailed = true;
    operationError = error;
  }

  let closeError: unknown;
  let closeFailed = false;
  try {
    await storageAdapter.close?.();
  } catch (error) {
    closeFailed = true;
    closeError = error;
  }

  if (operationFailed && closeFailed) {
    throw new AggregateError(
      [operationError, closeError],
      'Local reclamation and IndexedDB adapter cleanup failed',
    );
  }
  if (operationFailed) throw operationError;
  if (closeFailed) throw closeError;
  return result!;
}

export async function reclaimOpenLocalFile(path: string): Promise<LocalReclamationResult> {
  const client = getSyncClient();
  if (!client) throw new Error('No active project is available for local file reclamation');
  return withFreshStorageAdapter((storageAdapter) =>
    reclaimLocalFile({ client, storageAdapter, path }));
}

export async function reclaimClosedLocalProject(
  indexDocId: string,
): Promise<LocalReclamationResult> {
  return withFreshStorageAdapter((storageAdapter) =>
    reclaimLocalProject({ indexDocId, storageAdapter }));
}
