import { next as A } from '@automerge/automerge';
import { isValidDocumentId } from '@automerge/automerge-repo';
import type { DocumentId, StorageKey } from '@automerge/automerge-repo';
import type {
  BinaryDocumentContent,
  IndexDocument,
  ProjectSetDocument,
  SyncClient,
} from '@quarto/quarto-sync-client';
import { normalizeProjectPath, projectSetKey } from '@quarto/quarto-automerge-schema';
import * as branchService from './branchService';
import {
  persistenceReporter,
  type PersistenceOperation,
  type PersistenceReporter,
  type TrackedStorageAdapter,
} from './indexedDbPersistence';
import * as projectSetService from './projectSetService';
import * as projectStorage from './projectStorage';

export interface LocalReclamationResult {
  reclaimedDocumentIds: string[];
}

export interface LocalFileReclamationOptions {
  client: SyncClient;
  storageAdapter: TrackedStorageAdapter;
  path: string;
  reporter?: PersistenceReporter;
}

export interface LocalProjectReclamationOptions {
  indexDocId: string;
  storageAdapter: TrackedStorageAdapter;
  client?: SyncClient;
  reporter?: PersistenceReporter;
}

interface ClosureSnapshot {
  targetIndexId: string;
  candidateIds: Set<string>;
  fileIds: Set<string>;
}

interface DurableGraph {
  referencesBySource: Map<string, Set<string>>;
  documentKinds: Map<string, 'index' | 'project-set' | 'file'>;
}

function bareDocumentId(value: unknown): string {
  const stringValue = String(value);
  const bare = stringValue.startsWith('automerge:')
    ? stringValue.slice('automerge:'.length)
    : stringValue;
  if (!isValidDocumentId(bare)) {
    throw new Error(`Malformed Automerge document reference: ${stringValue}`);
  }
  return bare;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function indexClosure(targetIndexId: string, doc: IndexDocument): ClosureSnapshot {
  const candidateIds = new Set<string>([targetIndexId]);
  const fileIds = new Set<string>();
  if (!isRecord(doc.files)) throw new Error(`Malformed project index: ${targetIndexId}`);
  for (const fileId of Object.values(doc.files)) {
    const bare = bareDocumentId(fileId);
    candidateIds.add(bare);
    fileIds.add(bare);
  }
  if (doc.captures !== undefined) {
    if (!isRecord(doc.captures)) throw new Error(`Malformed project captures: ${targetIndexId}`);
    for (const capture of Object.values(doc.captures)) {
      if (!isRecord(capture)) throw new Error(`Malformed project capture: ${targetIndexId}`);
      candidateIds.add(bareDocumentId(capture.captureDocId));
    }
  }
  return { targetIndexId, candidateIds, fileIds };
}

function mergeChunks(chunks: Uint8Array[]): Uint8Array {
  const length = chunks.reduce((total, chunk) => total + chunk.byteLength, 0);
  const merged = new Uint8Array(length);
  let offset = 0;
  for (const chunk of chunks) {
    merged.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return merged;
}

function decodeStoredDocument(chunks: Uint8Array[]): A.Doc<unknown> | null {
  if (chunks.length === 0) return null;
  return A.loadIncremental(A.init(), mergeChunks(chunks));
}

async function loadStoredDocument(
  storageAdapter: TrackedStorageAdapter,
  documentId: string,
): Promise<A.Doc<unknown> | null> {
  const id = documentId as DocumentId;
  const keys: StorageKey[] = [
    [id, 'snapshot'],
    [id, 'incremental'],
  ];
  const chunks: Uint8Array[] = [];
  for (const key of keys) {
    const range = await storageAdapter.loadRange(key);
    for (const chunk of range) {
      if (!(chunk.data instanceof Uint8Array)) {
        throw new Error(`Malformed stored Automerge chunk: ${documentId}`);
      }
      chunks.push(chunk.data);
    }
  }
  return decodeStoredDocument(chunks);
}

function collectIndexReferences(doc: IndexDocument, referencedIds: Set<string>): void {
  if (!isRecord(doc.files)) throw new Error('Malformed stored Automerge document: index files');
  for (const fileId of Object.values(doc.files)) referencedIds.add(bareDocumentId(fileId));
  if (doc.captures === undefined) return;
  if (!isRecord(doc.captures)) {
    throw new Error('Malformed stored Automerge document: index captures');
  }
  for (const capture of Object.values(doc.captures)) {
    if (!isRecord(capture)) {
      throw new Error('Malformed stored Automerge document: capture reference');
    }
    referencedIds.add(bareDocumentId(capture.captureDocId));
  }
}

function collectProjectSetReferences(doc: ProjectSetDocument, referencedIds: Set<string>): void {
  if (!isRecord(doc.projects) || typeof doc.version !== 'number') {
    throw new Error('Malformed stored Automerge document: project set');
  }
  for (const [key, entry] of Object.entries(doc.projects)) {
    if (!isRecord(entry)) {
      throw new Error('Malformed stored Automerge document: project membership');
    }
    const indexDocId = bareDocumentId(entry.indexDocId);
    if (projectSetKey(key) !== indexDocId) {
      throw new Error('Malformed stored Automerge document: project membership key');
    }
    referencedIds.add(indexDocId);
  }
  if (doc.tombstones !== undefined) {
    if (!isRecord(doc.tombstones) ||
        Object.values(doc.tombstones).some((timestamp) => typeof timestamp !== 'string')) {
      throw new Error('Malformed stored Automerge document: project tombstones');
    }
  }
}

function classifyStoredDocument(
  documentId: string,
  doc: unknown,
  graph: DurableGraph,
): void {
  if (!isRecord(doc)) throw new Error(`Malformed stored Automerge document: ${documentId}`);
  if ('files' in doc || 'captures' in doc) {
    const references = new Set<string>();
    collectIndexReferences(doc as unknown as IndexDocument, references);
    graph.referencesBySource.set(documentId, references);
    graph.documentKinds.set(documentId, 'index');
    return;
  }
  if ('projects' in doc) {
    const references = new Set<string>();
    collectProjectSetReferences(doc as unknown as ProjectSetDocument, references);
    graph.referencesBySource.set(documentId, references);
    graph.documentKinds.set(documentId, 'project-set');
    return;
  }
  if ('text' in doc && !('content' in doc) && typeof doc.text === 'string') {
    graph.documentKinds.set(documentId, 'file');
    return;
  }
  if ('content' in doc && !('text' in doc)) {
    const binary = doc as unknown as BinaryDocumentContent;
    if (binary.content instanceof Uint8Array &&
        typeof binary.mimeType === 'string' && typeof binary.hash === 'string') {
      graph.documentKinds.set(documentId, 'file');
      return;
    }
  }
  throw new Error(`Malformed stored Automerge document: ${documentId}`);
}

async function readDurableGraph(storageAdapter: TrackedStorageAdapter): Promise<DurableGraph> {
  const graph: DurableGraph = { referencesBySource: new Map(), documentKinds: new Map() };
  const chunksByDocument = new Map<string, {
    snapshot: Uint8Array[];
    incremental: Uint8Array[];
  }>();
  for (const chunk of await storageAdapter.loadRange([])) {
    const documentId: unknown = chunk.key[0];
    if (documentId === 'storage-adapter-id') continue;
    if (typeof documentId !== 'string' || !isValidDocumentId(documentId)) {
      throw new Error(`Malformed stored Automerge document ID: ${String(documentId)}`);
    }
    let chunks = chunksByDocument.get(documentId);
    if (!chunks) {
      chunks = { snapshot: [], incremental: [] };
      chunksByDocument.set(documentId, chunks);
    }
    const kind = chunk.key[1];
    if (kind !== 'snapshot' && kind !== 'incremental') continue;
    if (!(chunk.data instanceof Uint8Array)) {
      throw new Error(`Malformed stored Automerge chunk: ${documentId}`);
    }
    chunks[kind].push(chunk.data);
  }
  for (const documentId of [...chunksByDocument.keys()].sort()) {
    const chunks = chunksByDocument.get(documentId)!;
    const doc = decodeStoredDocument([...chunks.snapshot, ...chunks.incremental]);
    if (!doc) throw new Error(`Stored Automerge document is unavailable: ${documentId}`);
    classifyStoredDocument(documentId, doc, graph);
  }
  return graph;
}

async function metadataStillReferences(indexDocId: string): Promise<boolean> {
  const bare = projectSetKey(indexDocId);
  const [unprefixed, prefixed] = await Promise.all([
    projectStorage.getProjectByIndexDocId(bare),
    projectStorage.getProjectByIndexDocId(`automerge:${bare}`),
  ]);
  return unprefixed !== undefined || prefixed !== undefined;
}

function liveReferences(graph: DurableGraph, excludedSource?: string): Set<string> {
  const referenced = new Set<string>();
  for (const [source, references] of graph.referencesBySource) {
    if (source === excludedSource) continue;
    for (const reference of references) referenced.add(reference);
  }
  return referenced;
}

async function reclaimClosure(
  snapshot: ClosureSnapshot,
  storageAdapter: TrackedStorageAdapter,
  client: SyncClient | undefined,
  requireUnreferencedTarget: boolean,
  setStage: (stage: PersistenceOperation) => void,
): Promise<string[]> {
  const graph = await readDurableGraph(storageAdapter);
  if (graph.documentKinds.get(snapshot.targetIndexId) !== 'index') {
    throw new Error(`Stored project index is unavailable: ${snapshot.targetIndexId}`);
  }
  const externalReferences = liveReferences(
    graph,
    requireUnreferencedTarget ? snapshot.targetIndexId : undefined,
  );
  if (requireUnreferencedTarget &&
      (externalReferences.has(snapshot.targetIndexId) ||
       await metadataStillReferences(snapshot.targetIndexId))) {
    return [];
  }

  const confirmedGraph = await readDurableGraph(storageAdapter);
  if (confirmedGraph.documentKinds.get(snapshot.targetIndexId) !== 'index') {
    throw new Error(`Stored project index is unavailable: ${snapshot.targetIndexId}`);
  }
  const confirmedReferences = liveReferences(
    confirmedGraph,
    requireUnreferencedTarget ? snapshot.targetIndexId : undefined,
  );
  if (requireUnreferencedTarget &&
      (confirmedReferences.has(snapshot.targetIndexId) ||
       await metadataStillReferences(snapshot.targetIndexId))) {
    return [];
  }

  const reclaimable = [...snapshot.candidateIds]
    .filter((documentId) => !confirmedReferences.has(documentId))
    .sort();
  setStage('removeRange');
  const repo = client?.getRepo();
  if (repo) {
    for (const documentId of reclaimable) {
      await repo.removeFromCache(documentId as DocumentId);
    }
  }
  for (const documentId of reclaimable) {
    await storageAdapter.removeRange([documentId]);
  }

  setStage('remove');
  const reclaimedIds = new Set(reclaimable);
  const reclaimedFiles = [...snapshot.fileIds].filter((documentId) =>
    reclaimedIds.has(documentId));
  if (reclaimedFiles.length > 0) {
    branchService.deleteBranchesForDocuments(reclaimedFiles);
    await branchService.whenIdle();
  }
  return reclaimable;
}

async function runReclamation(
  reporter: PersistenceReporter,
  operation: (setStage: (stage: PersistenceOperation) => void) => Promise<string[]>,
): Promise<LocalReclamationResult> {
  let stage: PersistenceOperation = 'load';
  try {
    const reclaimedDocumentIds = await operation((nextStage) => {
      stage = nextStage;
    });
    return { reclaimedDocumentIds };
  } catch (error) {
    reporter.report({ operation: stage, error });
    throw error;
  }
}

export async function reclaimLocalFile(
  options: LocalFileReclamationOptions,
): Promise<LocalReclamationResult> {
  const reporter = options.reporter ?? persistenceReporter;
  return runReclamation(reporter, async (setStage) => {
    const path = normalizeProjectPath(options.path);
    const index = options.client.getIndexHandle();
    const doc = index?.doc();
    if (!index || !doc || !isRecord(doc.files) || doc.files[path] === undefined) {
      throw new Error(`File is not present in the project index: ${path}`);
    }
    const expectedFileId = String(doc.files[path]);
    const targetIndexId = bareDocumentId(index.documentId);
    const candidateIds = new Set<string>([bareDocumentId(expectedFileId)]);
    const fileIds = new Set<string>(candidateIds);
    const capture = doc.captures?.[path];
    if (capture) candidateIds.add(bareDocumentId(capture.captureDocId));

    setStage('remove');
    options.client.deleteFileAndCapture(path, expectedFileId);
    setStage('flush');
    await options.client.flush();
    setStage('load');
    return reclaimClosure(
      { targetIndexId, candidateIds, fileIds },
      options.storageAdapter,
      options.client,
      false,
      setStage,
    );
  });
}

export async function reclaimLocalProject(
  options: LocalProjectReclamationOptions,
): Promise<LocalReclamationResult> {
  const reporter = options.reporter ?? persistenceReporter;
  return runReclamation(reporter, async (setStage) => {
    const targetIndexId = bareDocumentId(options.indexDocId);
    let snapshot: ClosureSnapshot;
    const index = options.client?.getIndexHandle();
    if (options.client) {
      const doc = index?.doc();
      if (!index || !doc || bareDocumentId(index.documentId) !== targetIndexId) {
        throw new Error(`Project is not connected: ${targetIndexId}`);
      }
      snapshot = indexClosure(targetIndexId, doc);
    } else {
      const doc = await loadStoredDocument(options.storageAdapter, targetIndexId);
      if (!doc) throw new Error(`Stored project index is unavailable: ${targetIndexId}`);
      snapshot = indexClosure(targetIndexId, doc as IndexDocument);
    }

    setStage('remove');
    for (const collection of projectSetService.listCollections()) {
      if (collection.entries.some((entry) =>
        bareDocumentId(entry.indexDocId) === targetIndexId)) {
        projectSetService.removeProjectFromCollection(collection.docId, targetIndexId);
      }
    }
    await projectStorage.deleteProjectByIndexDocId(targetIndexId);
    setStage('flush');
    await options.client?.flush();
    await projectSetService.flush();
    setStage('load');
    return reclaimClosure(snapshot, options.storageAdapter, options.client, true, setStage);
  });
}
