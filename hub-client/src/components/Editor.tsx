import { useState, useCallback, useMemo, useRef, useEffect } from 'react';
import type { ReactNode } from 'react';
import { initialsFor } from '../utils/facepile';
import { DiffEditor } from '@monaco-editor/react';
import type * as Monaco from 'monaco-editor';
import type { ProjectEntry, FileEntry } from '@quarto/preview-renderer/types/project';
import { isBinaryExtension, isImageExtension, isSourceFile } from '@quarto/preview-renderer/types/project';
import type { Route } from '../utils/routing';
import { buildFullUrl, buildShareableUrl } from '../utils/routing';
import { deleteFile, exportProjectAsZip, type EditorContentChange } from '@quarto/preview-runtime';
import { clearCapture, getFileContent } from '@quarto/preview-runtime';
import { PreviewStatusBar } from './render/PreviewStatusBar';
import { hasExecutableCells } from '../services/executableCells';
import { usePreference } from '../hooks/usePreference';
import { useTheme } from './ThemeContext';
import { useIntelligence } from '../hooks/useIntelligence';
import { useSlideThumbnails } from '../hooks/useSlideThumbnails';
import { useCursorToSlide } from '../hooks/useCursorToSlide';
import { useSidebarDrawer } from '../hooks/useSidebarDrawer';
import { editorDocumentTitle, useDocumentTitle } from '../hooks/useDocumentTitle';
import { useDocBranches } from '../hooks/useDocBranches';
import { setActiveBranch, createBranch, mergeBranchToMain, deleteBranch } from '../services/branchService';
import BranchBar from './BranchBar';
import { diagnosticsToMarkers } from '../utils/diagnosticToMonaco';
import { perfMark } from '../utils/perfCounters';
import EphemeralSessionBanner from './EphemeralSessionBanner';
import { importAvailable, type ImportOutcome } from '../pandoc/importService';
import { useImportFormats } from '../pandoc/useImportFormats';
import { commitImport, defaultImportStorageDeps } from '../services/importStorage';
import ShareDialog from './ShareDialog';
import ProjectTopBar from './ProjectTopBar';
import DocumentTopBar from './DocumentTopBar';
import DocumentEditor from './DocumentEditor';
import { getLanguageForFile } from '../utils/monacoLanguage';
import Tooltip from './Tooltip';
import { PreviewIcon } from './icons';
import SidebarTabs from './SidebarTabs';
import SidebarDrawer from './SidebarDrawer';
import OutlinePanel from './OutlinePanel';
import ProjectTab from './tabs/ProjectTab';
import StatusTab from './tabs/StatusTab';
import AboutTab from './tabs/AboutTab';
import ImageViewer from './ImageViewer';
import ReplayDrawer from './ReplayDrawer';
import './Editor.css';
import SplitFrame, { type SplitFrameHandle } from './SplitFrame';
import { ProjectSettings } from '../embed/ProjectSettings';
import ProjectFileSidebar from '../embed/ProjectFileSidebar';
import { ProjectSyncStatus } from '../embed/parts';
import { FileActionsProvider, useFileActions, type FileActionAdapters } from '../embed/useFileActions';
import {
  useProjectContent,
  useProjectEditorRegistration,
  useProjectFiles,
  useProjectPresence,
  useProjectPreviewOutput,
  useProjectPreviewStatus,
  useProjectReplay,
  useProjectSelection,
} from '../embed/ProjectProvider';
import PreviewRouter from './render/PreviewRouter';
import { isSlidesFormat } from './render/getQ2Format';
import { useDownloadAs } from '../pandoc/useDownloadAs';
import { download as downloadStrings } from '../strings';
import { isLocalEditor } from '../services/localDurability';
import { reclaimOpenLocalFile } from '../services/localReclamationRuntime';

interface Props {
  project: ProjectEntry;
  files: FileEntry[];
  /** Explicitly created folders (may be empty of files). */
  folders?: string[];
  fileContents: Map<string, string>;
  /**
   * Path -> change counter for binary (image) documents. Bumped by App when
   * a binary doc syncs or changes so the image viewer re-reads its bytes.
   */
  binaryFileVersions?: Map<string, number>;
  onDisconnect: () => void;
  onContentOperations: (path: string, changes: EditorContentChange[]) => void;
  /** Current route from URL */
  route: Route;
  /** Callback to update URL when file changes */
  onNavigateToFile: (filePath: string, options?: { anchor?: string; replace?: boolean }) => void;
  /** Actor ID -> identity mapping from the IndexDocument */
  identities?: Record<string, import('@quarto/preview-runtime').ActorIdentity>;
  /** Path -> recorded engine capture sidecar entry (bd-sfet3264). */
  captures?: Record<string, import('@quarto/preview-runtime').CaptureRef>;
  /**
   * Whether at least one q2 executor is currently online for this project
   * (bd-sfet3264 Phase 2). Gates the Run affordance (Phase 4b).
   */
  executorsOnline?: boolean;
  /**
   * Broadcast an "execute this document now" request to a connected executor
   * (bd-sfet3264 Phase 4b). Returns the request id, or null when not connected.
   */
  onRequestExecution?: (path: string) => string | null;
  /** Whether the project is connected to the sync server */
  isOnline: boolean;
  /**
   * `q2 preview --ui editor` without `--allow-edit` (bd-ov4gqk3m): edits
   * sync live to everyone connected but are never written to disk.
   * Drives the ephemeral-session banner. Absent/false on a real hub.
   */
  sessionEphemeral?: boolean;
  /**
   * Host-provided bar rendered under the top bar (bd-fxdcxbpq): the
   * one-time invite welcome banner. Hidden in fullscreen preview.
   */
  banner?: ReactNode;
  /**
   * The local user's display name; embedded as `from=` in share links
   * (bd-fxdcxbpq) so the invite landing can say who shared the document.
   */
  userName?: string;
}

interface EditorContentProps extends Props {
  localEditor: boolean;
  isEditorDragOver: boolean;
  buildFileShareUrl: (filePath: string) => string;
}

async function commitDocumentImport(
  outcome: Extract<ImportOutcome, { ok: true }>,
  qmdPath: string,
) {
  return commitImport(outcome, qmdPath, defaultImportStorageDeps());
}

export default function Editor(props: Props) {
  const { project: connectedProject, files, identities } = useProjectFiles();
  const project = connectedProject ?? props.project;
  const localEditor = isLocalEditor();
  const importEnabled = importAvailable();
  const importFormats = useImportFormats(importEnabled);
  const [isEditorDragOver, setIsEditorDragOver] = useState(false);

  const handleOpenInNewTab = useCallback((file: FileEntry) => {
    const url = buildFullUrl({ type: 'file', projectId: project.id, filePath: file.path });
    window.open(url, '_blank');
  }, [project.id]);

  const buildFileShareUrl = useCallback(
    (filePath: string) =>
      buildShareableUrl(
        project.indexDocId,
        project.syncServer,
        project.description,
        filePath,
        {
          from: props.userName,
          preview: {
            kind: 'project',
            fileName: filePath,
            topFiles: files.filter((file) => file.path !== filePath).slice(0, 2).map((file) => file.path),
            fileCount: files.length,
            contributorInitials: [
              ...new Set(
                [props.userName, ...Object.values(identities ?? {}).map((identity) => identity.name)].filter(
                  (name): name is string => !!name,
                ),
              ),
            ].map((name) => initialsFor(name)).slice(0, 4),
          },
        },
      ),
    [project.indexDocId, project.syncServer, project.description, files, identities, props.userName],
  );

  const handleCopyLink = useCallback(async (file: FileEntry) => {
    await navigator.clipboard.writeText(buildFileShareUrl(file.path));
  }, [buildFileShareUrl]);

  const deleteProjectFile = useCallback(async (file: FileEntry) => {
    if (localEditor) await reclaimOpenLocalFile(file.path);
    else deleteFile(file.path);
  }, [localEditor]);

  const adapters = useMemo<FileActionAdapters>(() => ({
    importFormats: importEnabled ? importFormats : undefined,
    commitImport: importEnabled ? commitDocumentImport : undefined,
    windowDrops: importEnabled,
    deleteFile: deleteProjectFile,
    onOpenInNewTab: localEditor ? undefined : handleOpenInNewTab,
    onCopyLink: localEditor ? undefined : handleCopyLink,
    onEditorDragOverChange: setIsEditorDragOver,
  }), [deleteProjectFile, handleCopyLink, handleOpenInNewTab, importEnabled, importFormats, localEditor]);

  return (
    <div className="editor-container">
      <FileActionsProvider adapters={adapters}>
        <EditorContent
          {...props}
          localEditor={localEditor}
          isEditorDragOver={isEditorDragOver}
          buildFileShareUrl={buildFileShareUrl}
        />
      </FileActionsProvider>
    </div>
  );
}

function EditorContent(props: EditorContentProps) {
  const {
    onDisconnect,
    onContentOperations,
    route,
    onNavigateToFile,
    executorsOnline,
    onRequestExecution,
    sessionEphemeral,
    banner,
    localEditor,
    isEditorDragOver,
    buildFileShareUrl,
  } = props;
  const {
    project: connectedProject,
    files,
    binaryFileVersions,
    identities,
    captures,
    isOnline,
  } = useProjectFiles();
  const project = connectedProject ?? props.project;
  const { currentFile, openFile, editorReady } = useProjectSelection();
  const { content, fileContents } = useProjectContent();
  const { remoteUsers } = useProjectPresence();
  const { state: replayState, controls: replayControls } = useProjectReplay();
  const {
    format: currentFormat,
    previewMode,
    wasmStatus,
    wasmError,
    outstandingCommentCount,
    attributionGenerating,
  } = useProjectPreviewStatus();
  const { diagnostics, astJson, currentSlideIndex } = useProjectPreviewOutput();
  const registration = useProjectEditorRegistration();
  const editorRef = registration.editorRef;
  const documentEditorRef = registration.editorHandleRef;
  const editorHasFocusRef = registration.editorHasFocusRef;
  const replayActiveRef = registration.replayActiveRef;
  const previewReplayScrollRef = registration.previewReplayScrollRef;
  const previewRestoreScrollRef = registration.previewRestoreScrollRef;
  const previewSetScrollRatioRef = registration.previewSetScrollRatioRef;
  const previewFocusRef = registration.previewFocusRef;
  const setContent = registration.setContent;
  const setRemoteUsers = registration.setRemoteUsers;
  const setPreviewMode = registration.setPreviewMode;
  const setAttributionGenerating = registration.setAttributionGenerating;
  const userCount = remoteUsers.length;
  const fileActions = useFileActions();
  const [editorPaneFraction, setEditorPaneFraction] = useState(0.5);
  const editorPaneFractionRef = useRef(0.5);
  const splitFrameRef = useRef<SplitFrameHandle>(null);
  const handleEditorPaneFractionChange = useCallback((fraction: number) => {
    editorPaneFractionRef.current = fraction;
    setEditorPaneFraction(fraction);
  }, []);
  const handleSetSplitPreset = useCallback((fraction: number) => {
    splitFrameRef.current?.setFraction(fraction);
  }, []);
  useEffect(() => {
    localStorage.removeItem('qh-view-mode');
  }, []);
  // Narrow-viewport sidebar drawer (Phase 5): ≤900px the sidebar leaves
  // the flex row and becomes a modal overlay drawer.
  const sidebarDrawer = useSidebarDrawer();
  const { effectiveTheme } = useTheme();

  // Image files open in the ImageViewer instead of Monaco. Their bytes live
  // in a binary Automerge doc, so the text-oriented hooks (sync, presence,
  // intelligence, replay, branches) are bound to `textFile`, which is null
  // while an image is selected.
  const currentFileIsImage = currentFile !== null && isImageExtension(currentFile.path);
  const textFile = currentFile !== null && !isBinaryExtension(currentFile.path) ? currentFile : null;
  // Text files that are not .qmd/.md (yml, css, json, ...) have no preview:
  // the editor pane takes the whole main area and stays visible in every
  // view mode; the divider and preview pane are not rendered.
  const currentFileIsPlainText = textFile !== null && !isSourceFile(textFile.path);
  // No preview pane for either -> split presets and comments modes are grayed out.
  const previewUnavailable = currentFileIsImage || currentFileIsPlainText;

  // Ensure URL includes the current file path on initial render
  // This handles the case where the URL is just #/p/<id> and we select a default file
  const initialUrlSyncRef = useRef(false);
  useEffect(() => {
    if (initialUrlSyncRef.current) return;
    initialUrlSyncRef.current = true;

    // If route doesn't include a file but we have a currentFile, update the URL
    if (route.type === 'project' && currentFile) {
      onNavigateToFile(currentFile.path, { replace: true });
    }
  }, [route, currentFile, onNavigateToFile]);

  // Local document branches ("forks") for the current file — behind an
  // experimental, default-off preference. When the flag is off, the
  // effective branch is forced to main so disabling it mid-branch can't
  // leave the editor bound to an invisible branch doc.
  const [documentBranchesEnabled] = usePreference('documentBranches');
  const { branches, activeBranchId: rawActiveBranchId } = useDocBranches(textFile?.path ?? null);
  const activeBranchId = documentBranchesEnabled ? rawActiveBranchId : null;

  // "Compare with main" diff view — session-only, leaves when the branch
  // or file changes (merge/delete reset activeBranchId, so those too).
  const [comparingWithMain, setComparingWithMain] = useState(false);
  // Leave the diff view on a file/branch switch — adjusted during render so
  // a stale comparison never commits (bd-cp9wzu6o).
  const [prevCompareContext, setPrevCompareContext] = useState({
    branch: activeBranchId,
    path: currentFile?.path,
  });
  if (
    prevCompareContext.branch !== activeBranchId ||
    prevCompareContext.path !== currentFile?.path
  ) {
    setPrevCompareContext({ branch: activeBranchId, path: currentFile?.path });
    if (comparingWithMain) setComparingWithMain(false);
  }

  // Intelligence for document outline
  const {
    symbols,
    loading: intelligenceLoading,
    error: intelligenceError,
    refresh: refreshIntelligence,
  } = useIntelligence({
    path: textFile?.path ?? null,
    enableSymbols: true,
  });

  // Set the content state on a file switch / create. Routed through the
  // document editor when mounted so its sync state agrees; otherwise (an
  // image is open, or the branch diff view) set the mirror directly.
  const setEditorContent = useCallback((next: string) => {
    const handle = documentEditorRef.current;
    if (handle) handle.setContent(next);
    else setContent(next);
  }, []);
  // Apply an AST rewrite from the preview through the document editor.
  const handleContentRewrite = useCallback((next: string) => {
    documentEditorRef.current?.rewriteContent(next);
  }, []);

  // Scroll sync state (persisted in localStorage)
  const [scrollSyncEnabled] = usePreference('scrollSyncEnabled');

  // q2-preview block editing on/off (bd-ew0vak6b) — the Edit pill in the
  // replay bar. Persisted; `ReactPreview` reads the same preference
  // directly (like `richText`) and forwards it to the iframe as
  // `editingDisabled`, so nothing is threaded through PreviewRouter.
  const [previewEditing, setPreviewEditing] = usePreference('previewEditing');

  // Attribution overlay — session-only useState (not persisted).
  // Owned here, surfaced via the toggle in the replay bar, and
  // threaded into ReactPreview where `useAttribution` consumes it
  // as the `enabled` flag. Treated as an inspection mode rather
  // than a setting: resets on reload so a previously-curious view
  // doesn't bleed into the next session.
  const [attributionOn, setAttributionOn] = useState(false);
  // Comment-bubble display mode (session-only, like attribution):
  // three-way toggle in the replay bar, threaded into the q2-preview
  // iframe where CommentBlock consumes it.
  const [commentsMode, setCommentsMode] = useState<'expand' | 'show' | 'hide'>('show');
  // Content version for triggering thumbnail regeneration
  const [contentVersion, setContentVersion] = useState(0);

  const handleFormatChange = registration.setFormat;

  // Generate thumbnails for slides (only for reveal decks)
  const thumbnails = useSlideThumbnails({
    astJson,
    currentFilePath: currentFile?.path ?? '',
    previewReady: wasmStatus === 'ready' && editorReady,
    contentVersion,
    enabled: isSlidesFormat(currentFormat),
  });

  const [showShareDialog, setShowShareDialog] = useState(false);

  // Fullscreen preview mode
  const [isFullscreenPreview, setIsFullscreenPreview] = useState(false);
  const fullscreenToggleRef = useRef<HTMLButtonElement>(null);
  const fullscreenExitRef = useRef<HTMLButtonElement>(null);
  const wasFullscreenPreviewRef = useRef(false);

  // Map cursor position to slide index
  const getSlideForLine = useCursorToSlide(astJson);

  // Keep getSlideForLine in a ref so the cursor listener always has the latest version
  const getSlideForLineRef = useRef(getSlideForLine);
  useEffect(() => {
    getSlideForLineRef.current = getSlideForLine;
  }, [getSlideForLine]);

  const handleSlideChange = registration.setCurrentSlideIndex;

  // Toggle fullscreen preview mode
  const handleToggleFullscreenPreview = useCallback(() => {
    setIsFullscreenPreview(prev => !prev);
  }, []);

  useEffect(() => {
    const wasFullscreen = wasFullscreenPreviewRef.current;
    wasFullscreenPreviewRef.current = isFullscreenPreview;
    if (isFullscreenPreview) {
      if (!previewFocusRef.current?.()) fullscreenExitRef.current?.focus();
    } else if (wasFullscreen) {
      fullscreenToggleRef.current?.focus();
    }
  }, [isFullscreenPreview]);

  // Callback for when preview wants to change file (via link click - adds history)
  const handlePreviewFileChange = useCallback((file: FileEntry, anchor?: string) => {
    openFile(file, { anchor, replace: false });
    setEditorContent(fileContents.get(file.path) ?? '');
  }, [fileContents, openFile, setEditorContent]);

  const handlePreviewOpenNewFileDialog = fileActions.onOpenNewFileDialog;

  const handleDiagnosticsChange = registration.setDiagnostics;
  const handleCommentsChange = registration.setComments;
  const handleWasmStatusChange = registration.setWasmStatus;

  // Callback for when preview AST changes
  const handleAstChange = useCallback((newAstJson: string | null) => {
    registration.setAstJson(newAstJson);
    setContentVersion(prev => prev + 1);
  }, [registration]);

  // Callbacks for preview to register scroll functions
  const handleRegisterSetScrollRatio = useCallback((fn: (ratio: number) => void) => {
    previewSetScrollRatioRef.current = fn;
  }, []);
  const handleRegisterReplayScroll = useCallback((fn: (line: number) => void) => {
    previewReplayScrollRef.current = fn;
  }, []);
  const handleRegisterRestoreScroll = useCallback((fn: (line: number) => void) => {
    previewRestoreScrollRef.current = fn;
  }, []);
  const handleRegisterPreviewFocus = useCallback((fn: () => boolean) => {
    previewFocusRef.current = fn;
  }, []);

  // Update document title based on current file and project.
  // The hook restores the default "Quarto Hub" title on unmount (e.g.
  // when exiting to the project selector).
  useDocumentTitle(editorDocumentTitle(project.description, currentFile?.path));

  // Content for preview: show replay content when active,
  // otherwise the normal Automerge-synced content. We keep `content` state
  // untouched during replay so that when replay exits, the Automerge sync
  // effect's setContent(automergeContent) always produces a state change.
  const displayContent = replayState.isActive ? replayState.currentContent : content;
  const downloadAs = useDownloadAs(currentFile?.path ?? null, displayContent, wasmStatus === 'ready', captures, identities);

  // Refresh intelligence (outline) when content changes
  // VFS is updated via Automerge callbacks, so we trigger refresh after content changes
  useEffect(() => {
    refreshIntelligence();
    perfMark('effect.editor-intelligence');
  }, [content, refreshIntelligence]);

  // Unlocated diagnostics are derived state: computed during render, so the
  // banner never lags one commit behind the markers (bd-cp9wzu6o).
  const { markers: diagnosticMarkers, unlocatedDiagnostics: unlocatedErrors } = useMemo(
    () => diagnosticsToMarkers(diagnostics),
    [diagnostics]
  );

  // Project-level wiring of a freshly created Monaco instance. The editor's
  // intrinsic behaviours (sync, presence, providers, paste, Cmd+B, gutter
  // compaction) are attached by DocumentEditor before this runs.
  const handleEditorMount = (editor: Monaco.editor.IStandaloneCodeEditor) => {
    const handle = documentEditorRef.current;
    if (handle !== null && currentFile !== null) {
      registration.registerEditor(editor, handle, { filePath: currentFile.path, branchId: activeBranchId });
    }

    // Track editor focus state for scroll sync
    editor.onDidFocusEditorText(() => {
      editorHasFocusRef.current = true;
    });
    editor.onDidBlurEditorText(() => {
      editorHasFocusRef.current = false;
    });

    // Track cursor position changes for slide navigation
    editor.onDidChangeCursorPosition((e) => {
      // Get the cursor line (0-based in Monaco)
      const line = e.position.lineNumber - 1; // Convert to 0-based for our mapping
      const slideIndex = getSlideForLineRef.current(line);
      // Only update if we have a valid slide mapping (null means AST is invalid)
      if (slideIndex !== null) {
        handleSlideChange(slideIndex);
      }
    });

    const domNode = editor.getDomNode();
    if (domNode) {
      domNode.addEventListener('dragover', fileActions.onEditorDragOver);
      domNode.addEventListener('dragleave', fileActions.onEditorDragLeave);
      domNode.addEventListener('drop', fileActions.onEditorDrop);
    }
  };

  const handleEditorUnmount = (editor: Monaco.editor.IStandaloneCodeEditor) => {
    const domNode = editor.getDomNode();
    if (domNode) {
      domNode.removeEventListener('dragover', fileActions.onEditorDragOver);
      domNode.removeEventListener('dragleave', fileActions.onEditorDragLeave);
      domNode.removeEventListener('drop', fileActions.onEditorDrop);
    }
    registration.unregisterEditor(editor);
  };

  // Handle symbol click from outline panel - navigate editor to symbol location
  const handleSymbolClick = useCallback((symbol: { range: { start: { line: number; character: number } } }) => {
    registration.cancelEditorViewStateRestore();
    if (!editorRef.current) return;

    // Convert from 0-based LSP position to 1-based Monaco position
    const lineNumber = symbol.range.start.line + 1;
    const column = symbol.range.start.character + 1;

    // Move cursor and reveal the line
    editorRef.current.setPosition({ lineNumber, column });
    editorRef.current.revealLineInCenter(lineNumber);
    editorRef.current.focus();
  }, [registration]);

  const handleShare = useCallback(() => {
    setShowShareDialog(true);
  }, []);

  const shareableUrl = currentFile ? buildFileShareUrl(currentFile.path) : undefined;

  return (
    <>
      <div className="editor-columns">
        {/* Project column: project-scoped chrome (top bar, sidebar).
            The whole column is inside SidebarDrawer, so at ≤900px
            it becomes the off-canvas drawer in one piece. */}
        {!isFullscreenPreview && (
          <SidebarDrawer drawer={sidebarDrawer}>
          <div className="project-column">
            <ProjectTopBar
              projectName={project.description}
              onChooseNewProject={onDisconnect}
              onShare={localEditor ? undefined : handleShare}
            />
            <SidebarTabs
              disabled={replayState.isActive}
              headerExtras={(id) =>
                id === 'files' ? (
                  <ProjectSyncStatus scope="project" dotPosition="end" enabled={!localEditor} />
                ) : null
              }
            >
            {(activeTab) => {
              switch (activeTab) {
                case 'files':
                  return (
                    <ProjectFileSidebar />
                  );
                case 'outline':
                  return (
                    <OutlinePanel
                      symbols={symbols}
                      onSymbolClick={handleSymbolClick}
                      loading={intelligenceLoading}
                      error={intelligenceError}
                      thumbnails={thumbnails}
                    />
                  );
                case 'project':
                  return (
                    <ProjectTab
                      project={project}
                      onExportZip={exportProjectAsZip}
                      showSyncServer={!localEditor}
                    />
                  );
                case 'status':
                  return (
                    <StatusTab
                      wasmStatus={wasmStatus}
                      wasmError={wasmError}
                      userCount={userCount}
                      remoteUsers={remoteUsers}
                      isOnline={isOnline}
                      showCollaborators={!localEditor}
                    />
                  );
                case 'settings':
                  return <ProjectSettings />;
                case 'about':
                  return <AboutTab wasmStatus={wasmStatus} />;
                default:
                  return null;
              }
            }}
          </SidebarTabs>
          </div>
          </SidebarDrawer>
        )}

        {/* Document column: document-scoped chrome (top bar, panes, bottom bar) */}
        <div className="document-column">
        {!isFullscreenPreview && (
          <div className="header-wrapper">
            <DocumentTopBar
              currentFilePath={currentFile?.path ?? null}
              currentFormat={currentFormat}
              onToggleFullscreenPreview={handleToggleFullscreenPreview}
              fullscreenToggleRef={fullscreenToggleRef}
              isFullscreenPreview={isFullscreenPreview}
              sidebarOpen={sidebarDrawer.sidebarVisible}
              onToggleSidebar={sidebarDrawer.toggle}
              sidebarToggleRef={sidebarDrawer.toggleRef}
              splitFraction={editorPaneFraction}
              onSetSplit={handleSetSplitPreset}
              splitDisabled={previewUnavailable}
              downloadAs={
                downloadAs.available && currentFile && isSourceFile(currentFile.path)
                  ? {
                      ...downloadAs,
                      disabledReason:
                        previewMode.mode === 'neither' ? downloadStrings.neitherDescription(previewMode.formatKey) : undefined,
                    }
                  : undefined
              }
            />
            {replayState.isActive && (
              <div className="replay-mode-banner">REPLAY MODE</div>
            )}
          </div>
        )}

        {!isFullscreenPreview && !localEditor && sessionEphemeral && <EphemeralSessionBanner />}

        {/* Invite welcome banner (bd-fxdcxbpq) or other host-provided chrome. */}
        {!isFullscreenPreview && !localEditor && banner}

        {!isFullscreenPreview && unlocatedErrors.length > 0 && (
          <div className="diagnostics-banner">
            {unlocatedErrors.map((diag, i) => (
              <div key={i} className={`diagnostic-item diagnostic-${diag.kind}`}>
                {diag.code && <span className="diagnostic-code">[{diag.code}]</span>}
                <span className="diagnostic-title">{diag.title}</span>
                {diag.problem && <span className="diagnostic-problem">: {diag.problem}</span>}
              </div>
            ))}
          </div>
        )}

        <main id="main-content" tabIndex={-1} className="editor-main">
        {/* No file selected (e.g. a project with no files): an empty state
            takes the whole editor + preview area. Mounting the editor here
            would offer a buffer that no file backs, so edits would be lost
            (GH #957). */}
        {!currentFile && (
          <div className="no-file-empty-state" data-testid="no-file-empty-state">
            <p>This project has no files yet. Create a file or pick one from the Files panel.</p>
            <button type="button" className="qh-btn primary" onClick={fileActions.onNewFile}>
              New file
            </button>
          </div>
        )}
        {/* Image files: the viewer takes the whole editor + preview area */}
        {currentFileIsImage && currentFile && (
          <ImageViewer
            key={currentFile.path}
            path={currentFile.path}
            version={binaryFileVersions?.get(currentFile.path) ?? 0}
          />
        )}
        {currentFile && !currentFileIsImage && (
          <SplitFrame
            ref={splitFrameRef}
            defaultFraction={editorPaneFractionRef.current}
            onFractionChange={handleEditorPaneFractionChange}
            dividerLabel="Resize editor and preview panes"
            leftClassName={`pane editor-pane${isEditorDragOver ? ' drag-over' : ''}`}
            rightClassName={`pane preview-pane${isFullscreenPreview ? ' fullscreen' : ''}`}
            dividerClassName="pane-divider"
            left={(!isFullscreenPreview || currentFileIsPlainText) ? (
              <>
                {documentBranchesEnabled && !isBinaryExtension(currentFile.path) && (
                  <BranchBar
                    branches={branches}
                    activeBranchId={activeBranchId}
                    disabled={replayState.isActive}
                    onSwitch={(id) => setActiveBranch(currentFile.path, id)}
                    onFork={(name) => createBranch(currentFile.path, name || undefined)}
                    onMerge={(id) => mergeBranchToMain(currentFile.path, id)}
                    onDelete={(id) => deleteBranch(currentFile.path, id)}
                    comparing={comparingWithMain}
                    onToggleCompare={() => setComparingWithMain((c) => !c)}
                  />
                )}
                <div style={{ display: 'block', flex: 1, minHeight: 0 }}>
                  {comparingWithMain && activeBranchId !== null ? (
                    <DiffEditor
                      key={`diff::${currentFile.path}::${activeBranchId}`}
                      height="100%"
                      language={getLanguageForFile(currentFile.path)}
                      theme={effectiveTheme === 'dark' ? 'quarto-dark' : 'quarto-light'}
                      original={getFileContent(currentFile.path) ?? ''}
                      modified={content}
                      options={{ readOnly: true, renderSideBySide: true, minimap: { enabled: false } }}
                    />
                  ) : (
                    <DocumentEditor
                      ref={documentEditorRef}
                      file={textFile}
                      fileContents={fileContents}
                      onContentOperations={onContentOperations}
                      theme={effectiveTheme}
                      markers={diagnosticMarkers}
                      readOnly={replayState.isActive}
                      replayActiveRef={replayActiveRef}
                      replayIsActive={replayState.isActive}
                      activeBranchId={activeBranchId}
                      presenceEnabled={!localEditor && activeBranchId === null}
                      wasmStatus={wasmStatus}
                      onContentChange={setContent}
                      onPresenceChange={localEditor ? undefined : setRemoteUsers}
                      onMount={handleEditorMount}
                      onUnmount={handleEditorUnmount}
                    />
                  )}
                </div>
              </>
            ) : null}
            right={!currentFileIsPlainText ? (
              <>
                {isFullscreenPreview && (
                  /* block: the tooltip anchor must not generate a box — the
                     button is position: fixed, and an in-flow anchor span
                     would leave an empty line at the top of the pane. */
                  <Tooltip content="Exit fullscreen preview" block>
                    <button
                      ref={fullscreenExitRef}
                      className="qh-icon-btn boxed fullscreen-close-btn"
                      onClick={handleToggleFullscreenPreview}
                      aria-label="Exit fullscreen preview"
                    >
                      <PreviewIcon />
                    </button>
                  </Tooltip>
                )}
                {!isFullscreenPreview && !localEditor && (
                  <PreviewStatusBar
                    path={currentFile.path}
                    executorsOnline={!!executorsOnline}
                    hasExecutableCells={hasExecutableCells(content)}
                    capture={captures?.[currentFile.path]}
                    onRun={(p) => { onRequestExecution?.(p); }}
                    onClear={(p) => clearCapture(p)}
                  />
                )}
                <PreviewRouter
                  onPreviewModeChange={setPreviewMode}
                  projectKey={project.id}
                  content={displayContent}
                  currentFile={currentFile}
                  files={files}
                  fileContents={fileContents}
                  scrollSyncEnabled={scrollSyncEnabled}
                  editorRef={editorRef}
                  editorReady={editorReady}
                  editorHasFocusRef={editorHasFocusRef}
                  onExplicitEditorNavigation={registration.cancelEditorViewStateRestore}
                  onFileChange={handlePreviewFileChange}
                  onOpenNewFileDialog={handlePreviewOpenNewFileDialog}
                  onDiagnosticsChange={handleDiagnosticsChange}
                  onCommentsChange={handleCommentsChange}
                  onWasmStatusChange={handleWasmStatusChange}
                  onRegisterScrollToLine={handleRegisterRestoreScroll}
                  onRegisterSetScrollRatio={handleRegisterSetScrollRatio}
                  onRegisterReplayScroll={handleRegisterReplayScroll}
                  onRegisterRestoreScroll={handleRegisterRestoreScroll}
                  onRegisterFocus={handleRegisterPreviewFocus}
                  onAstChange={handleAstChange}
                  currentSlideIndex={currentSlideIndex}
                  onSlideChange={handleSlideChange}
                  onFormatChange={handleFormatChange}
                  onContentRewrite={handleContentRewrite}
                  identities={identities}
                  captures={captures}
                  attributionOn={attributionOn}
                  attributionHeads={replayState.isActive ? replayState.currentHeads : null}
                  attributionBranchId={activeBranchId}
                  commentsMode={commentsMode}
                  onAttributionGeneratingChange={setAttributionGenerating}
                />
              </>
            ) : null}
          />
        )}
        </main>

        {/* Document bottom bar: replay drawer. Stays mounted in
            fullscreen preview so sync status and replay remain visible. */}
        <div className="document-bottom-bar">
          <ReplayDrawer
            state={replayState}
            controls={replayControls}
            disabled={!!currentFile && isBinaryExtension(currentFile.path)}
            identities={identities}
            attributionOn={attributionOn}
            onAttributionChange={setAttributionOn}
            commentsMode={commentsMode}
            onCommentsModeChange={setCommentsMode}
            commentsDisabled={previewUnavailable}
            previewEditing={previewEditing}
            onPreviewEditingChange={setPreviewEditing}
            // Only q2-preview has a block-edit surface (q2-debug ignores
            // editingDisabled; slides have no editor).
            // `currentFormat` is only reported by the preview router, which
            // is not mounted for images / plain-text files, so it would keep
            // the previous document's format — gate on previewUnavailable too.
            previewEditingDisabled={previewUnavailable || currentFormat !== 'q2-preview'}
            commentsCount={outstandingCommentCount}
            attributionGenerating={attributionGenerating}
            attributionDisabled={
              previewUnavailable || (currentFormat !== 'q2-debug' && currentFormat !== 'q2-preview')
            }
            statusSlot={<ProjectSyncStatus scope="document" verbose enabled={!localEditor} />}
          />
        </div>
        </div>
      </div>

      {/* Share project dialog — mounted only while open (bd-cp9wzu6o) */}
      {showShareDialog && !localEditor && (
        <ShareDialog
          isOpen
          shareableUrl={shareableUrl}
          onClose={() => setShowShareDialog(false)}
        />
      )}
    </>
  );
}
