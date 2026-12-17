/**
 * Tests for branchService — local-only document branches.
 *
 * A branch is a plain `@automerge/automerge` clone of a file's doc, held in
 * memory and persisted to localStorage (never registered with a Repo, so it
 * can never sync). "Merge to main" is a CRDT merge back into the file's
 * DocHandle via `handle.update`.
 *
 * The file DocHandle is obtained through an injectable getter
 * (`_setHandleGetterForTesting`); tests drive a fake handle wrapping a real
 * automerge doc so merge semantics are exercised for real.
 *
 * @vitest-environment jsdom
 */

import 'fake-indexeddb/auto';
import { IDBFactory } from 'fake-indexeddb';
import type { IDBPDatabase } from 'idb';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { next as A } from '@automerge/automerge';
import {
  getBranches,
  getActiveBranchId,
  getBranchSnapshot,
  setActiveBranch,
  createBranch,
  getBranchText,
  getBranchDoc,
  applyBranchEdits,
  mergeBranchToMain,
  deleteBranch,
  deleteBranchesForDocument,
  initializeBranchService,
  whenIdle,
  getPersistenceRevision,
  subscribe,
  _resetForTesting,
  _setHandleGetterForTesting,
  _setAuthorGetterForTesting,
} from './branchService';
import { persistenceReporter } from './indexedDbPersistence';
import { getDb, resetDbPromise } from './storage/db';
import { STORES } from './storage/types';
import { flush } from '@quarto/preview-runtime';

vi.mock('@quarto/preview-runtime', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@quarto/preview-runtime')>();
  return { ...actual, flush: vi.fn() };
});

vi.mock('./storage/db', async (importOriginal) => {
  const actual = await importOriginal<typeof import('./storage/db')>();
  return { ...actual, getDb: vi.fn(actual.getDb) };
});

interface TextDoc {
  text: string;
}

/** A stable test author id (any even-length hex string is a valid author). */
const TEST_AUTHOR = 'deadbeefdeadbeefdeadbeefdeadbeef';

/**
 * Resolve every change in the doc's history to its attribution key, the way
 * attribution readers do (Phase 0 finding 1): the change's own author footer
 * (seq-1 only), else the actor→author index, else the bare actor (legacy).
 */
function resolveAttributionKeys(doc: A.Doc<unknown>): string[] {
  return A.getAllChanges(doc).map((bytes) => {
    const decoded = A.decodeChange(bytes);
    return decoded.author ?? A.getAuthorForActor(doc, decoded.actor) ?? decoded.actor;
  });
}

/** Minimal stand-in for a DocHandle over a real automerge doc. */
function makeFakeHandle(initialText: string, documentId = 'doc-test-1') {
  let doc = A.from<TextDoc>({ text: initialText });
  return {
    documentId,
    doc: () => doc,
    update: (cb: (d: A.Doc<TextDoc>) => A.Doc<TextDoc>) => {
      doc = cb(doc);
    },
    change: (cb: (d: TextDoc) => void) => {
      doc = A.change(doc, cb);
    },
  };
}

const PATH = 'report.qmd';

function holdReadwriteTransaction(db: IDBPDatabase): {
  requested: Promise<void>;
  release: () => void;
} {
  let release!: () => void;
  let markRequested!: () => void;
  const gate = new Promise<void>((resolve) => { release = resolve; });
  const requested = new Promise<void>((resolve) => { markRequested = resolve; });
  const transaction = db.transaction.bind(db);
  let held = false;
  vi.spyOn(db, 'transaction').mockImplementation((storeNames, mode, options) => {
    const tx = transaction(storeNames, mode, options);
    if (mode !== 'readwrite' || held) return tx;
    held = true;
    return new Proxy(tx, {
      get(target, property) {
        if (property === 'done') {
          markRequested();
          return target.done.then(() => gate);
        }
        const value = Reflect.get(target, property, target) as unknown;
        return typeof value === 'function' ? value.bind(target) : value;
      },
    });
  });
  return { requested, release };
}

function abortNextPut(): void {
  const original = IDBObjectStore.prototype.put;
  let aborted = false;
  const implementation = function (this: IDBObjectStore, ...args: unknown[]): IDBRequest {
    const request = Reflect.apply(original, this, args) as IDBRequest;
    if (!aborted && this.name === STORES.BRANCH_METADATA) {
      aborted = true;
      request.addEventListener('success', () => request.transaction!.abort(), { once: true });
    }
    return request;
  };
  vi.spyOn(IDBObjectStore.prototype, 'put').mockImplementation(implementation as typeof original);
}

async function seedBranchRecord(
  docId: string,
  meta: { id: string; name: string; createdAt: number },
  bytes: unknown,
): Promise<void> {
  const db = await getDb();
  const tx = db.transaction([STORES.BRANCH_METADATA, STORES.BRANCH_DOCUMENTS], 'readwrite');
  tx.objectStore(STORES.BRANCH_METADATA).put({ docId, branches: [meta] });
  tx.objectStore(STORES.BRANCH_DOCUMENTS).put(bytes, [docId, meta.id]);
  await tx.done;
}

describe('branchService', () => {
  let handle: ReturnType<typeof makeFakeHandle>;

  beforeEach(() => {
    Object.defineProperty(globalThis, 'indexedDB', {
      value: new IDBFactory(),
      configurable: true,
      writable: true,
    });
    resetDbPromise();
    persistenceReporter.clear();
    vi.mocked(flush).mockReset().mockResolvedValue(undefined);
    vi.stubEnv('VITE_LOCAL_EDITOR', '');
    vi.stubEnv('VITE_PREVIEW_EMBED', '');
    vi.stubEnv('VITE_EPHEMERAL_STORAGE', '');
    localStorage.clear();
    _resetForTesting();
    handle = makeFakeHandle('hello world');
    _setHandleGetterForTesting((path: string) => (path === PATH ? handle : null));
  });

  afterEach(async () => {
    await whenIdle().catch(() => {});
    const db = await getDb().catch(() => null);
    db?.close();
    resetDbPromise();
    persistenceReporter.clear();
    vi.restoreAllMocks();
    vi.unstubAllEnvs();
    vi.unstubAllGlobals();
  });

  it('starts with no branches and main active', () => {
    expect(getBranches(PATH)).toEqual([]);
    expect(getActiveBranchId(PATH)).toBeNull();
  });

  it('createBranch forks the current main text and activates the branch', () => {
    const meta = createBranch(PATH, 'experiment');
    expect(meta).not.toBeNull();
    expect(meta!.name).toBe('experiment');
    expect(getBranches(PATH)).toHaveLength(1);
    expect(getActiveBranchId(PATH)).toBe(meta!.id);
    expect(getBranchText(PATH, meta!.id)).toBe('hello world');
  });

  it('generates unique default names', () => {
    const a = createBranch(PATH)!;
    const b = createBranch(PATH)!;
    expect(a.name).not.toBe(b.name);
  });

  it('returns null when the file has no handle', () => {
    expect(createBranch('nonexistent.qmd')).toBeNull();
  });

  it('applyBranchEdits edits the branch but not main', () => {
    const meta = createBranch(PATH)!;
    // Replace "world" -> "branch" (offset 6, length 5)
    applyBranchEdits(PATH, meta.id, [{ rangeOffset: 6, rangeLength: 5, text: 'branch' }]);
    expect(getBranchText(PATH, meta.id)).toBe('hello branch');
    expect((handle.doc() as TextDoc).text).toBe('hello world');
  });

  it('getBranchDoc returns the current branch doc, with main history plus branch edits', () => {
    const meta = createBranch(PATH)!;
    const mainChanges = A.getAllChanges(handle.doc() as A.Doc<TextDoc>).length;
    applyBranchEdits(PATH, meta.id, [{ rangeOffset: 0, rangeLength: 0, text: 'A: ' }]);

    const doc = getBranchDoc(PATH, meta.id)!;
    expect((doc as TextDoc).text).toBe('A: hello world');
    expect(A.getAllChanges(doc)).toHaveLength(mainChanges + 1);
    expect(getBranchDoc(PATH, 'no-such-branch')).toBeNull();
    expect(getBranchDoc('nonexistent.qmd', meta.id)).toBeNull();
  });

  it('forking while a branch is active forks that branch state', () => {
    const first = createBranch(PATH)!;
    applyBranchEdits(PATH, first.id, [{ rangeOffset: 0, rangeLength: 0, text: 'A: ' }]);
    const second = createBranch(PATH)!;
    expect(getBranchText(PATH, second.id)).toBe('A: hello world');
  });

  it('persists branches to localStorage and restores after reset (simulated reload)', () => {
    const meta = createBranch(PATH, 'kept')!;
    applyBranchEdits(PATH, meta.id, [{ rangeOffset: 0, rangeLength: 5, text: 'howdy' }]);

    // Simulate reload: drop in-memory state, keep localStorage.
    _resetForTesting({ keepStorage: true });
    _setHandleGetterForTesting((path: string) => (path === PATH ? handle : null));

    const restored = getBranches(PATH);
    expect(restored).toHaveLength(1);
    expect(restored[0].name).toBe('kept');
    expect(getActiveBranchId(PATH)).toBeNull(); // selection is session-only
    expect(getBranchText(PATH, restored[0].id)).toBe('howdy world');
  });

  it('mergeBranchToMain merges concurrent branch and main edits (CRDT merge)', async () => {
    const meta = createBranch(PATH)!;
    // Branch edit at the end...
    applyBranchEdits(PATH, meta.id, [{ rangeOffset: 11, rangeLength: 0, text: '!' }]);
    // ...while main gets a concurrent edit at the start.
    handle.change((d) => {
      A.splice(d, ['text'], 0, 0, '# ');
    });

    const ok = await mergeBranchToMain(PATH, meta.id);
    expect(ok).toBe(true);
    expect(flush).not.toHaveBeenCalled();
    expect((handle.doc() as TextDoc).text).toBe('# hello world!');
    // Merged branch is deleted and main becomes active again.
    expect(getBranches(PATH)).toHaveLength(0);
    expect(getActiveBranchId(PATH)).toBeNull();
  });

  it('does not inherit a same-path active branch from another project document', () => {
    createBranch(PATH, 'Project A');
    const other = makeFakeHandle('project B main', 'doc-test-2');
    _setHandleGetterForTesting((path: string) => (path === PATH ? other : null));

    expect(getActiveBranchId(PATH)).toBeNull();
    expect(getBranchSnapshot(PATH).activeBranchId).toBeNull();
    const second = createBranch(PATH, 'Project B');
    expect(second).not.toBeNull();
    expect(getBranchText(PATH, second!.id)).toBe('project B main');

    _setHandleGetterForTesting((path: string) => (path === PATH ? handle : null));
    expect(getActiveBranchId(PATH)).toBeNull();
  });

  it('deleteBranch removes the branch and its storage, resetting active to main', () => {
    const meta = createBranch(PATH)!;
    expect(localStorage.length).toBeGreaterThan(0);

    deleteBranch(PATH, meta.id);
    expect(getBranches(PATH)).toHaveLength(0);
    expect(getActiveBranchId(PATH)).toBeNull();
    expect(getBranchText(PATH, meta.id)).toBeNull();
    // No orphaned branch-doc blobs left behind.
    const keys = Object.keys(localStorage).filter((k) => k.includes(meta.id));
    expect(keys).toEqual([]);
  });

  it('setActiveBranch switches between main and branches', () => {
    const meta = createBranch(PATH)!;
    setActiveBranch(PATH, null);
    expect(getActiveBranchId(PATH)).toBeNull();
    setActiveBranch(PATH, meta.id);
    expect(getActiveBranchId(PATH)).toBe(meta.id);
  });

  it('notifies subscribers on structural changes', () => {
    let calls = 0;
    const unsub = subscribe(() => {
      calls += 1;
    });
    const meta = createBranch(PATH)!;
    setActiveBranch(PATH, null);
    deleteBranch(PATH, meta.id);
    expect(calls).toBeGreaterThanOrEqual(3);
    unsub();
    const before = calls;
    createBranch(PATH);
    expect(calls).toBe(before);
  });

  // ── Author attribution (author-ID transition) ─────────────────────────
  //
  // Branch docs get the current author applied at clone/load time so branch
  // edits merge back into main attributed to their author. Once actors are
  // random per document instance, an authorless branch would merge back as
  // an unrelated random actor.

  describe('author attribution', () => {
    it('stamps the author on branch edits, which merge back attributed', async () => {
      _setAuthorGetterForTesting(() => TEST_AUTHOR);
      const meta = createBranch(PATH)!;
      // Two edits: the first is the clone-actor's seq-1 change (author
      // footer), the second is seq 2 (no footer — resolves via the
      // actor→author index).
      applyBranchEdits(PATH, meta.id, [{ rangeOffset: 11, rangeLength: 0, text: '!' }]);
      applyBranchEdits(PATH, meta.id, [{ rangeOffset: 12, rangeLength: 0, text: '?' }]);

      expect(await mergeBranchToMain(PATH, meta.id)).toBe(true);

      const doc = handle.doc() as A.Doc<TextDoc>;
      const keys = resolveAttributionKeys(doc);
      expect(keys.filter((k) => k === TEST_AUTHOR)).toHaveLength(2);
      // Exactly one of the branch changes carries the footer; the other is
      // attributed purely through the actor→author index.
      const footers = A.getAllChanges(doc).filter(
        (bytes) => A.decodeChange(bytes).author === TEST_AUTHOR,
      );
      expect(footers).toHaveLength(1);
      // The pre-fork main change stays authorless (actor fallback).
      expect(keys.filter((k) => k !== TEST_AUTHOR)).toHaveLength(1);
    });

    it('applies the author on the load path after a simulated reload', async () => {
      _setAuthorGetterForTesting(() => TEST_AUTHOR);
      const meta = createBranch(PATH, 'kept')!;
      applyBranchEdits(PATH, meta.id, [{ rangeOffset: 11, rangeLength: 0, text: '!' }]);

      // Simulate reload: drop in-memory state, keep localStorage. The next
      // edit goes through loadDoc → clone(A.load(bytes), { author }) — a
      // plain A.load(bytes, { author }) would silently drop the author.
      _resetForTesting({ keepStorage: true });
      _setHandleGetterForTesting((path: string) => (path === PATH ? handle : null));
      _setAuthorGetterForTesting(() => TEST_AUTHOR);

      applyBranchEdits(PATH, meta.id, [{ rangeOffset: 12, rangeLength: 0, text: '?' }]);
      expect(await mergeBranchToMain(PATH, meta.id)).toBe(true);

      const keys = resolveAttributionKeys(handle.doc() as A.Doc<TextDoc>);
      expect(keys.filter((k) => k === TEST_AUTHOR)).toHaveLength(2);
    });

    it('stays authorless when there is no author (D8)', async () => {
      // Default getter: no connected sync client → null → no author.
      const meta = createBranch(PATH)!;
      applyBranchEdits(PATH, meta.id, [{ rangeOffset: 11, rangeLength: 0, text: '!' }]);

      expect(await mergeBranchToMain(PATH, meta.id)).toBe(true);

      const doc = handle.doc() as A.Doc<TextDoc>;
      for (const bytes of A.getAllChanges(doc)) {
        const decoded = A.decodeChange(bytes);
        expect(decoded.author ?? null).toBeNull();
        expect(A.getAuthorForActor(doc, decoded.actor) ?? null).toBeNull();
      }
    });
  });

  describe('getBranchSnapshot (useSyncExternalStore backing)', () => {
    it('returns the identical reference across reads without a mutation', () => {
      const first = getBranchSnapshot(PATH);
      expect(getBranchSnapshot(PATH)).toBe(first);
    });

    it('returns a new reference carrying the mutation after createBranch', () => {
      const before = getBranchSnapshot(PATH);
      const meta = createBranch(PATH)!;
      const after = getBranchSnapshot(PATH);
      expect(after).not.toBe(before);
      expect(after.branches).toEqual([meta]);
      expect(after.activeBranchId).toBe(meta.id);
    });

    it('returns a new reference after setActiveBranch and deleteBranch', () => {
      const meta = createBranch(PATH)!;
      const created = getBranchSnapshot(PATH);

      setActiveBranch(PATH, null);
      const backOnMain = getBranchSnapshot(PATH);
      expect(backOnMain).not.toBe(created);
      expect(backOnMain.activeBranchId).toBeNull();

      setActiveBranch(PATH, meta.id);
      deleteBranch(PATH, meta.id);
      const deleted = getBranchSnapshot(PATH);
      expect(deleted.branches).toEqual([]);
      expect(deleted.activeBranchId).toBeNull();
    });

    it('re-resolves when the path\'s docId appears without a notify', () => {
      // The handle for a file arrives on the sync client's schedule, not
      // branchService's: a snapshot taken while unresolved must not pin
      // the empty result once the docId becomes resolvable.
      _setHandleGetterForTesting(() => null);
      const unresolved = getBranchSnapshot(PATH);
      expect(unresolved.branches).toEqual([]);

      _setHandleGetterForTesting((path: string) => (path === PATH ? handle : null));
      createBranch(PATH, 'draft');
      const resolved = getBranchSnapshot(PATH);
      expect(resolved).not.toBe(unresolved);
      expect(resolved.branches).toHaveLength(1);
    });

    it('keeps snapshots per path independent', () => {
      const other = makeFakeHandle('other doc', 'doc-test-2');
      _setHandleGetterForTesting((path: string) =>
        path === PATH ? handle : path === 'other.qmd' ? other : null,
      );
      createBranch(PATH, 'draft');
      expect(getBranchSnapshot(PATH).branches).toHaveLength(1);
      expect(getBranchSnapshot('other.qmd').branches).toEqual([]);
      expect(getBranchSnapshot('other.qmd').activeBranchId).toBeNull();
    });
  });

  describe('local-editor IndexedDB persistence', () => {
    async function reloadLocalBranches(author?: string): Promise<void> {
      (await getDb()).close();
      resetDbPromise();
      _resetForTesting({ keepStorage: true });
      _setHandleGetterForTesting((path: string) => (path === PATH ? handle : null));
      if (author) _setAuthorGetterForTesting(() => author);
      await initializeBranchService();
    }

    beforeEach(() => {
      vi.stubEnv('VITE_LOCAL_EDITOR', '1');
    });

    it('preloads every record before synchronous metadata and document reads', async () => {
      const first = { id: 'branch-a', name: 'First', createdAt: 1 };
      const second = { id: 'branch-b', name: 'Second', createdAt: 2 };
      await seedBranchRecord(handle.documentId, first, A.save(A.from<TextDoc>({ text: 'first' })));
      const db = await getDb();
      const tx = db.transaction([STORES.BRANCH_METADATA, STORES.BRANCH_DOCUMENTS], 'readwrite');
      tx.objectStore(STORES.BRANCH_METADATA).put({
        docId: handle.documentId,
        branches: [first, second],
      });
      tx.objectStore(STORES.BRANCH_DOCUMENTS).put(
        A.save(A.from<TextDoc>({ text: 'second' })),
        [handle.documentId, second.id],
      );
      await tx.done;
      const getAllKeys = vi.spyOn(IDBObjectStore.prototype, 'getAllKeys');
      const openCursor = vi.spyOn(IDBObjectStore.prototype, 'openCursor');

      await initializeBranchService();

      expect(getAllKeys).not.toHaveBeenCalled();
      expect(openCursor).toHaveBeenCalledOnce();
      expect(getBranches(PATH)).toEqual([first, second]);
      expect(getBranchText(PATH, first.id)).toBe('first');
      expect(getBranchText(PATH, second.id)).toBe('second');
      expect(localStorage.length).toBe(0);
    });

    it('writes binary documents directly and preserves metadata insertion order on immediate reload', async () => {
      const first = createBranch(PATH, 'First')!;
      applyBranchEdits(PATH, first.id, [{ rangeOffset: 0, rangeLength: 5, text: 'howdy' }]);
      const second = createBranch(PATH, 'Second')!;
      await whenIdle();

      const db = await getDb();
      const bytes = await db.get(STORES.BRANCH_DOCUMENTS, [handle.documentId, first.id]);
      expect(ArrayBuffer.isView(bytes)).toBe(true);
      expect(Object.prototype.toString.call(bytes)).toBe('[object Uint8Array]');
      expect(typeof bytes).not.toBe('string');
      expect((A.load<TextDoc>(bytes) as TextDoc).text).toBe('howdy world');

      await reloadLocalBranches();

      expect(getBranches(PATH).map(({ id }) => id)).toEqual([first.id, second.id]);
      expect(getBranchText(PATH, first.id)).toBe('howdy world');
      expect(getBranchText(PATH, second.id)).toBe('howdy world');
      expect(getActiveBranchId(PATH)).toBeNull();
    });

    it('tracks branch creation, edits, and deletion in the persistence revision', async () => {
      const initial = getPersistenceRevision();
      const branch = createBranch(PATH, 'Revision')!;
      expect(getPersistenceRevision()).toBeGreaterThan(initial);
      const created = getPersistenceRevision();

      applyBranchEdits(PATH, branch.id, [{ rangeOffset: 0, rangeLength: 0, text: 'edit' }]);
      expect(getPersistenceRevision()).toBeGreaterThan(created);
      const edited = getPersistenceRevision();

      deleteBranch(PATH, branch.id);
      expect(getPersistenceRevision()).toBeGreaterThan(edited);
      await whenIdle();
    });

    it('serializes multi-store creation and does not finish before tx.done', async () => {
      await initializeBranchService();
      const realDb = await getDb();
      const db = {
        transaction: realDb.transaction.bind(realDb),
        close: realDb.close.bind(realDb),
      } as IDBPDatabase;
      vi.mocked(getDb).mockResolvedValueOnce(db);
      const transaction = holdReadwriteTransaction(db);

      createBranch(PATH, 'Committed');
      const idle = whenIdle();
      const first = await Promise.race([
        idle.then(() => 'idle' as const),
        transaction.requested.then(() => 'transaction' as const),
      ]);

      expect(first).toBe('transaction');
      expect(db.transaction).toHaveBeenCalledWith(
        [STORES.BRANCH_METADATA, STORES.BRANCH_DOCUMENTS],
        'readwrite',
      );
      transaction.release();
      await idle;
    });

    it.each([
      ['quota', new DOMException('Storage full', 'QuotaExceededError')],
      ['security', new DOMException('Storage denied', 'SecurityError')],
    ])('reports %s write failures and leaves later durable metadata consistent', async (_label, failure) => {
      await initializeBranchService();
      const db = await getDb();
      const transaction = db.transaction.bind(db);
      let nextFailure: unknown = failure;
      vi.spyOn(db, 'transaction').mockImplementation((storeNames, mode, options) => {
        if (nextFailure) {
          const error = nextFailure;
          nextFailure = null;
          throw error;
        }
        return transaction(storeNames, mode, options);
      });

      createBranch(PATH, 'Failed');
      const later = createBranch(PATH, 'Also unsaved')!;
      await expect(whenIdle()).rejects.toThrow(AggregateError);
      expect(persistenceReporter.getSnapshot()).toEqual({ operation: 'save', error: failure });

      await expect(whenIdle()).rejects.toThrow(AggregateError);
      expect(await db.get(STORES.BRANCH_DOCUMENTS, [handle.documentId, later.id])).toBeUndefined();
      expect(await db.get(STORES.BRANCH_METADATA, handle.documentId)).toBeUndefined();
      await reloadLocalBranches();
      expect(getBranches(PATH)).toEqual([]);
    });

    it('rejects an aborted multi-store commit without retaining partial records', async () => {
      await initializeBranchService();
      const db = await getDb();
      abortNextPut();

      const failed = createBranch(PATH, 'Aborted')!;
      await expect(whenIdle()).rejects.toThrow(AggregateError);

      expect(await db.get(STORES.BRANCH_METADATA, handle.documentId)).toBeUndefined();
      expect(await db.get(STORES.BRANCH_DOCUMENTS, [handle.documentId, failed.id])).toBeUndefined();
      expect(persistenceReporter.getSnapshot()).toMatchObject({
        operation: 'save',
        error: expect.objectContaining({ name: 'AbortError' }),
      });
    });

    it.each([
      ['malformed', 'not-a-byte-array'],
      ['corrupt', new Uint8Array([1, 2, 3, 4])],
    ])('rejects and reports %s persisted bytes', async (_label, bytes) => {
      await seedBranchRecord(
        handle.documentId,
        { id: 'broken', name: 'Broken', createdAt: 1 },
        bytes,
      );

      await expect(initializeBranchService()).rejects.toThrow();
      expect(persistenceReporter.getSnapshot()).toMatchObject({ operation: 'load' });
    });

    it('rejects branch metadata whose document bytes are missing', async () => {
      const db = await getDb();
      await db.put(STORES.BRANCH_METADATA, {
        docId: handle.documentId,
        branches: [{ id: 'missing', name: 'Missing', createdAt: 1 }],
      });

      await expect(initializeBranchService()).rejects.toThrow('Missing branch document');
      expect(persistenceReporter.getSnapshot()).toMatchObject({ operation: 'load' });
    });

    it('rejects and reports a security failure during preload', async () => {
      const db = await getDb();
      const failure = new DOMException('Read denied', 'SecurityError');
      vi.spyOn(db, 'transaction').mockImplementation(() => { throw failure; });

      await expect(initializeBranchService()).rejects.toBe(failure);
      expect(persistenceReporter.getSnapshot()).toEqual({ operation: 'load', error: failure });
    });

    it('deletes one branch atomically from metadata and bytes', async () => {
      await initializeBranchService();
      const first = createBranch(PATH, 'First')!;
      const second = createBranch(PATH, 'Second')!;
      await whenIdle();

      deleteBranch(PATH, first.id);
      await whenIdle();

      const db = await getDb();
      expect(await db.get(STORES.BRANCH_METADATA, handle.documentId)).toEqual({
        docId: handle.documentId,
        branches: [second],
      });
      expect(await db.get(STORES.BRANCH_DOCUMENTS, [handle.documentId, first.id])).toBeUndefined();
      const secondBytes = await db.get(STORES.BRANCH_DOCUMENTS, [handle.documentId, second.id]);
      expect(ArrayBuffer.isView(secondBytes)).toBe(true);
      expect(Object.prototype.toString.call(secondBytes)).toBe('[object Uint8Array]');
    });

    it('bulk deletes every branch for a document ID without touching another document', async () => {
      await initializeBranchService();
      const other = makeFakeHandle('other', 'doc-test-2');
      _setHandleGetterForTesting((path: string) =>
        path === PATH ? handle : path === 'other.qmd' ? other : null,
      );
      createBranch(PATH, 'First');
      createBranch(PATH, 'Second');
      const kept = createBranch('other.qmd', 'Kept')!;
      await whenIdle();

      deleteBranchesForDocument(handle.documentId);
      await whenIdle();

      expect(getBranches(PATH)).toEqual([]);
      expect(getActiveBranchId(PATH)).toBeNull();
      expect(getBranches('other.qmd')).toEqual([kept]);
      const db = await getDb();
      expect(await db.get(STORES.BRANCH_METADATA, handle.documentId)).toBeUndefined();
      expect(await db.getAllKeys(STORES.BRANCH_DOCUMENTS)).toEqual([[other.documentId, kept.id]]);
    });

    it('clears the active branch after the file handle is gone so a recreated path starts on main', async () => {
      await initializeBranchService();
      createBranch(PATH, 'Deleted');
      await whenIdle();
      _setHandleGetterForTesting(() => null);

      deleteBranchesForDocument(handle.documentId);
      await whenIdle();

      expect(getActiveBranchId(PATH)).toBeNull();
      const replacement = makeFakeHandle('replacement', 'doc-test-replacement');
      _setHandleGetterForTesting((path: string) => (path === PATH ? replacement : null));
      const branch = createBranch(PATH, 'Replacement branch');
      expect(branch).not.toBeNull();
      expect(getBranchText(PATH, branch!.id)).toBe('replacement');
      await whenIdle();
    });

    it('preserves stable-author attribution across a durable reload', async () => {
      _setAuthorGetterForTesting(() => TEST_AUTHOR);
      await initializeBranchService();
      const meta = createBranch(PATH, 'Attributed')!;
      applyBranchEdits(PATH, meta.id, [{ rangeOffset: 11, rangeLength: 0, text: '!' }]);
      await whenIdle();
      await reloadLocalBranches(TEST_AUTHOR);

      applyBranchEdits(PATH, meta.id, [{ rangeOffset: 12, rangeLength: 0, text: '?' }]);
      expect(await mergeBranchToMain(PATH, meta.id)).toBe(true);

      const keys = resolveAttributionKeys(handle.doc() as A.Doc<TextDoc>);
      expect(keys.filter((key) => key === TEST_AUTHOR)).toHaveLength(2);
    });

    it('flushes merged main before deleting the durable branch', async () => {
      await initializeBranchService();
      const meta = createBranch(PATH, 'Durable merge')!;
      applyBranchEdits(PATH, meta.id, [{ rangeOffset: 6, rangeLength: 5, text: 'branch' }]);
      await whenIdle();
      let finishFlush!: () => void;
      vi.mocked(flush).mockImplementation(() => new Promise<void>((resolve) => {
        finishFlush = resolve;
      }));

      const merging = mergeBranchToMain(PATH, meta.id);

      expect(flush).toHaveBeenCalledOnce();
      expect(getBranchText(PATH, meta.id)).toBe('hello branch');
      const db = await getDb();
      expect(await db.get(STORES.BRANCH_DOCUMENTS, [handle.documentId, meta.id])).toBeDefined();
      finishFlush();
      await expect(merging).resolves.toBe(true);
      await whenIdle();
      expect(getBranches(PATH)).toEqual([]);
      expect(await db.get(STORES.BRANCH_DOCUMENTS, [handle.documentId, meta.id])).toBeUndefined();
    });

    it('merges branch edits made while the main flush is pending', async () => {
      await initializeBranchService();
      const meta = createBranch(PATH, 'Concurrent merge')!;
      applyBranchEdits(PATH, meta.id, [{ rangeOffset: 6, rangeLength: 5, text: 'branch' }]);
      await whenIdle();
      let finishFirstFlush!: () => void;
      vi.mocked(flush)
        .mockImplementationOnce(() => new Promise<void>((resolve) => {
          finishFirstFlush = resolve;
        }))
        .mockResolvedValue(undefined);

      const merging = mergeBranchToMain(PATH, meta.id);
      applyBranchEdits(PATH, meta.id, [{ rangeOffset: 12, rangeLength: 0, text: '!' }]);
      finishFirstFlush();
      await expect(merging).resolves.toBe(true);

      expect(flush).toHaveBeenCalledTimes(2);
      expect((handle.doc() as TextDoc).text).toBe('hello branch!');
    });

    it('retains the durable branch when flushing merged main fails', async () => {
      await initializeBranchService();
      const meta = createBranch(PATH, 'Retained merge')!;
      applyBranchEdits(PATH, meta.id, [{ rangeOffset: 6, rangeLength: 5, text: 'branch' }]);
      await whenIdle();
      const failure = new Error('main flush failed');
      vi.mocked(flush).mockRejectedValue(failure);

      await expect(mergeBranchToMain(PATH, meta.id)).resolves.toBe(false);

      expect(getBranchText(PATH, meta.id)).toBe('hello branch');
      const db = await getDb();
      expect(await db.get(STORES.BRANCH_DOCUMENTS, [handle.documentId, meta.id])).toBeDefined();
      expect(persistenceReporter.getSnapshot()).toEqual({ operation: 'flush', error: failure });
    });
  });

  describe('storage mode controls', () => {
    it.each(['hub', 'preview'] as const)('%s mode retains localStorage and never opens branch IndexedDB', async (mode) => {
      if (mode === 'preview') {
        vi.stubEnv('VITE_PREVIEW_EMBED', '1');
        vi.stubEnv('VITE_EPHEMERAL_STORAGE', '1');
      }
      const open = vi.spyOn(indexedDB, 'open');

      await initializeBranchService();
      const meta = createBranch(PATH, mode)!;

      expect(open).not.toHaveBeenCalled();
      expect(localStorage.getItem(`qh-doc-branches:${handle.documentId}`)).toContain(meta.id);
      expect(localStorage.getItem(`qh-branch-doc:${handle.documentId}:${meta.id}`)).toEqual(
        expect.any(String),
      );
      await expect(whenIdle()).resolves.toBeUndefined();
    });

    it('does not copy existing hub localStorage records into local-editor IndexedDB', async () => {
      const hubBranch = createBranch(PATH, 'Hub')!;
      vi.stubEnv('VITE_LOCAL_EDITOR', '1');
      _resetForTesting({ keepStorage: true });
      _setHandleGetterForTesting((path: string) => (path === PATH ? handle : null));

      await initializeBranchService();

      expect(getBranches(PATH)).toEqual([]);
      expect(localStorage.getItem(`qh-doc-branches:${handle.documentId}`)).toContain(hubBranch.id);
      expect(await (await getDb()).getAll(STORES.BRANCH_METADATA)).toEqual([]);

      createBranch(PATH, 'Local');
      await whenIdle();
      vi.stubEnv('VITE_LOCAL_EDITOR', '');
      _resetForTesting({ keepStorage: true });
      _setHandleGetterForTesting((path: string) => (path === PATH ? handle : null));
      expect(getBranches(PATH)).toEqual([hubBranch]);
      expect(getBranchText(PATH, hubBranch.id)).toBe('hello world');
    });

    it('does not migrate records when the origin database changes', async () => {
      vi.stubEnv('VITE_LOCAL_EDITOR', '1');
      await initializeBranchService();
      createBranch(PATH, 'Original origin');
      await whenIdle();
      (await getDb()).close();
      resetDbPromise();
      _resetForTesting({ keepStorage: true });
      Object.defineProperty(globalThis, 'indexedDB', {
        value: new IDBFactory(),
        configurable: true,
        writable: true,
      });
      _setHandleGetterForTesting((path: string) => (path === PATH ? handle : null));

      await initializeBranchService();

      expect(getBranches(PATH)).toEqual([]);
      expect(await (await getDb()).getAll(STORES.BRANCH_METADATA)).toEqual([]);
      expect(localStorage.length).toBe(0);
    });
  });
});
