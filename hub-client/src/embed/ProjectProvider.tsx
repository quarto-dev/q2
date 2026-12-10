import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type Context,
  type ReactNode,
  type RefObject,
} from 'react';
import type * as Monaco from 'monaco-editor';
import { getFileContent, isWasmReady, vfsAddFile, type FileEntry } from '@quarto/preview-runtime';
import { isBinaryExtension, isImageExtension } from '@quarto/preview-renderer/types/project';
import type { Diagnostic, RenderComment } from '@quarto/preview-renderer/types/diagnostic';
import { useReplayMode, type ReplayControls, type ReplayState } from '../hooks/useReplayMode';
import type { PresenceState } from '../services/presenceService';
import type { DocumentEditorHandle } from '../components/DocumentEditor';
import type { PreviewMode } from '../components/render/getQ2Format';
import { diffToMonacoEdits } from '../utils/diffToMonacoEdits';
import {
  useProjectConnection,
  type ProjectConnection,
  type ProjectConnectionOptions,
} from './useProjectConnection';

export interface ProjectOpenFileOptions {
  anchor?: string;
  replace?: boolean;
  navigate?: boolean;
}

export type ProjectFiles = Omit<ProjectConnection, 'fileContents'>;

export interface ProjectSelection {
  currentFile: FileEntry | null;
  openFile: (target: string | FileEntry | null, options?: ProjectOpenFileOptions) => void;
  editor: Monaco.editor.IStandaloneCodeEditor | null;
  editorReady: boolean;
}

export interface ProjectContent {
  content: string;
  fileContents: Map<string, string>;
}

export interface ProjectPresence {
  remoteUsers: PresenceState[];
}

export interface ProjectReplay {
  state: ReplayState;
  controls: ReplayControls;
  attributionOn: boolean;
  commentsMode: CommentsMode;
}

export type CommentsMode = 'expand' | 'show' | 'hide';

export interface ProjectPreviewStatus {
  format: string | null;
  previewMode: PreviewMode;
  wasmStatus: 'loading' | 'ready' | 'error';
  wasmError: string | null;
  outstandingCommentCount: number;
  attributionGenerating: boolean;
}

export interface ProjectPreviewData {
  diagnostics: Diagnostic[];
  comments: RenderComment[];
  astJson: string | null;
  contentVersion: number;
}

export interface ProjectSlide {
  currentSlideIndex: number;
}

export interface ProjectPreviewOutput extends ProjectPreviewData, ProjectSlide {}

export type ProjectContextValue = ProjectConnection &
  ProjectSelection &
  ProjectContent &
  ProjectPresence &
  ProjectPreviewStatus &
  ProjectPreviewOutput & { replay: ProjectReplay };

export interface ProjectEditorIdentity {
  filePath: string;
  branchId: string | null;
}

export interface ProjectEditorRegistration {
  setContent: (content: string) => void;
  setRemoteUsers: (users: PresenceState[]) => void;
  registerEditor: (
    editor: Monaco.editor.IStandaloneCodeEditor,
    handle: DocumentEditorHandle,
    identity: ProjectEditorIdentity,
  ) => void;
  unregisterEditor: (editor: Monaco.editor.IStandaloneCodeEditor) => void;
  cancelEditorViewStateRestore: () => void;
  setDiagnostics: (diagnostics: Diagnostic[]) => void;
  setComments: (comments: RenderComment[]) => void;
  setAstJson: (astJson: string | null) => void;
  setCurrentSlideIndex: (index: number) => void;
  setFormat: (format: string | null) => void;
  setPreviewMode: (mode: PreviewMode) => void;
  setWasmStatus: (status: 'loading' | 'ready' | 'error', error: string | null) => void;
  setAttributionGenerating: (generating: boolean) => void;
  setAttributionOn: (enabled: boolean) => void;
  setCommentsMode: (mode: CommentsMode) => void;
  editorRef: RefObject<Monaco.editor.IStandaloneCodeEditor | null>;
  editorHandleRef: RefObject<DocumentEditorHandle | null>;
  editorHasFocusRef: RefObject<boolean>;
  replayActiveRef: RefObject<boolean>;
  previewReplayScrollRef: RefObject<((line: number) => void) | null>;
  previewRestoreScrollRef: RefObject<((line: number) => void) | null>;
  previewSetScrollRatioRef: RefObject<((ratio: number) => void) | null>;
  previewFocusRef: RefObject<(() => boolean) | null>;
}

interface ProjectSessionProps {
  initialFile?: string;
  children: ReactNode;
}

export interface ControlledProjectProviderProps extends ProjectSessionProps {
  connection: ProjectConnection;
  filePath?: string | null;
  anchor?: string;
  onNavigateToFile?: (path: string, options?: ProjectOpenFileOptions) => void;
}

export interface SelfConnectingProjectProviderProps extends ProjectConnectionOptions, ProjectSessionProps {
  connection?: never;
  filePath?: never;
  anchor?: never;
  onNavigateToFile?: never;
}

export type ProjectProviderProps = ControlledProjectProviderProps | SelfConnectingProjectProviderProps;

interface ProjectSessionGlobals {
  wasmStatus: 'loading' | 'ready' | 'error';
  wasmError: string | null;
  attributionOn: boolean;
  commentsMode: CommentsMode;
  setWasmStatus: (status: 'loading' | 'ready' | 'error', error: string | null) => void;
  setAttributionOn: (enabled: boolean) => void;
  setCommentsMode: (mode: CommentsMode) => void;
}

const ProjectFilesContext = createContext<ProjectFiles | null>(null);
const ProjectSelectionContext = createContext<ProjectSelection | null>(null);
const ProjectContentContext = createContext<ProjectContent | null>(null);
const ProjectPresenceContext = createContext<ProjectPresence | null>(null);
const ProjectReplayContext = createContext<ProjectReplay | null>(null);
const ProjectPreviewStatusContext = createContext<ProjectPreviewStatus | null>(null);
const ProjectPreviewOutputContext = createContext<ProjectPreviewData | null>(null);
const ProjectSlideContext = createContext<ProjectSlide | null>(null);
const ProjectEditorRegistrationContext = createContext<ProjectEditorRegistration | null>(null);

export function selectDefaultFile(files: FileEntry[]): FileEntry | null {
  return (
    files.find((file) => file.path === 'index.qmd') ??
    files.find((file) => file.path.endsWith('.qmd')) ??
    files.find((file) => file.path === 'index.md') ??
    files.find((file) => file.path.endsWith('.md')) ??
    files[0] ??
    null
  );
}

interface ProjectSessionProviderProps extends ProjectSessionProps, ProjectSessionGlobals {
  connection: ProjectConnection;
  filePath?: string | null;
  anchor?: string;
  onNavigateToFile?: (path: string, options?: ProjectOpenFileOptions) => void;
}

interface Selection {
  file: FileEntry | null;
  pendingPath: string | null;
  optimistic: boolean;
}

function editorViewStateKey({ filePath, branchId }: ProjectEditorIdentity): string {
  return `${filePath}::${branchId ?? 'main'}`;
}

function dropEditorViewStates(states: Map<string, Monaco.editor.ICodeEditorViewState>, path: string) {
  const prefix = `${path}::`;
  for (const key of Array.from(states.keys())) {
    if (key.startsWith(prefix)) states.delete(key);
  }
}

function moveEditorViewStates(
  states: Map<string, Monaco.editor.ICodeEditorViewState>,
  oldPath: string,
  newPath: string,
) {
  const prefix = `${oldPath}::`;
  for (const [key, state] of Array.from(states)) {
    if (!key.startsWith(prefix)) continue;
    states.delete(key);
    states.set(`${newPath}::${key.slice(prefix.length)}`, state);
  }
}

interface FoldingEditorContribution extends Monaco.editor.IEditorContribution {
  getFoldingModel: () => Promise<unknown> | null;
}

function equalPreviewMode(left: PreviewMode, right: PreviewMode): boolean {
  if (left.mode !== right.mode) return false;
  if ('format' in left && 'format' in right) return left.format === right.format;
  if ('formatKey' in left && 'formatKey' in right) return left.formatKey === right.formatKey;
  return true;
}

function ProjectSessionProvider({
  initialFile,
  children,
  connection,
  filePath: controlledPath,
  anchor: controlledAnchor,
  onNavigateToFile,
  wasmStatus,
  wasmError,
  attributionOn,
  commentsMode,
  setWasmStatus,
  setAttributionOn,
  setCommentsMode,
}: ProjectSessionProviderProps) {
  const [selection, setSelection] = useState<Selection>(() => {
    const requestedPath = controlledPath ?? initialFile ?? null;
    const requested = requestedPath === null
      ? undefined
      : connection.files.find((file) => file.path === requestedPath);
    return {
      file: requested ?? selectDefaultFile(connection.files),
      pendingPath: controlledPath === undefined ? initialFile ?? null : controlledPath,
      optimistic: false,
    };
  });
  const [content, setContent] = useState('');
  const [remoteUsers, setRemoteUsers] = useState<PresenceState[]>([]);
  const [editor, setEditorState] = useState<Monaco.editor.IStandaloneCodeEditor | null>(null);
  const [diagnostics, setDiagnostics] = useState<Diagnostic[]>([]);
  const [comments, setCommentsState] = useState<RenderComment[]>([]);
  const [astJson, setAstJsonState] = useState<string | null>(null);
  const [contentVersion, setContentVersion] = useState(0);
  const [currentSlideIndex, setCurrentSlideIndex] = useState(0);
  const [format, setFormat] = useState<string | null>(null);
  const [previewMode, setPreviewModeState] = useState<PreviewMode>({ mode: 'dom' });
  const [outstandingCommentCount, setOutstandingCommentCount] = useState(0);
  const [attributionGenerating, setAttributionGenerating] = useState(false);

  const editorRef = useRef<Monaco.editor.IStandaloneCodeEditor | null>(null);
  const editorHandleRef = useRef<DocumentEditorHandle | null>(null);
  const editorIdentityRef = useRef<ProjectEditorIdentity | null>(null);
  const editorViewStatesRef = useRef(new Map<string, Monaco.editor.ICodeEditorViewState>());
  const suppressedViewStateSavesRef = useRef(new WeakSet<Monaco.editor.IStandaloneCodeEditor>());
  const editorHasFocusRef = useRef(false);
  const previewReplayScrollRef = useRef<((line: number) => void) | null>(null);
  const previewRestoreScrollRef = useRef<((line: number) => void) | null>(null);
  const previewSetScrollRatioRef = useRef<((ratio: number) => void) | null>(null);
  const previewFocusRef = useRef<(() => boolean) | null>(null);
  const pendingRestoreRef = useRef<{
    editor: Monaco.editor.IStandaloneCodeEditor;
    first: number | null;
    second: number | null;
  } | null>(null);

  const cancelViewStateRestore = useCallback(() => {
    const pending = pendingRestoreRef.current;
    if (pending === null) return;
    if (pending.first !== null) cancelAnimationFrame(pending.first);
    if (pending.second !== null) cancelAnimationFrame(pending.second);
    pendingRestoreRef.current = null;
  }, []);
  useEffect(() => cancelViewStateRestore, [cancelViewStateRestore]);

  const setEditor = useCallback((next: Monaco.editor.IStandaloneCodeEditor | null) => {
    editorRef.current = next;
    setEditorState(next);
  }, []);

  let nextSelection = selection;
  const pendingFile = selection.pendingPath === null ||
    (controlledPath !== undefined && controlledPath !== selection.pendingPath)
    ? undefined
    : connection.files.find((file) => file.path === selection.pendingPath);
  if (pendingFile !== undefined) {
    if (selection.file !== pendingFile || selection.pendingPath !== null || selection.optimistic) {
      nextSelection = { file: pendingFile, pendingPath: null, optimistic: false };
    }
  } else if (selection.pendingPath !== null) {
    if (!selection.optimistic) {
      const fallback = selectDefaultFile(connection.files);
      if (selection.file !== fallback) nextSelection = { ...selection, file: fallback };
    }
  } else if (selection.file === null) {
    const fallback = selectDefaultFile(connection.files);
    if (fallback !== null) nextSelection = { file: fallback, pendingPath: null, optimistic: false };
  } else if (!connection.files.some((file) => file.path === selection.file?.path)) {
    nextSelection = { file: selectDefaultFile(connection.files), pendingPath: null, optimistic: false };
  }
  if (nextSelection !== selection) setSelection(nextSelection);
  const currentFile = nextSelection.file;
  const currentPath = currentFile?.path ?? null;
  const replayPath = currentPath !== null && !isBinaryExtension(currentPath) ? currentPath : null;
  const { state: replayState, controls: baseReplayControls, isActiveRef: replayActiveRef } = useReplayMode(replayPath);

  const registerEditor = useCallback((
    next: Monaco.editor.IStandaloneCodeEditor,
    handle: DocumentEditorHandle,
    identity: ProjectEditorIdentity,
  ) => {
    cancelViewStateRestore();
    editorHandleRef.current = handle;
    editorIdentityRef.current = identity;
    setEditor(next);
    if (replayActiveRef.current) return;
    const state = editorViewStatesRef.current.get(editorViewStateKey(identity));
    if (state === undefined) return;
    const pending: NonNullable<typeof pendingRestoreRef.current> = {
      editor: next,
      first: null,
      second: null,
    };
    pendingRestoreRef.current = pending;
    pending.first = requestAnimationFrame(() => {
      pending.first = null;
      pending.second = requestAnimationFrame(() => {
        pending.second = null;
        if (pendingRestoreRef.current !== pending || editorRef.current !== next || replayActiveRef.current) return;
        next.restoreViewState({
          cursorState: state.cursorState,
          viewState: state.viewState,
          contributionsState: {},
        });
        const position = next.getPosition();
        if (position !== null) {
          const scrollPreview = previewRestoreScrollRef.current ?? previewReplayScrollRef.current;
          scrollPreview?.(position.lineNumber);
        }

        const foldingState = state.contributionsState?.['editor.contrib.folding'] as { lineCount?: number } | undefined;
        const lineCount = next.getModel()?.getLineCount();
        if (foldingState?.lineCount !== undefined && lineCount !== undefined && foldingState.lineCount !== lineCount) {
          pendingRestoreRef.current = null;
          return;
        }

        // Folding restores from the contribution memento only after its asynchronous model is ready.
        const folding = next.getContribution<FoldingEditorContribution>('editor.contrib.folding');
        const foldingModel = folding?.getFoldingModel();
        if (folding === null || foldingModel == null) {
          pendingRestoreRef.current = null;
          return;
        }
        void foldingModel.then(() => {
          if (pendingRestoreRef.current !== pending || editorRef.current !== next || replayActiveRef.current) return;
          pendingRestoreRef.current = null;
          folding.restoreViewState?.(state.contributionsState?.['editor.contrib.folding']);
        }, () => {
          if (pendingRestoreRef.current === pending) pendingRestoreRef.current = null;
        });
      });
    });
  }, [cancelViewStateRestore, replayActiveRef, setEditor]);

  const unregisterEditor = useCallback((next: Monaco.editor.IStandaloneCodeEditor) => {
    if (editorRef.current !== next) return;
    cancelViewStateRestore();
    const identity = editorIdentityRef.current;
    const saveSuppressed = suppressedViewStateSavesRef.current.has(next);
    suppressedViewStateSavesRef.current.delete(next);
    if (!replayActiveRef.current && !saveSuppressed && identity !== null) {
      const state = next.saveViewState();
      if (state !== null) editorViewStatesRef.current.set(editorViewStateKey(identity), state);
    }
    editorIdentityRef.current = null;
    setEditor(null);
  }, [cancelViewStateRestore, replayActiveRef, setEditor]);

  const setComments = useCallback((next: RenderComment[]) => {
    setCommentsState(next);
    setOutstandingCommentCount(next.length);
  }, []);
  const setAstJson = useCallback((next: string | null) => {
    setAstJsonState(next);
    setContentVersion((version) => version + 1);
  }, []);
  const setPreviewMode = useCallback((next: PreviewMode) => {
    setPreviewModeState((previous) => equalPreviewMode(previous, next) ? previous : next);
  }, []);

  const { fileContents } = connection;
  const previousFiles = useRef(connection.files);
  useEffect(() => {
    const previous = previousFiles.current;
    previousFiles.current = connection.files;
    for (const oldFile of previous) {
      const renamed = connection.files.find((file) => file.docId === oldFile.docId);
      if (renamed === undefined) dropEditorViewStates(editorViewStatesRef.current, oldFile.path);
      else if (renamed.path !== oldFile.path) {
        moveEditorViewStates(editorViewStatesRef.current, oldFile.path, renamed.path);
      }
    }
  }, [connection.files]);

  const previewPathRef = useRef(currentPath);
  if (previewPathRef.current !== currentPath) {
    previewPathRef.current = currentPath;
    setDiagnostics([]);
    setCommentsState([]);
    setOutstandingCommentCount(0);
    setAstJsonState(null);
    setContentVersion(0);
    setCurrentSlideIndex(0);
    setFormat(null);
    setPreviewModeState((previous) => equalPreviewMode(previous, { mode: 'dom' }) ? previous : { mode: 'dom' });
    setAttributionGenerating(false);
  }

  const replayVfsPathRef = useRef<string | null>(null);
  const replayLiveContentRef = useRef<string | undefined>(undefined);
  const fileContentsRef = useRef(fileContents);
  useEffect(() => {
    fileContentsRef.current = fileContents;
    const replayedPath = replayVfsPathRef.current;
    if (replayedPath === null) return;
    const live = fileContents.get(replayedPath);
    if (live !== undefined) replayLiveContentRef.current = live;
  }, [fileContents]);

  const restoreReplayedDocument = useCallback((editorPath: string | null) => {
    const replayedPath = replayVfsPathRef.current;
    const cachedLive = replayLiveContentRef.current;
    replayVfsPathRef.current = null;
    replayLiveContentRef.current = undefined;
    if (replayedPath === null) return;
    const live = getFileContent(replayedPath) ?? fileContentsRef.current.get(replayedPath) ?? cachedLive;
    if (live === undefined) return;
    if (isWasmReady()) vfsAddFile(replayedPath, live);
    if (editorPath === null || replayedPath !== editorPath) return;

    const activeEditor = editorRef.current;
    const handle = editorHandleRef.current;
    if (activeEditor === null || handle === null) {
      setContent(live);
      return;
    }
    handle.setContent(live);
    const model = activeEditor.getModel();
    if (model === null) return;
    const shown = model.getValue();
    if (shown === live) return;
    const edits = diffToMonacoEdits(shown, live);
    if (edits.length === 0) return;
    handle.applyingRemoteRef.current = true;
    // Monaco rejects executeEdits while replay still has the editor read-only.
    model.applyEdits(edits);
    handle.applyingRemoteRef.current = false;
  }, []);

  const exitReplay = useCallback(() => {
    baseReplayControls.exit();
    restoreReplayedDocument(currentPath);
  }, [baseReplayControls, currentPath, restoreReplayedDocument]);
  const applyReplay = useCallback(() => {
    baseReplayControls.apply();
    restoreReplayedDocument(currentPath);
  }, [baseReplayControls, currentPath, restoreReplayedDocument]);
  const replayControls = useMemo<ReplayControls>(() => ({
    ...baseReplayControls,
    exit: exitReplay,
    apply: applyReplay,
  }), [baseReplayControls, exitReplay, applyReplay]);
  const exitReplayForNavigation = useCallback((nextPath: string | null) => {
    const activeEditor = editorRef.current;
    if (nextPath !== currentPath && replayActiveRef.current && activeEditor !== null) {
      suppressedViewStateSavesRef.current.add(activeEditor);
    }
    exitReplay();
  }, [currentPath, exitReplay, replayActiveRef]);

  useLayoutEffect(() => {
    if (!replayState.isActive) return;
    const replayedPath = replayVfsPathRef.current;
    if (replayedPath !== null && replayedPath !== currentPath) {
      exitReplayForNavigation(replayedPath);
      return;
    }
    if (currentPath === null) return;
    if (replayedPath !== currentPath) {
      replayVfsPathRef.current = currentPath;
      replayLiveContentRef.current = fileContentsRef.current.get(currentPath);
    }
    if (isWasmReady()) vfsAddFile(currentPath, replayState.currentContent);
  }, [replayState.isActive, replayState.currentContent, currentPath, exitReplayForNavigation, fileContents]);
  useEffect(() => () => restoreReplayedDocument(null), [restoreReplayedDocument]);

  const replayShownRef = useRef<{
    content: string;
    index: number;
    editor: Monaco.editor.IStandaloneCodeEditor | null;
  }>({ content: '', index: 0, editor: null });
  useEffect(() => {
    if (!replayState.isActive) {
      replayShownRef.current = { content: '', index: 0, editor: null };
      return;
    }
    const previous = replayShownRef.current;
    replayShownRef.current = {
      content: replayState.currentContent,
      index: replayState.currentIndex,
      editor,
    };
    const model = editor?.getModel() ?? null;
    const handle = editorHandleRef.current;
    if (
      editor === null || model === null || handle === null ||
      (previous.editor === editor && previous.content === replayState.currentContent)
    ) return;

    handle.applyingRemoteRef.current = true;
    if (
      previous.editor === editor &&
      Math.abs(replayState.currentIndex - previous.index) === 1 &&
      previous.content !== ''
    ) {
      const edits = diffToMonacoEdits(previous.content, replayState.currentContent);
      if (edits.length > 0) model.applyEdits(edits);
    } else {
      model.setValue(replayState.currentContent);
    }
    handle.applyingRemoteRef.current = false;

    let changedLine = 1;
    const shared = Math.min(previous.content.length, replayState.currentContent.length);
    for (let index = 0; index < shared && previous.content[index] === replayState.currentContent[index]; index += 1) {
      if (replayState.currentContent[index] === '\n') changedLine += 1;
    }
    editor.revealLineInCenter(changedLine);
    previewReplayScrollRef.current?.(changedLine);
    requestAnimationFrame(() => {
      if (editorRef.current !== editor) return;
      const maxScroll = editor.getScrollHeight() - editor.getLayoutInfo().height;
      if (maxScroll > 0) previewSetScrollRatioRef.current?.(editor.getScrollTop() / maxScroll);
    });
  }, [editor, replayState.isActive, replayState.currentContent, replayState.currentIndex]);

  const openFile = useCallback((
    target: string | FileEntry | null,
    options: ProjectOpenFileOptions = {},
  ) => {
    if (options.anchor !== undefined) cancelViewStateRestore();
    if (target === null) {
      exitReplayForNavigation(null);
      setSelection({ file: null, pendingPath: null, optimistic: false });
      return;
    }
    const path = typeof target === 'string' ? target : target.path;
    if (isBinaryExtension(path) && !isImageExtension(path)) return;
    const synced = connection.files.find((file) => file.path === path);
    const file = typeof target === 'string' ? synced : target;
    if (
      typeof target !== 'string' &&
      currentFile !== null &&
      currentFile.docId === target.docId &&
      currentFile.path !== target.path
    ) {
      moveEditorViewStates(editorViewStatesRef.current, currentFile.path, target.path);
    }
    exitReplayForNavigation(path);
    if (file !== undefined) {
      const optimistic = synced === undefined && typeof target !== 'string';
      setSelection({ file, pendingPath: optimistic ? path : null, optimistic });
    } else {
      setSelection({ file: selectDefaultFile(connection.files), pendingPath: path, optimistic: false });
    }
    const { navigate = true, ...navigation } = options;
    if (navigate) onNavigateToFile?.(path, navigation);
  }, [cancelViewStateRestore, connection.files, currentFile, exitReplayForNavigation, onNavigateToFile]);

  const previousControlledTarget = useRef({ path: controlledPath, anchor: controlledAnchor });
  useEffect(() => {
    const previous = previousControlledTarget.current;
    if (previous.path === controlledPath && previous.anchor === controlledAnchor) return;
    previousControlledTarget.current = { path: controlledPath, anchor: controlledAnchor };
    if (controlledAnchor !== undefined) cancelViewStateRestore();
    const clearPendingTarget = () => {
      setSelection((previous) => previous.pendingPath === null && !previous.optimistic
        ? previous
        : { ...previous, pendingPath: null, optimistic: false });
    };
    if (controlledPath == null || controlledPath === currentPath) {
      clearPendingTarget();
      return;
    }
    const target = connection.files.find((file) => file.path === controlledPath);
    if (target !== undefined && isBinaryExtension(target.path) && !isImageExtension(target.path)) {
      clearPendingTarget();
      return;
    }
    exitReplayForNavigation(controlledPath);
    setSelection({
      file: target ?? selectDefaultFile(connection.files),
      pendingPath: target === undefined ? controlledPath : null,
      optimistic: false,
    });
  }, [cancelViewStateRestore, connection.files, controlledAnchor, controlledPath, currentPath, exitReplayForNavigation]);

  const filesValue = useMemo<ProjectFiles>(() => ({
    project: connection.project,
    files: connection.files,
    folders: connection.folders,
    binaryFileVersions: connection.binaryFileVersions,
    identities: connection.identities,
    captures: connection.captures,
    isOnline: connection.isOnline,
    error: connection.error,
  }), [
    connection.project,
    connection.files,
    connection.folders,
    connection.binaryFileVersions,
    connection.identities,
    connection.captures,
    connection.isOnline,
    connection.error,
  ]);
  const selectionValue = useMemo<ProjectSelection>(() => ({
    currentFile,
    openFile,
    editor,
    editorReady: editor !== null,
  }), [currentFile, openFile, editor]);
  const contentValue = useMemo(() => ({ content, fileContents }), [content, fileContents]);
  const presenceValue = useMemo(() => ({ remoteUsers }), [remoteUsers]);
  const replayValue = useMemo(() => ({
    state: replayState,
    controls: replayControls,
    attributionOn,
    commentsMode,
  }), [replayState, replayControls, attributionOn, commentsMode]);
  const previewStatusValue = useMemo<ProjectPreviewStatus>(() => ({
    format,
    previewMode,
    wasmStatus,
    wasmError,
    outstandingCommentCount,
    attributionGenerating,
  }), [format, previewMode, wasmStatus, wasmError, outstandingCommentCount, attributionGenerating]);
  const previewOutputValue = useMemo<ProjectPreviewData>(() => ({
    diagnostics,
    comments,
    astJson,
    contentVersion,
  }), [diagnostics, comments, astJson, contentVersion]);
  const slideValue = useMemo<ProjectSlide>(() => ({ currentSlideIndex }), [currentSlideIndex]);
  const registration = useMemo<ProjectEditorRegistration>(() => ({
    setContent,
    setRemoteUsers,
    registerEditor,
    unregisterEditor,
    cancelEditorViewStateRestore: cancelViewStateRestore,
    setDiagnostics,
    setComments,
    setAstJson,
    setCurrentSlideIndex,
    setFormat,
    setPreviewMode,
    setWasmStatus,
    setAttributionGenerating,
    setAttributionOn,
    setCommentsMode,
    editorRef,
    editorHandleRef,
    editorHasFocusRef,
    replayActiveRef,
    previewReplayScrollRef,
    previewRestoreScrollRef,
    previewSetScrollRatioRef,
    previewFocusRef,
  }), [
    registerEditor,
    unregisterEditor,
    cancelViewStateRestore,
    setComments,
    setAstJson,
    setPreviewMode,
    setWasmStatus,
    setAttributionOn,
    setCommentsMode,
    replayActiveRef,
  ]);

  return (
    <ProjectEditorRegistrationContext.Provider value={registration}>
      <ProjectFilesContext.Provider value={filesValue}>
        <ProjectSelectionContext.Provider value={selectionValue}>
          <ProjectContentContext.Provider value={contentValue}>
            <ProjectPresenceContext.Provider value={presenceValue}>
              <ProjectReplayContext.Provider value={replayValue}>
                <ProjectPreviewStatusContext.Provider value={previewStatusValue}>
                  <ProjectPreviewOutputContext.Provider value={previewOutputValue}>
                    <ProjectSlideContext.Provider value={slideValue}>
                      {children}
                    </ProjectSlideContext.Provider>
                  </ProjectPreviewOutputContext.Provider>
                </ProjectPreviewStatusContext.Provider>
              </ProjectReplayContext.Provider>
            </ProjectPresenceContext.Provider>
          </ProjectContentContext.Provider>
        </ProjectSelectionContext.Provider>
      </ProjectFilesContext.Provider>
    </ProjectEditorRegistrationContext.Provider>
  );
}

function requestedProjectIdentity({ syncServer, indexDocId }: ProjectConnectionOptions): string {
  return JSON.stringify([syncServer, indexDocId]);
}

function useControlledProjectSessionKey(connection: ProjectConnection | undefined): string {
  // Initial metadata arrival preserves the session; disconnects and identity changes reset it.
  const [identity, setIdentity] = useState<{ known: string | null; sessionKey: string }>({
    known: null,
    sessionKey: 'connecting',
  });
  const project = connection?.project ?? null;
  if (project === null) {
    if (identity.known !== null) {
      setIdentity({ known: null, sessionKey: 'disconnected' });
    }
  } else {
    const next = JSON.stringify([project.syncServer, project.id, project.indexDocId]);
    if (identity.known !== next) {
      setIdentity({
        known: next,
        sessionKey: identity.known === null ? identity.sessionKey : next,
      });
    }
  }
  return identity.sessionKey;
}

function useProjectSessionGlobals(): ProjectSessionGlobals {
  const [wasmStatus, setWasmStatusState] = useState<'loading' | 'ready' | 'error'>('loading');
  const [wasmError, setWasmError] = useState<string | null>(null);
  const [attributionOn, setAttributionOn] = useState(false);
  const [commentsMode, setCommentsMode] = useState<CommentsMode>('show');
  const setWasmStatus = useCallback((status: 'loading' | 'ready' | 'error', error: string | null) => {
    setWasmStatusState(status);
    setWasmError(error);
  }, []);
  return useMemo(() => ({
    wasmStatus,
    wasmError,
    attributionOn,
    commentsMode,
    setWasmStatus,
    setAttributionOn,
    setCommentsMode,
  }), [wasmStatus, wasmError, attributionOn, commentsMode, setWasmStatus]);
}

function SelfConnectingProjectProvider({
  initialFile,
  children,
  globals,
  ...connectionOptions
}: SelfConnectingProjectProviderProps & { globals: ProjectSessionGlobals }) {
  const connection = useProjectConnection(connectionOptions);
  return (
    <ProjectSessionProvider
      connection={connection}
      initialFile={initialFile}
      {...globals}
    >
      {children}
    </ProjectSessionProvider>
  );
}

export function ProjectProvider(props: ProjectProviderProps) {
  const globals = useProjectSessionGlobals();
  const controlledSessionKey = useControlledProjectSessionKey(
    'connection' in props ? props.connection : undefined,
  );
  if ('connection' in props && props.connection !== undefined) {
    return (
      <ProjectSessionProvider
        key={controlledSessionKey}
        connection={props.connection}
        filePath={props.filePath}
        anchor={props.anchor}
        initialFile={props.initialFile}
        onNavigateToFile={props.onNavigateToFile}
        {...globals}
      >
        {props.children}
      </ProjectSessionProvider>
    );
  }
  return (
    <SelfConnectingProjectProvider
      key={requestedProjectIdentity(props)}
      globals={globals}
      {...props}
    />
  );
}

function useRequiredContext<T>(context: Context<T | null>, name: string): T {
  const value = useContext(context);
  if (value === null) throw new Error(`${name} must be used within a ProjectProvider`);
  return value;
}

export function useProjectFiles(): ProjectFiles {
  return useRequiredContext(ProjectFilesContext, 'useProjectFiles');
}

export function useProjectSelection(): ProjectSelection {
  return useRequiredContext(ProjectSelectionContext, 'useProjectSelection');
}

export function useProjectContent(): ProjectContent {
  return useRequiredContext(ProjectContentContext, 'useProjectContent');
}

export function useProjectPresence(): ProjectPresence {
  return useRequiredContext(ProjectPresenceContext, 'useProjectPresence');
}

export function useProjectReplay(): ProjectReplay {
  return useRequiredContext(ProjectReplayContext, 'useProjectReplay');
}

export function useProjectPreviewStatus(): ProjectPreviewStatus {
  return useRequiredContext(ProjectPreviewStatusContext, 'useProjectPreviewStatus');
}

export function useProjectPreviewData(): ProjectPreviewData {
  return useRequiredContext(ProjectPreviewOutputContext, 'useProjectPreviewData');
}

export function useProjectPreviewOutput(): ProjectPreviewOutput {
  const output = useProjectPreviewData();
  const slide = useProjectSlide();
  return useMemo(() => ({ ...output, ...slide }), [output, slide]);
}

export function useProjectSlide(): ProjectSlide {
  return useRequiredContext(ProjectSlideContext, 'useProjectSlide');
}

export function useProjectEditorRegistration(): ProjectEditorRegistration {
  return useRequiredContext(ProjectEditorRegistrationContext, 'useProjectEditorRegistration');
}

/** Convenience union of all session slices; re-renders when any slice changes. */
export function useProject(): ProjectContextValue {
  const files = useProjectFiles();
  const selection = useProjectSelection();
  const content = useProjectContent();
  const presence = useProjectPresence();
  const replay = useProjectReplay();
  const previewStatus = useProjectPreviewStatus();
  const previewOutput = useProjectPreviewOutput();
  return useMemo(() => ({
    ...files,
    ...selection,
    ...content,
    ...presence,
    ...previewStatus,
    ...previewOutput,
    replay,
  }), [files, selection, content, presence, replay, previewStatus, previewOutput]);
}
