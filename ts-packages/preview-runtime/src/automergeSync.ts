/**
 * Automerge Sync Service
 *
 * Thin wrapper around @quarto/quarto-sync-client that provides
 * VFS callbacks to keep the WASM virtual filesystem in sync.
 */

import {
  createSyncClient,
  exportProjectAsZip as exportZip,
  exportFolderAsZip as exportFolderZip,
  parseProjectZip,
  type SyncClient,
  type SyncClientCallbacks,
  type ConnectOptions,
  type Patch,
  type EditorContentChange,
  type FileEntry,
  type ActorIdentity,
  type CaptureRef,
  type CreateBinaryFileResult,
  type CreateFileIfAbsentResult,
  type CreateProjectOptions,
  type CreateProjectResult,
  type DisconnectOptions,
  type FilePayload,
  type SyncDiagnostics,
  type DocInventoryEntry,
} from '@quarto/quarto-sync-client';
import type { Repo } from '@automerge/automerge-repo';

import { vfsAddFile, vfsAddBinaryFile, vfsRemoveFile, vfsClear, initWasm, isWasmReady, type ProjectFile } from './wasmRenderer';

// Re-export types for use in other components
export type { ConnectOptions, Patch, EditorContentChange, FileEntry, ActorIdentity, CaptureRef, CreateBinaryFileResult, CreateFileIfAbsentResult, CreateProjectOptions, CreateProjectResult, DisconnectOptions, SyncDiagnostics, DocInventoryEntry };

// Event handlers for state changes
type FilesChangeHandler = (files: FileEntry[]) => void;
type IdentitiesChangeHandler = (identities: Record<string, ActorIdentity>) => void;
type CapturesChangeHandler = (captures: Record<string, CaptureRef>) => void;
type FoldersChangeHandler = (folders: string[]) => void;
type FileContentHandler = (path: string, content: string, patches: Patch[]) => void;
type BinaryContentHandler = (path: string, content: Uint8Array, mimeType: string) => void;
type ConnectionHandler = (connected: boolean) => void;
type ErrorHandler = (error: Error) => void;

let onFilesChange: FilesChangeHandler | null = null;
let onIdentitiesChange: IdentitiesChangeHandler | null = null;
let onCapturesChange: CapturesChangeHandler | null = null;
let onFoldersChange: FoldersChangeHandler | null = null;
let onFileContent: FileContentHandler | null = null;
let onBinaryContent: BinaryContentHandler | null = null;
let onConnectionChange: ConnectionHandler | null = null;
let onError: ErrorHandler | null = null;

// Synchronous callback that fires from within onFileChanged, BEFORE the React
// state update path. Used by useAutomergeSync to apply remote diffs to Monaco
// immediately (real-time remote edit path), preventing position mismatch when
// keystrokes interleave with async React state updates.
type ImmediateFileChangeCallback = (path: string, content: string) => void;
let immediateFileChangeCallback: ImmediateFileChangeCallback | null = null;

export function setImmediateFileChangeCallback(cb: ImmediateFileChangeCallback | null): void {
  immediateFileChangeCallback = cb;
}

// The sync client instance
let client: SyncClient | null = null;
let generation = 0;

function operationCancelled(): Error {
  const error = new Error('Automerge sync operation was cancelled');
  error.name = 'AbortError';
  return error;
}

function assertGeneration(expected: number): void {
  if (generation !== expected) throw operationCancelled();
}

/**
 * Set event handlers for sync events.
 */
export function setSyncHandlers(handlers: {
  onFilesChange?: FilesChangeHandler;
  onIdentitiesChange?: IdentitiesChangeHandler;
  onCapturesChange?: CapturesChangeHandler;
  onFoldersChange?: FoldersChangeHandler;
  onFileContent?: FileContentHandler;
  onBinaryContent?: BinaryContentHandler;
  onConnectionChange?: ConnectionHandler;
  onError?: ErrorHandler;
}) {
  if (handlers.onFilesChange) onFilesChange = handlers.onFilesChange;
  if (handlers.onIdentitiesChange) onIdentitiesChange = handlers.onIdentitiesChange;
  if (handlers.onCapturesChange) onCapturesChange = handlers.onCapturesChange;
  if (handlers.onFoldersChange) onFoldersChange = handlers.onFoldersChange;
  if (handlers.onFileContent) onFileContent = handlers.onFileContent;
  if (handlers.onBinaryContent) onBinaryContent = handlers.onBinaryContent;
  if (handlers.onConnectionChange) onConnectionChange = handlers.onConnectionChange;
  if (handlers.onError) onError = handlers.onError;
}

/**
 * Create the internal callback chain that bridges SyncClient events to
 * module-level handlers (VFS updates, immediate callback, React state).
 */
function createInternalCallbacks(): SyncClientCallbacks {
  return {
    onFileAdded: (path: string, file: FilePayload) => {
      if (file.type === 'text') {
        vfsAddFile(path, file.text);
        onFileContent?.(path, file.text, []);
      } else {
        vfsAddBinaryFile(path, file.data);
        onBinaryContent?.(path, file.data, file.mimeType);
      }
    },
    onFileChanged: (path: string, text: string, patches: Patch[]) => {
      vfsAddFile(path, text);
      immediateFileChangeCallback?.(path, text);
      onFileContent?.(path, text, patches);
    },
    onBinaryChanged: (path: string, data: Uint8Array, mimeType: string) => {
      vfsAddBinaryFile(path, data);
      onBinaryContent?.(path, data, mimeType);
    },
    onFileRemoved: (path: string) => {
      vfsRemoveFile(path);
    },
    onFilesChange: (files: FileEntry[]) => {
      onFilesChange?.(files);
    },
    onIdentitiesChange: (identities: Record<string, ActorIdentity>) => {
      onIdentitiesChange?.(identities);
    },
    onCapturesChange: (captures: Record<string, CaptureRef>) => {
      onCapturesChange?.(captures);
    },
    onFoldersChange: (folders: string[]) => {
      onFoldersChange?.(folders);
    },
    onConnectionChange: (connected: boolean) => {
      onConnectionChange?.(connected);
    },
    onError: (error: Error) => {
      onError?.(error);
    },
  };
}

/**
 * Create the sync client with VFS callbacks.
 */
function ensureClient(): SyncClient {
  if (!client) {
    client = createSyncClient(createInternalCallbacks());
  }
  return client;
}

/**
 * Connect to a sync server and load a project.
 *
 * Auth is handled via HttpOnly cookies, sent automatically by the
 * browser on same-origin WebSocket upgrades.
 *
 * `options` is forwarded to the sync client (`ConnectOptions`): storage
 * and network choices, or a prebuilt repo.
 */
export async function connect(syncServerUrl: string, indexDocId: string, authorId?: string, screenName?: string, color?: string, options: ConnectOptions = {}): Promise<FileEntry[]> {
  const operationGeneration = ++generation;
  await initWasm();
  assertGeneration(operationGeneration);
  vfsClear();

  return ensureClient().connect(syncServerUrl, indexDocId, authorId, screenName, color, options);
}

/**
 * Disconnect from the sync server.
 */
export async function disconnect(options?: DisconnectOptions): Promise<void> {
  const operationGeneration = ++generation;
  if (!options?.flush && isWasmReady()) vfsClear();
  if (client) {
    if (options === undefined) await client.disconnect();
    else await client.disconnect(options);
  }
  if (options?.flush && generation === operationGeneration && isWasmReady()) vfsClear();
}

/**
 * Stop syncing for good while the open project, and the VFS the
 * preview renders from, stay in place. See `SyncClient.stopNetwork`.
 */
export function stopNetwork(): void {
  client?.stopNetwork();
}

export async function flush(): Promise<void> {
  if (client) await client.flush();
}

/**
 * Check if a file is binary.
 */
export function isFileBinary(path: string): boolean {
  return ensureClient().isFileBinary(path);
}

/**
 * Get the current text content of a file.
 */
export function getFileContent(path: string): string | null {
  return ensureClient().getFileContent(path);
}

/**
 * Get the current binary content of a file.
 */
export function getBinaryFileContent(path: string): { content: Uint8Array; mimeType: string } | null {
  return ensureClient().getBinaryFileContent(path);
}

/**
 * Fetch a binary document by samod document ID (not by path).
 *
 * Used by Phase C.4 (bd-kw93.3) to resolve capture binary docs
 * referenced from the IndexDocument's V2 capture sidecar.
 * Returns `null` for unknown ids or non-binary documents.
 */
export async function getBinaryDocById(
  docId: string,
): Promise<{ content: Uint8Array; mimeType: string } | null> {
  return ensureClient().getBinaryDocById(docId);
}

/**
 * Update the content of a file using incremental text updates.
 */
export function updateFileContent(path: string, content: string): void {
  ensureClient().updateFileContent(path, content);
  // VFS is updated via callback
}

/**
 * Apply positional editor operations (splice-based) to a text file.
 * Each change maps directly to an Automerge splice, avoiding the
 * full-text diff race in updateText.
 */
export function applyEditorOperations(path: string, changes: EditorContentChange[]): void {
  ensureClient().applyEditorOperations(path, changes);
  // VFS is updated via callback (change handler fires onFileChanged)
}

/**
 * Create a new text file in the project.
 */
export async function createFile(path: string, content: string = ''): Promise<void> {
  await ensureClient().createFile(path, content);
  // VFS is updated via callback
}

/**
 * Create a new text file only if the path is not already in the index.
 * The content is the document's single initial change. See the client's
 * `createFileIfAbsent` for the residual unsynced-peer risk.
 */
export async function createFileIfAbsent(
  path: string,
  content: string
): Promise<CreateFileIfAbsentResult> {
  return ensureClient().createFileIfAbsent(path, content);
  // VFS is updated via callback
}

/**
 * Create a new binary file in the project.
 */
export async function createBinaryFile(
  path: string,
  content: Uint8Array,
  mimeType: string
): Promise<CreateBinaryFileResult> {
  return ensureClient().createBinaryFile(path, content, mimeType);
  // VFS is updated via callback
}

/**
 * Delete a file from the project.
 */
export function deleteFile(path: string): void {
  ensureClient().deleteFile(path);
  // VFS is updated via callback
}

/**
 * Clear the recorded engine capture for a document (D6 / bd-sfet3264).
 *
 * Removes the `CaptureRef` sidecar entry so the preview falls back to
 * source-only rendering. Pure CRDT map-key delete — needs no executor
 * and no server round-trip; the removal syncs to every peer and fires
 * `onCapturesChange`. No-op when the path has no capture.
 */
export function clearCapture(path: string): void {
  ensureClient().clearCapture(path);
}

/**
 * Rename a file in the project.
 */
export function renameFile(oldPath: string, newPath: string): void {
  ensureClient().renameFile(oldPath, newPath);
  // VFS is updated via callback
}

/**
 * Record an explicitly created (possibly empty) folder.
 */
export function createFolder(path: string): void {
  ensureClient().createFolder(path);
}

/**
 * Forget an explicitly created folder (files under it are untouched).
 */
export function deleteFolder(path: string): void {
  ensureClient().deleteFolder(path);
}

/**
 * Check if connected.
 */
export function isConnected(): boolean {
  return client?.isConnected() ?? false;
}

export function getSyncClient(): SyncClient | null {
  return client;
}

/**
 * Create a new project with the given files.
 */
export async function createNewProject(
  options: CreateProjectOptions,
  authorId?: string,
  screenName?: string,
  color?: string,
  resolveAuthorId?: (indexDocId: string) => Promise<string | null | undefined>,
): Promise<CreateProjectResult> {
  const operationGeneration = ++generation;
  await initWasm();
  assertGeneration(operationGeneration);
  vfsClear();

  return ensureClient().createNewProject(options, authorId, screenName, color, resolveAuthorId);
}

/**
 * Get the current author ID — the attribution key identifying this
 * user's changes — or null if not set.
 */
export function getAuthorId(): string | null {
  return client?.getAuthorId() ?? null;
}

/**
 * Diagnostic snapshot of sync health: stranded (index-referenced but
 * never-loaded) files with their automerge-repo DocHandle states, plus
 * peer/retry-poll state. Consumed by the e2e smoke-diag classifier via the
 * test hooks; reads only in-memory state.
 */
export function getSyncDiagnostics(): SyncDiagnostics {
  return ensureClient().getSyncDiagnostics();
}

/**
 * The live Repo backing the current connection, or null when no client
 * is connected. Debug accessor for `quartoDebug.am` (bd-q93tkglb) —
 * observation only; mutations must keep going through the sync client.
 * Null-safe (never throws): debug tooling probes before connect.
 */
export function getRepo(): Repo | null {
  return client?.getRepo() ?? null;
}

/**
 * Inventory of every Automerge document the current connection knows
 * about (index doc, per-file docs, dangling entries). Empty when no
 * client is connected. Debug accessor for `quartoDebug.am`
 * (bd-q93tkglb); null-safe like {@link getRepo}.
 */
export function getDocInventory(): DocInventoryEntry[] {
  return client?.getDocInventory() ?? [];
}

/**
 * Get the DocHandle for a file by path.
 * Used by the presence service for ephemeral messaging.
 */
export function getFileHandle(path: string) {
  return ensureClient().getFileHandle(path);
}

/**
 * Get the index DocHandle for project-scoped ephemeral messaging
 * (bd-sfet3264). The execution beacon/request channel broadcasts here so a
 * single channel reaches every peer regardless of the active file. Returns
 * null before connect.
 */
export function getIndexHandle() {
  return client?.getIndexHandle() ?? null;
}

/**
 * Live, independent connection signals (websocket readyState, peer
 * handshake) for the connection-status dialog. Null before connect.
 */
export function getConnectionInfo() {
  return client?.getConnectionInfo() ?? null;
}

/**
 * Get all current file paths that have handles.
 */
export function getFilePaths(): string[] {
  return ensureClient().getFilePaths();
}

/**
 * Export all project files as a ZIP archive.
 *
 * @param rootDir - Optional top-level folder to nest every entry under
 *   (typically the project's name). See {@link exportZip} for the path
 *   normalization applied (leading slashes stripped, folder sanitized).
 * @returns a Uint8Array containing the ZIP file bytes.
 */
export function exportProjectAsZip(rootDir?: string): Uint8Array {
  return exportZip(ensureClient(), rootDir);
}

/**
 * Export one folder (recursively) as a ZIP rooted at `<folder>/`.
 * Null when the folder holds no files.
 */
export function exportFolderAsZip(folder: string): Uint8Array | null {
  return exportFolderZip(ensureClient(), folder);
}

/**
 * Parse a ZIP archive into the scaffold-file shape used by the
 * "create new project" flow.
 *
 * The inverse of {@link exportProjectAsZip}: it produces `ProjectFile[]`
 * (the same snake_case shape `create_project` returns from WASM), so the
 * result flows straight into the existing project-creation callback
 * without any further mapping. Pure — does not need a connected client.
 *
 * @param zipBytes - Raw bytes of an uploaded `.zip`
 * @returns Files ready to hand to the project-creation path
 * @throws If the archive is corrupt, contains an unsafe path, or yields
 *   no usable files.
 */
export function importProjectFromZip(zipBytes: Uint8Array): ProjectFile[] {
  return parseProjectZip(zipBytes).map(f => ({
    path: f.path,
    content_type: f.contentType,
    content: f.content,
    mime_type: f.mimeType,
  }));
}

// ============================================================================
// Testing Utilities
// ============================================================================

/**
 * Reset the sync service state for testing.
 *
 * This function resets all module-level state to initial values,
 * ensuring test isolation. Call this in beforeEach() to prevent
 * state leakage between tests.
 *
 * @internal For testing only - not part of the public API
 */
export function _resetForTesting(): void {
  generation++;

  // Clear the client instance (will be recreated on next ensureClient() call)
  client = null;

  // Clear all event handlers
  onFilesChange = null;
  onIdentitiesChange = null;
  onFileContent = null;
  onBinaryContent = null;
  onConnectionChange = null;
  onError = null;
  immediateFileChangeCallback = null;
}

/**
 * Inject a mock sync client for testing.
 *
 * This allows tests to provide a mock implementation of the SyncClient
 * instead of using the real createSyncClient function.
 *
 * @internal For testing only - not part of the public API
 */
export function _setClientForTesting(mockClient: SyncClient | null): void {
  client = mockClient;
}

/**
 * Get the internal callback chain for use with mock clients in tests.
 * @internal For testing only - not part of the public API
 */
export function _getCallbacksForTesting(): SyncClientCallbacks {
  return createInternalCallbacks();
}
