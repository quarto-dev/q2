/**
 * Branch Service — local-only per-document branches ("forks").
 *
 * Each text file in a project is one synced automerge doc (its implicit
 * "main" branch). A branch is `A.clone` of that doc at fork time: a plain
 * `@automerge/automerge` document that is deliberately NEVER registered with
 * an automerge-repo `Repo`. No repo, no network adapter — a branch cannot
 * reach the sync server. Hub and preview branches use localStorage; the
 * hosted local editor preloads IndexedDB records into this synchronous facade.
 *
 * "Merge to main" is a true CRDT merge: `handle.update(d => A.merge(d,
 * branchDoc))` on the file's synced DocHandle. Because the branch shares
 * history with main (clone, not copy), concurrent main edits made while the
 * branch diverged interleave cleanly, and the merge propagates to peers
 * through the ordinary sync-client change path (VFS, Monaco, preview).
 *
 * Module-level singleton with a subscribe/notify surface, following the
 * established service pattern (cf. presenceService, projectSetService).
 * State is keyed by the file's automerge documentId (stable across renames);
 * the API is keyed by path, which is the UI's currency.
 */

import { next as A } from '@automerge/automerge';
import type { IDBPDatabase, IDBPTransaction } from 'idb';
import { flush, getFileHandle, getAuthorId, type EditorContentChange } from '@quarto/preview-runtime';
import { resolveEditorRuntime } from './editorRuntime';
import { persistenceReporter, type PersistenceOperation } from './indexedDbPersistence';
import { getDb } from './storage/db';
import {
  STORES,
  type BranchDocumentKey,
  type BranchMetadataRecord,
} from './storage/types';

export interface BranchMeta {
  id: string;
  name: string;
  createdAt: number;
}

/** Structural view of a text file doc; matches TextDocumentContent. */
interface FileDocShape {
  text: string;
}

/** The subset of DocHandle the service needs (structural, for testability). */
interface FileHandleLike {
  documentId: string;
  doc(): unknown;
  update(cb: (d: A.Doc<FileDocShape>) => A.Doc<FileDocShape>): void;
}

type HandleGetter = (path: string) => FileHandleLike | null | undefined;

const defaultHandleGetter: HandleGetter = (path) =>
  getFileHandle(path) as unknown as FileHandleLike | null | undefined;

let handleGetter: HandleGetter = defaultHandleGetter;

/**
 * Source of the current user's author ID, applied to branch docs at
 * clone/load time so branch edits merge back into main attributed (once
 * actors are random per document instance, an authorless branch would merge
 * back as an unrelated random actor). Null/absent means authorless (D8).
 */
type AuthorGetter = () => string | null | undefined;

const defaultAuthorGetter: AuthorGetter = () => getAuthorId();

let authorGetter: AuthorGetter = defaultAuthorGetter;

/** Clone options carrying the current author; none when authorless (D8). */
function authorCloneOpts(): { author: string } | undefined {
  const author = authorGetter();
  return author ? { author } : undefined;
}

const INDEX_KEY_PREFIX = 'qh-doc-branches:';
const DOC_KEY_PREFIX = 'qh-branch-doc:';

// ── Module state ────────────────────────────────────────────────────────

/** In-memory branch docs, keyed `${docId}:${branchId}`. */
let branchDocs = new Map<string, A.Doc<FileDocShape>>();
/** Active branch selection per path, valid only for its file document ID. */
let activeByPath = new Map<string, { docId: string; branchId: string }>();
let localBranchMetadata = new Map<string, BranchMeta[]>();
let initialization: Promise<void> | null = null;
let writeTail = Promise.resolve();
const pendingWrites = new Set<Promise<void>>();
let writeFailures: unknown[] = [];
let listeners = new Set<() => void>();

/**
 * Mutation counter backing the memoized per-path snapshots below. Every
 * state change funnels through `notify()`, which bumps it.
 */
let version = 0;
let persistenceRevision = 0;

/**
 * Everything a component reads about one path's branches at render time,
 * as one referentially stable object — `useSyncExternalStore` requires
 * `getSnapshot` to return the same reference until the data changes
 * (`getBranches` alone returns a fresh array per call and cannot serve).
 */
export interface BranchSnapshot {
  branches: BranchMeta[];
  activeBranchId: string | null;
}

/**
 * Per-path memoized snapshot. Recomputed when the version moved (any
 * mutation) or when the path now resolves to a different docId (the file's
 * handle appeared after the first read — resolveDocId can go null → real
 * without a notify, since handle arrival is not a branchService event).
 */
const snapshotCache = new Map<
  string,
  { version: number; docId: string | null; snapshot: BranchSnapshot }
>();

// ── Helpers ─────────────────────────────────────────────────────────────

function indexKey(docId: string): string {
  return `${INDEX_KEY_PREFIX}${docId}`;
}

function docKey(docId: string, branchId: string): string {
  return `${DOC_KEY_PREFIX}${docId}:${branchId}`;
}

function memKey(docId: string, branchId: string): string {
  return `${docId}:${branchId}`;
}

function usesIndexedDb(): boolean {
  return resolveEditorRuntime().kind === 'local-editor';
}

function enqueueWrite(
  operation: PersistenceOperation,
  write: (db: IDBPDatabase) => Promise<void>,
): void {
  const result = writeTail.then(async () => write(await getDb()));
  writeTail = result;
  const tracked: Promise<void> = result
    .catch((error: unknown) => {
      writeFailures.push(error);
      persistenceReporter.report({ operation, error });
    })
    .finally(() => {
      pendingWrites.delete(tracked);
    });
  pendingWrites.add(tracked);
}

function metadataValue(docId: string, branches: BranchMeta[]): BranchMetadataRecord {
  return { docId, branches: [...branches] };
}

function putMetadata(
  tx: IDBPTransaction<unknown, string[], 'readwrite'>,
  docId: string,
  branches: BranchMeta[],
): Promise<unknown> {
  if (branches.length === 0) {
    return tx.objectStore(STORES.BRANCH_METADATA).delete(docId);
  }
  return tx.objectStore(STORES.BRANCH_METADATA).put(metadataValue(docId, branches));
}

function persistCreatedBranch(
  docId: string,
  branchId: string,
  branches: BranchMeta[],
  bytes: Uint8Array,
): void {
  persistenceRevision += 1;
  enqueueWrite('save', async (db) => {
    const tx = db.transaction([STORES.BRANCH_METADATA, STORES.BRANCH_DOCUMENTS], 'readwrite');
    void tx.done.catch(() => {});
    const key: BranchDocumentKey = [docId, branchId];
    await Promise.all([
      putMetadata(tx, docId, branches),
      tx.objectStore(STORES.BRANCH_DOCUMENTS).put(bytes, key),
    ]);
    await tx.done;
  });
}

function notify(): void {
  version++;
  for (const listener of listeners) listener();
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = '';
  const CHUNK = 0x8000;
  for (let i = 0; i < bytes.length; i += CHUNK) {
    binary += String.fromCharCode(...bytes.subarray(i, i + CHUNK));
  }
  return btoa(binary);
}

function base64ToBytes(b64: string): Uint8Array {
  const binary = atob(b64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

function readIndex(docId: string): BranchMeta[] {
  if (usesIndexedDb()) return [...(localBranchMetadata.get(docId) ?? [])];
  try {
    const raw = localStorage.getItem(indexKey(docId));
    if (!raw) return [];
    const parsed = JSON.parse(raw) as { branches?: BranchMeta[] };
    return Array.isArray(parsed.branches) ? parsed.branches : [];
  } catch {
    return [];
  }
}

function writeIndex(docId: string, branches: BranchMeta[]): void {
  if (branches.length === 0) {
    localStorage.removeItem(indexKey(docId));
  } else {
    localStorage.setItem(indexKey(docId), JSON.stringify({ branches }));
  }
}

function persistDoc(docId: string, branchId: string): void {
  const doc = branchDocs.get(memKey(docId, branchId));
  if (!doc) return;
  if (usesIndexedDb()) {
    persistenceRevision += 1;
    const bytes = A.save(doc);
    enqueueWrite('save', async (db) => {
      const tx = db.transaction(STORES.BRANCH_DOCUMENTS, 'readwrite');
      void tx.done.catch(() => {});
      await tx.objectStore(STORES.BRANCH_DOCUMENTS).put(bytes, [docId, branchId]);
      await tx.done;
    });
    return;
  }
  try {
    localStorage.setItem(docKey(docId, branchId), bytesToBase64(A.save(doc)));
  } catch (err) {
    // Quota exceeded or storage unavailable — branch keeps working
    // in-memory; it just won't survive a reload.
    console.warn('branchService: failed to persist branch doc', err);
  }
}

function loadDoc(docId: string, branchId: string): A.Doc<FileDocShape> | null {
  const cached = branchDocs.get(memKey(docId, branchId));
  if (cached || usesIndexedDb()) return cached ?? null;
  const raw = localStorage.getItem(docKey(docId, branchId));
  if (!raw) return null;
  try {
    // clone(A.load(bytes), { author }) — NOT A.load(bytes, { author }):
    // the plain load path silently drops the author option (author-ID
    // transition, Phase 0 finding 5).
    const doc = A.clone(A.load<FileDocShape>(base64ToBytes(raw)), authorCloneOpts());
    branchDocs.set(memKey(docId, branchId), doc);
    return doc;
  } catch (err) {
    console.warn('branchService: failed to load branch doc', err);
    return null;
  }
}

function resolveDocId(path: string): string | null {
  const handle = handleGetter(path);
  return handle ? handle.documentId : null;
}

function generateBranchId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

function isMetadataRecord(value: unknown): value is BranchMetadataRecord {
  if (!value || typeof value !== 'object') return false;
  const record = value as Partial<BranchMetadataRecord>;
  return typeof record.docId === 'string' && Array.isArray(record.branches) &&
    record.branches.every((branch) =>
      branch && typeof branch.id === 'string' && typeof branch.name === 'string' &&
      typeof branch.createdAt === 'number'
    );
}

function persistedBytes(value: unknown): Uint8Array | null {
  if (!ArrayBuffer.isView(value) ||
      Object.prototype.toString.call(value) !== '[object Uint8Array]') return null;
  return new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
}

async function preloadLocalBranches(): Promise<void> {
  try {
    const db = await getDb();
    const tx = db.transaction([STORES.BRANCH_METADATA, STORES.BRANCH_DOCUMENTS], 'readonly');
    void tx.done.catch(() => {});
    const records = await tx.objectStore(STORES.BRANCH_METADATA).getAll();
    const documentsByKey = new Map<string, A.Doc<FileDocShape>>();
    let cursor = await tx.objectStore(STORES.BRANCH_DOCUMENTS).openCursor();
    while (cursor) {
      const key = cursor.key;
      const bytes = persistedBytes(cursor.value);
      if (!Array.isArray(key) || key.length !== 2 ||
          typeof key[0] !== 'string' || typeof key[1] !== 'string' || !bytes) {
        throw new TypeError('Invalid branch document record');
      }
      const doc = A.clone(A.load<FileDocShape>(bytes), authorCloneOpts());
      documentsByKey.set(memKey(key[0], key[1]), doc);
      cursor = await cursor.continue();
    }
    await tx.done;

    const metadata = new Map<string, BranchMeta[]>();
    for (const record of records) {
      if (!isMetadataRecord(record)) throw new TypeError('Invalid branch metadata record');
      metadata.set(record.docId, [...record.branches]);
    }
    for (const [docId, branches] of metadata) {
      for (const branch of branches) {
        if (!documentsByKey.has(memKey(docId, branch.id))) {
          throw new TypeError(`Missing branch document: ${docId}:${branch.id}`);
        }
      }
    }
    localBranchMetadata = metadata;
    branchDocs = documentsByKey;
  } catch (error) {
    persistenceReporter.report({ operation: 'load', error });
    throw error;
  }
}

// ── Public API ──────────────────────────────────────────────────────────

export async function initializeBranchService(): Promise<void> {
  if (!usesIndexedDb()) return;
  if (!initialization) {
    initialization = preloadLocalBranches().catch((error: unknown) => {
      initialization = null;
      throw error;
    });
  }
  await initialization;
}

export async function whenIdle(): Promise<void> {
  while (pendingWrites.size > 0) {
    await Promise.all([...pendingWrites]);
  }
  if (writeFailures.length === 0) return;
  throw new AggregateError([...writeFailures], 'IndexedDB branch persistence operations failed');
}

export function getPersistenceRevision(): number {
  return persistenceRevision;
}

export function getBranches(path: string): BranchMeta[] {
  const docId = resolveDocId(path);
  return docId ? readIndex(docId) : [];
}

export function getActiveBranchId(path: string): string | null {
  const active = activeByPath.get(path);
  return active && resolveDocId(path) === active.docId ? active.branchId : null;
}

/**
 * Memoized `{ branches, activeBranchId }` for `path`, stable by reference
 * until the next mutation (or until the path resolves to a different
 * docId). This is the `getSnapshot` for `useSyncExternalStore` consumers
 * (useDocBranches); the returned object must be treated as read-only.
 */
export function getBranchSnapshot(path: string): BranchSnapshot {
  const docId = resolveDocId(path);
  const cached = snapshotCache.get(path);
  if (cached && cached.version === version && cached.docId === docId) {
    return cached.snapshot;
  }
  const snapshot: BranchSnapshot = {
    branches: docId ? readIndex(docId) : [],
    activeBranchId: getActiveBranchId(path),
  };
  snapshotCache.set(path, { version, docId, snapshot });
  return snapshot;
}

export function setActiveBranch(path: string, branchId: string | null): void {
  if (branchId === null) {
    activeByPath.delete(path);
    notify();
    return;
  }
  const docId = resolveDocId(path);
  if (!docId || loadDoc(docId, branchId) === null) return; // unknown branch
  activeByPath.set(path, { docId, branchId });
  notify();
}

/**
 * Fork the currently viewed state of `path` (main, or the active branch)
 * into a new local-only branch, and make it active.
 * Returns null for unknown files and non-text documents.
 */
export function createBranch(path: string, name?: string): BranchMeta | null {
  const handle = handleGetter(path);
  if (!handle) return null;
  const docId = handle.documentId;

  const activeId = getActiveBranchId(path);
  const sourceDoc = activeId !== null
    ? loadDoc(docId, activeId)
    : (handle.doc() as A.Doc<FileDocShape> | undefined);
  if (!sourceDoc || typeof (sourceDoc as FileDocShape).text !== 'string') {
    return null; // not loaded yet, or a binary document
  }

  const branches = readIndex(docId);
  let finalName = name?.trim() ?? '';
  if (!finalName) {
    let n = branches.length + 1;
    while (branches.some((b) => b.name === `fork-${n}`)) n += 1;
    finalName = `fork-${n}`;
  }

  const meta: BranchMeta = {
    id: generateBranchId(),
    name: finalName,
    createdAt: Date.now(),
  };

  // A.clone shares full history with the source but gets a fresh actor id,
  // which is exactly what makes the eventual A.merge back into main clean.
  // The current author rides along so branch edits merge back attributed.
  const branchDoc = A.clone(sourceDoc, authorCloneOpts());
  const nextBranches = [...branches, meta];
  branchDocs.set(memKey(docId, meta.id), branchDoc);
  if (usesIndexedDb()) {
    localBranchMetadata.set(docId, nextBranches);
    persistCreatedBranch(docId, meta.id, nextBranches, A.save(branchDoc));
  } else {
    writeIndex(docId, nextBranches);
    persistDoc(docId, meta.id);
  }
  activeByPath.set(path, { docId, branchId: meta.id });
  notify();
  return meta;
}

/**
 * The branch's current Automerge doc (read-only; each edit replaces it), or
 * null. It carries main's history up to the fork plus the branch's own
 * changes, which is what authorship on a branch is built from.
 */
export function getBranchDoc(path: string, branchId: string): A.Doc<FileDocShape> | null {
  const docId = resolveDocId(path);
  return docId ? loadDoc(docId, branchId) : null;
}

export function getBranchText(path: string, branchId: string): string | null {
  const docId = resolveDocId(path);
  if (!docId) return null;
  const doc = loadDoc(docId, branchId);
  if (!doc) return null;
  const text = (doc as FileDocShape).text;
  return typeof text === 'string' ? text : null;
}

/**
 * Apply Monaco editor operations to a branch doc as automerge splices.
 * Mirrors the sync client's `applyEditorOperations` for main.
 */
export function applyBranchEdits(path: string, branchId: string, changes: EditorContentChange[]): void {
  if (changes.length === 0) return;
  const docId = resolveDocId(path);
  if (!docId) return;
  const doc = loadDoc(docId, branchId);
  if (!doc) return;

  const updated = A.change(doc, (d) => {
    for (const change of changes) {
      A.splice(d, ['text'], change.rangeOffset, change.rangeLength, change.text);
    }
  });
  branchDocs.set(memKey(docId, branchId), updated);
  persistDoc(docId, branchId);
}

/**
 * CRDT-merge a branch back into the file's synced main doc, then delete the
 * branch and return to main. The `handle.update` fires the sync client's
 * normal change path, so peers, VFS, and the editor all pick up the result.
 */
export async function mergeBranchToMain(path: string, branchId: string): Promise<boolean> {
  const handle = handleGetter(path);
  if (!handle || !loadDoc(handle.documentId, branchId)) return false;
  const mergeLatestBranch = () => {
    const branchDoc = loadDoc(handle.documentId, branchId);
    if (!branchDoc) return null;
    handle.update((mainDoc) => A.merge(mainDoc, branchDoc));
    return A.getHeads(branchDoc);
  };

  if (!usesIndexedDb()) {
    try {
      if (!mergeLatestBranch()) return false;
    } catch (err) {
      console.error('branchService: merge failed', err);
      return false;
    }
    deleteBranch(path, branchId);
    return true;
  }

  try {
    while (true) {
      const mergedHeads = mergeLatestBranch();
      if (!mergedHeads) return false;
      await flush();
      const latestBranch = loadDoc(handle.documentId, branchId);
      if (!latestBranch) break;
      const latestHeads = A.getHeads(latestBranch);
      if (
        mergedHeads.length === latestHeads.length &&
        mergedHeads.every((head, index) => head === latestHeads[index])
      ) break;
    }
  } catch (err) {
    persistenceReporter.report({ operation: 'flush', error: err });
    console.error('branchService: merge flush failed', err);
    return false;
  }
  deleteBranch(path, branchId);
  return true;
}

export function deleteBranch(path: string, branchId: string): void {
  const docId = resolveDocId(path);
  if (!docId) return;
  const branches = readIndex(docId).filter((branch) => branch.id !== branchId);
  if (usesIndexedDb()) {
    persistenceRevision += 1;
    if (branches.length === 0) localBranchMetadata.delete(docId);
    else localBranchMetadata.set(docId, branches);
    enqueueWrite('remove', async (db) => {
      const tx = db.transaction([STORES.BRANCH_METADATA, STORES.BRANCH_DOCUMENTS], 'readwrite');
      void tx.done.catch(() => {});
      await Promise.all([
        putMetadata(tx, docId, branches),
        tx.objectStore(STORES.BRANCH_DOCUMENTS).delete([docId, branchId]),
      ]);
      await tx.done;
    });
  } else {
    writeIndex(docId, branches);
    localStorage.removeItem(docKey(docId, branchId));
  }
  branchDocs.delete(memKey(docId, branchId));
  if (getActiveBranchId(path) === branchId) {
    activeByPath.delete(path);
  }
  notify();
}

export function deleteBranchesForDocuments(documentIds: readonly string[]): void {
  const ids = new Set(documentIds);
  if (ids.size === 0) return;
  if (usesIndexedDb()) {
    persistenceRevision += ids.size;
    for (const docId of ids) localBranchMetadata.delete(docId);
    enqueueWrite('remove', async (db) => {
      const tx = db.transaction([STORES.BRANCH_METADATA, STORES.BRANCH_DOCUMENTS], 'readwrite');
      void tx.done.catch(() => {});
      const metadataStore = tx.objectStore(STORES.BRANCH_METADATA);
      const documentStore = tx.objectStore(STORES.BRANCH_DOCUMENTS);
      for (const docId of ids) {
        await metadataStore.delete(docId);
        const range = IDBKeyRange.bound([docId], [docId, []]);
        let cursor = await documentStore.openCursor(range);
        while (cursor) {
          await cursor.delete();
          cursor = await cursor.continue();
        }
      }
      await tx.done;
    });
  } else {
    for (const docId of ids) {
      const branches = readIndex(docId);
      writeIndex(docId, []);
      for (const branch of branches) localStorage.removeItem(docKey(docId, branch.id));
    }
  }
  for (const key of [...branchDocs.keys()]) {
    if (ids.has(key.slice(0, key.indexOf(':')))) branchDocs.delete(key);
  }
  for (const [path, active] of activeByPath) {
    if (ids.has(active.docId)) activeByPath.delete(path);
  }
  notify();
}

export function deleteBranchesForDocument(docId: string): void {
  deleteBranchesForDocuments([docId]);
}

export function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

// ── Testing utilities ───────────────────────────────────────────────────

/** @internal For testing only. */
export function _resetForTesting(opts?: { keepStorage?: boolean }): void {
  branchDocs = new Map();
  activeByPath = new Map();
  localBranchMetadata = new Map();
  initialization = null;
  writeTail = Promise.resolve();
  pendingWrites.clear();
  writeFailures = [];
  listeners = new Set();
  version = 0;
  persistenceRevision = 0;
  snapshotCache.clear();
  handleGetter = defaultHandleGetter;
  authorGetter = defaultAuthorGetter;
  if (!opts?.keepStorage && typeof localStorage !== 'undefined') {
    const doomed: string[] = [];
    for (let i = 0; i < localStorage.length; i++) {
      const key = localStorage.key(i);
      if (key && (key.startsWith(INDEX_KEY_PREFIX) || key.startsWith(DOC_KEY_PREFIX))) {
        doomed.push(key);
      }
    }
    doomed.forEach((k) => localStorage.removeItem(k));
  }
}

/** @internal For testing only. Pass null to restore the default getter. */
export function _setHandleGetterForTesting(getter: HandleGetter | null): void {
  handleGetter = getter ?? defaultHandleGetter;
}

/** @internal For testing only. Pass null to restore the default getter. */
export function _setAuthorGetterForTesting(getter: AuthorGetter | null): void {
  authorGetter = getter ?? defaultAuthorGetter;
}
