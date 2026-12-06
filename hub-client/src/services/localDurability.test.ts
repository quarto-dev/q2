import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PersistenceReporter } from './indexedDbPersistence';

const mocks = vi.hoisted(() => ({
  local: true,
  flush: vi.fn<() => Promise<void>>(),
  disconnect: vi.fn(),
  inventory: vi.fn(),
  branchIdle: vi.fn<() => Promise<void>>(),
  branchRevision: vi.fn<() => number>(),
  collectionFlush: vi.fn<() => Promise<void>>(),
  collections: vi.fn(),
}));

vi.mock('./editorRuntime', () => ({
  resolveEditorRuntime: () => ({ kind: mocks.local ? 'local-editor' : 'hub-unauthenticated' }),
}));

vi.mock('@quarto/preview-runtime', () => ({
  flush: mocks.flush,
  disconnect: mocks.disconnect,
  getDocInventory: mocks.inventory,
}));

vi.mock('./branchService', () => ({
  whenIdle: mocks.branchIdle,
  getPersistenceRevision: mocks.branchRevision,
}));

vi.mock('./projectSetService', () => ({
  flush: mocks.collectionFlush,
  listCollections: mocks.collections,
}));

import {
  disconnectProjectForRuntime,
  flushLocalProject,
  flushLocalSave,
  reportLocalFlush,
} from './localDurability';

const entry = (heads: string[]) => [{
  docId: 'index-1',
  role: 'index',
  path: null,
  handleState: 'ready',
  heads,
  unavailableMarker: false,
}];

beforeEach(() => {
  vi.clearAllMocks();
  mocks.local = true;
  mocks.flush.mockResolvedValue(undefined);
  mocks.disconnect.mockResolvedValue(undefined);
  mocks.inventory.mockReturnValue(entry(['head-a']));
  mocks.branchIdle.mockResolvedValue(undefined);
  mocks.branchRevision.mockReturnValue(0);
  mocks.collectionFlush.mockResolvedValue(undefined);
  mocks.collections.mockReturnValue([]);
});

describe('local durability reporting', () => {
  it('routes a Repo.flush-level failure through PersistenceReporter and rejects', async () => {
    const reporter = new PersistenceReporter();
    const failure = new Error('Repo.flush failed');
    mocks.flush.mockRejectedValue(failure);

    await expect(flushLocalProject(reporter)).rejects.toBe(failure);

    expect(reporter.getSnapshot()).toEqual({ operation: 'flush', error: failure });
  });

  it('reports project-set barriers through the same seam', async () => {
    const reporter = new PersistenceReporter();
    const failure = new Error('collection flush failed');

    await expect(reportLocalFlush(() => Promise.reject(failure), reporter)).rejects.toBe(failure);

    expect(reporter.getSnapshot()).toEqual({ operation: 'flush', error: failure });
  });

  it('uses flushing disconnect only in the local editor', async () => {
    await disconnectProjectForRuntime();
    expect(mocks.disconnect).toHaveBeenCalledWith({ flush: true });

    mocks.local = false;
    await disconnectProjectForRuntime();
    expect(mocks.disconnect).toHaveBeenLastCalledWith();
  });

  it('drains branch writes at local save and disconnect boundaries only', async () => {
    await flushLocalProject();
    expect(mocks.branchIdle).toHaveBeenCalledOnce();

    await disconnectProjectForRuntime();
    expect(mocks.branchIdle).toHaveBeenCalledTimes(3);
    expect(mocks.branchIdle.mock.invocationCallOrder[1]).toBeLessThan(
      mocks.disconnect.mock.invocationCallOrder[0],
    );
    expect(mocks.branchIdle.mock.invocationCallOrder[2]).toBeGreaterThan(
      mocks.disconnect.mock.invocationCallOrder[0],
    );

    mocks.branchIdle.mockClear();
    mocks.flush.mockClear();
    mocks.local = false;
    await flushLocalProject();
    await disconnectProjectForRuntime();
    expect(mocks.branchIdle).not.toHaveBeenCalled();
    expect(mocks.flush).not.toHaveBeenCalled();
  });

  it('drains a branch edit that arrives while the project disconnect is flushing', async () => {
    mocks.disconnect.mockImplementation(async () => {
      mocks.branchRevision.mockReturnValue(1);
    });

    await disconnectProjectForRuntime();

    expect(mocks.branchIdle).toHaveBeenCalledTimes(2);
    expect(mocks.branchIdle.mock.invocationCallOrder[1]).toBeGreaterThan(
      mocks.disconnect.mock.invocationCallOrder[0],
    );
  });

  it('rejects a save when the branch transaction barrier fails', async () => {
    const reporter = new PersistenceReporter();
    const failure = new AggregateError([new Error('branch commit failed')]);
    mocks.branchIdle.mockRejectedValue(failure);

    await expect(flushLocalProject(reporter)).rejects.toBe(failure);
    expect(reporter.getSnapshot()).toEqual({ operation: 'flush', error: failure });
  });

  it('starts every independent save barrier before waiting for any of them', async () => {
    let finishProject!: () => void;
    let finishCollections!: () => void;
    let finishBranches!: () => void;
    mocks.flush.mockReturnValue(new Promise<void>((resolve) => { finishProject = resolve; }));
    mocks.collectionFlush.mockReturnValue(new Promise<void>((resolve) => { finishCollections = resolve; }));
    mocks.branchIdle.mockReturnValue(new Promise<void>((resolve) => { finishBranches = resolve; }));

    const flushing = flushLocalProject();
    const started = [
      mocks.flush.mock.calls.length,
      mocks.collectionFlush.mock.calls.length,
      mocks.branchIdle.mock.calls.length,
    ];
    finishProject();
    finishCollections();
    finishBranches();
    await flushing;

    expect(started).toEqual([1, 1, 1]);
  });

  it('runs the other save barriers when the project barrier rejects', async () => {
    const reporter = new PersistenceReporter();
    const failure = new Error('project flush failed');
    let finishCollections!: () => void;
    let finishBranches!: () => void;
    mocks.flush.mockRejectedValue(failure);
    mocks.collectionFlush.mockReturnValue(new Promise<void>((resolve) => { finishCollections = resolve; }));
    mocks.branchIdle.mockReturnValue(new Promise<void>((resolve) => { finishBranches = resolve; }));

    const flushing = flushLocalProject(reporter);
    const started = [
      mocks.flush.mock.calls.length,
      mocks.collectionFlush.mock.calls.length,
      mocks.branchIdle.mock.calls.length,
    ];
    finishCollections();
    finishBranches();

    await expect(flushing).rejects.toBe(failure);
    expect(started).toEqual([1, 1, 1]);
  });
});

describe('local save revision guard', () => {
  it('keeps the save dirty when any document heads change during the barrier', async () => {
    let finish!: () => void;
    mocks.flush.mockImplementation(() => new Promise<void>((resolve) => {
      finish = () => {
        mocks.inventory.mockReturnValue(entry(['head-b']));
        resolve();
      };
    }));

    const saving = flushLocalSave();
    await vi.waitFor(() => expect(mocks.flush).toHaveBeenCalledOnce());
    finish();

    await expect(saving).resolves.toBe(false);
  });

  it('flushes collection edits and keeps the save dirty when one arrives during the barrier', async () => {
    let finish!: () => void;
    mocks.collectionFlush.mockImplementation(() => new Promise<void>((resolve) => {
      finish = () => {
        mocks.collections.mockReturnValue([{ docId: 'collection-1', name: 'Renamed' }]);
        resolve();
      };
    }));

    const saving = flushLocalSave();
    await vi.waitFor(() => expect(mocks.collectionFlush).toHaveBeenCalledOnce());
    finish();

    await expect(saving).resolves.toBe(false);
  });

  it('keeps the save dirty when a branch edit arrives during the barrier', async () => {
    let finish!: () => void;
    mocks.branchIdle.mockImplementation(() => new Promise<void>((resolve) => {
      finish = () => {
        mocks.branchRevision.mockReturnValue(1);
        resolve();
      };
    }));

    const saving = flushLocalSave();
    await vi.waitFor(() => expect(mocks.branchIdle).toHaveBeenCalledOnce());
    finish();

    await expect(saving).resolves.toBe(false);
  });

  it('allows a saved result only when the revision is unchanged', async () => {
    await expect(flushLocalSave()).resolves.toBe(true);
    expect(mocks.inventory).toHaveBeenCalledTimes(2);
  });

  it('does not report saved while an earlier persistence failure remains sticky', async () => {
    const reporter = new PersistenceReporter();
    reporter.report({ operation: 'save', error: new Error('earlier quota failure') });

    await expect(flushLocalSave(reporter)).resolves.toBe(false);
  });
});
