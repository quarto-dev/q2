/**
 * @vitest-environment jsdom
 *
 * useCollectionSets.retry(): after a failed root connect (status 'error'),
 * re-read the pointers and re-enter the state machine, so the retry card
 * that replaced the setup form (bd-4h1hv60p) has something to call.
 *
 * Plan: claude-notes/plans/2026-09-15-auto-create-project-set-on-first-run.md
 */
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { renderHook, act, cleanup, waitFor } from '@testing-library/react';

vi.mock('../services/projectSetStorage', () => ({
  getCollectionPointers: vi.fn(),
  addCollectionPointer: vi.fn(async () => {}),
  removeCollectionPointer: vi.fn(async () => {}),
  setProjectSetPointer: vi.fn(async () => {}),
}));
vi.mock('../services/projectSetService', () => ({
  setProjectSetHandlers: vi.fn(),
  connectCollections: vi.fn(),
  connectCollection: vi.fn(),
  createCollection: vi.fn(),
  flush: vi.fn(async () => {}),
  listCollections: vi.fn(() => []),
  listProjects: vi.fn(() => []),
  renameCollection: vi.fn(),
  getProjectSetDocId: vi.fn(() => null),
  addProjectsBulk: vi.fn(() => 0),
}));
vi.mock('../services/projectStorage', () => ({
  listProjects: vi.fn(async () => []),
}));
vi.mock('../services/projectSetReconciler', () => ({
  reconcileIntoConnectedProjectSet: vi.fn(async () => 0),
  importProjectsAndReconcile: vi.fn(),
}));
vi.mock('../services/localDurability', () => ({
  isLocalEditor: vi.fn(() => false),
  reportLocalFlush: vi.fn(async (barrier: () => Promise<void>) => barrier()),
}));

import { useCollectionSets } from './useCollectionSets';
import * as projectSetStorage from '../services/projectSetStorage';
import * as projectSetService from '../services/projectSetService';
import * as projectStorage from '../services/projectStorage';
import { importProjectsAndReconcile, reconcileIntoConnectedProjectSet } from '../services/projectSetReconciler';
import { isLocalEditor } from '../services/localDurability';
import { LOCAL_EDITOR_SYNC_SERVER } from '../services/repositoryPolicy';

const ROOT = { projectSetDocId: 'automerge:root', syncServer: 'ws://hub/ws' };
const rootSnapshot = {
  docId: ROOT.projectSetDocId,
  syncServer: ROOT.syncServer,
  name: 'My projects',
  entries: [],
  isRoot: true,
};

beforeEach(() => {
  vi.mocked(projectSetStorage.getCollectionPointers).mockResolvedValue([ROOT]);
  vi.mocked(projectSetService.listCollections).mockReturnValue([rootSnapshot]);
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  vi.unstubAllEnvs();
  localStorage.clear();
});

describe('useCollectionSets lifecycle', () => {
  it('does not initialize while disabled', () => {
    renderHook(() => useCollectionSets(false));

    expect(projectSetStorage.getCollectionPointers).not.toHaveBeenCalled();
  });

  it('does not connect collections when a pending pointer read completes after disable', async () => {
    let resolvePointers!: (value: typeof ROOT[]) => void;
    vi.mocked(projectSetStorage.getCollectionPointers).mockReturnValue(
      new Promise((resolve) => { resolvePointers = resolve; }),
    );
    const { rerender } = renderHook(
      ({ enabled }) => useCollectionSets(enabled),
      { initialProps: { enabled: true } },
    );
    expect(projectSetStorage.getCollectionPointers).toHaveBeenCalledTimes(1);

    rerender({ enabled: false });
    resolvePointers([ROOT]);
    await act(async () => { await Promise.resolve(); });

    expect(projectSetService.connectCollections).not.toHaveBeenCalled();
  });

  it('ignores a collection connection that completes after disable', async () => {
    let resolveConnect!: (value: { connected: typeof rootSnapshot[]; failed: [] }) => void;
    vi.mocked(projectSetService.connectCollections).mockReturnValue(
      new Promise((resolve) => { resolveConnect = resolve; }),
    );
    const { result, rerender } = renderHook(
      ({ enabled }) => useCollectionSets(enabled),
      { initialProps: { enabled: true } },
    );
    await waitFor(() => expect(projectSetService.connectCollections).toHaveBeenCalledTimes(1));

    rerender({ enabled: false });
    vi.mocked(projectSetService.listCollections).mockClear();
    resolveConnect({ connected: [rootSnapshot], failed: [] });
    await act(async () => { await Promise.resolve(); });

    expect(result.current[0].status).toBe('connecting');
    expect(projectSetService.listCollections).not.toHaveBeenCalled();
  });
});

describe('useCollectionSets local durability', () => {
  it('flushes a new collection and its pointer before resolving', async () => {
    vi.mocked(isLocalEditor).mockReturnValue(true);
    vi.mocked(projectSetService.connectCollections).mockResolvedValue({
      connected: [rootSnapshot],
      failed: [],
    });
    vi.mocked(projectSetService.createCollection).mockResolvedValue('automerge:team');
    const { result } = renderHook(() => useCollectionSets());
    await waitFor(() => expect(result.current[0].status).toBe('connected'));

    await act(async () => {
      await result.current[1].createCollection('Team');
    });

    expect(projectSetStorage.addCollectionPointer).toHaveBeenCalledWith({
      projectSetDocId: 'automerge:team',
      syncServer: ROOT.syncServer,
    });
    expect(projectSetService.flush).toHaveBeenCalledOnce();
    expect(vi.mocked(projectSetStorage.addCollectionPointer).mock.invocationCallOrder[0])
      .toBeLessThan(vi.mocked(projectSetService.flush).mock.invocationCallOrder[0]!);
  });
});

describe('useCollectionSets local workspace policy', () => {
  beforeEach(() => {
    vi.stubEnv('VITE_LOCAL_EDITOR', '1');
    vi.stubEnv('VITE_PREVIEW_EMBED', '0');
    vi.mocked(isLocalEditor).mockReturnValue(true);
    vi.mocked(projectSetService.connectCollections).mockResolvedValue({
      connected: [{ ...rootSnapshot, syncServer: LOCAL_EDITOR_SYNC_SERVER }],
      failed: [],
    });
    vi.mocked(projectSetService.listCollections).mockReturnValue([
      { ...rootSnapshot, syncServer: LOCAL_EDITOR_SYNC_SERVER },
    ]);
    vi.mocked(projectSetService.createCollection).mockResolvedValue('automerge:new-root');
  });

  it('treats a browser with legacy project rows as fresh without reading or migrating them', async () => {
    vi.mocked(projectSetStorage.getCollectionPointers).mockResolvedValue([]);

    const { result } = renderHook(() => useCollectionSets());

    await waitFor(() => expect(result.current[0].status).toBe('needs-setup'));
    expect(projectStorage.listProjects).not.toHaveBeenCalled();
    expect(result.current[0].legacyProjects).toEqual([]);
  });

  it('skips share reconciliation and legacy collection migration, and retains the local sentinel', async () => {
    localStorage.setItem('qh-collections-v1', JSON.stringify([
      { id: 'legacy', name: 'Legacy', projectIds: ['automerge:old'] },
    ]));

    const { result } = renderHook(() => useCollectionSets());

    await waitFor(() => expect(result.current[0].status).toBe('connected'));
    expect(reconcileIntoConnectedProjectSet).not.toHaveBeenCalled();
    expect(projectSetService.createCollection).not.toHaveBeenCalled();
    expect(localStorage.getItem('qh-collections-v1')).not.toBeNull();
    expect(result.current[1].getSyncServer()).toBe(LOCAL_EDITOR_SYNC_SERVER);
  });

  it('flushes a newly created local root before publishing its pointers', async () => {
    vi.mocked(projectSetStorage.getCollectionPointers).mockResolvedValue([]);
    localStorage.setItem('qh-collections-v1', JSON.stringify([]));
    const { result } = renderHook(() => useCollectionSets());
    await waitFor(() => expect(result.current[0].status).toBe('needs-setup'));

    await act(async () => {
      await result.current[1].createProjectSet('wss://remote.example');
    });

    expect(projectSetService.createCollection).toHaveBeenCalledWith(
      LOCAL_EDITOR_SYNC_SERVER,
      'My projects',
    );
    expect(projectSetService.flush).toHaveBeenCalledOnce();
    const flushOrder = vi.mocked(projectSetService.flush).mock.invocationCallOrder[0]!;
    expect(vi.mocked(projectSetService.createCollection).mock.invocationCallOrder[0]!)
      .toBeLessThan(flushOrder);
    expect(flushOrder).toBeLessThan(
      vi.mocked(projectSetStorage.addCollectionPointer).mock.invocationCallOrder[0]!,
    );
    expect(flushOrder).toBeLessThan(
      vi.mocked(projectSetStorage.setProjectSetPointer).mock.invocationCallOrder[0]!,
    );
    expect(projectSetStorage.addCollectionPointer).toHaveBeenCalledWith({
      projectSetDocId: 'automerge:new-root',
      syncServer: LOCAL_EDITOR_SYNC_SERVER,
    });
    expect(projectSetStorage.setProjectSetPointer).toHaveBeenCalledWith(
      'automerge:new-root',
      LOCAL_EDITOR_SYNC_SERVER,
    );
    expect(localStorage.getItem('qh-collections-v1')).not.toBeNull();
  });

  it('never imports legacy project rows through the migration action in local mode', async () => {
    vi.mocked(projectSetStorage.getCollectionPointers).mockResolvedValue([]);
    const { result } = renderHook(() => useCollectionSets());
    await waitFor(() => expect(result.current[0].status).toBe('needs-setup'));

    await act(async () => {
      await result.current[1].migrateProjects('wss://remote.example');
    });

    expect(projectStorage.listProjects).not.toHaveBeenCalled();
    expect(projectSetService.addProjectsBulk).not.toHaveBeenCalled();
    expect(projectSetStorage.addCollectionPointer).toHaveBeenCalledWith({
      projectSetDocId: 'automerge:new-root',
      syncServer: LOCAL_EDITOR_SYNC_SERVER,
    });
  });

  it('rewrites imported project and collection pointers to the local sentinel', async () => {
    vi.mocked(importProjectsAndReconcile).mockResolvedValue({
      imported: 1,
      reconciled: 1,
      connected: true,
    });
    const { result } = renderHook(() => useCollectionSets());
    await waitFor(() => expect(result.current[0].status).toBe('connected'));
    const imported = JSON.stringify({
      schemaVersion: 5,
      projects: [{
        id: 'p1',
        indexDocId: 'automerge:p1',
        syncServer: 'wss://remote.example',
        description: 'Imported',
        createdAt: '2026-12-01T00:00:00.000Z',
        lastAccessed: '2026-12-01T00:00:00.000Z',
      }],
      collections: [{
        projectSetDocId: 'automerge:team',
        syncServer: 'wss://remote.example',
        name: 'Team',
      }],
    });

    await act(async () => {
      await result.current[1].importProjects(imported);
    });

    const json = vi.mocked(importProjectsAndReconcile).mock.calls[0][0];
    const sanitized = JSON.parse(json) as {
      projects: Array<{ syncServer: string }>;
      collections: Array<{ syncServer: string }>;
    };
    expect(sanitized.projects[0].syncServer).toBe(LOCAL_EDITOR_SYNC_SERVER);
    expect(sanitized.collections[0].syncServer).toBe(LOCAL_EDITOR_SYNC_SERVER);
  });
});

describe('useCollectionSets.retry', () => {
  it('re-reads the pointers and connects after a failed root connect', async () => {
    vi.mocked(projectSetService.connectCollections)
      .mockResolvedValueOnce({
        connected: [],
        failed: [{ pointer: ROOT, error: 'sync server unreachable' }],
      })
      .mockResolvedValueOnce({ connected: [rootSnapshot], failed: [] });

    const { result } = renderHook(() => useCollectionSets());

    await waitFor(() => expect(result.current[0].status).toBe('error'));
    expect(result.current[0].error).toBe('sync server unreachable');

    await act(async () => {
      await result.current[1].retry();
    });

    await waitFor(() => expect(result.current[0].status).toBe('connected'));
    expect(result.current[0].error).toBeNull();
    expect(projectSetStorage.getCollectionPointers).toHaveBeenCalledTimes(2);
    expect(projectSetService.connectCollections).toHaveBeenCalledTimes(2);
  });

  it('passes through loading so a fresh browser re-enters needs-setup', async () => {
    // A failed silent create leaves status 'error' with no pointer written;
    // retry must land back on needs-setup so the auto-establish hook can
    // fire again (it re-arms whenever status passes through 'loading').
    vi.mocked(projectSetStorage.getCollectionPointers).mockResolvedValue([]);

    const { result } = renderHook(() => useCollectionSets());
    await waitFor(() => expect(result.current[0].status).toBe('needs-setup'));

    vi.mocked(projectSetService.createCollection).mockRejectedValueOnce(new Error('offline'));
    await act(async () => {
      await result.current[1].createProjectSet('ws://hub/ws');
    });
    expect(result.current[0].status).toBe('error');

    // Kick off the retry without flushing its continuation: the synchronous
    // part must already have published 'loading', which is what re-arms
    // useAutoEstablishRoot.
    let pending!: Promise<void>;
    act(() => {
      pending = result.current[1].retry();
    });
    expect(result.current[0].status).toBe('loading');

    await act(async () => {
      await pending;
    });
    await waitFor(() => expect(result.current[0].status).toBe('needs-setup'));
    expect(result.current[0].error).toBeNull();
  });
});
