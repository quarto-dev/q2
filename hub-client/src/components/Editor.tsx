import { useState, useCallback, useMemo, useRef, useEffect } from 'react';
import type { ReactNode } from 'react';
import { initialsFor } from '../utils/facepile';
import { DiffEditor } from '@monaco-editor/react';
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
import { useSidebarDrawer } from '../hooks/useSidebarDrawer';
import { editorDocumentTitle, useDocumentTitle } from '../hooks/useDocumentTitle';
import { useDocBranches } from '../hooks/useDocBranches';
import { setActiveBranch, createBranch, mergeBranchToMain, deleteBranch } from '../services/branchService';
import BranchBar from './BranchBar';
import { diagnosticsToMarkers } from '../utils/diagnosticToMonaco';
import EphemeralSessionBanner from './EphemeralSessionBanner';
import { importAvailable, type ImportOutcome } from '../pandoc/importService';
import { useImportFormats } from '../pandoc/useImportFormats';
import { commitImport, defaultImportStorageDeps } from '../services/importStorage';
import ShareDialog from './ShareDialog';
import ProjectTopBar from './ProjectTopBar';
import DocumentTopBar from './DocumentTopBar';
import { getLanguageForFile } from '../utils/monacoLanguage';
import Tooltip from './Tooltip';
import { PreviewIcon } from './icons';
import SidebarTabs from './SidebarTabs';
import SidebarDrawer from './SidebarDrawer';
import ProjectTab from './tabs/ProjectTab';
import StatusTab from './tabs/StatusTab';
import AboutTab from './tabs/AboutTab';
import ImageViewer from './ImageViewer';
import './Editor.css';
import SplitFrame, { type SplitFrameHandle } from './SplitFrame';
import { ProjectSettings } from '../embed/ProjectSettings';
import ProjectFileSidebar from '../embed/ProjectFileSidebar';
import {
  ProjectDocument,
  ProjectHistory,
  ProjectOutline,
  ProjectPreview,
  ProjectSyncStatus,
} from '../embed/parts';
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
    binaryFileVersions,
    identities,
    captures,
    isOnline,
  } = useProjectFiles();
  const project = connectedProject ?? props.project;
  const { currentFile } = useProjectSelection();
  const { content } = useProjectContent();
  const { remoteUsers } = useProjectPresence();
  const { state: replayState } = useProjectReplay();
  const {
    format: currentFormat,
    previewMode,
    wasmStatus,
    wasmError,
  } = useProjectPreviewStatus();
  const { diagnostics } = useProjectPreviewOutput();
  const { previewFocusRef } = useProjectEditorRegistration();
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

  const [showShareDialog, setShowShareDialog] = useState(false);

  // Fullscreen preview mode
  const [isFullscreenPreview, setIsFullscreenPreview] = useState(false);
  const fullscreenToggleRef = useRef<HTMLButtonElement>(null);
  const fullscreenExitRef = useRef<HTMLButtonElement>(null);
  const wasFullscreenPreviewRef = useRef(false);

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

  // Unlocated diagnostics are derived state: computed during render, so the
  // banner never lags one commit behind the markers (bd-cp9wzu6o).
  const { unlocatedDiagnostics: unlocatedErrors } = useMemo(
    () => diagnosticsToMarkers(diagnostics),
    [diagnostics]
  );

  const handleShare = useCallback(() => {
    setShowShareDialog(true);
  }, []);

  const shareableUrl = currentFile ? buildFileShareUrl(currentFile.path) : undefined;
  const historyStatusSlot = useMemo(
    () => <ProjectSyncStatus scope="document" verbose enabled={!localEditor} />,
    [localEditor],
  );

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
                    <ProjectOutline />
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
                    <ProjectDocument
                      activeBranchId={activeBranchId}
                      presenceEnabled={!localEditor && activeBranchId === null}
                      onContentOperations={props.onContentOperations}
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
                <ProjectPreview attributionBranchId={activeBranchId} />
              </>
            ) : null}
          />
        )}
        </main>

        {/* Document bottom bar: replay drawer. Stays mounted in
            fullscreen preview so sync status and replay remain visible. */}
        <div className="document-bottom-bar">
          <ProjectHistory statusSlot={historyStatusSlot} />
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
