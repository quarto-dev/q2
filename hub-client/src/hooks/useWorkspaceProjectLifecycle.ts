import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { RefObject } from 'react';
import type { ProjectEntry, FileEntry } from '@quarto/preview-renderer/types/project';
import {
  connect,
  disconnect,
  setSyncHandlers,
  getFileContent,
  createNewProject,
  type ActorIdentity,
  type CaptureRef,
} from '@quarto/preview-runtime';
import type { ProjectFile } from '@quarto/preview-runtime';
import * as projectStorage from '../services/projectStorage';
import { createConnectionChangeHandler } from '../services/connectionHandlers';
import { repositoryConnectionPolicy } from '../services/repositoryPolicy';
import {
  disconnectProjectForRuntime,
  isLocalEditor,
  reportLocalFlush,
} from '../services/localDurability';
import { persistenceReporter } from '../services/indexedDbPersistence';
import { disconnect as disconnectProjectSet, flush as flushProjectSets } from '../services/projectSetService';
import type { CollectionSetsActions, CollectionSetsState } from './useCollectionSets';
import type { UseRoutingResult } from './useRouting';

interface WorkspaceProjectLifecycleOptions {
  active: boolean;
  onTeardown?: (teardown: () => Promise<void>) => void;
  resolveAuthorId: (indexDocId: string) => Promise<string | null | undefined>;
  screenName: string | undefined;
  cursorColor: string | undefined;
  projectSetStateRef: RefObject<CollectionSetsState>;
  projectSetActions: CollectionSetsActions;
  navigateToProject: UseRoutingResult['navigateToProject'];
  navigateToFile: UseRoutingResult['navigateToFile'];
  navigateToProjectSelector: UseRoutingResult['navigateToProjectSelector'];
}

async function connectAndLoadContents(
  syncServer: string,
  indexDocId: string,
  authorId?: string,
  screenName?: string,
  color?: string,
): Promise<{ files: FileEntry[]; contents: Map<string, string> }> {
  // E2E builds: honour __QUARTO_TEST_AUTHOR_ID__ so getAuthorId() returns a
  // stable, known value inside the preview iframe. Tree-shaken in production.
  if (import.meta.env.VITE_E2E === '1') {
    authorId = (window as Window & { __QUARTO_TEST_AUTHOR_ID__?: string })
      .__QUARTO_TEST_AUTHOR_ID__ ?? authorId;
  }
  // Offline-first: production builds pass no peerTimeoutMs, so connect()
  // never waits for a peer; a cached project opens straight from
  // IndexedDB and the socket lands in the background (see
  // claude-notes/plans/2026-08-28-instant-project-open.md).
  //
  // E2E builds start with EMPTY storage and must sync every doc from the
  // local server: without a wait, the index doc can be reported
  // unavailable before a peer connects and the open fails (smoke-all
  // CONNECT_STALL, bd-e1x239z5), so they wait up to 30 s.
  //
  // Ephemeral storage mode (bd-sw4xy1vw): the q2 preview embed build
  // keeps the automerge document cache in memory — each preview session
  // is a fresh origin, so a persisted cache could never hit and would
  // just accumulate in IndexedDB.
  const policy = repositoryConnectionPolicy(syncServer);
  if (isLocalEditor()) await disconnectProjectForRuntime();
  const files = await connect(policy.resolvedSyncServer, indexDocId, authorId, screenName, color, {
    ...(import.meta.env.VITE_E2E === '1' ? { peerTimeoutMs: 30000 } : {}),
    storage: policy.storage,
    network: policy.network,
    storageAdapter: policy.storageAdapter,
  });
  const contents = new Map<string, string>();
  for (const file of files) {
    const content = getFileContent(file.path);
    if (content !== null) contents.set(file.path, content);
  }
  return { files, contents };
}

export function workspaceOperationCancelled(): Error {
  const error = new Error('Workspace operation was cancelled');
  error.name = 'AbortError';
  return error;
}

export function useWorkspaceProjectLifecycle({
  active,
  onTeardown,
  resolveAuthorId,
  screenName,
  cursorColor,
  projectSetStateRef,
  projectSetActions,
  navigateToProject,
  navigateToFile,
  navigateToProjectSelector,
}: WorkspaceProjectLifecycleOptions) {
  const activeRef = useRef(active);
  const operationGenerationRef = useRef(0);
  useLayoutEffect(() => {
    if (activeRef.current !== active) {
      activeRef.current = active;
      operationGenerationRef.current += 1;
    }
  }, [active]);
  const operationIsCurrent = useCallback(
    (generation: number) => activeRef.current && operationGenerationRef.current === generation,
    [],
  );

  const [project, setProject] = useState<ProjectEntry | null>(null);
  const [files, setFiles] = useState<FileEntry[]>([]);
  const [connectionError, setConnectionError] = useState<string | null>(null);
  const [fileContents, setFileContents] = useState<Map<string, string>>(new Map());
  // Path -> change counter for binary docs (images). The bytes themselves
  // stay in the sync client; the counter tells the image viewer to re-read.
  const [binaryFileVersions, setBinaryFileVersions] = useState<Map<string, number>>(new Map());
  const [identities, setIdentities] = useState<Record<string, ActorIdentity>>({});
  // bd-sfet3264 (Phase 1C): IndexDocument V2 capture sidecar (path → CaptureRef).
  // Populated by the sync client's onCapturesChange; threaded down to the
  // preview so recorded engine output can be spliced into the rendered AST.
  const [captures, setCaptures] = useState<Record<string, CaptureRef>>({});
  // IndexDocument V3 explicit-folder set: folders that exist with no files.
  const [folders, setFolders] = useState<string[]>([]);
  const [isOnline, setIsOnline] = useState<boolean>(false);
  const [lastOpenAttempt, setLastOpenAttempt] = useState<
    { project: ProjectEntry; filePathOverride?: string } | null
  >(null);
  const clearSyncSnapshot = useCallback(() => {
    setProject(null);
    setFiles([]);
    setFolders([]);
    setIdentities({});
    setCaptures({});
    setBinaryFileVersions(new Map());
    setFileContents(new Map());
    setIsOnline(false);
  }, []);
  const clearConnectionSnapshot = useCallback(() => {
    clearSyncSnapshot();
    setConnectionError(null);
  }, [clearSyncSnapshot]);
  const resetConnectionSnapshot = useCallback(() => {
    clearConnectionSnapshot();
    setLastOpenAttempt(null);
  }, [clearConnectionSnapshot]);

  const teardownWorkspace = useCallback(async () => {
    operationGenerationRef.current += 1;
    if (isLocalEditor()) {
      await disconnectProjectForRuntime();
      await reportLocalFlush(() => flushProjectSets(true));
      await disconnectProjectSet();
      resetConnectionSnapshot();
      return;
    }
    try {
      await disconnect();
    } finally {
      try {
        await disconnectProjectSet();
      } finally {
        resetConnectionSnapshot();
      }
    }
  }, [resetConnectionSnapshot]);

  useLayoutEffect(() => {
    onTeardown?.(teardownWorkspace);
  }, [onTeardown, teardownWorkspace]);

  // A failed open, author lookup included, is recorded as the retry target
  // for the home's error banner, whether the open came from a selector
  // click or a URL.
  const openProject = useCallback(async (targetProject: ProjectEntry, generation: number, filePathOverride?: string) => {
    let loaded: Awaited<ReturnType<typeof connectAndLoadContents>>;
    try {
      const newAuthorId = await resolveAuthorId(targetProject.indexDocId);
      if (!operationIsCurrent(generation) || newAuthorId === null) return false;
      clearConnectionSnapshot();
      loaded = await connectAndLoadContents(
        targetProject.syncServer,
        targetProject.indexDocId,
        newAuthorId,
        screenName,
        cursorColor,
      );
    } catch (err) {
      if (operationIsCurrent(generation)) setLastOpenAttempt({ project: targetProject, filePathOverride });
      throw err;
    }
    const { files: loadedFiles, contents } = loaded;
    if (!operationIsCurrent(generation)) return false;
    setProject(targetProject);
    setFiles(loadedFiles);
    setFileContents(contents);
    return true;
  }, [resolveAuthorId, screenName, cursorColor, operationIsCurrent, clearConnectionSnapshot]);

  // selectorError: Workspace navigated to the selector to report this
  // error. It is set after the disconnect, which reports the closing
  // project offline; keepRetry keeps lastOpenAttempt as its Retry target.
  const disconnectForRoute = useCallback(async (
    generation: number,
    selectorError?: { message: string; keepRetry: boolean },
  ) => {
    if (isLocalEditor()) await disconnectProjectForRuntime();
    else await disconnect();
    if (!operationIsCurrent(generation)) return;
    if (selectorError === undefined) {
      resetConnectionSnapshot();
      return;
    }
    clearSyncSnapshot();
    setConnectionError(selectorError.message);
    if (!selectorError.keepRetry) setLastOpenAttempt(null);
  }, [operationIsCurrent, clearSyncSnapshot, resetConnectionSnapshot]);

  const connectToSharedProject = useCallback(
    async (
      share: { indexDocId: string; syncServer: string; name: string; filePath: string },
      opts?: { quiet?: boolean; addToSet?: boolean },
    ): Promise<string | null> => {
      const generation = operationGenerationRef.current;
      if (!operationIsCurrent(generation)) return null;
      const normalizedIndexDocId = share.indexDocId.startsWith('automerge:')
        ? share.indexDocId
        : `automerge:${share.indexDocId}`;

      let targetProject = await projectStorage.getProjectByIndexDocId(normalizedIndexDocId);
      if (!operationIsCurrent(generation)) return null;
      if (!targetProject) {
        targetProject = await projectStorage.addProject(
          normalizedIndexDocId,
          share.syncServer,
          share.name
        );
        if (!operationIsCurrent(generation)) return null;
      }

      if (opts?.addToSet !== false && projectSetStateRef.current.status === 'connected') {
        try {
          projectSetActions.addProject({
            indexDocId: normalizedIndexDocId,
            syncServer: share.syncServer,
            description: share.name,
          });
        } catch {
          // Non-fatal: project set update failed, but project is in IDB
        }
      }

      setConnectionError(null);
      try {
        const newAuthorId = await resolveAuthorId(targetProject.indexDocId);
        if (!operationIsCurrent(generation)) return null;
        if (newAuthorId === null) return 'Your session has expired. Please sign in again.';
        clearConnectionSnapshot();
        const { files: loadedFiles, contents } = await connectAndLoadContents(targetProject.syncServer, targetProject.indexDocId, newAuthorId, screenName, cursorColor);
        if (!operationIsCurrent(generation)) return null;
        setProject(targetProject);
        setFiles(loadedFiles);
        setFileContents(contents);

        navigateToFile(targetProject.id, share.filePath, { replace: true });
        return null;
      } catch (err) {
        if (!operationIsCurrent(generation)) return null;
        const message = err instanceof Error ? err.message : String(err);
        if (!opts?.quiet) setConnectionError(message);
        return message;
      }
    },
    [projectSetActions, resolveAuthorId, screenName, cursorColor, navigateToFile, operationIsCurrent, projectSetStateRef, clearConnectionSnapshot],
  );

  useEffect(() => {
    setSyncHandlers({
      onFilesChange: (newFiles) => {
        setFiles(newFiles);
      },
      onIdentitiesChange: (newIdentities) => {
        setIdentities(newIdentities);
      },
      onCapturesChange: (newCaptures) => {
        setCaptures(newCaptures);
      },
      onFoldersChange: (newFolders) => {
        setFolders(newFolders);
      },
      onFileContent: (path, content, _patches) => {
        // Note: patches are ignored - we use diff-based sync in Editor.tsx
        setFileContents((prev) => {
          const next = new Map(prev);
          next.set(path, content);
          return next;
        });
      },
      onBinaryContent: (path) => {
        setBinaryFileVersions((prev) => {
          const next = new Map(prev);
          next.set(path, (prev.get(path) ?? 0) + 1);
          return next;
        });
      },
      // The factory-built handler never reads React state from this
      // effect's closure: the pre-fix inline version compared against a
      // `connectionError` frozen at registration time, so the offline
      // banner never cleared on reconnect (bd-lsf2v5n0).
      onConnectionChange: createConnectionChangeHandler({
        projectOpen: project !== null,
        setIsOnline,
        setConnectionError,
      }),
      onError: (error) => {
        if (isLocalEditor()) persistenceReporter.report({ operation: 'save', error });
        setConnectionError(error.message);
      },
    });
  }, [project]);

  const handleSelectProject = useCallback(async (selectedProject: ProjectEntry, filePathOverride?: string) => {
    const generation = operationGenerationRef.current;
    if (!operationIsCurrent(generation)) return;
    setConnectionError(null);
    setLastOpenAttempt({ project: selectedProject, filePathOverride });

    try {
      const opened = await openProject(selectedProject, generation, filePathOverride);
      if (!opened) return;
      setLastOpenAttempt(null);

      if (filePathOverride) {
        navigateToFile(selectedProject.id, filePathOverride, { replace: true });
      } else {
        navigateToProject(selectedProject.id, { replace: true });
      }
    } catch (err) {
      if (operationIsCurrent(generation)) {
        setConnectionError(err instanceof Error ? err.message : String(err));
      }
    }
  }, [navigateToProject, navigateToFile, openProject, operationIsCurrent]);

  const handleDisconnect = useCallback(async () => {
    operationGenerationRef.current += 1;
    try {
      if (isLocalEditor()) await disconnectProjectForRuntime();
      else await disconnect();
    } catch (error) {
      if (!isLocalEditor()) throw error;
      if (activeRef.current) {
        setConnectionError(error instanceof Error ? error.message : String(error));
      }
      return;
    }
    if (!activeRef.current) return;
    resetConnectionSnapshot();
    navigateToProjectSelector({ replace: true });
  }, [navigateToProjectSelector, resetConnectionSnapshot]);

  const handleProjectCreated = useCallback(async (
    scaffoldFiles: ProjectFile[],
    title: string,
    _projectType: string,
    syncServer: string
  ) => {
    const generation = operationGenerationRef.current;
    if (!operationIsCurrent(generation)) return;
    setConnectionError(null);
    setLastOpenAttempt(null);

    try {
      const files = scaffoldFiles.map(f => ({
        path: f.path,
        content: f.content,
        contentType: f.content_type,
        mimeType: f.mime_type,
      }));

      if (isLocalEditor()) await disconnectProjectForRuntime();
      if (!operationIsCurrent(generation)) return;
      const policy = repositoryConnectionPolicy(syncServer);
      clearConnectionSnapshot();
      const result = await createNewProject({
        syncServer: policy.resolvedSyncServer,
        files,
        storage: policy.storage,
        network: policy.network,
        storageAdapter: policy.storageAdapter,
      }, undefined, screenName, cursorColor, resolveAuthorId);
      if (!operationIsCurrent(generation)) return;

      const projectEntry = await projectStorage.addProject(
        result.indexDocId,
        policy.syncServer,
        title
      );
      if (!operationIsCurrent(generation)) return;

      if (projectSetStateRef.current.status === 'connected') {
        const entry = {
          indexDocId: result.indexDocId,
          syncServer: policy.syncServer,
          description: title,
        };
        if (isLocalEditor()) {
          projectSetActions.addProject(entry);
        } else {
          try {
            projectSetActions.addProject(entry);
          } catch {
            // Non-fatal
          }
        }
      }
      if (isLocalEditor()) await reportLocalFlush(flushProjectSets);
      if (!operationIsCurrent(generation)) return;

      setProject(projectEntry);
      setFiles(result.files);

      const contents = new Map<string, string>();
      for (const file of scaffoldFiles) {
        if (file.content_type === 'text') {
          contents.set(file.path, file.content);
        }
      }
      setFileContents(contents);

      navigateToProject(projectEntry.id, { replace: true });
    } catch (err) {
      if (operationIsCurrent(generation)) {
        setConnectionError(err instanceof Error ? err.message : String(err));
      }
      if (isLocalEditor()) throw err;
    }
  }, [navigateToProject, resolveAuthorId, screenName, cursorColor, operationIsCurrent, projectSetStateRef, projectSetActions, clearConnectionSnapshot]);

  return {
    project,
    files,
    folders,
    fileContents,
    binaryFileVersions,
    identities,
    captures,
    isOnline,
    connectionError,
    setConnectionError,
    lastOpenAttempt,
    operationGenerationRef,
    operationIsCurrent,
    teardownWorkspace,
    openProject,
    disconnectForRoute,
    connectToSharedProject,
    handleSelectProject,
    handleDisconnect,
    handleProjectCreated,
  };
}
