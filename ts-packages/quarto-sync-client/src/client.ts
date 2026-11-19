/**
 * Sync Client Implementation
 *
 * Manages real-time document synchronization using automerge-repo.
 * Uses callbacks to notify consumers of document changes, allowing
 * them to provide their own storage/VFS implementation.
 */

import { Repo, DocHandle, updateText, splice, generateAutomergeUrl, parseAutomergeUrl, decodeHeads } from '@automerge/automerge-repo';
import type {
  DocumentId,
  StorageId,
  UrlHeads,
  DocHandleChangePayload,
} from '@automerge/automerge-repo';
import {
  from as automergeFrom,
  save as automergeSerialize,
  getChangesMetaSince as automergeGetChangesMetaSince,
  getHeads as automergeGetHeads,
  getChangesSince as automergeGetChangesSince,
  getActorId as automergeGetActorId,
  getBackend as automergeGetBackend,
} from '@automerge/automerge';
import type { NetworkAdapter } from '@automerge/automerge-repo/slim';

import { createSwapCoordinator, type SwapCoordinator } from '@quarto/quarto-git-epochs';
import { StoppableWebSocketClientAdapter } from './StoppableWebSocketClientAdapter.js';

import { buildStorageAdapter } from './storage-adapter.js';

import type {
  IndexDocument,
  TextDocumentContent,
  BinaryDocumentContent,
  FileEntry,
  ActorIdentity,
  CaptureRef,
  ProjectSetDocument,
} from '@quarto/quarto-automerge-schema';
import {
  CURRENT_SCHEMA_VERSION,
  isTextDocument,
  isBinaryDocument,
  getDocumentType,
  isBinaryExtension,
  migrateIndexDocument,
  normalizeProjectPath,
  setIdentity,
} from '@quarto/quarto-automerge-schema';

import type {
  AnnotatedFileEntry,
  EditorContentChange,
  SyncClientCallbacks,
  ASTOptions,
  ConnectOptions,
  CreateBinaryFileResult,
  CreateFileIfAbsentResult,
  CreateProjectOptions,
  CreateProjectResult,
  DisconnectOptions,
  DisconnectReport,
  FindDocRetryOptions,
  RecoveryBackoffOptions,
  SyncClientAuthOptions,
} from './types.js';
import { computeSHA256 } from './hash.js';
import { syncLog } from './log.js';
import {
  recordSyncMessage,
  recordEphemeralMessage,
  recordRemoteChange,
  recordLocalChange,
  recordLocalDelivery,
  recordConnectionEvent,
  getDocSyncActivityWithPersisted,
} from './sync-activity.js';

/**
 * The sync server could not be reached within the peer-wait budget
 * and the caller demanded a live connection (`requireOnline: true`).
 * See bd-xnmd5ni1.
 */
export class PeerUnavailableError extends Error {
  override readonly name = 'PeerUnavailableError';
  constructor(serverUrl: string, timeoutMs: number, cause?: unknown) {
    super(
      `no peer connection to ${serverUrl} within ${timeoutMs} ms; ` +
        'refusing to continue offline (requireOnline is set)',
    );
    if (cause !== undefined) (this as { cause?: unknown }).cause = cause;
  }
}

/**
 * Peer-wait budget used when a caller sets `requireOnline` without a
 * `peerTimeoutMs` of its own.
 */
const DEFAULT_REQUIRE_ONLINE_TIMEOUT_MS = 15_000;

/**
 * Normalize a document id from the index into the `automerge:<id>`
 * URL form that `repo.find()` requires (bd-4uvv). `String(...)`
 * coerces first because automerge's read proxy can return
 * string-valued fields as `RawString` (no `.startsWith` method)
 * depending on how the doc was constructed.
 */
function normalizeDocId(docId: string): string {
  const docIdStr = String(docId);
  return docIdStr.startsWith('automerge:') ? docIdStr : `automerge:${docIdStr}`;
}

/** The bare document id (no `automerge:` prefix), the form `DocHandle.documentId` uses. */
function bareDocId(docId: string): string {
  return normalizeDocId(docId).slice('automerge:'.length);
}

/**
 * Copy a binary document into the primitive-string shape exposed by this
 * client. Rust-authored Automerge scalar strings surface as ImmutableString
 * objects, while TypeScript-authored values are already primitive strings.
 * String(...) accepts both without changing their contents.
 */
function normalizeBinaryDocument(doc: BinaryDocumentContent): BinaryDocumentContent {
  return {
    content: doc.content,
    mimeType: String(doc.mimeType),
    hash: String(doc.hash),
  };
}

/**
 * True for the "document is unavailable" error shape thrown by
 * `repo.find()` (and re-thrown by `findDoc`) when a document cannot
 * be fetched. Used to tell dangling-entry failures (tolerated,
 * bd-vm5e5u10) apart from real bugs (re-thrown).
 */
function isUnavailableError(err: unknown): boolean {
  const message = err instanceof Error ? err.message : String(err);
  return /unavailable/i.test(message);
}

/**
 * Error text for a dangling index entry: a file document the index
 * references but the sync server cannot provide (bd-vm5e5u10). Names
 * the path and the kind of document — during the 2026-06-12 incident
 * the bare `Document <id> is unavailable` text misled the response
 * into suspecting the index. Wording is locked by
 * dangling-entries.test.ts; quarto-hub-mcp reuses it for per-file
 * tool errors.
 */
export function fileUnavailableMessage(path: string, docId: string): string {
  return (
    `file document for '${path}' (${normalizeDocId(docId)}) is unavailable ` +
    'on the sync server — the file may have been created by a client that ' +
    'never synced it; other files in the project remain usable'
  );
}

/**
 * Error text for an unavailable project index document — this one IS
 * fatal: nothing sensible can be done without the index.
 */
export function indexUnavailableMessage(indexDocId: string): string {
  return (
    `project index document ${normalizeDocId(indexDocId)} is unavailable ` +
    'on the sync server — cannot open the project (verify the project id ' +
    'and the sync server URL)'
  );
}

/**
 * Build the WebSocket adapter for a sync connection. With `auth` set,
 * we lazily import the Node adapter (which depends on `ws`) so browser
 * bundles never pull it in. Without `auth`, connections use
 * `StoppableWebSocketClientAdapter` — the upstream browser adapter
 * plus terminal disconnect() and the wake/network-change
 * force-reconnect triggers.
 *
 * `retryIntervalMs` is forwarded to the adapter's reconnect loop when
 * set; when unset, the adapter's own default (5000 ms) applies.
 */
async function buildWsAdapter(
  url: string,
  auth: SyncClientAuthOptions | undefined,
  retryIntervalMs?: number,
): Promise<NetworkAdapter> {
  if (!auth) {
    // Stoppable subclass: upstream's disconnect() doesn't cancel the
    // onClose-scheduled reconnect timer, so a discarded adapter would
    // otherwise resurrect and retry a dead port forever (zombie
    // churn; see StoppableWebSocketClientAdapter.ts).
    const adapter =
      retryIntervalMs !== undefined
        ? new StoppableWebSocketClientAdapter(url, retryIntervalMs)
        : new StoppableWebSocketClientAdapter(url);
    return adapter as unknown as NetworkAdapter;
  }
  const mod = await import('./NodeWebSocketClientAdapter.js');
  return new mod.NodeWebSocketClientAdapter(url, {
    getBearer: auth.getBearer,
    retryInterval: retryIntervalMs,
    onAuthRejected: auth.onAuthRejected,
  }) as unknown as NetworkAdapter;
}

/**
 * Optional wrapper applied to the freshly built websocket adapter at
 * Repo construction (module-level injection, same pattern as
 * `setSyncLogger`). Lets a host observe sync traffic without the
 * options plumbing — e.g. hub-client's debug message tap
 * (bd-6ogrov5r). The wrapper must be fully forwarding (a
 * `NetworkAdapter` that delegates connect/send/disconnect and
 * re-emits events). Takes effect on the NEXT connect/createNewProject;
 * existing connections are untouched. Clear with null.
 */
export type NetworkAdapterWrapper = (adapter: NetworkAdapter) => NetworkAdapter;

let networkAdapterWrapper: NetworkAdapterWrapper | null = null;

export function setNetworkAdapterWrapper(
  fn: NetworkAdapterWrapper | null,
): void {
  networkAdapterWrapper = fn;
}

/** Apply the module-level wrapper, if any, to a freshly built adapter. */
function wrapAdapter(adapter: NetworkAdapter): NetworkAdapter {
  return networkAdapterWrapper ? networkAdapterWrapper(adapter) : adapter;
}

// FileDocument can be text or binary - use runtime detection
type FileDocument = TextDocumentContent | BinaryDocumentContent;

/**
 * The identities map of an index document snapshot ({} when absent —
 * V1 documents predate it). Returns a shallow copy so callers can't
 * mutate the live doc. Module-level and exported (quarto-hub-mcp
 * CAP-2): the MCP server reads these out of `getIndexHandle().doc()`.
 */
export function getIdentitiesFromIndex(doc: IndexDocument): Record<string, ActorIdentity> {
  return doc.identities ? { ...doc.identities } : {};
}

/**
 * The engine-capture sidecar of an index document snapshot ({} when
 * absent — V1 documents predate it). Shallow copy, same rationale as
 * {@link getIdentitiesFromIndex}.
 */
export function getCapturesFromIndex(doc: IndexDocument): Record<string, CaptureRef> {
  return doc.captures ? { ...doc.captures } : {};
}

/**
 * Order-insensitive equality of two automerge head sets (URL-encoded
 * change hashes). Equality with a peer's last-confirmed heads is the
 * sync protocol's convergence steady state — the delivery signal the
 * exit drain waits for (bd-10deu8h4).
 */
function sameHeads(a: readonly string[], b: readonly string[]): boolean {
  if (a.length !== b.length) return false;
  const bSet = new Set<string>(b);
  return a.every((h) => bSet.has(h));
}

/** Live, independent connection signals (see getConnectionInfo). */
export interface ConnectionInfo {
  /** WebSocket.readyState (0–3), or null when there is no socket. */
  wsReadyState: number | null;
  wsUrl: string | null;
  /** Peers whose automerge handshake is currently established. */
  peers: Array<{ peerId: string; storageId?: string }>;
}

/**
 * Internal state for a sync client instance.
 */
interface SyncClientState {
  repo: Repo | null;
  wsAdapter: NetworkAdapter | null;
  /**
   * The unwrapped websocket adapter (wsAdapter may be a debug-tap
   * wrapper); kept so getConnectionInfo can read the live socket.
   */
  rawWsAdapter: NetworkAdapter | null;
  indexHandle: DocHandle<IndexDocument> | null;
  fileHandles: Map<string, DocHandle<FileDocument>>;
  /**
   * Registers a handle with the sync-activity bookkeeping installed by
   * `trackPeers` (change classification + delivery stamping). Every
   * handle this client obtains goes through `createDoc` / `findDoc`,
   * which call it at creation, so listeners are in place before the
   * first sync exchange. Null while no repo is connected.
   */
  watchHandle: ((handle: DocHandle<unknown>) => void) | null;
  /**
   * Dangling index entries (path → doc id as stored in the index):
   * files the index references but whose documents the sync server
   * could not provide (bd-vm5e5u10). Tracked so listings can mark
   * them `unavailable` instead of the whole project failing.
   */
  unavailableFiles: Map<string, string>;
  binaryFiles: Set<string>;
  cleanupFns: (() => void)[];
  /**
   * The stable per-user attribution identity applied to every document
   * this client touches as automerge change-level author metadata (D9).
   * Never an actor ID: actors are automerge's random per-document-instance
   * defaults (D1) and no code here may set one.
   */
  authorId: string | null;
  /**
   * Peers currently connected on this repo's network subsystem.
   * Gates the findDoc "unavailable" retry: with zero peers,
   * unavailable is the truth (offline), not a sync race.
   */
  connectedPeers: Set<string>;
  /**
   * storageIds announced in peer handshake metadata, by peerId.
   * Storage-backed peers (the hub — samod always announces one) are
   * the ones whose remote-heads sync info counts as delivery proof
   * for the exit drain (bd-10deu8h4). Entries are kept after a peer
   * disconnects: heads a hub confirmed remain delivered.
   */
  peerStorageIds: Map<string, string>;
  /** Resolved retry policy for the current connection. */
  findDocRetry: Required<FindDocRetryOptions>;
  /**
   * Set once the initial `loadFileDocuments` pass has finished. Gates the
   * unavailable-file retry: a peer event during the initial load must not race
   * it (that load's own findDocs already benefit from the connected peer).
   */
  initialLoadComplete: boolean;
  /**
   * Active timer for the bounded "retry unavailable files while a peer is
   * connected" loop, or null when idle. Cleared on disconnect.
   */
  unavailableRetryTimer: ReturnType<typeof setTimeout> | null;
  /**
   * Cumulative count of unavailable-retry poll ticks fired on this
   * connection. Diagnostic only (see {@link getSyncDiagnostics}) — lets a
   * failure snapshot show whether the poll actually ran, and how often,
   * for a file that never recovered. Reset on disconnect.
   */
  unavailableRetryTicks: number;
  /**
   * Live 'change' subscription per tracked file document, keyed by
   * document id (not path, so renameFile needs no re-key and recovery
   * looks the handler up directly from the colliding message's
   * documentId). Tracked so a duplicate-seq recovery can detach the old
   * handle's subscription without waiting for disconnect() — the
   * unsubscribe closures in state.cleanupFns are unreachable for a
   * targeted swap. Entries are added by subscribeToFile /
   * subscribeToFileInternal and removed wherever fileHandles entries are
   * dropped (the removed-files branch of syncWithFiles, deleteFile,
   * disconnect()).
   */
  fileChangeHandlers: Map<
    DocumentId,
    { handle: DocHandle<FileDocument>; handler: (payload: DocHandleChangePayload<FileDocument>) => void }
  >;
  /**
   * Per-document duplicate-seq recovery bookkeeping (bd-0h8crv6u):
   * attempts so far within the current quiet window and when the last
   * recovery started. Reset lazily inside the recovery path once a
   * collision-free gap exceeds the quiet window — deliberately NOT
   * reset on clean inbound sync messages, which would put a branch on
   * the every-message hot path and couple the generic wrapper to
   * recovery bookkeeping for no real gain.
   */
  fileRecoveryAttempts: Map<DocumentId, { attempts: number; lastAt: number }>;
  /** Documents with a recovery currently running (per-document guard). */
  fileRecoveryInFlight: Set<DocumentId>;
  /** Resolved recovery backoff policy for the current connection. */
  recoveryBackoff: Required<RecoveryBackoffOptions>;
}

/**
 * One index-referenced file that has NOT loaded, as reported by
 * `getSyncDiagnostics()`. `handleState` is the repo's verdict on the doc
 * (`'loading'` / `'unavailable'` / `'failed'` from its DocumentQuery, or
 * the handle's own `'ready'` / `'deleted'` once loaded), or null when the
 * repo holds no query for the doc at all. `unavailableMarker`
 * is this client's own dangling-entry marker (`markFileUnavailable`).
 * The two disagree exactly when a stall mechanism is hiding: e.g. a query
 * stuck `loading` with no marker means a find is still in flight (or
 * hung), while marker-set + `unavailable` is the settled verdict.
 */
export interface StrandedFileDiagnostic {
  path: string;
  docId: string;
  handleState: string | null;
  unavailableMarker: boolean;
}

/** Snapshot returned by `getSyncDiagnostics()`. */
export interface SyncDiagnostics {
  connectedPeers: number;
  unavailableRetryTicks: number;
  retryTimerActive: boolean;
  stranded: StrandedFileDiagnostic[];
}

/**
 * One document known to this sync client, as reported by
 * {@link getDocInventory}. Built for the hub-client in-context debug
 * API (`quartoDebug.am`, bd-q93tkglb).
 *
 * `docId` is the bare document id (no `automerge:` prefix).
 * `handleState` is the repo's verdict on the doc (see
 * {@link StrandedFileDiagnostic}), or null when the repo holds no query
 * for the doc. `heads` is the doc's
 * current change-hash heads when the handle is ready, else null.
 * `unavailableMarker` mirrors the client's dangling-entry marker: the
 * index references this path but the document never loaded — for those
 * entries binary-ness is unknowable, so the role is the generic `file`.
 */
export interface DocInventoryEntry {
  docId: string;
  role: 'index' | 'file' | 'binary-file';
  path: string | null;
  handleState: string | null;
  heads: string[] | null;
  unavailableMarker: boolean;
}

const DEFAULT_FIND_DOC_RETRY: Required<FindDocRetryOptions> = {
  attempts: 3,
  baseDelayMs: 250,
};

/**
 * Default backoff for the file-document duplicate-seq self-heal
 * (bd-0h8crv6u): at most 3 recoveries per document, each at least 30 s
 * after the previous, with the count resetting after a 5-minute
 * collision-free gap. A legacy client *actively editing* under a shared
 * stable actor re-wedges the document after every recovery, so without
 * the cap each colliding message would trigger a full discard + refetch
 * — and with binary contents stored inline and no automerge compaction
 * anywhere in the system, refetch cost only grows over a project's
 * lifetime. Past the cap the circuit breaker routes the file into the
 * bounded unavailable-files retry poll instead.
 */
const DEFAULT_RECOVERY_COOLDOWN_MS = 30_000;
const DEFAULT_RECOVERY_BACKOFF: Required<RecoveryBackoffOptions> = {
  maxAttempts: 3,
  cooldownMs: DEFAULT_RECOVERY_COOLDOWN_MS,
  quietWindowMs: 10 * DEFAULT_RECOVERY_COOLDOWN_MS,
};

/** Resolve a partial recovery-backoff config against the defaults. */
function resolveRecoveryBackoff(
  options?: RecoveryBackoffOptions,
): Required<RecoveryBackoffOptions> {
  const cooldownMs = options?.cooldownMs ?? DEFAULT_RECOVERY_BACKOFF.cooldownMs;
  return {
    maxAttempts: options?.maxAttempts ?? DEFAULT_RECOVERY_BACKOFF.maxAttempts,
    cooldownMs,
    // The default quiet window is relative to the configured cooldown,
    // not to the default cooldown.
    quietWindowMs: options?.quietWindowMs ?? 10 * cooldownMs,
  };
}

/**
 * Per-attempt deadline for `repo.find()` inside {@link findDoc}.
 *
 * Without it, `repo.find()` waits out automerge-repo's *own* unavailable-doc
 * timeout (~60s in v2.5.6) before rejecting. Because `loadFileDocuments` loads
 * every project file doc serially, a single slow-to-serve doc — common when
 * the sync server is CPU-starved, or in large projects — stalls the whole
 * project open (and any caller awaiting it) for a full minute. That 60s serial
 * stall was the dominant cause of the smoke-all E2E flakiness (the project
 * never finished loading, so the Editor/preview never mounted within the test
 * budget) and is a real user-facing hang on loaded machines.
 *
 * Bounding each attempt lets a genuinely-slow doc abort fast into the existing
 * unavailable-retry path: with `attempts` retries it still gets several
 * chances (≈17s total worst case at the default), and if it never arrives it
 * degrades to the graceful `unavailable` marker instead of hanging the open.
 * A truly-needed doc that loses the race re-loads when its index entry next
 * changes (`syncWithFiles`); fully eager retry-on-peer-arrival is tracked
 * separately (the "plan D2" gap noted in `syncWithFiles`).
 */
const FIND_DOC_ATTEMPT_TIMEOUT_MS = 5000;

/** True for an AbortSignal.timeout / abort rejection from `repo.find()`. */
function isAbortOrTimeoutError(err: unknown): boolean {
  if (!(err instanceof Error)) return false;
  return (
    err.name === 'TimeoutError' ||
    err.name === 'AbortError' ||
    /\baborted?\b|timed?\s*out/i.test(err.message)
  );
}

/**
 * Default file filter: only parse .qmd files.
 */
function defaultFileFilter(path: string): boolean {
  return path.endsWith('.qmd');
}

/**
 * Create a new sync client with the given callbacks.
 *
 * @param callbacks - Callbacks for sync client events
 * @param astOptions - Optional AST options for automatic parsing of QMD files.
 *   When provided, the sync client will parse text files on change and fire
 *   `onASTChanged` on successful parses. Also enables `updateFileAst`.
 */
export function createSyncClient(callbacks: SyncClientCallbacks, astOptions?: ASTOptions) {
  const state: SyncClientState = {
    repo: null,
    wsAdapter: null,
    rawWsAdapter: null,
    indexHandle: null,
    fileHandles: new Map(),
    watchHandle: null,
    unavailableFiles: new Map(),
    binaryFiles: new Set(),
    cleanupFns: [],
    authorId: null,
    connectedPeers: new Set(),
    peerStorageIds: new Map(),
    findDocRetry: DEFAULT_FIND_DOC_RETRY,
    initialLoadComplete: false,
    unavailableRetryTimer: null,
    unavailableRetryTicks: 0,
    fileChangeHandlers: new Map(),
    fileRecoveryAttempts: new Map(),
    fileRecoveryInFlight: new Set(),
    recoveryBackoff: DEFAULT_RECOVERY_BACKOFF,
  };

  // AST cache: last successful parse per file (for round-tripping)
  const astCache = new Map<string, { source: string; ast: unknown }>();

  // The swap coordinator (GE-7, G26): follows the project owner's flip of `files[path]` to a different doc. Built on
  // connect and disposed on disconnect, because its host closes over the connection's repo.
  let swap: SwapCoordinator<DocHandle<FileDocument>> | null = null;

  // Resolved file filter
  const astFileFilter = astOptions?.fileFilter ?? defaultFileFilter;

  // Set up browser online/offline event listeners once at client creation.
  // These persist across connect/disconnect cycles and are NOT added to
  // state.cleanupFns (which runs on disconnect). They'll be cleaned up
  // naturally when the page unloads or the window is destroyed.
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const g = globalThis as any;
  if (typeof g.addEventListener === 'function') {
    const onBrowserOffline = () => {
      syncLog('Browser offline event fired');
      recordConnectionEvent('browser-offline');
      callbacks.onConnectionChange?.(false);
    };
    const onBrowserOnline = () => {
      syncLog('Browser online event fired');
      recordConnectionEvent('browser-online');
      callbacks.onConnectionChange?.(true);
    };

    g.addEventListener('offline', onBrowserOffline);
    g.addEventListener('online', onBrowserOnline);
  }

  /**
   * Try parsing a text file and fire onASTChanged if successful.
   * Parse failures (null return) are logged. Exceptions from the parser
   * are caught and logged; exceptions from the callback are NOT caught.
   */
  function tryParseAndNotify(path: string, text: string): void {
    if (!astOptions || !callbacks.onASTChanged) return;
    if (!astFileFilter(path)) return;

    // Parse the text — catch exceptions from the parser only
    let ast: unknown;
    try {
      ast = astOptions.parseQmd(text);
    } catch (e) {
      console.warn(`[quarto-sync-client] Parse threw for ${path}:`, e);
      return;
    }

    if (ast == null) {
      console.warn(`[quarto-sync-client] Parse returned null for ${path}`);
      return;
    }

    // Cache and notify — exceptions from callback propagate normally
    astCache.set(path, { source: text, ast });
    callbacks.onASTChanged(path, ast);
  }

  // Helper: get files from index document
  function getFilesFromIndex(doc: IndexDocument): FileEntry[] {
    const files = doc.files || {};
    return Object.entries(files).map(([path, docId]) => ({
      path,
      docId: String(docId),
    }));
  }

  // Identity/capture getters are the module-level exports above
  // (quarto-hub-mcp CAP-2 shares them); the closures only diff + fire.

  // Track last-seen identities for diffing
  let lastIdentities: Record<string, ActorIdentity> = {};

  // Track last-seen captures for diffing
  let lastCaptures: Record<string, CaptureRef> = {};

  // Helper: get the explicit-folder set from the index document (V3+)
  function getFoldersFromIndex(doc: IndexDocument): string[] {
    return doc.folders ? Object.keys(doc.folders).sort() : [];
  }

  // Track last-seen folders for diffing
  let lastFolders: string[] = [];

  // Helper: fire onFoldersChange if the folder set differs from last seen
  function notifyFoldersIfChanged(doc: IndexDocument): void {
    const current = getFoldersFromIndex(doc);
    if (JSON.stringify(current) !== JSON.stringify(lastFolders)) {
      lastFolders = current;
      callbacks.onFoldersChange?.(current);
    }
  }

  // Index-document self-heal (bd-6f21d4c6 / H4): the 'change' handler
  // currently attached to state.indexHandle, tracked so a recovery can
  // detach it from the old (about-to-be-deleted) handle before attaching
  // a fresh one. See attachIndexSubscription / recoverIndexDocument below.
  let indexChangeHandler: (() => void) | null = null;
  let indexRecoveryInFlight = false;

  // Helper: fire onIdentitiesChange if identities differ from last seen
  function notifyIdentitiesIfChanged(doc: IndexDocument): void {
    const current = getIdentitiesFromIndex(doc);
    if (JSON.stringify(current) !== JSON.stringify(lastIdentities)) {
      lastIdentities = current;
      callbacks.onIdentitiesChange?.(current);
    }
  }

  // Helper: fire onCapturesChange if the sidecar differs from last seen
  function notifyCapturesIfChanged(doc: IndexDocument): void {
    const current = getCapturesFromIndex(doc);
    if (JSON.stringify(current) !== JSON.stringify(lastCaptures)) {
      lastCaptures = current;
      callbacks.onCapturesChange?.(current);
    }
  }

  // Helper: wait for a peer connection. Resolves at once when a peer is
  // already connected (a caller-supplied repo may be). `Infinity` means
  // wait with no deadline at all — no timer is scheduled (setTimeout
  // would coerce a non-finite delay to 0 and fire immediately, the exact
  // opposite of the intent).
  function waitForPeer(repo: Repo, timeoutMs: number): Promise<void> {
    return new Promise((resolve, reject) => {
      // (`peers` is absent on the repo doubles some tests install.)
      if (state.connectedPeers.size > 0 || (repo.peers?.length ?? 0) > 0) {
        resolve();
        return;
      }
      let timeoutId: ReturnType<typeof setTimeout> | undefined;
      if (Number.isFinite(timeoutMs)) {
        timeoutId = setTimeout(() => {
          cleanup();
          reject(new Error('Timeout waiting for peer connection'));
        }, timeoutMs);
      }

      const onPeer = () => {
        cleanup();
        resolve();
      };

      const cleanup = () => {
        if (timeoutId !== undefined) clearTimeout(timeoutId);
        repo.networkSubsystem.off('peer', onPeer);
      };

      repo.networkSubsystem.on('peer', onPeer);
    });
  }

  // Helper: the opt-in peer wait. By default nothing waits for a peer
  // (the hub-client app never asks to). A caller that passes
  // `peerTimeoutMs` and/or `requireOnline` gets a wait: on timeout,
  // `requireOnline` tears the connection down and rejects with
  // PeerUnavailableError; without it the caller carries on, exactly as
  // if it had not waited. Must run after trackPeers so the first peer
  // event is counted.
  async function awaitPeerIfRequested(
    repo: Repo,
    serverUrl: string,
    peerTimeoutMs: number | undefined,
    requireOnline: boolean | undefined,
  ): Promise<void> {
    if (peerTimeoutMs === undefined && requireOnline !== true) return;
    const timeoutMs = peerTimeoutMs ?? DEFAULT_REQUIRE_ONLINE_TIMEOUT_MS;
    try {
      syncLog('Waiting for peer connection...');
      await waitForPeer(repo, timeoutMs);
      syncLog('Peer connected');
    } catch (peerError) {
      if (requireOnline === true) {
        // Tear down the adapter's reconnect loop before failing — the
        // caller asked for online-or-error, not a background retry it
        // can't observe.
        await disconnect();
        throw new PeerUnavailableError(serverUrl, timeoutMs, peerError);
      }
      syncLog('No peer within the wait budget; continuing without one');
    }
  }

  // Helper: start tracking connected peers on a freshly-created repo.
  // Returns a cleanup registered into state.cleanupFns by the caller.
  function trackPeers(repo: Repo): void {
    const onPeer = ({
      peerId,
      peerMetadata,
    }: {
      peerId: string;
      peerMetadata?: { storageId?: string };
    }) => {
      state.connectedPeers.add(peerId);
      // Deliberately not removed on peer-disconnected: see the field
      // doc on SyncClientState.peerStorageIds.
      if (peerMetadata?.storageId) {
        state.peerStorageIds.set(peerId, peerMetadata.storageId);
      }
      recordConnectionEvent(
        'peer-connected',
        peerMetadata?.storageId ? `${peerId} (storage ${peerMetadata.storageId})` : peerId,
      );
    };
    const onPeerGone = ({ peerId }: { peerId: string }) => {
      state.connectedPeers.delete(peerId);
      recordConnectionEvent('peer-disconnected', peerId);
    };
    // Stamp sync-activity timestamps for the connection-status dialog.
    const onMessage = (msg: {
      type: string;
      documentId?: string;
      senderId?: string;
      data?: Uint8Array;
    }) => {
      if (msg.type === 'ephemeral') {
        recordEphemeralMessage(msg.documentId);
      } else {
        recordSyncMessage({
          type: msg.type,
          documentId: msg.documentId,
          senderId: msg.senderId,
          byteLength: msg.data?.byteLength,
        });
      }
    };
    // Record the diff (patches) of remotely-caused document changes so
    // the connection-status dialog can show what the last sync did.
    //
    // The installed automerge-repo neither emits Repo `document` events
    // nor reports patchInfo.source (hardcoded 'change' — upstream TODO),
    // so instead: every handle is registered by `createDoc` / `findDoc`
    // the moment it is obtained (state.watchHandle), and a change is
    // classified as remote when any of its applied automerge changes
    // carries an actor other than the doc's own local actor.
    // Handle-level listeners die with the repo.
    const onHandleChange = ({
      handle,
      doc,
      patches,
      patchInfo,
    }: DocHandleChangePayload<unknown>) => {
      // The initial load/arrival event fires before the handle flips to
      // ready; skip it so a doc loaded from IndexedDB (full of historic
      // remote actors) isn't reported as a fresh remote change.
      if (!handle.isReady()) return;
      // automerge-repo ≥ 2.6 types the payload's `doc` as possibly undefined
      // (a sub-handle whose path no longer resolves); root handles always
      // carry one, so this only guards the type.
      if (doc === undefined) return;
      try {
        const localActor = automergeGetActorId(doc);
        // Metadata only: decoding the full changes (getChanges + decodeChange)
        // re-encodes and re-parses every op, which for a freshly created or
        // uploaded multi-MB document doubled tool latency in hub-mcp.
        const changes = automergeGetChangesMetaSince(
          patchInfo.after,
          automergeGetHeads(patchInfo.before),
        );
        if (changes.some(c => c.actor !== localActor)) {
          // Text docs (schema TextDocumentContent) carry a `text` field;
          // capture before/after so the UI can render a real diff view.
          const textOf = (d: unknown): string | undefined => {
            const t = (d as { text?: unknown } | null)?.text;
            return typeof t === 'string' ? t : undefined;
          };
          recordRemoteChange(String(handle.documentId), patches, {
            beforeText: textOf(patchInfo.before),
            afterText: textOf(patchInfo.after),
          });
        } else if (changes.length > 0) {
          // All applied changes carry the local actor: a local edit.
          recordLocalChange(String(handle.documentId));
        }
      } catch {
        // Classification is best-effort display info; never break sync.
      }
    };
    // Stamp "your change got synced": when a storage-backed peer's
    // confirmed heads catch up to a doc that has an unacknowledged local
    // change, record the delivery time. The local-change timestamp is
    // read with its persisted value so an edit made offline in a previous
    // page session (then reloaded, e.g. by the sign-in redirect) is still
    // seen as pending and its first acknowledgement counts. Same signal
    // the exit drain uses (isDelivered, bd-10deu8h4).
    const checkDelivery = (handle: DocHandle<unknown>) => {
      try {
        if (!handle.isReady()) return;
        const docId = String(handle.documentId);
        const a = getDocSyncActivityWithPersisted(docId);
        if (!a.lastLocalChangeAt) return;
        if ((a.lastLocalDeliveredAt ?? 0) >= a.lastLocalChangeAt) return;
        if (isDelivered(handle)) recordLocalDelivery(docId);
      } catch {
        // Display-only bookkeeping; never break sync.
      }
    };
    const watchedHandles = new Set<DocHandle<unknown>>();
    const watchHandle = (handle: DocHandle<unknown>) => {
      if (watchedHandles.has(handle)) return;
      watchedHandles.add(handle);
      handle.on('change', onHandleChange);
      handle.on('remote-heads', () => checkDelivery(handle));
      // A handle obtained from the repo's cache may already have been
      // acknowledged by the hub; evaluate once so that is not missed.
      checkDelivery(handle);
    };
    state.watchHandle = watchHandle;
    const onPeerWithDeliveryCheck = (ev: Parameters<typeof onPeer>[0]) => {
      onPeer(ev);
      // A peer's storageId is only known from here on; re-check every
      // watched doc so a delivery acknowledged before the listener could
      // compare against the storage peer gets stamped.
      for (const handle of watchedHandles) checkDelivery(handle);
    };
    repo.networkSubsystem.on('peer', onPeerWithDeliveryCheck);
    repo.networkSubsystem.on('peer-disconnected', onPeerGone);
    repo.networkSubsystem.on('message', onMessage);
    state.cleanupFns.push(() => {
      state.watchHandle = null;
      watchedHandles.clear();
      repo.networkSubsystem.off('peer', onPeerWithDeliveryCheck);
      repo.networkSubsystem.off('peer-disconnected', onPeerGone);
      repo.networkSubsystem.off('message', onMessage);
    });
  }

  // Helper: apply the author ID to a document handle, in place on the
  // shared backend (D9). Author is runtime-only backend state (never
  // serialized), so setting it directly is semantically correct and avoids
  // the clone's side effects (a fresh fork per find, a re-randomized actor
  // per call, a spurious applyMutation notification). setAuthor mints a
  // fresh random actor when the value changes (automerge's 1-author→N-actors
  // model) and is a no-op when re-applied with the same value, so calling
  // this on every findDoc is safe and idempotent.
  //
  // Documented fallback if the @hidden `getBackend` hatch is ever removed:
  // handle.update(doc => automergeClone(doc, { author: authorId })).
  function applyAuthorId<T>(handle: DocHandle<T>, authorId: string | null): void {
    if (!authorId) return;
    const doc = handle.doc();
    if (!doc) return;
    automergeGetBackend(doc).setAuthor(authorId);
  }

  // Helper: create a new document with the author ID stamped on the
  // very first change. Uses Automerge.from() + repo.import() so the
  // initial data carries the author footer (its seq-1 change).
  // applyAuthorId is still needed after import because repo.import()
  // does not preserve the author setting for future handle.change() calls
  // (it re-creates the doc via Automerge.load with no options).
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  function createDoc<T>(initialValue?: any, docId?: DocumentId): DocHandle<T> {
    if (state.authorId) {
      const doc = automergeFrom(initialValue ?? {}, { author: state.authorId });
      const handle = state.repo!.import<T>(automergeSerialize(doc), docId ? { docId } : undefined);
      applyAuthorId(handle, state.authorId);
      state.watchHandle?.(handle as unknown as DocHandle<unknown>);
      return handle;
    }
    // No author ID - use import without author to respect the provided docId
    const doc = automergeFrom(initialValue ?? {});
    const handle = state.repo!.import<T>(automergeSerialize(doc), docId ? { docId } : undefined);
    state.watchHandle?.(handle as unknown as DocHandle<unknown>);
    return handle;
  }

  // Helper: find a document by ID, wait for it to be ready, and apply
  // actor ID. Retries the cold-start "unavailable" race (bd-jit6pdwq):
  // a doc can resolve unavailable when `handle.request()` fires before
  // the peer has finished syncing it. Retry only while a peer is
  // connected — with zero peers, unavailable is the truth (offline)
  // and the fast-fail path must be preserved: opening a project whose
  // index isn't in local storage fails at once rather than after the
  // whole retry budget.
  async function findDoc<T>(docId: DocumentId): Promise<DocHandle<T>> {
    const { attempts, baseDelayMs } = state.findDocRetry;
    const repo = state.repo!;
    for (let attempt = 0; ; attempt++) {
      try {
        // Bound each attempt so a slow-to-serve doc aborts fast instead of
        // hanging on automerge-repo's ~60s internal unavailable timeout (see
        // FIND_DOC_ATTEMPT_TIMEOUT_MS). A timed-out attempt is treated like the
        // cold-start "unavailable" race: retried while a peer is connected,
        // then surfaced as unavailable.
        const handle = await repo.find<T>(docId, {
          signal: AbortSignal.timeout(FIND_DOC_ATTEMPT_TIMEOUT_MS),
        });
        // Watch before waiting on readiness so the change and
        // remote-heads listeners are in place for the first sync
        // exchange (the change handler itself skips the not-ready load).
        state.watchHandle?.(handle as unknown as DocHandle<unknown>);
        await handle.whenReady();
        applyAuthorId(handle, state.authorId);
        return handle;
      } catch (err) {
        const message = err instanceof Error ? err.message : String(err);
        const retriable = /unavailable/i.test(message) || isAbortOrTimeoutError(err);
        if (!retriable) throw err;
        if (attempt >= attempts) {
          // Out of attempts. Normalize a timeout into the "unavailable" shape
          // so callers (loadFileDocuments / syncWithFiles) degrade gracefully
          // via markFileUnavailable instead of failing the whole connect.
          if (isAbortOrTimeoutError(err)) {
            throw new Error(
              `document ${String(docId)} is unavailable: not served within ` +
                `${FIND_DOC_ATTEMPT_TIMEOUT_MS}ms over ${attempts + 1} attempts`,
            );
          }
          throw err;
        }
        if (state.connectedPeers.size === 0) throw err;
        await new Promise((r) => setTimeout(r, baseDelayMs * 2 ** attempt));
        // The connection may have been torn down while we slept.
        if (state.repo !== repo) throw err;
      }
    }
  }

  // ---------------------------------------------------------------------
  // Index-document self-heal (bd-6f21d4c6; see
  // claude-notes/plans/2026-09-17-index-doc-duplicate-seq-self-heal.md).
  // An Automerge actor id reused across two sessions (the pre-transition
  // stable actor from actorIdFromUserId, userSettings.ts — no longer minted
  // by this client, but still emitted by legacy clients during the
  // version-skew window) can make two independently-edited
  // copies of the SAME document claim the same (actor, seq) pair. When a
  // sync message carrying the colliding change arrives, the underlying
  // `automerge` library correctly throws `RangeError: duplicate seq N
  // found for actor <id>` out of its (synchronous) receiveSyncMessage —
  // that part is unaffected by automerge-repo's own version. automerge-repo
  // itself just logs that throw and drops the message, with no recovery:
  // in v2.5.6 that happened via an unhandled promise rejection from
  // `Repo#receiveMessage`'s `this.synchronizer.receiveMessage(message)
  // .catch(...)`; from v2.6.0-alpha.5 `receiveMessage` became synchronous
  // and the same log-and-drop moved to a `try/catch` around dispatch in
  // `Repo`'s own inbound "message" handler. Either way, the affected peer
  // relationship for that document is wedged permanently, surviving
  // reload, until something discards the local copy and re-fetches. This
  // wraps the repo's own public CollectionSynchronizer#receiveMessage
  // (still present, and still called through the same code path, across
  // both automerge-repo shapes above — only whether it returns a promise
  // changed) to detect that specific error for THIS connection's index
  // document, and automates the scoped equivalent of the manual "clear
  // IndexedDB" workaround: repo.delete() (drops the wedged per-peer sync
  // state AND the persisted storage entry for that one document — see
  // Repo's "delete-document" handling) followed by a fresh repo.find().
  // No automerge-repo source is modified; this only monkey-patches an
  // instance property on the Repo this SyncClient itself created, so it
  // can't affect any other Repo instance.
  // ---------------------------------------------------------------------

  type RepoSynchronizer = Repo['synchronizer'];
  type ReceivedSyncMessage = Parameters<RepoSynchronizer['receiveMessage']>[0];

  // Helper: reconcile file/identity/capture state against the index
  // document's current content. Shared by the live 'change' subscription
  // and by recoverIndexDocument's one-time post-recovery catch-up (a
  // 'change' event only fires on FUTURE mutations, not retroactively).
  function reconcileIndexDoc(handle: DocHandle<IndexDocument>, notifyCaptures: boolean): void {
    const changedDoc = handle.doc();
    if (changedDoc) {
      const newFiles = getFilesFromIndex(changedDoc);
      syncWithFilesHandled(newFiles);
      callbacks.onFilesChange?.(newFiles);
      notifyIdentitiesIfChanged(changedDoc);
      if (notifyCaptures) notifyCapturesIfChanged(changedDoc);
      notifyFoldersIfChanged(changedDoc);
    }
  }

  // Helper: subscribe to index changes on the given handle, tracking the
  // handler so a later recovery can detach it from a since-replaced handle.
  function attachIndexSubscription(handle: DocHandle<IndexDocument>, notifyCaptures: boolean): void {
    const handler = () => reconcileIndexDoc(handle, notifyCaptures);
    handle.on('change', handler);
    indexChangeHandler = handler;
    state.cleanupFns.push(() => handle.off('change', handler));
  }

  /**
   * Detect the swallowed duplicate-seq collision (H4) and trigger
   * recovery, routing by the colliding message's documentId: this
   * connection's index document (`targetDocumentId`) goes to
   * recoverIndexDocument; a tracked file document goes to
   * recoverFileDocument (bd-0h8crv6u); anything else (e.g. a capture
   * binary doc, or a file already circuit-broken into the unavailable
   * set) is left alone, as before. Returns an uninstall function;
   * callers push it onto state.cleanupFns so disconnect() restores the
   * original method.
   */
  function installDuplicateSeqRecovery(repo: Repo, targetDocumentId: DocumentId): () => void {
    const synchronizer = repo.synchronizer as RepoSynchronizer | undefined;
    // Defensive: some test doubles (and conceivably a future
    // automerge-repo version) don't expose a real .synchronizer. This is
    // a best-effort enhancement, not a required invariant for connect()
    // to function — skip installing rather than crash the connection.
    if (!synchronizer || typeof synchronizer.receiveMessage !== 'function') {
      return () => {};
    }
    const original = synchronizer.receiveMessage.bind(synchronizer);
    const handleCollision = (message: ReceivedSyncMessage, err: unknown): void => {
      if (
        !(err instanceof RangeError) ||
        !/duplicate seq \d+ found for actor/.test(err.message)
      ) {
        return;
      }
      if (message.documentId === targetDocumentId) {
        void recoverIndexDocument(message.documentId);
        return;
      }
      // Resolve the document id to a tracked file by scanning
      // state.fileHandles — the same comparison recoverIndexDocument
      // relies on. The scan runs only on this error path and needs no
      // maintained reverse map (which would have to be kept in sync
      // across subscribeToFile / subscribeToFileInternal, the
      // removed-files branch of syncWithFiles, renameFile, deleteFile,
      // and disconnect()).
      for (const handle of state.fileHandles.values()) {
        if (handle.documentId === message.documentId) {
          void recoverFileDocument(message.documentId);
          return;
        }
      }
    };
    // Handle both shapes receiveMessage has had across automerge-repo
    // versions (see the block comment above) without assuming which is
    // currently installed, so a future version bump doesn't silently
    // disable this: a synchronous throw (v2.6.0-alpha.5+) is caught
    // directly and re-thrown so the repo's own handling still runs
    // unchanged; a rejecting promise (v2.5.6) is tapped with an
    // additional `.catch` without altering what's returned to the caller.
    const wrapped = (message: ReceivedSyncMessage) => {
      try {
        const result: unknown = original(message);
        if (result instanceof Promise) {
          result.catch((err: unknown) => handleCollision(message, err));
        }
        return result;
      } catch (err) {
        handleCollision(message, err);
        throw err;
      }
    };
    synchronizer.receiveMessage = wrapped as typeof synchronizer.receiveMessage;
    return () => {
      if (synchronizer.receiveMessage === wrapped) {
        synchronizer.receiveMessage = original;
      }
    };
  }

  /**
   * Recover a permanently-wedged index document (H4): discard the local
   * copy (dropping its DocSynchronizer's poisoned per-peer sync state and
   * its persisted storage entry) and re-fetch a fresh copy from the hub,
   * then re-wire the live subscription and reconcile file/identity/
   * capture state against whatever changed while this client was stuck.
   * Scoped to the index document only — a collision on some OTHER
   * document is not this connection's index doc and is left alone.
   */
  async function recoverIndexDocument(collidedDocumentId: DocumentId): Promise<void> {
    const repo = state.repo;
    const oldHandle = state.indexHandle;
    if (!repo || !oldHandle || oldHandle.documentId !== collidedDocumentId) return;
    if (indexRecoveryInFlight) return;
    indexRecoveryInFlight = true;
    try {
      console.warn(
        `[quarto-sync-client] index document ${collidedDocumentId} hit a duplicate-seq actor ` +
          `collision (bd-6f21d4c6); discarding the local copy and re-fetching from the hub`,
      );
      if (indexChangeHandler) oldHandle.off('change', indexChangeHandler);
      repo.delete(collidedDocumentId);

      let freshHandle: DocHandle<IndexDocument>;
      try {
        freshHandle = await findDoc<IndexDocument>(collidedDocumentId);
      } catch (err) {
        console.warn(
          `[quarto-sync-client] re-fetch of index document ${collidedDocumentId} after a ` +
            `duplicate-seq collision failed; will retry on the next collision`,
          err,
        );
        return;
      }

      // The connection may have been torn down (or replaced by a new
      // connect()) while we were awaiting the re-fetch above — same race
      // findDoc's own retry loop guards against. Applying a stale
      // recovery's result to unrelated new state would be worse than the
      // original collision.
      if (state.repo !== repo) return;

      freshHandle.change(d => migrateIndexDocument(d));
      state.indexHandle = freshHandle;
      attachIndexSubscription(freshHandle, true);
      reconcileIndexDoc(freshHandle, true);

      console.warn(`[quarto-sync-client] recovered index document ${collidedDocumentId}`);
    } finally {
      indexRecoveryInFlight = false;
    }
  }

  /**
   * Recover a permanently-wedged file document (bd-0h8crv6u): the file
   * counterpart of {@link recoverIndexDocument}. Discards the local
   * copy (dropping its DocSynchronizer's poisoned per-peer sync state)
   * and re-fetches from the hub, then resubscribes — which re-fires
   * `onFileAdded` with the fresh content. Consumers fully replace state
   * on `onFileAdded` (e.g. `vfsAddFile(path, text)` in preview-runtime),
   * so this rebuilds the VFS, preview, and editor model from the
   * recovered document; the Monaco cursor/undo-history disruption on
   * recovering the open file is accepted UX (the alternative is a
   * permanently stale file).
   *
   * Two safety additions the index-only version did not need:
   *
   *  - Per-document backoff. A legacy client *actively editing* under a
   *    shared stable actor re-wedges the document after every recovery,
   *    so recoveries are spaced by `cooldownMs` and capped at
   *    `maxAttempts` per quiet window (`quietWindowMs`). The count
   *    resets lazily here once a collision-free gap exceeds the window
   *    (deliberately not on clean inbound messages — that would put a
   *    branch on the every-message hot path).
   *  - A circuit breaker. At the cap the local copy is deleted FIRST —
   *    load-bearing, not hygiene: the retry poll's plain findDoc would
   *    otherwise return the same wedged handle (the poison lives in the
   *    local DocSynchronizer's per-peer sync state), so without the
   *    delete the poll could never heal a circuit-broken file — then
   *    the file is marked unavailable and routed into the bounded
   *    unavailable-files retry poll, and no further recoveries are
   *    scheduled while it is marked.
   */
  async function recoverFileDocument(collidedDocumentId: DocumentId): Promise<void> {
    const repo = state.repo;
    if (!repo) return;

    // Resolve the document id to its current path (scan on the error
    // path only; see the routing comment in installDuplicateSeqRecovery).
    let path: string | null = null;
    for (const [p, handle] of state.fileHandles) {
      if (handle.documentId === collidedDocumentId) {
        path = p;
        break;
      }
    }
    if (!path) return;

    // A circuit-broken file stays with the retry poll — no further
    // recoveries while it is marked unavailable.
    if (state.unavailableFiles.has(path)) return;

    if (state.fileRecoveryInFlight.has(collidedDocumentId)) return;

    const backoff = state.recoveryBackoff;
    const now = Date.now();
    const entry = state.fileRecoveryAttempts.get(collidedDocumentId) ?? {
      attempts: 0,
      lastAt: 0,
    };
    // Quiet-window reset, evaluated lazily on the recovery path only.
    if (now - entry.lastAt > backoff.quietWindowMs) entry.attempts = 0;

    if (entry.attempts >= backoff.maxAttempts) {
      // Circuit breaker: delete FIRST (see the doc comment), then mark
      // and poll. repo.delete() is a no-op for a document the repo no
      // longer holds, so repeat collisions while marked are safe.
      console.warn(
        `[quarto-sync-client] file document ${collidedDocumentId} (${path}) hit the ` +
          `duplicate-seq recovery cap (${backoff.maxAttempts} attempts); deleting the local ` +
          `copy and marking the file unavailable for the bounded retry poll`,
      );
      state.fileRecoveryAttempts.delete(collidedDocumentId);
      detachFileChangeHandler(collidedDocumentId);
      repo.delete(collidedDocumentId);
      state.fileHandles.delete(path);
      markFileUnavailable(path, String(collidedDocumentId));
      startUnavailableRetry();
      return;
    }

    // Inside the cooldown after a previous recovery: stay wedged until
    // the next collision once the cooldown has elapsed.
    if (entry.attempts > 0 && now - entry.lastAt < backoff.cooldownMs) return;

    entry.attempts += 1;
    entry.lastAt = now;
    state.fileRecoveryAttempts.set(collidedDocumentId, entry);

    state.fileRecoveryInFlight.add(collidedDocumentId);
    try {
      console.warn(
        `[quarto-sync-client] file document ${collidedDocumentId} (${path}) hit a duplicate-seq ` +
          `actor collision (bd-0h8crv6u); discarding the local copy and re-fetching from the hub`,
      );
      detachFileChangeHandler(collidedDocumentId);
      repo.delete(collidedDocumentId);

      let freshHandle: DocHandle<FileDocument>;
      try {
        freshHandle = await findDoc<FileDocument>(collidedDocumentId);
      } catch (err) {
        console.warn(
          `[quarto-sync-client] re-fetch of file document ${collidedDocumentId} (${path}) after a ` +
            `duplicate-seq collision failed; will retry on the next collision`,
          err,
        );
        return;
      }

      // The connection may have been torn down (or replaced by a new
      // connect()) while we were awaiting the re-fetch above — same race
      // findDoc's own retry loop guards against. Applying a stale
      // recovery's result to unrelated new state would be worse than the
      // original collision.
      if (state.repo !== repo) return;

      await subscribeToFile(path, freshHandle);

      console.warn(
        `[quarto-sync-client] recovered file document ${collidedDocumentId} (${path})`,
      );
    } finally {
      state.fileRecoveryInFlight.delete(collidedDocumentId);
    }
  }

  // Helper: detach a file document's tracked 'change' handler from its
  // handle, if one is registered (bd-0h8crv6u). Used by the recovery
  // path (the old handle is about to be repo.delete'd), by the removal
  // paths that drop fileHandles entries, and defensively by the
  // subscribe helpers so a re-subscribe of the same document id never
  // leaves two live handlers.
  function detachFileChangeHandler(documentId: DocumentId): void {
    const entry = state.fileChangeHandlers.get(documentId);
    if (entry) {
      entry.handle.off('change', entry.handler);
      state.fileChangeHandlers.delete(documentId);
    }
  }

  // Helper: subscribe to a file document (assumes handle is already ready).
  async function subscribeToFile(path: string, handle: DocHandle<FileDocument>): Promise<void> {
    state.fileHandles.set(path, handle);

    const doc = handle.doc();
    if (doc) {
      const docType = getDocumentType(doc);

      if (docType === 'binary' && isBinaryDocument(doc)) {
        state.binaryFiles.add(path);
        const normalized = normalizeBinaryDocument(doc);
        callbacks.onFileAdded(path, {
          type: 'binary',
          data: normalized.content,
          mimeType: normalized.mimeType,
          docId: handle.documentId,
        });
      } else if (docType === 'text' && isTextDocument(doc)) {
        const text = doc.text || '';
        callbacks.onFileAdded(path, {
          type: 'text',
          text,
          docId: handle.documentId,
        });
        tryParseAndNotify(path, text);
      } else {
        // Invalid or unknown document type - try to infer from extension
        if (isBinaryExtension(path)) {
          console.warn(`Document at ${path} has invalid structure but binary extension, skipping`);
        } else {
          console.warn(`Document at ${path} has invalid structure, treating as empty text`);
          callbacks.onFileAdded(path, { type: 'text', text: '', docId: handle.documentId });
        }
      }
    }

    // Subscribe to changes
    const changeHandler = ({ patches }: DocHandleChangePayload<FileDocument>) => {
      const changedDoc = handle.doc();
      if (!changedDoc) return;

      const docType = getDocumentType(changedDoc);

      if (docType === 'binary' && isBinaryDocument(changedDoc)) {
        state.binaryFiles.add(path);
        const normalized = normalizeBinaryDocument(changedDoc);
        callbacks.onBinaryChanged(path, normalized.content, normalized.mimeType);
      } else if (docType === 'text' && isTextDocument(changedDoc)) {
        state.binaryFiles.delete(path);
        const text = changedDoc.text || '';
        callbacks.onFileChanged(path, text, patches);
        tryParseAndNotify(path, text);
      }
    };

    detachFileChangeHandler(handle.documentId);
    handle.on('change', changeHandler);
    state.fileChangeHandlers.set(handle.documentId, { handle, handler: changeHandler });
    state.cleanupFns.push(() => handle.off('change', changeHandler));
  }

  // Helper: subscribe to file (internal, doesn't wait for ready)
  async function subscribeToFileInternal(path: string, handle: DocHandle<FileDocument>): Promise<void> {
    state.fileHandles.set(path, handle);

    const changeHandler = ({ patches }: DocHandleChangePayload<FileDocument>) => {
      const changedDoc = handle.doc();
      if (!changedDoc) return;

      const docType = getDocumentType(changedDoc);

      if (docType === 'binary' && isBinaryDocument(changedDoc)) {
        state.binaryFiles.add(path);
        const normalized = normalizeBinaryDocument(changedDoc);
        callbacks.onBinaryChanged(path, normalized.content, normalized.mimeType);
      } else if (docType === 'text' && isTextDocument(changedDoc)) {
        state.binaryFiles.delete(path);
        const text = changedDoc.text || '';
        callbacks.onFileChanged(path, text, patches);
        tryParseAndNotify(path, text);
      }
    };

    detachFileChangeHandler(handle.documentId);
    handle.on('change', changeHandler);
    state.fileChangeHandlers.set(handle.documentId, { handle, handler: changeHandler });
    state.cleanupFns.push(() => handle.off('change', changeHandler));
  }

  // Helper: run syncWithFiles from an index-change handler. The
  // handler is a synchronous event callback, so the promise used to be
  // fire-and-forget — a dangling entry appearing mid-session became an
  // unhandled rejection that took down the whole session
  // (bd-vm5e5u10). Unavailable documents are tolerated inside
  // syncWithFiles; anything else is surfaced through onError.
  function syncWithFilesHandled(newFiles: FileEntry[]): void {
    void syncWithFiles(newFiles).catch((err: unknown) => {
      const error = err instanceof Error ? err : new Error(String(err));
      syncLog('Error syncing files after index change:', error);
      callbacks.onError?.(error);
    });
  }

  // Helper: record a dangling index entry and notify, without failing
  // the project (bd-vm5e5u10).
  function markFileUnavailable(path: string, docId: string): void {
    state.unavailableFiles.set(path, docId);
    syncLog(fileUnavailableMessage(path, docId));
    callbacks.onFileUnavailable?.(path, docId);
  }

  // Helper: load file documents. One dangling entry must not brick the
  // project (bd-vm5e5u10): unavailable documents are recorded and
  // skipped; other errors still throw (don't mask real bugs).
  async function loadFileDocuments(files: FileEntry[]): Promise<void> {
    if (!state.repo) return;

    // Load file docs CONCURRENTLY. Serial loading made the whole connect
    // wait out each slow doc end-to-end — with the per-attempt findDoc cap
    // that is still attempts×timeout *per slow doc, summed*, which on a
    // contended sync server (or a large project) blows past any caller's
    // budget. Concurrent loading bounds the wait to the single slowest doc.
    // Each file's own unavailable handling is preserved; a non-unavailable
    // error still rejects (propagating out of connect) exactly as before.
    await Promise.all(
      files.map(async (file) => {
        try {
          const handle = await findDoc<FileDocument>(normalizeDocId(file.docId) as DocumentId);
          await subscribeToFile(file.path, handle);
        } catch (err) {
          if (!isUnavailableError(err)) throw err;
          markFileUnavailable(file.path, String(file.docId));
        }
      }),
    );
  }

  // Bounded "retry unavailable files while a peer is connected" loop. This
  // closes the gap that made the smoke-all preview tests flaky in CI: the app
  // opens each project without waiting for a peer (connect never does), the
  // websocket connects in the background, most docs sync — but a doc still in flight when loadFileDocuments' 5 s findDoc cap
  // fires is marked `unavailable`, and was then NEVER retried, so the render
  // failed permanently with "Path not found". The key insight from the CI
  // diagnostics: the peer is *connected* by then (vfs shows ~all files) — the
  // straggler is sync-lag, not a dangling entry — yet retry-on-peer-*transition*
  // never fires because the peer doesn't drop+reconnect. So instead, while a
  // peer is present, poll: re-fetch the stranded files every few seconds until
  // they arrive or a deadline. subscribeToFile feeds the normal onFileContent
  // path, so a late file flows into the VFS and re-renders like any live edit.
  // (Implements retry-on-peer-arrival, deferred as "plan D2" at the
  // syncWithFiles dangling-entry guard.)
  const UNAVAILABLE_RETRY_INTERVAL_MS = 2000;
  const UNAVAILABLE_RETRY_WINDOW_MS = 60000;

  async function retryUnavailableFilesOnce(): Promise<void> {
    if (!state.repo || state.unavailableFiles.size === 0) return;
    const entries = Array.from(state.unavailableFiles.entries());
    await Promise.all(
      entries.map(async ([path, docId]) => {
        if (state.fileHandles.has(path)) {
          // A flipped path whose new doc was unavailable: the old doc is still bound, so the retry is a swap, not a
          // fresh subscription. The marker stays until the swap completes (rebind clears it).
          swap?.indexChanged(path, bareDocId(docId));
          return;
        }
        try {
          const handle = await findDoc<FileDocument>(normalizeDocId(docId) as DocumentId);
          state.unavailableFiles.delete(path);
          await subscribeToFile(path, handle);
        } catch (err) {
          if (!isUnavailableError(err)) throw err;
          // Still unavailable — leave the marker for the next poll tick.
        }
      }),
    );
  }

  // Start (idempotently) the bounded retry poll. No-op when nothing is
  // unavailable or a poll is already scheduled. With zero connected peers an
  // unavailable file IS the truth (offline), so the tick re-fetches only while
  // a peer is present; the deadline bounds the whole effort.
  function startUnavailableRetry(): void {
    if (state.unavailableRetryTimer || state.unavailableFiles.size === 0) return;
    const deadline = Date.now() + UNAVAILABLE_RETRY_WINDOW_MS;
    const tick = async (): Promise<void> => {
      state.unavailableRetryTimer = null;
      state.unavailableRetryTicks += 1;
      if (state.unavailableFiles.size === 0) return;
      if (state.connectedPeers.size > 0) {
        await retryUnavailableFilesOnce();
      }
      if (state.unavailableFiles.size > 0 && Date.now() < deadline) {
        state.unavailableRetryTimer = setTimeout(() => void tick(), UNAVAILABLE_RETRY_INTERVAL_MS);
      }
    };
    state.unavailableRetryTimer = setTimeout(() => void tick(), UNAVAILABLE_RETRY_INTERVAL_MS);
  }

  function stopUnavailableRetry(): void {
    if (state.unavailableRetryTimer) {
      clearTimeout(state.unavailableRetryTimer);
      state.unavailableRetryTimer = null;
    }
  }

  // Rejects when `signal` aborts; the wrapped promise keeps running but its result is ignored.
  function abortable<T>(p: Promise<T>, signal: AbortSignal): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      if (signal.aborted) {
        reject(new Error('aborted'));
        return;
      }
      signal.addEventListener('abort', () => reject(new Error('aborted')), { once: true });
      p.then(resolve, reject);
    });
  }

  /**
   * How many of this peer's edits to `handle` no storage-backed peer has confirmed yet (typed while offline, for
   * example). Counted as stranded when a swap starts, because they are already in the old doc and never pass through
   * `resolveWriteTarget` (GE-6's `unconfirmedLocalEdits`). With a confirmed baseline this is the number of changes
   * since it; with none it is 1 when the doc has a local change that was never delivered.
   */
  function unconfirmedLocalEdits(handle: DocHandle<FileDocument>): number {
    try {
      if (isDelivered(handle as unknown as DocHandle<unknown>)) return 0;
      const doc = handle.doc();
      for (const storageId of new Set(state.peerStorageIds.values())) {
        const info = handle.getSyncInfo(storageId as StorageId);
        if (info) return automergeGetChangesSince(doc as never, decodeHeads(info.lastHeads as UrlHeads)).length;
      }
      const activity = getDocSyncActivityWithPersisted(String(handle.documentId));
      return activity.lastLocalChangeAt &&
        (activity.lastLocalDeliveredAt ?? 0) < activity.lastLocalChangeAt
        ? 1
        : 0;
    } catch {
      return 0;
    }
  }

  // Build the swap coordinator for a new connection (GE-7). Its host rebinds a path in place: the old handle's
  // change handler is detached, the caches for the path are dropped, and `subscribeToFile` rebinds and re-fires
  // `onFileAdded` with the new doc.
  function startSwap(): void {
    swap?.dispose();
    swap = createSwapCoordinator<DocHandle<FileDocument>>({
      currentDocId: (path) => {
        const h = state.fileHandles.get(path);
        return h === undefined ? undefined : String(h.documentId);
      },
      currentHandle: (path) => state.fileHandles.get(path),
      loadDoc: (docId, signal) =>
        abortable(findDoc<FileDocument>(normalizeDocId(docId) as DocumentId), signal),
      rebind: async (path, _newDocId, newHandle, oldHandle) => {
        if (oldHandle) detachFileChangeHandler(oldHandle.documentId);
        state.binaryFiles.delete(path);
        astCache.delete(path);
        state.unavailableFiles.delete(path);
        await subscribeToFile(path, newHandle);
      },
      unconfirmedLocalEdits: (_path, oldHandle) => unconfirmedLocalEdits(oldHandle),
      onReplaced: (event) => {
        if (event.phase === 'unavailable') {
          markFileUnavailable(event.path, event.newDocId);
          startUnavailableRetry();
        }
        callbacks.onFileReplaced?.(event);
      },
      // Arrow wrappers, not the bare globals: the coordinator calls `clock.setTimeout(...)`, and in a browser
      // `window.setTimeout` throws "Illegal invocation" when called as a method of another object.
      clock: {
        setTimeout: ((handler: () => void, ms?: number) => setTimeout(handler, ms)) as typeof setTimeout,
        clearTimeout: ((id: Parameters<typeof clearTimeout>[0]) => clearTimeout(id)) as typeof clearTimeout,
      },
    });
  }

  // Helper: sync files with index changes
  async function syncWithFiles(newFiles: FileEntry[]): Promise<void> {
    const newPaths = new Set(newFiles.map(f => f.path));
    const currentPaths = new Set(state.fileHandles.keys());

    // A path we already hold whose index entry now names a different doc: the project owner flipped it (GE-7).
    // The swap runs on its own promise chain per path, so it is deliberately not awaited here.
    for (const file of newFiles) {
      if (!currentPaths.has(file.path) || !state.repo || !swap) continue;
      const rawDocId = String(file.docId);
      const bound = state.fileHandles.get(file.path)?.documentId;
      if (bound === undefined || normalizeDocId(rawDocId) === normalizeDocId(String(bound))) continue;
      if (state.unavailableFiles.get(file.path) === rawDocId) continue;
      swap.indexChanged(file.path, bareDocId(rawDocId));
    }

    // Find new files
    for (const file of newFiles) {
      if (!currentPaths.has(file.path) && state.repo) {
        const rawDocId = String(file.docId);
        // Don't re-probe a known dangling entry on every index change —
        // retry-on-peer-arrival is out of scope here (parent plan D2).
        // A changed doc id means the entry was repaired; re-attempt then.
        if (state.unavailableFiles.get(file.path) === rawDocId) continue;
        try {
          const handle = await findDoc<FileDocument>(normalizeDocId(rawDocId) as DocumentId);
          state.unavailableFiles.delete(file.path);
          await subscribeToFile(file.path, handle);
        } catch (err) {
          if (!isUnavailableError(err)) throw err;
          markFileUnavailable(file.path, rawDocId);
        }
      }
    }

    // Find removed files
    for (const path of currentPaths) {
      if (!newPaths.has(path)) {
        const handle = state.fileHandles.get(path);
        if (handle) detachFileChangeHandler(handle.documentId);
        state.fileHandles.delete(path);
        state.binaryFiles.delete(path);
        astCache.delete(path);
        callbacks.onFileRemoved(path);
      }
    }

    // Dangling entries removed from the index (e.g. a colleague's
    // delete-file repair): drop the marker and notify — the path was
    // visible in listings as `unavailable`.
    for (const path of Array.from(state.unavailableFiles.keys())) {
      if (!newPaths.has(path)) {
        state.unavailableFiles.delete(path);
        callbacks.onFileRemoved(path);
      }
    }
  }

  // ============================================================================
  // Public API
  // ============================================================================

  /**
   * Connect to a sync server and load a project.
   *
   * By default there is no peer wait and no separate online/offline
   * mode (the hub-client app relies on this and must never wait): the
   * repo is built (or supplied) and documents are found through it —
   * from local storage (IndexedDB by default), or from a peer once one
   * is connected. An index that stays unavailable is fatal and throws;
   * a file that stays unavailable is marked as such and retried while
   * a peer is connected. Whether a peer is currently connected is
   * reported separately, through `onConnectionChange`.
   *
   * Server-backed callers and tests can opt in to a wait with
   * `peerTimeoutMs` and/or `requireOnline` (see {@link ConnectOptions}):
   * `requireOnline` rejects with `PeerUnavailableError` when no peer
   * arrives in time.
   *
   * The sixth parameter is a {@link ConnectOptions} bag. Callers
   * without an IndexedDB cache (the q2-preview SPA, which runs against
   * ephemeral hubs) should pass `{ storage: 'memory' }`, which keeps
   * the IndexedDB open off the critical path of the WebSocket `join`.
   */
  async function connect(syncServerUrl: string, indexDocId: string, authorId?: string, screenName?: string, color?: string, options: ConnectOptions = {}, auth?: SyncClientAuthOptions): Promise<AnnotatedFileEntry[]> {
    if (options.auth && auth) {
      throw new TypeError(
        'connect(): pass auth either positionally or in the options bag, not both',
      );
    }
    const effectiveAuth = options.auth ?? auth;

    // Disconnect from any existing connection
    await disconnect();
    startSwap();

    recordConnectionEvent('connect', syncServerUrl);
    try {
      // The repo: the caller's, or one built here from storage and network
      // adapters. Nothing waits for a peer — the repo syncs whenever its
      // network is up, and documents are found through it (from storage,
      // or from a peer once one is there), as automerge-repo works.
      if (options.repo) {
        state.repo = options.repo;
      } else {
        if (options.network !== 'none') {
          const rawAdapter =
            options.networkAdapter ??
            (await buildWsAdapter(syncServerUrl, effectiveAuth, options.retryIntervalMs));
          state.rawWsAdapter = rawAdapter;
          state.wsAdapter = wrapAdapter(rawAdapter);
        }
        state.repo = new Repo({
          network: state.wsAdapter ? [state.wsAdapter] : [],
          storage: options.storageAdapter ?? buildStorageAdapter(options.storage),
        });
      }
      state.authorId = authorId ?? null;
      state.findDocRetry = { ...DEFAULT_FIND_DOC_RETRY, ...options.findDocRetry };
      state.recoveryBackoff = resolveRecoveryBackoff(options.recoveryBackoff);
      trackPeers(state.repo);
      state.cleanupFns.push(
        installDuplicateSeqRecovery(state.repo, indexDocId as DocumentId),
      );

      await awaitPeerIfRequested(
        state.repo,
        syncServerUrl,
        options.peerTimeoutMs,
        options.requireOnline,
      );

      // The index staying unavailable IS fatal — nothing sensible can
      // be done without it — but say so precisely: "index" vs "file"
      // confusion misled the 2026-06-12 incident response.
      const docId = indexDocId as DocumentId;
      let indexHandle: DocHandle<IndexDocument>;
      try {
        indexHandle = await findDoc<IndexDocument>(docId);
      } catch (err) {
        if (!isUnavailableError(err)) throw err;
        const wrapped = new Error(indexUnavailableMessage(indexDocId));
        (wrapped as { cause?: unknown }).cause = err;
        throw wrapped;
      }
      state.indexHandle = indexHandle;

      const doc = indexHandle.doc();
      if (!doc) {
        throw new Error('Failed to load index document');
      }

      // Migrate schema and sync identity.
      // Always write locally — Automerge will sync when the peer connects.
      indexHandle.change(d => {
        migrateIndexDocument(d);
        if (authorId && screenName) {
          setIdentity(d, authorId, screenName, color || '');
        }
      });

      const currentDoc = indexHandle.doc()!;
      const files = getFilesFromIndex(currentDoc);

      // Fire initial identities
      lastIdentities = getIdentitiesFromIndex(currentDoc);
      callbacks.onIdentitiesChange?.(lastIdentities);

      // Fire initial captures (may be empty on V1 docs or freshly-created projects)
      lastCaptures = getCapturesFromIndex(currentDoc);
      callbacks.onCapturesChange?.(lastCaptures);

      // Fire initial folders (empty before V3)
      lastFolders = getFoldersFromIndex(currentDoc);
      callbacks.onFoldersChange?.(lastFolders);

      // Subscribe to index changes
      attachIndexSubscription(indexHandle, true);

      // Subscribe to network events for ongoing connection status.
      // Initialize from the live peer set: connect() doesn't wait for a
      // peer, so one may or may not have completed its handshake by now.
      // A peer that connected before this subscription would otherwise be
      // missed, leaving the flag stuck at "disconnected" while a peer is
      // connected (trackPeers is subscribed at repo setup, so its set has
      // no such gap).
      let currentlyOnline = state.connectedPeers.size > 0;
      const onPeerConnect = () => {
        if (!currentlyOnline) {
          currentlyOnline = true;
          syncLog('Peer connected');
          callbacks.onConnectionChange?.(true);
          // A peer just (re)connected; (re)start the bounded retry of any
          // stranded files. Guarded to after the initial load so it can't
          // race it (that load's own findDocs already see this peer).
          if (state.initialLoadComplete) {
            startUnavailableRetry();
          }
        }
      };
      const onPeerDisconnect = () => {
        if (currentlyOnline) {
          currentlyOnline = false;
          syncLog('Peer disconnected');
          callbacks.onConnectionChange?.(false);
        }
      };
      state.repo!.networkSubsystem.on('peer', onPeerConnect);
      state.repo!.networkSubsystem.on('peer-disconnected', onPeerDisconnect);
      state.cleanupFns.push(() => {
        state.repo!.networkSubsystem.off('peer', onPeerConnect);
        state.repo!.networkSubsystem.off('peer-disconnected', onPeerDisconnect);
        stopUnavailableRetry();
      });

      // Load file documents
      await loadFileDocuments(files);
      // From here, stranded files are retried by the bounded poll below (and
      // re-kicked on any later peer reconnect).
      state.initialLoadComplete = true;
      // Kick the bounded retry for anything the initial load left stranded
      // (the common CI case: peer connected mid-load, last doc lost the 5 s
      // race; it syncs a moment later and the poll picks it up).
      startUnavailableRetry();

      callbacks.onConnectionChange?.(currentlyOnline);
      // Annotate dangling entries so callers can list-but-mark them
      // (bd-vm5e5u10). Presentation only; the index is not changed.
      return files.map((f): AnnotatedFileEntry =>
        state.unavailableFiles.has(f.path) ? { ...f, status: 'unavailable' } : f,
      );
    } catch (err) {
      const error = err instanceof Error ? err : new Error(String(err));
      callbacks.onError?.(error);
      throw error;
    }
  }

  // ---------------------------------------------------------------------
  // Exit drain (bd-10deu8h4)
  //
  // Delivery proof for a document: some storage-backed peer's
  // last-confirmed heads (DocHandle sync info, which automerge-repo
  // updates from `syncState.theirHeads` on every received sync
  // message) equal the handle's current heads. The hub (samod) always
  // announces a storageId in its handshake metadata, so against a real
  // hub this signal fires as soon as the hub has acked our changes.
  // ---------------------------------------------------------------------

  /** Every document this connection is responsible for delivering. */
  function trackedDocs(): Array<{ path: string | null; handle: DocHandle<unknown> }> {
    const docs: Array<{ path: string | null; handle: DocHandle<unknown> }> = [];
    if (state.indexHandle) {
      docs.push({ path: null, handle: state.indexHandle as unknown as DocHandle<unknown> });
    }
    for (const [path, handle] of state.fileHandles) {
      docs.push({ path, handle: handle as unknown as DocHandle<unknown> });
    }
    return docs;
  }

  /** True iff some storage-backed peer has confirmed the handle's current heads. */
  function isDelivered(handle: DocHandle<unknown>): boolean {
    // A handle that never became ready holds no local changes of ours
    // — there is nothing to deliver (and `heads()` would throw).
    if (!handle.isReady()) return true;
    const heads = handle.heads();
    for (const storageId of new Set(state.peerStorageIds.values())) {
      const info = handle.getSyncInfo(storageId as StorageId);
      if (info && sameHeads(info.lastHeads, heads)) return true;
    }
    return false;
  }

  /**
   * Wait (bounded by `drainMs`, returning early on confirmation) until
   * every tracked document is delivered. Event-driven: re-checks on
   * each `remote-heads` update and on `peer` (a reconnect mid-drain
   * brings a fresh storageId and a fresh chance to deliver). Never
   * rejects; never waits past the budget.
   */
  async function drainOutbound(drainMs: number): Promise<DisconnectReport> {
    const repo = state.repo;
    if (!repo) return { drained: true, undelivered: [] };
    const docs = trackedDocs();
    const pendingDocs = () => docs.filter((d) => !isDelivered(d.handle));

    if (pendingDocs().length > 0) {
      await new Promise<void>((resolve) => {
        let done = false;
        const cleanups: Array<() => void> = [];
        const finish = () => {
          if (done) return;
          done = true;
          for (const cleanup of cleanups) cleanup();
          resolve();
        };
        const timer = setTimeout(finish, drainMs);
        cleanups.push(() => clearTimeout(timer));
        const recheck = () => {
          if (pendingDocs().length === 0) finish();
        };
        for (const { handle } of docs) {
          handle.on('remote-heads', recheck);
          cleanups.push(() => handle.off('remote-heads', recheck));
        }
        repo.networkSubsystem.on('peer', recheck);
        cleanups.push(() => repo.networkSubsystem.off('peer', recheck));
      });
    }

    const undelivered = pendingDocs().map(({ path, handle }) => ({
      path,
      docId: String(handle.documentId),
    }));
    return { drained: undelivered.length === 0, undelivered };
  }

  /**
   * Bounded per-write delivery confirmation (ERG-2 — quarto-hub-mcp's
   * write tools): wait until the named file documents AND the index
   * document have been delivered to a storage-backed peer (the hub),
   * returning early on confirmation. Resolves `true` when everything
   * outstanding is delivered, `false` when the budget expires — the
   * write is never rolled back either way, so `false` means "not yet
   * confirmed", not "lost".
   *
   * The index handle always participates: delete/rename touch only the
   * index, and create touches both. Event-driven on `remote-heads` /
   * `peer`, sharing the exit drain's delivery signal (bd-10deu8h4).
   */
  async function awaitDelivery(paths: string[], timeoutMs: number): Promise<boolean> {
    const handles: Array<DocHandle<unknown>> = [];
    if (state.indexHandle) {
      handles.push(state.indexHandle as unknown as DocHandle<unknown>);
    }
    for (const path of paths) {
      const handle = state.fileHandles.get(path);
      if (!handle) return false; // unknown document — nothing to wait on
      handles.push(handle as unknown as DocHandle<unknown>);
    }
    if (handles.length === 0) return false;
    if (handles.every(isDelivered)) return true;
    return await new Promise<boolean>((resolve) => {
      let done = false;
      const cleanup = () => {
        clearTimeout(timer);
        for (const handle of handles) handle.off('remote-heads', recheck);
        state.repo?.networkSubsystem.off('peer', recheck);
      };
      const finish = (ok: boolean) => {
        if (done) return;
        done = true;
        cleanup();
        resolve(ok);
      };
      const timer = setTimeout(() => finish(false), timeoutMs);
      const recheck = () => {
        if (handles.every(isDelivered)) finish(true);
      };
      for (const handle of handles) handle.on('remote-heads', recheck);
      state.repo?.networkSubsystem.on('peer', recheck);
    });
  }

  /**
   * Disconnect from the sync server.
   *
   * With `drainMs > 0`, first gives outbound document sync a bounded
   * window to reach the hub (see {@link DisconnectOptions}); the
   * teardown itself is unconditional and identical either way.
   */
  async function disconnect(options?: DisconnectOptions): Promise<DisconnectReport> {
    const drainMs = options?.drainMs ?? 0;
    let report: DisconnectReport = { drained: true, undelivered: [] };
    if (drainMs > 0 && state.repo) {
      report = await drainOutbound(drainMs);
      if (!report.drained) {
        syncLog(
          `[disconnect] drain budget (${drainMs} ms) expired with ` +
            `${report.undelivered.length} possibly-undelivered document(s): ` +
            report.undelivered.map((u) => u.path ?? `<index ${u.docId}>`).join(', '),
        );
      }
    }
    // Clean up subscriptions
    swap?.dispose();
    swap = null;
    for (const cleanup of state.cleanupFns) {
      cleanup();
    }
    state.cleanupFns = [];

    // Notify about removed files
    for (const path of state.fileHandles.keys()) {
      callbacks.onFileRemoved(path);
    }

    state.fileHandles.clear();
    state.unavailableFiles.clear();
    state.binaryFiles.clear();
    state.fileChangeHandlers.clear();
    state.fileRecoveryAttempts.clear();
    state.fileRecoveryInFlight.clear();
    astCache.clear();

    if (state.wsAdapter) {
      recordConnectionEvent('disconnect');
      (state.wsAdapter as { disconnect: () => void }).disconnect();
      state.wsAdapter = null;
    }
    state.rawWsAdapter = null;

    state.repo = null;
    state.indexHandle = null;
    state.authorId = null;
    state.connectedPeers = new Set();
    state.peerStorageIds = new Map();
    state.findDocRetry = DEFAULT_FIND_DOC_RETRY;
    state.recoveryBackoff = DEFAULT_RECOVERY_BACKOFF;
    state.unavailableRetryTicks = 0;
    lastIdentities = {};
    lastCaptures = {};

    callbacks.onConnectionChange?.(false);
    return report;
  }

  /**
   * Check if a file is binary.
   */
  function isFileBinary(path: string): boolean {
    return state.binaryFiles.has(path);
  }

  /**
   * Get text content of a file.
   */
  function getFileContent(path: string): string | null {
    const handle = state.fileHandles.get(path);
    if (!handle) return null;
    if (state.binaryFiles.has(path)) return null;

    const doc = handle.doc();
    if (!doc || !isTextDocument(doc)) return null;
    return doc.text;
  }

  /**
   * Get binary content of a file.
   */
  function getBinaryFileContent(path: string): { content: Uint8Array; mimeType: string } | null {
    const handle = state.fileHandles.get(path);
    if (!handle) return null;
    if (!state.binaryFiles.has(path)) return null;

    const doc = handle.doc();
    if (!doc || !isBinaryDocument(doc)) return null;
    const { content, mimeType } = normalizeBinaryDocument(doc);
    return { content, mimeType };
  }

  /**
   * Fetch a binary document by its samod document ID, regardless of
   * whether it's tracked in the project's `files` index.
   *
   * Phase C.4 (bd-kw93.3) uses this to resolve capture binary docs
   * referenced from the IndexDocument's V2 capture sidecar: those
   * docs aren't files (no path), so the path-keyed APIs above don't
   * see them. Returns `null` if the document doesn't exist or isn't a
   * binary document.
   */
  async function getBinaryDocById(
    docId: string,
  ): Promise<{ content: Uint8Array; mimeType: string } | null> {
    if (!state.repo) return null;
    // bd-4uvv: samod's TS `repo.find()` requires the `automerge:<id>`
    // URL scheme; the bare docId we get from the IndexDocument capture
    // sidecar throws `Invalid AutomergeUrl`. `normalizeDocId` is the
    // shared normalization used by the file loaders too.
    const normalized = normalizeDocId(docId);
    try {
      const handle = await findDoc<BinaryDocumentContent>(normalized as DocumentId);
      const doc = handle.doc();
      if (!doc || !isBinaryDocument(doc)) return null;
      const { content, mimeType } = normalizeBinaryDocument(doc);
      return { content, mimeType };
    } catch {
      return null;
    }
  }

  /**
   * The handle a write by path must go to (GE-7). With no `baseDocId` this is the path's live handle, exactly as
   * before. With one, the write is bound to the doc the caller read: if the path has since been swapped, the write
   * goes to that (retired) doc and is counted as stranded; an id the path never had is dropped with a warning.
   */
  function resolveWriteHandle(path: string, baseDocId?: string): DocHandle<FileDocument> | undefined {
    if (baseDocId === undefined) {
      const handle = state.fileHandles.get(path);
      if (!handle) console.warn(`No handle found for file: ${path}`);
      return handle;
    }
    const bare = bareDocId(baseDocId);
    const target = swap
      ? swap.resolveWriteTarget(path, bare)
      : ({ kind: 'drop', reason: `not connected; no doc bound to ${path}` } as const);
    if (target.kind === 'drop') {
      console.warn(`[quarto-sync-client] write to ${path} dropped: ${target.reason}`);
      return undefined;
    }
    return target.handle;
  }

  /**
   * Update text file content using incremental updates.
   */
  function updateFileContent(path: string, content: string, baseDocId?: string): void {
    const handle = resolveWriteHandle(path, baseDocId);
    if (!handle) return;

    handle.change(doc => {
      updateText(doc, ['text'], content);
    });

    // onFileChanged and tryParseAndNotify are called by the 'change' event handler
    // registered in subscribeToFile/subscribeToFileInternal, which passes the true
    // merged Automerge document state. Calling them again here with the raw editor
    // content would overwrite the merged state in fileContents, causing concurrent
    // remote edits to be silently deleted on the next updateFileContent call.
  }

  /**
   * Apply positional editor operations (splice-based) to a text file.
   *
   * Each change maps directly to an Automerge `splice` call, avoiding the
   * full-text diff race condition in `updateText`. Changes must be ordered
   * end-to-beginning (Monaco's documented ordering) so earlier offsets
   * remain valid as later changes are applied.
   */
  function applyEditorOperations(path: string, changes: EditorContentChange[], baseDocId?: string): void {
    if (changes.length === 0) return;

    const handle = resolveWriteHandle(path, baseDocId);
    if (!handle) return;

    handle.change((doc) => {
      const textDoc = doc as unknown as { text: string };
      for (const change of changes) {
        splice(textDoc, ['text'], change.rangeOffset, change.rangeLength, change.text);
      }
    });
  }

  /**
   * Create a new text file.
   */
  async function createFile(rawPath: string, content: string = ''): Promise<void> {
    if (!state.repo || !state.indexHandle) {
      throw new Error('Not connected');
    }
    const path = normalizeProjectPath(rawPath);

    const handle = createDoc<TextDocumentContent>();
    handle.change(doc => {
      doc.text = content;
    });

    const indexHandle = state.indexHandle;
    indexHandle.change(doc => {
      doc.files[path] = handle.documentId;
    });

    await subscribeToFileInternal(path, handle as unknown as DocHandle<FileDocument>);
    callbacks.onFileAdded(path, { type: 'text', text: content, docId: handle.documentId });
    tryParseAndNotify(path, content);
  }

  /**
   * Create a new text file only if `path` is not already in the index.
   *
   * Unlike `createFile`, this never replaces an index entry. The presence
   * check and the index write happen inside one `indexHandle.change`
   * callback, so nothing local can slip in between them. The text goes into
   * the new document as its initial value, so the document's history is a
   * single change holding the whole content (document import keeps that as
   * its recoverable base, I20) instead of an empty document plus a second
   * change.
   *
   * Residual risk: the check sees only this client's copy of the index. A
   * file another client created at the same path that has not synced yet is
   * invisible here, and the index map then resolves last-writer-wins.
   */
  async function createFileIfAbsent(
    rawPath: string,
    content: string
  ): Promise<CreateFileIfAbsentResult> {
    if (!state.repo || !state.indexHandle) {
      throw new Error('Not connected');
    }
    const path = normalizeProjectPath(rawPath);

    const handle = createDoc<TextDocumentContent>({ text: content });
    const docId = handle.documentId;

    let present = false;
    state.indexHandle.change(doc => {
      if (doc.files[path]) {
        present = true;
        return;
      }
      doc.files[path] = docId;
    });
    if (present) return { created: false };

    // Same follow-up as createFile.
    await subscribeToFileInternal(path, handle as unknown as DocHandle<FileDocument>);
    callbacks.onFileAdded(path, { type: 'text', text: content, docId: handle.documentId });
    tryParseAndNotify(path, content);
    return { created: true, docId };
  }

  /**
   * Create a new binary file with deduplication.
   */
  async function createBinaryFile(
    rawPath: string,
    content: Uint8Array,
    mimeType: string
  ): Promise<CreateBinaryFileResult> {
    if (!state.repo || !state.indexHandle) {
      throw new Error('Not connected');
    }
    let path = normalizeProjectPath(rawPath);

    const hash = await computeSHA256(content);
    const indexDoc = state.indexHandle.doc();
    const existingDocId = indexDoc?.files?.[path];

    if (existingDocId) {
      const existingHandle = state.fileHandles.get(path);
      if (existingHandle) {
        const existingDoc = existingHandle.doc();
        if (
          existingDoc &&
          isBinaryDocument(existingDoc) &&
          normalizeBinaryDocument(existingDoc).hash === hash
        ) {
          return { docId: existingDocId, path, deduplicated: true };
        }
      }

      // Different content - generate unique name
      const lastDot = path.lastIndexOf('.');
      const hashPrefix = hash.slice(0, 8);
      if (lastDot > 0) {
        const name = path.slice(0, lastDot);
        const ext = path.slice(lastDot);
        path = `${name}-${hashPrefix}${ext}`;
      } else {
        path = `${path}-${hashPrefix}`;
      }
    }

    const handle = createDoc<BinaryDocumentContent>();
    handle.change(doc => {
      doc.content = content;
      doc.mimeType = mimeType;
      doc.hash = hash;
    });

    const indexHandle = state.indexHandle;
    const docId = handle.documentId;
    indexHandle.change(doc => {
      doc.files[path] = docId;
    });

    state.binaryFiles.add(path);
    await subscribeToFileInternal(path, handle as unknown as DocHandle<FileDocument>);
    callbacks.onFileAdded(path, { type: 'binary', data: content, mimeType, docId: handle.documentId });

    return { docId, path, deduplicated: false };
  }

  /**
   * Replace a binary file's bytes in place (quarto-hub-mcp CAP-5:
   * `write_file` with `encoding: "base64"` on an existing binary).
   * Mirrors {@link updateFileContent} for text: the path keeps its
   * document, so index entries and collaborators' handles are
   * untouched, and the BinaryDocumentContent invariant (`hash` tracks
   * `content`) is maintained here rather than by callers reaching into
   * the doc. Throws when the path is unknown or names a text file —
   * replacing across the text/binary boundary is a delete+create, which
   * is the caller's explicit choice to make.
   */
  async function updateBinaryFileContent(
    rawPath: string,
    content: Uint8Array,
    mimeType: string,
  ): Promise<void> {
    const path = normalizeProjectPath(rawPath);
    const handle = state.fileHandles.get(path);
    if (!handle) {
      throw new Error(`No handle found for file: ${path}`);
    }
    if (!state.binaryFiles.has(path)) {
      throw new Error(`File is not binary: ${path}`);
    }
    const hash = await computeSHA256(content);
    handle.change((doc) => {
      if (!isBinaryDocument(doc)) return;
      doc.content = content;
      doc.mimeType = mimeType;
      doc.hash = hash;
    });
  }

  /**
   * Delete a file.
   */
  function deleteFile(rawPath: string): void {
    if (!state.indexHandle) {
      throw new Error('Not connected');
    }
    const path = normalizeProjectPath(rawPath);

    const indexHandle = state.indexHandle;
    indexHandle.change(doc => {
      delete doc.files[path];
    });

    const handle = state.fileHandles.get(path);
    if (handle) detachFileChangeHandler(handle.documentId);
    state.fileHandles.delete(path);
    // Deleting a dangling entry is the self-service repair for
    // bd-vm5e5u10 — only the index is edited, no document fetch needed.
    state.unavailableFiles.delete(path);
    state.binaryFiles.delete(path);
    astCache.delete(path);
    callbacks.onFileRemoved(path);
  }

  /**
   * Clear the recorded engine capture for `path` (D6 / bd-sfet3264).
   *
   * Removes the `CaptureRef` sidecar entry from the index document so
   * the editor falls back to source-only rendering (the splice has
   * nothing to apply). This is a pure CRDT map-key delete — it touches
   * only the index doc, never the capture binary doc (samod has no
   * document-delete API; the orphaned bytes are a separate server-GC
   * concern). It needs no executor and no server round-trip; the
   * removal syncs to every connected peer and fires `onCapturesChange`
   * for all of them.
   *
   * No-op when `path` has no capture entry. Throws only if not
   * connected (no index handle to mutate).
   */
  function clearCapture(path: string): void {
    if (!state.indexHandle) {
      throw new Error('Not connected');
    }
    const indexHandle = state.indexHandle;
    indexHandle.change(doc => {
      if (doc.captures && doc.captures[path] !== undefined) {
        delete doc.captures[path];
      }
    });
  }

  /**
   * Record an explicitly created folder so it exists (and is listed) even
   * with no files under it. Idempotent. `path` is root-relative with no
   * leading or trailing slash.
   */
  function createFolder(rawPath: string): void {
    if (!state.indexHandle) {
      throw new Error('Not connected');
    }
    const path = normalizeProjectPath(rawPath);
    if (!path) return;
    state.indexHandle.change(doc => {
      if (!doc.folders) doc.folders = {};
      if (doc.folders[path] !== true) doc.folders[path] = true;
    });
  }

  /**
   * Forget an explicitly created folder. Only the folder marker is
   * removed — files under the path are untouched, so a folder that still
   * contains files keeps appearing in listings (derived from those
   * paths). Callers wanting "delete folder" semantics delete the files
   * first. No-op when the marker is absent.
   */
  function deleteFolder(rawPath: string): void {
    if (!state.indexHandle) {
      throw new Error('Not connected');
    }
    const path = normalizeProjectPath(rawPath);
    state.indexHandle.change(doc => {
      if (doc.folders && doc.folders[path] !== undefined) {
        delete doc.folders[path];
      }
    });
  }

  /**
   * List explicitly created folders (V3+). Empty before connect.
   */
  function getFolderPaths(): string[] {
    const doc = state.indexHandle?.doc();
    return doc ? getFoldersFromIndex(doc) : [];
  }

  /**
   * Rename a file.
   */
  function renameFile(rawOldPath: string, rawNewPath: string): void {
    if (!state.indexHandle) {
      throw new Error('Not connected');
    }
    // Existing keys may predate normalization, so look the old path up
    // as given and fall back to its normalized form.
    const indexBefore = state.indexHandle.doc();
    const oldPath = indexBefore?.files?.[rawOldPath] !== undefined
      ? rawOldPath
      : normalizeProjectPath(rawOldPath);
    const newPath = normalizeProjectPath(rawNewPath);
    if (!newPath) {
      throw new Error('New path is empty');
    }

    const indexDoc = state.indexHandle.doc();
    const docId = indexDoc?.files?.[oldPath];
    if (!docId) {
      throw new Error(`File not found: ${oldPath}`);
    }

    if (indexDoc?.files?.[newPath]) {
      throw new Error(`File already exists: ${newPath}`);
    }

    const indexHandle = state.indexHandle;
    indexHandle.change(doc => {
      delete doc.files[oldPath];
      doc.files[newPath] = docId;
    });

    const handle = state.fileHandles.get(oldPath);
    if (handle) {
      state.fileHandles.delete(oldPath);
      state.fileHandles.set(newPath, handle);
    }

    // A dangling entry can be renamed too — it only edits the index.
    const ghostDocId = state.unavailableFiles.get(oldPath);
    if (ghostDocId !== undefined) {
      state.unavailableFiles.delete(oldPath);
      state.unavailableFiles.set(newPath, ghostDocId);
    }

    if (state.binaryFiles.has(oldPath)) {
      state.binaryFiles.delete(oldPath);
      state.binaryFiles.add(newPath);
    }

    // Notify callbacks
    callbacks.onFileRemoved(oldPath);
    const content = getFileContent(newPath);
    const binary = getBinaryFileContent(newPath);
    const renamedDocId = state.fileHandles.get(newPath)?.documentId;
    if (binary) {
      callbacks.onFileAdded(newPath, { type: 'binary', data: binary.content, mimeType: binary.mimeType, docId: renamedDocId });
    } else if (content !== null) {
      callbacks.onFileAdded(newPath, { type: 'text', text: content, docId: renamedDocId });
    }
  }

  /**
   * Check if connected to the sync server and browser is online.
   */
  function isConnected(): boolean {
    return (
      state.repo !== null &&
      state.indexHandle !== null &&
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      (typeof navigator === 'undefined' || (navigator as any).onLine !== false)
    );
  }

  /**
   * Get file handle for presence/ephemeral messaging.
   */
  function getFileHandle(path: string): DocHandle<FileDocument> | null {
    return state.fileHandles.get(path) ?? null;
  }

  /**
   * Get the index DocHandle for project-scoped ephemeral messaging
   * (bd-sfet3264). Unlike `getFileHandle` (per-file), the index handle is
   * the natural carrier for the execution beacon/request protocol: every
   * peer subscribes to the index doc, so a single ephemeral channel reaches
   * all of them regardless of which file is active. Returns null before
   * connect.
   */
  function getIndexHandle(): DocHandle<IndexDocument> | null {
    return state.indexHandle;
  }

  /**
   * Live, independent connection signals for the connection-status
   * dialog: raw websocket readyState (read straight off the socket)
   * and the current automerge peer handshake state.
   */
  function getConnectionInfo(): ConnectionInfo {
    // Both ws adapters expose their underlying socket as `socket`.
    const socket = (state.rawWsAdapter as { socket?: { readyState?: number; url?: string } } | null)
      ?.socket;
    return {
      wsReadyState: socket?.readyState ?? null,
      wsUrl: socket?.url ?? null,
      peers: [...state.connectedPeers].map(peerId => ({
        peerId,
        storageId: state.peerStorageIds.get(peerId),
      })),
    };
  }

  /**
   * Get all file paths.
   */
  function getFilePaths(): string[] {
    return Array.from(state.fileHandles.keys());
  }

  /**
   * Dangling index entries currently known to this connection
   * (bd-vm5e5u10): paths the index references whose documents the
   * sync server could not provide. `docId` is as stored in the index.
   * Empty when every file loaded. Listings should mark these
   * `unavailable`; `deleteFile`/`renameFile` work on them (they only
   * edit the index), which is the self-service repair path.
   */
  function getUnavailableFiles(): FileEntry[] {
    return Array.from(state.unavailableFiles, ([path, docId]) => ({ path, docId }));
  }

  /**
   * Diagnostic snapshot of sync health for files the index references but
   * that have NOT loaded (no entry in `fileHandles`). Built for the e2e
   * smoke-diag classifier: the nightly suite's dominant failure is a render
   * target that never lands in the VFS, and the *mechanism* differs by the
   * stranded doc's automerge-repo DocHandle state — `requesting` (request
   * frame lost in flight), `unavailable` (automerge-repo's terminal
   * verdict), `loading` (storage load never finished), or null (no handle
   * was ever created). Those are indistinguishable in the timeout symptom;
   * this makes them observable. Reads only in-memory state — no network,
   * no storage; safe to call at any time, including mid-connect (returns
   * empty `stranded` before the index doc loads).
   */
  function getSyncDiagnostics(): SyncDiagnostics {
    const repo = state.repo;
    const indexDoc = state.indexHandle?.doc() as
      | { files?: Record<string, string> }
      | undefined;
    const entries = indexDoc?.files ? Object.entries(indexDoc.files) : [];
    const stranded: StrandedFileDiagnostic[] = entries
      .filter(([path]) => !state.fileHandles.has(path))
      .map(([path, docId]) => {
        const raw = String(docId);
        // `repo.handles` is keyed by the bare document id; index entries may
        // carry the `automerge:`-prefixed URL form.
        const bareId = raw.startsWith('automerge:')
          ? raw.slice('automerge:'.length)
          : raw;
        return {
          path,
          docId: raw,
          handleState: cachedDocState(repo, bareId),
          unavailableMarker: state.unavailableFiles.has(path),
        };
      });
    return {
      connectedPeers: state.connectedPeers.size,
      unavailableRetryTicks: state.unavailableRetryTicks,
      retryTimerActive: state.unavailableRetryTimer !== null,
      stranded,
    };
  }

  /**
   * The live Repo backing this connection, or null when disconnected.
   * Exposed for same-heap debug tooling (`quartoDebug.am`); observation
   * only — mutations must keep going through this client's methods so
   * its caches (fileHandles, binaryFiles, VFS callbacks) stay coherent.
   */
  function getRepo(): Repo | null {
    return state.repo;
  }

  /**
   * The repo's verdict on a document it already knows about, or null
   * when it holds no query for that doc. Since automerge-repo 2.6,
   * availability lives on the DocumentQuery, not the DocHandle: a
   * handle's own `state` is only ever 'ready' or 'deleted', and
   * `repo.find()` rejects for a doc no peer has instead of handing out
   * an 'unavailable' handle. Only an existing query is consulted —
   * `findWithProgress` on an unknown id would create one and start
   * requesting the doc, which diagnostics must never do.
   */
  function cachedDocState(repo: Repo | null, bareId: string): string | null {
    const cached = repo?.handles?.[bareId as DocumentId];
    if (!repo || !cached) return null;
    const query = repo.findWithProgress<unknown>(bareId as DocumentId).peek();
    return query.state === 'ready' ? cached.state : query.state;
  }

  /** Heads of a handle's doc when ready, else null (plain string[]). */
  function headsOf(handle: DocHandle<unknown>): string[] | null {
    if (handle.state !== 'ready') return null;
    return [...handle.heads()];
  }

  /**
   * Every document this client knows about: the index doc first, then
   * per-path entries (loaded file docs + dangling index entries) sorted
   * by path. See {@link DocInventoryEntry} for field semantics.
   */
  function getDocInventory(): DocInventoryEntry[] {
    const entries: DocInventoryEntry[] = [];
    if (state.indexHandle) {
      entries.push({
        docId: state.indexHandle.documentId,
        role: 'index',
        path: null,
        handleState: state.indexHandle.state,
        heads: headsOf(state.indexHandle),
        unavailableMarker: false,
      });
    }
    const byPath: DocInventoryEntry[] = [];
    for (const [path, handle] of state.fileHandles) {
      byPath.push({
        docId: handle.documentId,
        role: state.binaryFiles.has(path) ? 'binary-file' : 'file',
        path,
        handleState: handle.state,
        heads: headsOf(handle),
        unavailableMarker: false,
      });
    }
    for (const [path, rawDocId] of state.unavailableFiles) {
      // A file can recover after being marked (retry loop); the loaded
      // handle entry above is then the truth.
      if (state.fileHandles.has(path)) continue;
      const bareId = rawDocId.startsWith('automerge:')
        ? rawDocId.slice('automerge:'.length)
        : rawDocId;
      byPath.push({
        docId: bareId,
        role: 'file',
        path,
        handleState: cachedDocState(state.repo, bareId),
        heads: null,
        unavailableMarker: true,
      });
    }
    byPath.sort((a, b) => a.path!.localeCompare(b.path!));
    entries.push(...byPath);
    return entries;
  }

  /**
   * Create a new project with the given files.
   */
  async function createNewProject(
    options: CreateProjectOptions,
    authorId?: string,
    screenName?: string,
    color?: string,
    resolveAuthorId?: (indexDocId: string) => Promise<string | null | undefined>,
  ): Promise<CreateProjectResult> {
    await disconnect();
    startSwap();

    try {
      const localOnly = options.network === 'none';
      if (!localOnly) {
        const rawAdapter = await buildWsAdapter(
          options.syncServer,
          options.auth,
          options.retryIntervalMs,
        );
        state.rawWsAdapter = rawAdapter;
        state.wsAdapter = wrapAdapter(rawAdapter);
      }
      state.repo = new Repo({
        network: state.wsAdapter ? [state.wsAdapter] : [],
        storage: buildStorageAdapter(options.storage),
      });
      state.findDocRetry = { ...DEFAULT_FIND_DOC_RETRY, ...options.findDocRetry };
      state.recoveryBackoff = resolveRecoveryBackoff(options.recoveryBackoff);
      trackPeers(state.repo);

      await awaitPeerIfRequested(
        state.repo,
        options.syncServer,
        options.peerTimeoutMs,
        options.requireOnline,
      );

      // Phase 1: Generate a document ID and resolve the author ID before
      // creating any documents. This avoids the chicken-and-egg problem
      // where repo.create() writes an initial change before the author is
      // known.
      const indexUrl = generateAutomergeUrl();
      const { documentId: indexDocId } = parseAutomergeUrl(indexUrl);
      state.cleanupFns.push(installDuplicateSeqRecovery(state.repo, indexDocId));

      const resolvedAuthorId = resolveAuthorId
        ? (await resolveAuthorId(indexDocId)) ?? undefined
        : authorId;
      state.authorId = resolvedAuthorId ?? null;

      // Phase 2: Create the index document via createDoc with the
      // pre-generated ID so the first change carries the author.
      syncLog(`[createNewProject] Creating index document with ID ${indexDocId}`);
      const indexHandle = createDoc<IndexDocument>(
        { files: {}, version: CURRENT_SCHEMA_VERSION, identities: {}, folders: {} },
        indexDocId,
      );
      state.indexHandle = indexHandle;
      syncLog(`[createNewProject] Index document created, ID:`, indexHandle.documentId);

      // Write identity (separate change so the schema init is clean).
      if (resolvedAuthorId && screenName) {
        indexHandle.change(doc => {
          setIdentity(doc, resolvedAuthorId, screenName, color || '');
        });
      }

      // Fire initial identities
      lastIdentities = getIdentitiesFromIndex(indexHandle.doc()!);
      callbacks.onIdentitiesChange?.(lastIdentities);

      // Fire initial captures (always empty for a fresh project)
      lastCaptures = getCapturesFromIndex(indexHandle.doc()!);
      callbacks.onCapturesChange?.(lastCaptures);

      // Fire initial folders (always empty for a fresh project)
      lastFolders = getFoldersFromIndex(indexHandle.doc()!);
      callbacks.onFoldersChange?.(lastFolders);

      // Phase 3: Create file documents (now using the correct actor).
      const createdFiles: FileEntry[] = [];

      for (const file of options.files) {
        if (file.contentType === 'binary') {
          const binaryContent = Uint8Array.from(atob(file.content), c => c.charCodeAt(0));
          const mimeType = file.mimeType || 'application/octet-stream';
          const hash = await computeSHA256(binaryContent);

          const handle = createDoc<BinaryDocumentContent>();
          handle.change(doc => {
            doc.content = binaryContent;
            doc.mimeType = mimeType;
            doc.hash = hash;
          });

          const docId = handle.documentId;
          indexHandle.change(doc => {
            doc.files[file.path] = docId;
          });

          state.binaryFiles.add(file.path);
          await subscribeToFileInternal(file.path, handle as unknown as DocHandle<FileDocument>);
          callbacks.onFileAdded(file.path, { type: 'binary', data: binaryContent, mimeType, docId });
          createdFiles.push({ path: file.path, docId });
        } else {
          const handle = createDoc<TextDocumentContent>();
          handle.change(doc => {
            doc.text = file.content;
          });

          const docId = handle.documentId;
          indexHandle.change(doc => {
            doc.files[file.path] = docId;
          });

          await subscribeToFileInternal(file.path, handle as unknown as DocHandle<FileDocument>);
          callbacks.onFileAdded(file.path, { type: 'text', text: file.content, docId });
          createdFiles.push({ path: file.path, docId });
        }
      }

      // Subscribe to index changes
      attachIndexSubscription(indexHandle, false);

      // Subscribe to network events for ongoing connection status.
      // Initialized from the live peer set for the same missed-peer-event
      // reason as in connect() above.
      let currentlyOnline = state.connectedPeers.size > 0;
      const onPeerConnect = () => {
        if (!currentlyOnline) {
          currentlyOnline = true;
          syncLog('Peer connected');
          callbacks.onConnectionChange?.(true);
        }
      };
      const onPeerDisconnect = () => {
        if (currentlyOnline) {
          currentlyOnline = false;
          syncLog('Peer disconnected');
          callbacks.onConnectionChange?.(false);
        }
      };
      state.repo!.networkSubsystem.on('peer', onPeerConnect);
      state.repo!.networkSubsystem.on('peer-disconnected', onPeerDisconnect);
      state.cleanupFns.push(() => {
        state.repo!.networkSubsystem.off('peer', onPeerConnect);
        state.repo!.networkSubsystem.off('peer-disconnected', onPeerDisconnect);
      });

      callbacks.onConnectionChange?.(currentlyOnline);

      return { indexDocId, files: createdFiles };
    } catch (err) {
      const error = err instanceof Error ? err : new Error(String(err));
      callbacks.onError?.(error);
      throw error;
    }
  }

  /**
   * Update a file's content by providing a new AST.
   * When incrementalWriteQmd is available and the original source is cached,
   * uses the incremental writer to preserve unchanged portions verbatim.
   * Otherwise falls back to writeQmd for a full rewrite.
   *
   * Requires astOptions to be provided when creating the sync client.
   * Throws if writeQmd/incrementalWriteQmd throws or if astOptions was not configured.
   */
  function updateFileAst(path: string, ast: unknown): void {
    if (!astOptions) {
      throw new Error('updateFileAst called without astOptions configured');
    }

    let qmdText: string;
    const cached = astCache.get(path);

    if (astOptions.incrementalWriteQmd && cached) {
      // Use incremental writer with cached original source
      qmdText = astOptions.incrementalWriteQmd(cached.source, ast);
    } else {
      // Fallback to full rewrite
      qmdText = astOptions.writeQmd(ast);
    }

    updateFileContent(path, qmdText);
  }

  /**
   * Get the last successfully parsed AST for a file.
   * Returns null if the file hasn't been parsed or if astOptions is not configured.
   */
  function getFileAst(path: string): unknown {
    return astCache.get(path)?.ast ?? null;
  }

  /**
   * Get the current author ID — the attribution key identifying this
   * user's changes (per the author-ID transition, identities and
   * attribution runs key off this value) — or null if not set.
   */
  function getAuthorId(): string | null {
    return state.authorId;
  }

  // Return the public API
  return {
    connect,
    disconnect,
    awaitDelivery,
    isFileBinary,
    getFileContent,
    getBinaryFileContent,
    getBinaryDocById,
    updateFileContent,
    applyEditorOperations,
    updateFileAst,
    getFileAst,
    createFile,
    createFileIfAbsent,
    createBinaryFile,
    updateBinaryFileContent,
    deleteFile,
    renameFile,
    createFolder,
    deleteFolder,
    getFolderPaths,
    clearCapture,
    isConnected,
    getFileHandle,
    getIndexHandle,
    getConnectionInfo,
    getFilePaths,
    getUnavailableFiles,
    getSyncDiagnostics,
    getRepo,
    getDocInventory,
    createNewProject,
    getAuthorId,
  };
}

/**
 * Type for the sync client instance.
 */
export type SyncClient = ReturnType<typeof createSyncClient>;

// ---------------------------------------------------------------------------
// Project-set reads (quarto-hub-mcp CAP-3)
// ---------------------------------------------------------------------------

export interface ReadProjectSetOptions {
  /** WebSocket URL of the sync server hosting the project-set document. */
  serverUrl: string;
  /** The project-set document id (bare or `automerge:`-prefixed). */
  docId: string;
  /** Bearer plumbing for hubs that require auth; omitted for open hubs. */
  auth?: SyncClientAuthOptions;
  /** Budget in ms for the document to arrive (default 15000). */
  timeoutMs?: number;
}

/**
 * One-shot read of a ProjectSetDocument by doc id. A project-set
 * document is not a project index, so a full SyncClient cannot open it —
 * this stands up a temporary repo + adapter, fetches the document, and
 * tears down. Throws when the document does not arrive within the budget,
 * is unavailable, or is not a project set (the id usually
 * names a project index instead — pass project ids to `connect`).
 */
export async function readProjectSetDoc(
  options: ReadProjectSetOptions,
): Promise<ProjectSetDocument> {
  const adapter = wrapAdapter(await buildWsAdapter(options.serverUrl, options.auth, undefined));
  const repo = new Repo({ network: [adapter] });
  try {
    // No peer wait: the find itself waits for the network, within the budget.
    const handle = await repo.find<ProjectSetDocument>(
      normalizeDocId(options.docId) as DocumentId,
      { signal: AbortSignal.timeout(options.timeoutMs ?? 15000) },
    );
    await handle.whenReady();
    const doc = handle.doc();
    if (
      !doc ||
      typeof doc !== 'object' ||
      typeof (doc as { version?: unknown }).version !== 'number' ||
      typeof (doc as { projects?: unknown }).projects !== 'object' ||
      (doc as { projects?: unknown }).projects === null
    ) {
      throw new Error(
        `document ${options.docId} is not a project-set document (no version/projects map)`,
      );
    }
    return doc;
  } finally {
    (adapter as unknown as { disconnect?: () => void }).disconnect?.();
  }
}
