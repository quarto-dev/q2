import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import type { ReactNode } from 'react';
import type * as Monaco from 'monaco-editor';
import {
  createBinaryFile,
  createFile,
  createFolder,
  deleteFile as runtimeDeleteFile,
  deleteFolder,
  renameFile,
  type FileEntry,
} from '@quarto/preview-runtime';
import { isBinaryExtension, isImageExtension, isTextExtension, normalizeProjectPath } from '@quarto/preview-renderer/types/project';
import ConfirmDialog from '../components/ConfirmDialog';
import FileActionErrorNotification from '../components/FileActionErrorNotification';
import ImportDialog from '../components/ImportDialog';
import NewAssetDialog from '../components/NewAssetDialog';
import NewFileDialog from '../components/NewFileDialog';
import NewFolderDialog from '../components/NewFolderDialog';
import PlaceFileDialog, { type PlaceRequest } from '../components/PlaceFileDialog';
import SearchFilesDialog from '../components/SearchFilesDialog';
import type { FileSidebarProps } from '../components/FileSidebar';
import type { ImportControlProps } from '../components/ImportControl';
import { buildDropMarkdown, resolveDefaultDestination } from '../components/fileUpload';
import { processAssetFiles } from '../components/fileUpload/processAssetFiles';
import '../components/notifications.css';
import { useWindowFileDrop } from '../hooks/useWindowFileDrop';
import type { ImportFormats, ImportOutcome } from '../pandoc/importService';
import type { CommitResult } from '../services/importStorage';
import { processFileForUpload, sanitizeFilename } from '../services/resourceService';
import type { MatchRange } from '../services/search';
import { useProjectSearch } from '../services/search/useProjectSearch';
import { dialogs as dialogStrings, fileSidebar } from '../strings';
import { collectDroppedEntries, type DroppedEntries } from '../utils/droppedEntries';
import { getAncestorPaths } from '../utils/fileTree';
import { routeDroppedEntries } from '../utils/routeDroppedEntries';
import { joinPath } from '../utils/uniquePath';
import {
  selectDefaultFile,
  useProjectContent,
  useProjectEditorRegistration,
  useProjectFiles,
  useProjectReplay,
  useProjectSelection,
  type ProjectEditorRegistration,
} from './ProjectProvider';

export interface FileActionAdapters {
  importFormats?: ImportFormats | null;
  commitImport?: (
    outcome: Extract<ImportOutcome, { ok: true }>,
    qmdPath: string,
  ) => Promise<CommitResult>;
  windowDrops?: boolean;
  setEditorContent?: (text: string) => void;
  deleteFile?: (file: FileEntry) => void | Promise<void>;
  onOpenInNewTab?: (file: FileEntry) => void;
  onCopyLink?: (file: FileEntry) => void | Promise<void>;
  onEditorDragOverChange?: (over: boolean) => void;
}

export type FileActions = Required<Pick<
  FileSidebarProps,
  | 'onSelectFile'
  | 'onNewFile'
  | 'onNewFileIn'
  | 'onNewFolder'
  | 'onDeleteFolder'
  | 'onMoveFile'
  | 'onMoveFolder'
  | 'onUploadFiles'
  | 'onDropFiles'
  | 'onDeleteFile'
  | 'onRenameFile'
  | 'onOpenSearch'
>> & {
  onImportFile: (file: File) => void;
  onOpenNewFileDialog: (initialFilename?: string) => void;
  onEditorDragOver: (event: DragEvent) => void;
  onEditorDragLeave: (event: DragEvent) => void;
  onEditorDrop: (event: DragEvent) => void;
};

interface FileActionCapabilities {
  importDocument?: ImportControlProps;
  onOpenInNewTab?: (file: FileEntry) => void;
  onCopyLink?: (file: FileEntry) => void;
}

export interface FileActionsProviderProps {
  adapters?: FileActionAdapters;
  children: ReactNode;
}

type DialogRequest =
  | { kind: 'new-file'; initialFilename: string }
  | { kind: 'new-folder'; parent: string }
  | { kind: 'asset'; files: File[]; destination: string }
  | { kind: 'search' }
  | { kind: 'delete-file'; file: FileEntry }
  | { kind: 'delete-folder'; path: string }
  | PlaceRequest;

interface QueuedDialog {
  id: number;
  request: DialogRequest;
}

interface ErrorNotification {
  id: number;
  message: string;
  count: number;
}

interface LatestSession {
  files: FileEntry[];
  folders: string[];
  fileContents: Map<string, string>;
  currentFile: FileEntry | null;
  editor: Monaco.editor.IStandaloneCodeEditor | null;
  openFile: ReturnType<typeof useProjectSelection>['openFile'];
  registration: ProjectEditorRegistration;
  replaying: boolean;
  adapters: FileActionAdapters;
}

const FileActionsContext = createContext<FileActions | null>(null);
const FileActionCapabilitiesContext = createContext<FileActionCapabilities | null>(null);

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function sanitizeRelativePath(path: string): string {
  return path.split('/').filter(Boolean).map(sanitizeFilename).join('/');
}

function insertMarkdown(
  editor: Monaco.editor.IStandaloneCodeEditor,
  position: Monaco.IPosition,
  source: string,
  text: string,
) {
  editor.executeEdits(source, [{
    range: {
      startLineNumber: position.lineNumber,
      startColumn: position.column,
      endLineNumber: position.lineNumber,
      endColumn: position.column,
    },
    text,
    forceMoveMarkers: true,
  }]);
}

export function FileActionsProvider({ adapters = {}, children }: FileActionsProviderProps) {
  const { files, folders } = useProjectFiles();
  const { fileContents } = useProjectContent();
  const { currentFile, openFile, editor } = useProjectSelection();
  const replay = useProjectReplay();
  const registration = useProjectEditorRegistration();
  const [queue, setQueue] = useState<QueuedDialog[]>([]);
  const [notifications, setNotifications] = useState<ErrorNotification[]>([]);
  const nextDialogId = useRef(0);
  const nextNotificationId = useRef(0);
  const pendingDropPosition = useRef<Monaco.IPosition | null>(null);
  const editorDragOver = useRef(false);
  const pendingMatch = useRef<{
    path: string;
    match: MatchRange;
    previousEditor: Monaco.editor.IStandaloneCodeEditor | null;
  } | null>(null);
  const latest = useRef<LatestSession>(null!);
  useLayoutEffect(() => {
    latest.current = {
      files,
      folders,
      fileContents,
      currentFile,
      editor,
      openFile,
      registration,
      replaying: replay.state.isActive,
      adapters,
    };
  });

  const enqueue = useCallback((request: DialogRequest) => {
    const id = nextDialogId.current++;
    setQueue((current) => [...current, { id, request }]);
  }, []);
  const dequeue = useCallback((id: number) => {
    setQueue((current) => current.filter((dialog) => dialog.id !== id));
  }, []);
  const notify = useCallback((message: string) => {
    setNotifications((current) => {
      const duplicate = current.find((notification) => notification.message === message);
      if (duplicate) {
        return current.map((notification) => notification.id === duplicate.id
          ? { ...notification, count: notification.count + 1 }
          : notification);
      }
      return [...current, { id: nextNotificationId.current++, message, count: 1 }];
    });
  }, []);
  const dismissNotification = useCallback((id: number) => {
    setNotifications((current) => current.filter((notification) => notification.id !== id));
  }, []);
  const setContent = useCallback((text: string) => {
    const current = latest.current;
    if (current.adapters.setEditorContent) current.adapters.setEditorContent(text);
    else if (current.registration.editorHandleRef?.current) current.registration.editorHandleRef.current.setContent(text);
    else current.registration.setContent(text);
  }, []);

  const createTextFile = useCallback(async (rawPath: string, content: string) => {
    const path = normalizeProjectPath(rawPath);
    await createFile(path, content);
    latest.current.openFile({ path, docId: '' }, { navigate: false });
    setContent(content);
  }, [setContent]);

  const uploadAsset = useCallback(async (file: File, targetPath: string) => {
    try {
      if (isTextExtension(targetPath)) {
        await createTextFile(targetPath, await file.text());
        return;
      }
      const { content, mimeType } = await processFileForUpload(file);
      const result = await createBinaryFile(targetPath, content, mimeType);
      const current = latest.current;
      const position = pendingDropPosition.current;
      if (file.type.startsWith('image/') && position) {
        if (current.editor) {
          const markdown = buildDropMarkdown('image', current.currentFile?.path ?? null, result.path);
          insertMarkdown(current.editor, position, 'image-drop', markdown);
        }
        pendingDropPosition.current = null;
      }
    } catch (error) {
      pendingDropPosition.current = null;
      throw error;
    }
  }, [createTextFile]);

  const renameOrThrow = useCallback((file: FileEntry, rawNewPath: string) => {
    const newPath = normalizeProjectPath(rawNewPath);
    if (!newPath || newPath === file.path) return;
    renameFile(file.path, newPath);
    const current = latest.current;
    if (current.currentFile?.path === file.path) {
      current.openFile({ ...file, path: newPath }, { navigate: false });
    }
  }, []);

  const selectFile = useCallback((file: FileEntry) => {
    const current = latest.current;
    if (current.replaying || (isBinaryExtension(file.path) && !isImageExtension(file.path))) return;
    current.openFile(file, { replace: true });
    setContent(current.fileContents.get(file.path) ?? '');
  }, [setContent]);

  const selectMatch = useCallback((
    target: Monaco.editor.IStandaloneCodeEditor,
    match: MatchRange,
  ) => {
    latest.current.registration.cancelEditorViewStateRestore();
    requestAnimationFrame(() => requestAnimationFrame(() => {
      const model = target.getModel();
      if (!model) return;
      const start = model.getPositionAt(match.index);
      const end = model.getPositionAt(match.index + match.length);
      const range = {
        startLineNumber: start.lineNumber,
        startColumn: start.column,
        endLineNumber: end.lineNumber,
        endColumn: end.column,
      };
      target.setSelection(range);
      target.revealRangeInCenter(range, 1);
      target.focus();
    }));
  }, []);

  const selectSearchResult = useCallback((file: FileEntry, match: MatchRange | null) => {
    const current = latest.current;
    if (current.replaying) return;
    const alreadyOpen = current.currentFile?.path === file.path;
    selectFile(file);
    if (!match) return;
    if (alreadyOpen && current.editor) selectMatch(current.editor, match);
    else pendingMatch.current = { path: file.path, match, previousEditor: current.editor };
  }, [selectFile, selectMatch]);

  useEffect(() => {
    const pending = pendingMatch.current;
    if (!pending || !editor || pending.path !== currentFile?.path || pending.previousEditor === editor) return;
    pendingMatch.current = null;
    selectMatch(editor, pending.match);
  }, [currentFile?.path, editor, selectMatch]);

  const dropFiles = useCallback((dropped: DroppedEntries, destination: string) => {
    const current = latest.current;
    if (current.replaying) return;
    const { imports, uploads } = routeDroppedEntries(dropped, {
      formats: current.adapters.commitImport ? current.adapters.importFormats ?? null : null,
      destination,
    });
    for (const { file, folder } of imports) enqueue({ kind: 'import', file, folder });
    const taken = new Set(current.files.map((file) => file.path));
    for (const folder of uploads.folders) {
      try {
        createFolder(joinPath(destination, sanitizeRelativePath(folder)));
      } catch (error) {
        notify(`Failed to create dropped folder ${folder}: ${errorMessage(error)}`);
      }
    }
    const relativePaths = new Map(uploads.files.map((entry) => [entry.file, entry.relativePath]));
    const skipped: string[] = [];
    for (const { file, error } of processAssetFiles(uploads.files.map((entry) => entry.file))) {
      if (error) {
        skipped.push(`${file.name}: ${error}`);
        continue;
      }
      const relative = sanitizeRelativePath(relativePaths.get(file) ?? file.name);
      const path = joinPath(destination, relative);
      if (taken.has(path)) {
        const slash = relative.lastIndexOf('/');
        enqueue({
          kind: 'add',
          file,
          folder: joinPath(destination, slash >= 0 ? relative.slice(0, slash) : ''),
          name: slash >= 0 ? relative.slice(slash + 1) : relative,
        });
        continue;
      }
      taken.add(path);
      void uploadAsset(file, path).catch((error) => {
        notify(`Failed to upload dropped file ${file.name}: ${errorMessage(error)}`);
      });
    }
    if (skipped.length > 0) {
      notify(`Skipped ${skipped.length} dropped ${skipped.length === 1 ? 'file' : 'files'}: ${skipped.join('; ')}`);
    }
  }, [enqueue, notify, uploadAsset]);

  const setEditorDragOver = useCallback((over: boolean) => {
    if (editorDragOver.current === over) return;
    editorDragOver.current = over;
    latest.current.adapters.onEditorDragOverChange?.(over);
  }, []);
  useEffect(() => () => latest.current.adapters.onEditorDragOverChange?.(false), []);

  useWindowFileDrop({
    enabled: adapters.windowDrops === true,
    onDrop: useCallback((entries: DroppedEntries) => {
      const current = latest.current;
      if (current.replaying) return;
      dropFiles(entries, resolveDefaultDestination({ selection: current.currentFile?.path ?? null }));
    }, [dropFiles]),
  });

  const actions = useMemo<FileActions>(() => ({
    onSelectFile: selectFile,
    onNewFile: () => {
      const path = latest.current.currentFile?.path ?? null;
      const slash = path?.lastIndexOf('/') ?? -1;
      enqueue({ kind: 'new-file', initialFilename: path && slash >= 0 ? path.slice(0, slash + 1) : '' });
    },
    onNewFileIn: (folder) => enqueue({ kind: 'new-file', initialFilename: folder ? `${folder}/` : '' }),
    onNewFolder: (parent) => enqueue({ kind: 'new-folder', parent }),
    onDeleteFolder: (path) => enqueue({ kind: 'delete-folder', path }),
    onMoveFile: (file, preset = {}) => enqueue({ kind: 'move', file, ...preset }),
    onMoveFolder: (folder, destination) => {
      const current = latest.current;
      const newFolder = joinPath(destination, folder.split('/').pop() ?? folder);
      const prefix = `${folder}/`;
      const taken = new Set(current.files.map((file) => file.path));
      const renames = current.files
        .filter((file) => file.path.startsWith(prefix))
        .map((file) => [file, `${newFolder}/${file.path.slice(prefix.length)}`] as const);
      if (renames.some(([, to]) => taken.has(to))) {
        notify(dialogStrings.moveFile.errorFolderConflict(newFolder));
        return;
      }
      try {
        for (const [file, to] of renames) renameOrThrow(file, to);
      } catch (error) {
        notify(`Failed to move folder ${folder}: ${errorMessage(error)}`);
        return;
      }
      const allFolders = new Set(current.folders);
      for (const file of current.files) {
        for (const ancestor of getAncestorPaths(file.path)) allFolders.add(ancestor);
      }
      for (const marker of Array.from(allFolders).sort()) {
        if (marker !== folder && !marker.startsWith(prefix)) continue;
        try {
          createFolder(`${newFolder}${marker.slice(folder.length)}`);
          deleteFolder(marker);
        } catch (error) {
          notify(`Failed to move folder ${marker}: ${errorMessage(error)}`);
        }
      }
    },
    onUploadFiles: (picked, destination) => enqueue({ kind: 'asset', files: picked, destination }),
    onDropFiles: dropFiles,
    onDeleteFile: (file) => enqueue({ kind: 'delete-file', file }),
    onRenameFile: (file, newPath) => {
      try {
        renameOrThrow(file, newPath);
      } catch (error) {
        notify(`Failed to rename file: ${errorMessage(error)}`);
      }
    },
    onOpenSearch: () => enqueue({ kind: 'search' }),
    onImportFile: (file) => {
      const current = latest.current;
      if (current.replaying || !current.adapters.commitImport || current.adapters.importFormats === undefined) return;
      enqueue({
        kind: 'import',
        file,
        folder: resolveDefaultDestination({ selection: current.currentFile?.path ?? null }),
      });
    },
    onOpenNewFileDialog: (initialFilename = '') => enqueue({ kind: 'new-file', initialFilename }),
    onEditorDragOver: (event) => {
      if (latest.current.replaying) return;
      const types = Array.from(event.dataTransfer?.types ?? []);
      if (!types.includes('Files') && !types.includes('application/x-hub-file')) return;
      event.preventDefault();
      event.stopPropagation();
      setEditorDragOver(true);
    },
    onEditorDragLeave: (event) => {
      event.preventDefault();
      event.stopPropagation();
      setEditorDragOver(false);
    },
    onEditorDrop: (event) => {
      event.preventDefault();
      event.stopPropagation();
      setEditorDragOver(false);
      const current = latest.current;
      if (current.replaying) return;
      const internalData = event.dataTransfer?.getData('application/x-hub-file');
      if (internalData && current.editor) {
        let internal: { path: string; type: 'image' | 'qmd' | 'other' } | null = null;
        try {
          internal = JSON.parse(internalData) as { path: string; type: 'image' | 'qmd' | 'other' };
        } catch {
          internal = null;
        }
        if (internal) {
          const target = current.editor.getTargetAtClientPoint(event.clientX, event.clientY);
          const position = target?.position ?? current.editor.getPosition();
          if (position && (internal.type === 'image' || internal.type === 'qmd')) {
            const markdown = buildDropMarkdown(
              internal.type === 'image' ? 'image' : 'link',
              current.currentFile?.path ?? null,
              internal.path,
            );
            try {
              insertMarkdown(current.editor, position, 'file-drop', markdown);
            } catch (error) {
              notify(`Failed to insert dropped file: ${errorMessage(error)}`);
            }
          }
          return;
        }
      }
      const droppedFiles = Array.from(event.dataTransfer?.files ?? []);
      if (droppedFiles.length === 0) return;
      if (droppedFiles.some((file) => file.type.startsWith('image/')) && current.editor) {
        const target = current.editor.getTargetAtClientPoint(event.clientX, event.clientY);
        pendingDropPosition.current = target?.position ?? current.editor.getPosition();
      }
      const destination = resolveDefaultDestination({ selection: current.currentFile?.path ?? null });
      if (event.dataTransfer) {
        void collectDroppedEntries(event.dataTransfer)
          .then((entries) => dropFiles(entries, destination))
          .catch((error) => notify(`Failed to read dropped files: ${errorMessage(error)}`));
      }
    },
  }), [dropFiles, enqueue, notify, renameOrThrow, selectFile, setEditorDragOver]);

  const openInNewTab = adapters.onOpenInNewTab;
  const copyLink = adapters.onCopyLink;
  const capabilities = useMemo<FileActionCapabilities>(() => ({
    importDocument: adapters.commitImport && adapters.importFormats !== undefined
      ? { formats: adapters.importFormats, disabled: replay.state.isActive, onPick: actions.onImportFile }
      : undefined,
    onOpenInNewTab: openInNewTab
      ? (file) => {
          try {
            openInNewTab(file);
          } catch (error) {
            notify(`Failed to open file in a new tab: ${errorMessage(error)}`);
          }
        }
      : undefined,
    onCopyLink: copyLink
      ? (file) => {
          try {
            void Promise.resolve(copyLink(file)).catch((error) => {
              notify(`Failed to copy file link: ${errorMessage(error)}`);
            });
          } catch (error) {
            notify(`Failed to copy file link: ${errorMessage(error)}`);
          }
        }
      : undefined,
  }), [actions.onImportFile, adapters.commitImport, adapters.importFormats, copyLink, openInNewTab, notify, replay.state.isActive]);

  const existingPaths = useMemo(() => files.map((file) => file.path), [files]);
  const allFolders = useMemo(() => {
    const result = new Set(folders);
    for (const file of files) for (const ancestor of getAncestorPaths(file.path)) result.add(ancestor);
    return Array.from(result).sort();
  }, [files, folders]);
  const active = queue[0];
  const request = active?.request;
  let dialog: ReactNode = null;
  if (active && request) {
    switch (request.kind) {
      case 'new-file':
        dialog = (
          <NewFileDialog
            key={active.id}
            isOpen
            existingPaths={existingPaths}
            folders={allFolders}
            initialFilename={request.initialFilename}
            onClose={() => dequeue(active.id)}
            onCreateTextFile={createTextFile}
          />
        );
        break;
      case 'new-folder':
        dialog = (
          <NewFolderDialog
            key={active.id}
            isOpen
            parent={request.parent}
            existingFolders={allFolders}
            existingPaths={existingPaths}
            onClose={() => dequeue(active.id)}
            onCreateFolder={async (path) => createFolder(path)}
          />
        );
        break;
      case 'asset':
        dialog = (
          <NewAssetDialog
            key={active.id}
            isOpen
            existingPaths={existingPaths}
            defaultDestination={request.destination}
            folders={allFolders}
            initialFiles={request.files}
            onClose={() => dequeue(active.id)}
            onUploadAsset={uploadAsset}
          />
        );
        break;
      case 'search':
        dialog = (
          <SearchDialogController
            key={active.id}
            files={files}
            fileContents={fileContents}
            onClose={() => dequeue(active.id)}
            onSelectFile={selectSearchResult}
          />
        );
        break;
      case 'move':
      case 'add':
        dialog = (
          <PlaceFileDialog
            key={active.id}
            request={request}
            folders={allFolders}
            existingPaths={existingPaths}
            onClose={() => dequeue(active.id)}
            onConfirm={async (place, newPath) => {
              if (place.kind === 'move') renameOrThrow(place.file, newPath);
              else await uploadAsset(place.file, newPath);
            }}
          />
        );
        break;
      case 'import':
        dialog = (
          <ImportDialog
            key={active.id}
            request={request}
            folders={allFolders}
            existingPaths={existingPaths}
            onClose={() => dequeue(active.id)}
            commit={async (outcome, qmdPath) => {
              const commit = latest.current.adapters.commitImport;
              if (!commit) throw new Error('Document import is not available.');
              const result = await commit(outcome, qmdPath);
              if (result.ok) {
                latest.current.openFile({ path: result.qmdPath, docId: result.qmdDocId }, { replace: true });
                setContent(result.qmd);
              }
              return result;
            }}
          />
        );
        break;
      case 'delete-file':
        dialog = (
          <ConfirmDialog
            key={active.id}
            title={fileSidebar.confirmDelete(request.file.path)}
            body="This action cannot be undone."
            onClose={() => dequeue(active.id)}
            onConfirm={async () => {
              const current = latest.current;
              if (current.adapters.deleteFile) await current.adapters.deleteFile(request.file);
              else runtimeDeleteFile(request.file.path);
              if (current.currentFile?.path === request.file.path) {
                const remaining = current.files.filter((file) => file.path !== request.file.path);
                current.openFile(selectDefaultFile(remaining), { navigate: false });
              }
            }}
          />
        );
        break;
      case 'delete-folder':
        dialog = (
          <ConfirmDialog
            key={active.id}
            title={fileSidebar.confirmDeleteFolder(request.path)}
            body="This action cannot be undone."
            onClose={() => dequeue(active.id)}
            onConfirm={async () => deleteFolder(request.path)}
          />
        );
        break;
    }
  }

  return (
    <FileActionsContext.Provider value={actions}>
      <FileActionCapabilitiesContext.Provider value={capabilities}>
        {children}
        {dialog}
        <div className="qh-scope file-action-notifications" data-testid="file-action-notifications">
          {notifications.map((notification) => (
            <FileActionErrorNotification
              key={notification.id}
              message={notification.message}
              count={notification.count}
              onDismiss={() => dismissNotification(notification.id)}
            />
          ))}
        </div>
      </FileActionCapabilitiesContext.Provider>
    </FileActionsContext.Provider>
  );
}

function SearchDialogController({
  files,
  fileContents,
  onClose,
  onSelectFile,
}: {
  files: FileEntry[];
  fileContents: Map<string, string>;
  onClose: () => void;
  onSelectFile: (file: FileEntry, match: MatchRange | null) => void;
}) {
  const searchFiles = useProjectSearch(files, fileContents);
  return (
    <SearchFilesDialog
      isOpen
      files={files}
      searchFiles={searchFiles}
      fileContents={fileContents}
      onClose={onClose}
      onSelectFile={onSelectFile}
    />
  );
}

export function useFileActions(): FileActions {
  const context = useContext(FileActionsContext);
  if (!context) throw new Error('useFileActions requires a FileActionsProvider.');
  return context;
}

export function useOptionalFileActions(): FileActions | null {
  return useContext(FileActionsContext);
}

export function useFileActionCapabilities(): FileActionCapabilities {
  const context = useContext(FileActionCapabilitiesContext);
  if (!context) throw new Error('File-action parts require a FileActionsProvider.');
  return context;
}
