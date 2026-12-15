import { memo, useCallback, useEffect, useMemo, useRef, type ReactNode } from 'react';
import {
  applyEditorOperations,
  diffToEditorChanges,
  getFileContent,
} from '@quarto/preview-runtime';
import type { RenderComment } from '@quarto/preview-renderer/types/diagnostic';
import type { PresenceState } from '../services/presenceService';
import { isBinaryExtension, isSourceFile } from '@quarto/preview-renderer/types/project';
import DocumentEditor, { type DocumentEditorProps } from '../components/DocumentEditor';
import { ConnectionStatusPanel } from '../components/ConnectionStatusDialog';
import FileSidebarToolbar, { type FileSidebarToolbarProps } from '../components/FileSidebarToolbar';
import FileTree, { type FileTreeProps } from '../components/FileTree';
import '../components/FileSidebar.css';
import OutlinePanel from '../components/OutlinePanel';
import ReplayDrawer from '../components/ReplayDrawer';
import SyncStatusBadge from '../components/SyncStatusBadge';
import PreviewRouter from '../components/render/PreviewRouter';
import { isSlidesFormat } from '../components/render/getQ2Format';
import { useTheme } from '../components/themeContext';
import { useCursorToSlide } from '../hooks/useCursorToSlide';
import { useIntelligence } from '../hooks/useIntelligence';
import { usePreference } from '../hooks/usePreference';
import { useSlideThumbnails } from '../hooks/useSlideThumbnails';
import { diagnosticsToMarkers } from '../utils/diagnosticToMonaco';
import {
  useProjectContent,
  useProjectEditorRegistration,
  useProjectFiles,
  useProjectPreviewData,
  useProjectPreviewStatus,
  useProjectReplay,
  useProjectSelection,
  useProjectSlide,
  type CommentsMode,
} from './projectContext';
import { PartPlaceholder, ProjectPart } from './ProjectPart';
import { useFileActionCapabilities, useFileActions, useOptionalFileActions } from './fileActionsContext';

export { ProjectSettings } from './ProjectSettings';
export type { CommentsMode } from './projectContext';

export const ProjectFileToolbar = memo(function ProjectFileToolbar(props: Partial<FileSidebarToolbarProps>) {
  useFileActions();
  return <ProjectPart part="file toolbar"><ProjectFileToolbarContent {...props} /></ProjectPart>;
});

function ProjectFileToolbarContent(props: Partial<FileSidebarToolbarProps>) {
  const { currentFile } = useProjectSelection();
  const actions = useFileActions();
  const capabilities = useFileActionCapabilities();
  return (
    <FileSidebarToolbar
      currentFile={currentFile}
      onNewFile={actions.onNewFile}
      onNewFolder={actions.onNewFolder}
      onUploadFiles={actions.onUploadFiles}
      onOpenSearch={actions.onOpenSearch}
      importDocument={capabilities.importDocument}
      {...props}
    />
  );
}

export const ProjectFileTree = memo(function ProjectFileTree(props: Partial<FileTreeProps>) {
  useFileActions();
  return <ProjectPart part="files"><ProjectFileTreeContent {...props} /></ProjectPart>;
});

function ProjectFileTreeContent(props: Partial<FileTreeProps>) {
  const { files, folders } = useProjectFiles();
  const { currentFile } = useProjectSelection();
  const actions = useFileActions();
  const capabilities = useFileActionCapabilities();
  return (
    <FileTree
      files={files}
      folders={folders}
      currentFile={currentFile}
      onSelectFile={actions.onSelectFile}
      onNewFileIn={actions.onNewFileIn}
      onNewFolder={actions.onNewFolder}
      onDeleteFolder={actions.onDeleteFolder}
      onMoveFile={actions.onMoveFile}
      onUploadFiles={actions.onUploadFiles}
      onDropFiles={actions.onDropFiles}
      onMoveFolder={actions.onMoveFolder}
      onDeleteFile={actions.onDeleteFile}
      onRenameFile={actions.onRenameFile}
      onOpenInNewTab={capabilities.onOpenInNewTab}
      onCopyLink={capabilities.onCopyLink}
      {...props}
    />
  );
}

export type ProjectDocumentProps = Partial<Omit<
  DocumentEditorProps,
  'file' | 'fileContents' | 'theme' | 'readOnly' | 'replayActiveRef' | 'replayIsActive'
>>;

export const ProjectDocument = memo(function ProjectDocument(props: ProjectDocumentProps) {
  return <ProjectPart part="document"><ProjectDocumentContent {...props} /></ProjectPart>;
});

function ProjectDocumentContent(props: ProjectDocumentProps) {
  const { currentFile, editor } = useProjectSelection();
  const { fileContents } = useProjectContent();
  const replay = useProjectReplay();
  const { astJson, diagnostics } = useProjectPreviewData();
  const { wasmStatus: sessionWasmStatus } = useProjectPreviewStatus();
  const registration = useProjectEditorRegistration();
  const { editorHandleRef, editorHasFocusRef, replayActiveRef } = registration;
  const { effectiveTheme } = useTheme();
  const fileActions = useOptionalFileActions();
  const {
    onMount,
    onUnmount,
    onContentChange,
    onPresenceChange,
    onContentOperations = applyEditorOperations,
    activeBranchId,
    markers: suppliedMarkers,
    wasmStatus: suppliedWasmStatus,
    ...documentProps
  } = props;
  const file = currentFile !== null && !isBinaryExtension(currentFile.path) ? currentFile : null;
  const derivedMarkers = useMemo(() => diagnosticsToMarkers(diagnostics).markers, [diagnostics]);
  const getSlideForLine = useCursorToSlide(astJson);
  const getSlideForLineRef = useRef(getSlideForLine);
  useEffect(() => {
    getSlideForLineRef.current = getSlideForLine;
  }, [getSlideForLine]);

  const handleMount = useCallback((mounted: Parameters<NonNullable<DocumentEditorProps['onMount']>>[0], monaco: Parameters<NonNullable<DocumentEditorProps['onMount']>>[1]) => {
    if (file !== null && editorHandleRef.current !== null) {
      registration.registerEditor(mounted, editorHandleRef.current, {
        filePath: file.path,
        branchId: activeBranchId ?? null,
      });
    }
    mounted.onDidFocusEditorText(() => {
      editorHasFocusRef.current = true;
    });
    mounted.onDidBlurEditorText(() => {
      editorHasFocusRef.current = false;
    });
    mounted.onDidChangeCursorPosition((event) => {
      const slideIndex = getSlideForLineRef.current(event.position.lineNumber - 1);
      if (slideIndex !== null) registration.setCurrentSlideIndex(slideIndex);
    });
    const domNode = mounted.getDomNode();
    if (domNode !== null && fileActions !== null) {
      domNode.addEventListener('dragover', fileActions.onEditorDragOver);
      domNode.addEventListener('dragleave', fileActions.onEditorDragLeave);
      domNode.addEventListener('drop', fileActions.onEditorDrop);
    }
    onMount?.(mounted, monaco);
  }, [activeBranchId, editorHandleRef, editorHasFocusRef, file, fileActions, onMount, registration]);
  const handleUnmount = useCallback((
    mounted: Parameters<NonNullable<DocumentEditorProps['onUnmount']>>[0],
    monaco: Parameters<NonNullable<DocumentEditorProps['onUnmount']>>[1],
  ) => {
    const domNode = mounted.getDomNode();
    if (domNode !== null && fileActions !== null) {
      domNode.removeEventListener('dragover', fileActions.onEditorDragOver);
      domNode.removeEventListener('dragleave', fileActions.onEditorDragLeave);
      domNode.removeEventListener('drop', fileActions.onEditorDrop);
    }
    editorHasFocusRef.current = false;
    registration.unregisterEditor(mounted);
    onUnmount?.(mounted, monaco);
  }, [editorHasFocusRef, fileActions, onUnmount, registration]);
  const handleContentChange = useCallback((next: string) => {
    registration.setContent(next);
    onContentChange?.(next);
  }, [onContentChange, registration]);
  const handlePresenceChange = useCallback((users: PresenceState[]) => {
    registration.setRemoteUsers(users);
    onPresenceChange?.(users);
  }, [onPresenceChange, registration]);

  const { isActive: replaying } = replay.state;
  useEffect(() => {
    if (editor === null || replaying === false) return;
    const container = editor.getContainerDomNode();
    if (container.contains(document.activeElement)) (document.activeElement as HTMLElement).blur();
    container.inert = true;
    container.classList.add('project-document--replaying');
    return () => {
      container.inert = false;
      container.classList.remove('project-document--replaying');
    };
  }, [editor, replaying]);

  if (file === null) return <PartPlaceholder part="document" state="empty" />;
  return (
    <DocumentEditor
      {...documentProps}
      ref={editorHandleRef}
      file={file}
      fileContents={fileContents}
      onContentOperations={onContentOperations}
      theme={effectiveTheme}
      markers={suppliedMarkers ?? derivedMarkers}
      wasmStatus={suppliedWasmStatus ?? sessionWasmStatus}
      activeBranchId={activeBranchId}
      readOnly={replaying}
      replayActiveRef={replayActiveRef}
      replayIsActive={replaying}
      onContentChange={handleContentChange}
      onPresenceChange={handlePresenceChange}
      onMount={handleMount}
      onUnmount={handleUnmount}
    />
  );
}

export interface ProjectPreviewProps {
  commentsMode?: CommentsMode;
  renderComponents?: Record<string, string>;
  onCommentsChange?: (comments: RenderComment[]) => void;
  authors?: boolean;
  attributionBranchId?: string | null;
  onFormatChange?: (format: string | null) => void;
}

export const ProjectPreview = memo(function ProjectPreview(props: ProjectPreviewProps) {
  return <ProjectPart part="preview"><ProjectPreviewContent {...props} /></ProjectPart>;
});

function ProjectPreviewContent({
  commentsMode: controlledCommentsMode,
  authors,
  attributionBranchId,
  renderComponents,
  onCommentsChange,
  onFormatChange,
}: ProjectPreviewProps) {
  const [scrollSync] = usePreference('scrollSyncEnabled');
  const { project, files, identities, captures } = useProjectFiles();
  const { currentFile, editorReady, openFile } = useProjectSelection();
  const { content, fileContents } = useProjectContent();
  const { currentSlideIndex } = useProjectSlide();
  const replay = useProjectReplay();
  const { attributionOn, commentsMode: sessionCommentsMode } = replay;
  const registration = useProjectEditorRegistration();
  const { editorHandleRef, editorHasFocusRef, previewFocusRef, replayActiveRef } = registration;
  const fileActions = useOptionalFileActions();
  const replaying = replay.state.isActive;
  const path = currentFile?.path ?? null;

  const rewrite = useCallback((newContent: string) => {
    if (replayActiveRef.current === true) return;
    const handle = editorHandleRef.current;
    if (handle !== null && handle.editor !== null) {
      handle.rewriteContent(newContent);
    } else if (path !== null && attributionBranchId == null) {
      const changes = diffToEditorChanges(getFileContent(path) ?? '', newContent);
      if (changes.length > 0) applyEditorOperations(path, changes);
    }
  }, [replayActiveRef, editorHandleRef, path, attributionBranchId]);

  const { previewReplayScrollRef, previewRestoreScrollRef, previewSetScrollRatioRef } = registration;
  const registerReplayScroll = useCallback((scroll: (line: number) => void) => {
    previewReplayScrollRef.current = scroll;
  }, [previewReplayScrollRef]);
  const registerRestoreScroll = useCallback((scroll: (line: number) => void) => {
    previewRestoreScrollRef.current = scroll;
  }, [previewRestoreScrollRef]);
  const registerSetScrollRatio = useCallback((setRatio: (ratio: number) => void) => {
    previewSetScrollRatioRef.current = setRatio;
  }, [previewSetScrollRatioRef]);
  const registerPreviewFocus = useCallback((focus: () => boolean) => {
    previewFocusRef.current = focus;
  }, [previewFocusRef]);
  const handleCommentsChange = useCallback((next: RenderComment[]) => {
    registration.setComments(next);
    onCommentsChange?.(next);
  }, [onCommentsChange, registration]);
  const handleFormatChange = useCallback((next: string | null) => {
    registration.setFormat(next);
    onFormatChange?.(next);
  }, [onFormatChange, registration]);
  const handleFileChange = useCallback((file: NonNullable<typeof currentFile>, anchor?: string) => {
    openFile(file, { anchor, replace: false });
    const nextContent = fileContents.get(file.path) ?? '';
    const handle = editorHandleRef.current;
    if (handle !== null) handle.setContent(nextContent);
    else registration.setContent(nextContent);
  }, [editorHandleRef, fileContents, openFile, registration]);

  const setDiagnostics = registration.setDiagnostics;
  useEffect(() => () => setDiagnostics([]), [setDiagnostics]);

  if (currentFile === null || !isSourceFile(currentFile.path)) {
    return <PartPlaceholder part="preview" state="empty" />;
  }
  return (
    <PreviewRouter
      projectKey={project?.id}
      content={replaying ? replay.state.currentContent : editorReady ? content : fileContents.get(currentFile.path) ?? ''}
      currentFile={currentFile}
      files={files}
      fileContents={fileContents}
      scrollSyncEnabled={scrollSync}
      editorRef={registration.editorRef}
      editorReady={editorReady}
      editorHasFocusRef={editorHasFocusRef}
      onExplicitEditorNavigation={registration.cancelEditorViewStateRestore}
      onFileChange={handleFileChange}
      onOpenNewFileDialog={fileActions?.onOpenNewFileDialog}
      onDiagnosticsChange={registration.setDiagnostics}
      onContentRewrite={rewrite}
      identities={identities}
      captures={captures}
      attributionOn={authors ?? attributionOn}
      attributionHeads={replaying ? replay.state.currentHeads : null}
      attributionBranchId={attributionBranchId}
      onRegisterReplayScroll={registerReplayScroll}
      onRegisterRestoreScroll={registerRestoreScroll}
      onRegisterScrollToLine={registerRestoreScroll}
      onRegisterSetScrollRatio={registerSetScrollRatio}
      onRegisterFocus={registerPreviewFocus}
      onWasmStatusChange={registration.setWasmStatus}
      onPreviewModeChange={registration.setPreviewMode}
      onAstChange={registration.setAstJson}
      currentSlideIndex={currentSlideIndex}
      onSlideChange={registration.setCurrentSlideIndex}
      onAttributionGeneratingChange={registration.setAttributionGenerating}
      commentsMode={controlledCommentsMode ?? sessionCommentsMode}
      renderComponents={renderComponents}
      onCommentsChange={handleCommentsChange}
      onFormatChange={handleFormatChange}
    />
  );
}

export const ProjectOutline = memo(function ProjectOutline() {
  return <ProjectPart part="outline"><ProjectOutlineContent /></ProjectPart>;
});

function ProjectOutlineContent() {
  const { currentFile, editor, editorReady } = useProjectSelection();
  const { content } = useProjectContent();
  const { format, wasmStatus } = useProjectPreviewStatus();
  const { astJson, contentVersion } = useProjectPreviewData();
  const registration = useProjectEditorRegistration();
  const textFile = currentFile !== null && !isBinaryExtension(currentFile.path) ? currentFile : null;
  const { symbols, loading, error, refresh } = useIntelligence({
    path: textFile?.path ?? null,
    enableSymbols: true,
  });
  const thumbnails = useSlideThumbnails({
    astJson,
    currentFilePath: textFile?.path ?? '',
    previewReady: wasmStatus === 'ready' && editorReady,
    contentVersion,
    enabled: textFile !== null && isSlidesFormat(format),
  });

  useEffect(() => {
    refresh();
  }, [content, refresh]);

  if (textFile === null) return <PartPlaceholder part="outline" state="empty" />;
  return (
    <OutlinePanel
      symbols={symbols}
      loading={loading}
      error={error}
      thumbnails={thumbnails}
      onSymbolClick={(symbol) => {
        registration.cancelEditorViewStateRestore();
        if (editor === null) return;
        const lineNumber = symbol.range.start.line + 1;
        editor.setPosition({ lineNumber, column: symbol.range.start.character + 1 });
        editor.revealLineInCenter(lineNumber);
        editor.focus();
      }}
    />
  );
}

export const ProjectHistory = memo(function ProjectHistory({ statusSlot }: { statusSlot?: ReactNode }) {
  return <ProjectPart part="history"><ProjectHistoryContent statusSlot={statusSlot} /></ProjectPart>;
});

function ProjectHistoryContent({ statusSlot }: { statusSlot?: ReactNode }) {
  const { identities } = useProjectFiles();
  const { currentFile } = useProjectSelection();
  const replay = useProjectReplay();
  const {
    format,
    outstandingCommentCount,
    attributionGenerating,
  } = useProjectPreviewStatus();
  const { attributionOn, commentsMode } = replay;
  const registration = useProjectEditorRegistration();
  const [previewEditing, setPreviewEditing] = usePreference('previewEditing');
  if (currentFile === null) return <PartPlaceholder part="history" state="empty" />;
  const previewUnavailable = !isSourceFile(currentFile.path);
  return (
    <ReplayDrawer
      state={replay.state}
      controls={replay.controls}
      disabled={isBinaryExtension(currentFile.path)}
      identities={identities}
      attributionOn={attributionOn}
      onAttributionChange={registration.setAttributionOn}
      attributionGenerating={attributionGenerating}
      attributionDisabled={previewUnavailable || (format !== 'q2-debug' && format !== 'q2-preview')}
      commentsMode={commentsMode}
      onCommentsModeChange={registration.setCommentsMode}
      commentsDisabled={previewUnavailable}
      commentsCount={outstandingCommentCount}
      previewEditing={previewEditing}
      onPreviewEditingChange={setPreviewEditing}
      previewEditingDisabled={previewUnavailable || format !== 'q2-preview'}
      statusSlot={statusSlot}
    />
  );
}

export interface ProjectSyncStatusProps {
  scope?: 'project' | 'document';
  verbose?: boolean;
  dotPosition?: 'start' | 'end';
  enabled?: boolean;
}

export const ProjectSyncStatus = memo(function ProjectSyncStatus({
  scope = 'project',
  verbose = false,
  dotPosition = 'start',
  enabled = true,
}: ProjectSyncStatusProps) {
  const { currentFile } = useProjectSelection();
  if (!enabled) return null;
  return (
    <ProjectPart part="sync status">
      {scope === 'document' && currentFile === null
        ? <PartPlaceholder part="document sync status" state="empty" />
        : <SyncStatusBadge scope={scope} currentFilePath={currentFile?.path ?? null} verbose={verbose} dotPosition={dotPosition} />}
    </ProjectPart>
  );
});

export const ProjectConnectionStatus = memo(function ProjectConnectionStatus() {
  return <ProjectPart part="connection"><ProjectConnectionStatusContent /></ProjectPart>;
});

function ProjectConnectionStatusContent() {
  const { currentFile } = useProjectSelection();
  if (currentFile === null) return <PartPlaceholder part="connection" state="empty" />;
  return <ConnectionStatusPanel currentFilePath={currentFile.path} />;
}
