/**
 * @vitest-environment jsdom
 */

import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { FileEntry, ProjectEntry } from '@quarto/preview-renderer/types/project';
import type { ActorIdentity, CaptureRef } from '@quarto/preview-runtime';
import type { setSyncHandlers } from '@quarto/preview-runtime';
import type { CollectionSetsActions, CollectionSetsState } from './useCollectionSets';
import { useWorkspaceProjectLifecycle } from './useWorkspaceProjectLifecycle';

const h = vi.hoisted(() => ({
  handlers: null as Parameters<typeof setSyncHandlers>[0] | null,
  connectionOptions: null as {
    setIsOnline: (online: boolean) => void;
    setConnectionError: (error: string | null) => void;
  } | null,
  connect: vi.fn(),
  disconnect: vi.fn(),
  disconnectProjectSet: vi.fn(),
  isLocalEditor: vi.fn(),
}));

vi.mock('@quarto/preview-runtime', () => ({
  connect: h.connect,
  disconnect: h.disconnect,
  setSyncHandlers: (handlers: Parameters<typeof setSyncHandlers>[0]) => {
    h.handlers = handlers;
  },
  getFileContent: (path: string) => `content:${path}`,
  createNewProject: vi.fn(),
}));

vi.mock('../services/connectionHandlers', () => ({
  createConnectionChangeHandler: (options: typeof h.connectionOptions) => {
    h.connectionOptions = options;
    return vi.fn();
  },
}));

vi.mock('../services/repositoryPolicy', () => ({
  repositoryConnectionPolicy: (syncServer: string) => ({ resolvedSyncServer: syncServer, syncServer }),
}));

vi.mock('../services/localDurability', () => ({
  disconnectProjectForRuntime: vi.fn(),
  isLocalEditor: h.isLocalEditor,
  reportLocalFlush: vi.fn(),
}));

vi.mock('../services/indexedDbPersistence', () => ({
  persistenceReporter: { report: vi.fn() },
}));

vi.mock('../services/projectSetService', () => ({
  disconnect: h.disconnectProjectSet,
  flush: vi.fn(),
}));

const projectA: ProjectEntry = {
  id: 'project-a',
  indexDocId: 'automerge:a',
  syncServer: 'wss://a.example.com',
  description: 'Project A',
  createdAt: '2026-01-01T00:00:00.000Z',
  lastAccessed: '2026-01-01T00:00:00.000Z',
};
const projectB = { ...projectA, id: 'project-b', indexDocId: 'automerge:b', description: 'Project B' };
const fileA: FileEntry = { path: 'a.qmd', docId: 'doc-a' };
const fileB: FileEntry = { path: 'b.qmd', docId: 'doc-b' };

function renderLifecycle(
  resolveAuthorId: (indexDocId: string) => Promise<string | null | undefined> = async () => 'author',
) {
  const projectSetState: CollectionSetsState = {
    status: 'loading',
    collections: [],
    projects: [],
    unreachable: [],
    error: null,
    legacyProjects: [],
  };
  const navigateToProjectSelector = vi.fn();
  const view = renderHook(() => useWorkspaceProjectLifecycle({
    active: true,
    resolveAuthorId,
    screenName: 'Test User',
    cursorColor: '#123456',
    projectSetStateRef: { current: projectSetState },
    projectSetActions: { addProject: vi.fn() } as unknown as CollectionSetsActions,
    navigateToProject: vi.fn(),
    navigateToFile: vi.fn(),
    navigateToProjectSelector,
  }));
  return { ...view, navigateToProjectSelector };
}

async function openProject(result: ReturnType<typeof renderLifecycle>['result'], project = projectA) {
  await act(async () => {
    await result.current.openProject(project, result.current.operationGenerationRef.current);
  });
}

function seedConnectionSnapshot(result: ReturnType<typeof renderLifecycle>['result']) {
  act(() => {
    h.handlers?.onFilesChange?.([{ path: 'stale.qmd', docId: 'doc-stale' }]);
    h.handlers?.onFoldersChange?.(['stale-folder']);
    h.handlers?.onIdentitiesChange?.({ stale: { name: 'Stale User' } as ActorIdentity });
    h.handlers?.onCapturesChange?.({ 'stale.qmd': {} as CaptureRef });
    h.handlers?.onFileContent?.('stale.qmd', 'stale content', []);
    h.handlers?.onBinaryContent?.('stale.png', new Uint8Array([1]), 'image/png');
    h.connectionOptions?.setIsOnline(true);
    h.connectionOptions?.setConnectionError('stale error');
  });
  expect(result.current.folders).toEqual(['stale-folder']);
  expect(result.current.isOnline).toBe(true);
  expect(result.current.connectionError).toBe('stale error');
}

function expectEmptySnapshot(result: ReturnType<typeof renderLifecycle>['result']) {
  expect(result.current.project).toBeNull();
  expect(result.current.files).toEqual([]);
  expect(result.current.folders).toEqual([]);
  expect(result.current.identities).toEqual({});
  expect(result.current.captures).toEqual({});
  expect(result.current.fileContents.size).toBe(0);
  expect(result.current.binaryFileVersions.size).toBe(0);
  expect(result.current.isOnline).toBe(false);
  expect(result.current.connectionError).toBeNull();
  expect(result.current.lastOpenAttempt).toBeNull();
}

beforeEach(() => {
  h.handlers = null;
  h.connectionOptions = null;
  h.connect.mockReset();
  h.connect.mockResolvedValue([fileA]);
  h.disconnect.mockReset();
  h.disconnect.mockResolvedValue(undefined);
  h.disconnectProjectSet.mockReset();
  h.disconnectProjectSet.mockResolvedValue(undefined);
  h.isLocalEditor.mockReset();
  h.isLocalEditor.mockReturnValue(false);
});

describe('useWorkspaceProjectLifecycle connection snapshots', () => {
  it('clears all previous connection-owned values when another project opens', async () => {
    const { result } = renderLifecycle();
    await openProject(result);
    seedConnectionSnapshot(result);
    h.connect.mockResolvedValueOnce([fileB]);

    await openProject(result, projectB);

    expect(result.current.project).toBe(projectB);
    expect(result.current.files).toEqual([fileB]);
    expect(result.current.folders).toEqual([]);
    expect(result.current.identities).toEqual({});
    expect(result.current.captures).toEqual({});
    expect(result.current.fileContents).toEqual(new Map([['b.qmd', 'content:b.qmd']]));
    expect(result.current.binaryFileVersions.size).toBe(0);
    expect(result.current.isOnline).toBe(false);
    expect(result.current.connectionError).toBeNull();
    expect(result.current.lastOpenAttempt).toBeNull();
  });

  it('preserves fresh sync values delivered while the new project connects', async () => {
    const { result } = renderLifecycle();
    const identities = { fresh: { name: 'Fresh User' } as ActorIdentity };
    const captures = { 'b.qmd': {} as CaptureRef };
    h.connect.mockImplementation(async () => {
      h.handlers?.onFoldersChange?.(['fresh-folder']);
      h.handlers?.onIdentitiesChange?.(identities);
      h.handlers?.onCapturesChange?.(captures);
      h.handlers?.onBinaryContent?.('fresh.png', new Uint8Array([1]), 'image/png');
      h.connectionOptions?.setIsOnline(true);
      return [fileB];
    });

    await openProject(result, projectB);

    expect(result.current.folders).toEqual(['fresh-folder']);
    expect(result.current.identities).toBe(identities);
    expect(result.current.captures).toBe(captures);
    expect(result.current.binaryFileVersions).toEqual(new Map([['fresh.png', 1]]));
    expect(result.current.isOnline).toBe(true);
  });

  it.each(['route', 'explicit', 'teardown'] as const)('clears the complete snapshot on %s disconnect', async (kind) => {
    const { result, navigateToProjectSelector } = renderLifecycle();
    await openProject(result);
    seedConnectionSnapshot(result);
    const generation = result.current.operationGenerationRef.current;

    await act(async () => {
      if (kind === 'route') await result.current.disconnectForRoute(generation);
      else if (kind === 'explicit') await result.current.handleDisconnect();
      else await result.current.teardownWorkspace();
    });

    expectEmptySnapshot(result);
    expect(h.disconnect).toHaveBeenCalledTimes(1);
    if (kind === 'explicit') expect(navigateToProjectSelector).toHaveBeenCalledWith({ replace: true });
  });

  // Workspace reports an open failure by setting the error and navigating
  // to the selector; the route change then calls disconnectForRoute with
  // the error, which must still close the open project (bd-e1x239z5).
  it('keeps the error but closes the open project on a route disconnect that reports an error', async () => {
    const { result } = renderLifecycle();
    await openProject(result);
    seedConnectionSnapshot(result);
    act(() => result.current.setConnectionError('Project not found. It may have been deleted.'));

    await act(async () => {
      await result.current.disconnectForRoute(result.current.operationGenerationRef.current, { message: 'Project not found. It may have been deleted.', keepRetry: false });
    });

    expect(h.disconnect).toHaveBeenCalledTimes(1);
    expect(result.current.project).toBeNull();
    expect(result.current.files).toEqual([]);
    expect(result.current.isOnline).toBe(false);
    expect(result.current.connectionError).toBe('Project not found. It may have been deleted.');
  });

  // disconnect() reports the closing project going offline, which would
  // replace the route error with the offline banner.
  it('keeps the route error over the offline report of the closing project', async () => {
    const { result } = renderLifecycle();
    await openProject(result);
    h.disconnect.mockImplementation(async () => {
      h.connectionOptions?.setConnectionError('Connection lost - working offline');
    });
    act(() => result.current.setConnectionError('Project not found. It may have been deleted.'));

    await act(async () => {
      await result.current.disconnectForRoute(result.current.operationGenerationRef.current, { message: 'Project not found. It may have been deleted.', keepRetry: false });
    });

    expect(result.current.connectionError).toBe('Project not found. It may have been deleted.');
  });

  it('drops an earlier retry target when the route error has none', async () => {
    const { result } = renderLifecycle();
    h.connect.mockRejectedValueOnce(new Error('index document is unavailable'));
    await act(async () => {
      await expect(
        result.current.openProject(projectA, result.current.operationGenerationRef.current),
      ).rejects.toThrow('index document is unavailable');
    });
    expect(result.current.lastOpenAttempt).not.toBeNull();
    act(() => result.current.setConnectionError('Project not found. It may have been deleted.'));

    await act(async () => {
      await result.current.disconnectForRoute(result.current.operationGenerationRef.current, { message: 'Project not found. It may have been deleted.', keepRetry: false });
    });

    expect(result.current.lastOpenAttempt).toBeNull();
  });

  // A failed open started from a URL has no selector click behind it; the
  // recorded attempt is what gives the home's error banner a Retry, so it
  // must survive the route disconnect too.
  it('records a failed open as the retry target and keeps it when the route error asks to', async () => {
    const { result } = renderLifecycle();
    h.connect.mockRejectedValueOnce(new Error('index document is unavailable'));

    await act(async () => {
      await expect(
        result.current.openProject(projectB, result.current.operationGenerationRef.current, 'docs/intro.qmd'),
      ).rejects.toThrow('index document is unavailable');
    });
    act(() => result.current.setConnectionError('index document is unavailable'));
    await act(async () => {
      await result.current.disconnectForRoute(result.current.operationGenerationRef.current, { message: 'index document is unavailable', keepRetry: true });
    });

    expect(result.current.connectionError).toBe('index document is unavailable');
    expect(result.current.lastOpenAttempt).toEqual({ project: projectB, filePathOverride: 'docs/intro.qmd' });
  });

  // The author lookup throws on a server error (authService.resolveAuthorId);
  // the Retry offered with that error must reopen this project, not the one
  // an earlier failed open recorded.
  it('records an open that fails in the author lookup as the retry target', async () => {
    const { result } = renderLifecycle(async (indexDocId) => {
      if (indexDocId === projectB.indexDocId) throw new Error('author lookup failed: 500');
      return 'author';
    });
    h.connect.mockRejectedValueOnce(new Error('index document is unavailable'));
    await act(async () => {
      await expect(
        result.current.openProject(projectA, result.current.operationGenerationRef.current),
      ).rejects.toThrow('index document is unavailable');
    });

    await act(async () => {
      await expect(
        result.current.openProject(projectB, result.current.operationGenerationRef.current, 'b.qmd'),
      ).rejects.toThrow('author lookup failed: 500');
    });

    expect(result.current.lastOpenAttempt).toEqual({ project: projectB, filePathOverride: 'b.qmd' });
  });
});

describe('useWorkspaceProjectLifecycle peer wait', () => {
  afterEach(() => {
    vi.unstubAllEnvs();
  });

  it('waits up to 30 s for a peer in E2E builds', async () => {
    vi.stubEnv('VITE_E2E', '1');
    const { result } = renderLifecycle();

    await openProject(result);

    expect(h.connect.mock.calls[0]![5]).toMatchObject({ peerTimeoutMs: 30000 });
  });

  it('does not wait for a peer outside E2E builds', async () => {
    vi.stubEnv('VITE_E2E', '');
    const { result } = renderLifecycle();

    await openProject(result);

    expect(h.connect.mock.calls[0]![5]).not.toHaveProperty('peerTimeoutMs');
  });
});
