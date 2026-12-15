import type { StorageAdapterInterface } from '@automerge/automerge-repo';
import type { StorageKind } from '@quarto/quarto-sync-client';
import { repoStorageAdapter } from './ephemeralStorage';
import { resolveEditorRuntime } from './editorRuntime';
import { resolveSyncServerUrl } from '../utils/routing';

export const LOCAL_EDITOR_SYNC_SERVER = 'local://browser';

export interface RepositoryConnectionPolicy {
  syncServer: string;
  resolvedSyncServer: string;
  storage: StorageKind;
  network: 'websocket' | 'none';
  storageAdapter: StorageAdapterInterface;
}

export function repositoryConnectionPolicy(syncServer: string): RepositoryConnectionPolicy {
  const runtime = resolveEditorRuntime();
  const local = runtime.kind === 'local-editor';
  return {
    syncServer: local ? LOCAL_EDITOR_SYNC_SERVER : syncServer,
    resolvedSyncServer: local ? LOCAL_EDITOR_SYNC_SERVER : resolveSyncServerUrl(syncServer),
    storage: runtime.repositoryPolicy.storage,
    network: runtime.repositoryPolicy.network,
    storageAdapter: repoStorageAdapter(),
  };
}

export function defaultRepositorySyncServer(): string {
  return resolveEditorRuntime().repositoryPolicy.server;
}
