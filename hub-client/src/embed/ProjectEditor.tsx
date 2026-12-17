import { memo, useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import type { ReactNode, RefObject } from 'react';
import { exportProjectAsZip } from '@quarto/preview-runtime';
import type { EditorContentChange } from '@quarto/preview-runtime';
import { isBinaryExtension, isImageExtension, isSourceFile } from '@quarto/preview-renderer/types/project';
import DocumentTopBar from '../components/DocumentTopBar';
import DownloadAsControl from '../components/DownloadAsControl';
import EphemeralSessionBanner from '../components/EphemeralSessionBanner';
import ProjectTopBar from '../components/ProjectTopBar';
import ShareDialog from '../components/ShareDialog';
import SidebarDrawer from '../components/SidebarDrawer';
import AboutTab from '../components/tabs/AboutTab';
import ProjectTab from '../components/tabs/ProjectTab';
import StatusTab from '../components/tabs/StatusTab';
import '../components/Editor.css';
import { editorDocumentTitle, useDocumentTitle } from '../hooks/useDocumentTitle';
import { useSidebarDrawer } from '../hooks/useSidebarDrawer';
import { useViewMode } from '../hooks/useViewMode';
import type { ViewMode } from '../hooks/useViewMode';
import { useDownloadAs } from '../pandoc/useDownloadAs';
import { download as downloadStrings, sections } from '../strings';
import { diagnosticsToMarkers } from '../utils/diagnosticToMonaco';
import type { Route } from '../utils/routing';
import { ProjectContent } from './ProjectContent';
import type { ProjectExecutionAdapter } from './ProjectContent';
import ProjectFileSidebar from './ProjectFileSidebar';
import { PartPlaceholder, ProjectPart } from './ProjectPart';
import {
  useProjectContent,
  useProjectEditorRegistration,
  useProjectFiles,
  useProjectPresence,
  useProjectPreviewData,
  useProjectPreviewStatus,
  useProjectReplay,
  useProjectSelection,
} from './projectContext';
import { ProjectSettings } from './ProjectSettings';
import { ProjectSidebar, ProjectSidebarSection } from './ProjectSidebar';
import { ProjectHistory, ProjectOutline, ProjectSyncStatus } from './parts';
import { FileActionsProvider } from './useFileActions';
import type { FileActionAdapters } from './useFileActions';

export interface ProjectEditorAdapters {
  onDisconnect: () => void;
  onContentOperations?: (path: string, changes: EditorContentChange[]) => void;
  route?: Route;
  onNavigateToFile?: (filePath: string, options?: { anchor?: string; replace?: boolean }) => void;
  buildShareUrl?: (filePath: string) => string;
  fileActions?: FileActionAdapters;
  presenceEnabled?: boolean;
  syncStatusEnabled?: boolean;
  collaborationEnabled?: boolean;
  execution?: ProjectExecutionAdapter;
  onOpenPrintable?: (path: string, format: string | null) => void | Promise<void>;
  onExportProject?: (rootDir: string) => Uint8Array;
}

export interface ProjectEditorProps {
  adapters: ProjectEditorAdapters;
  sessionEphemeral?: boolean;
  banner?: ReactNode;
  mainContentId?: string;
}

export interface ProjectHeaderProps {
  onChooseNewProject: () => void;
  buildShareUrl?: (filePath: string) => string;
}

export function ProjectHeader(props: ProjectHeaderProps) {
  return <ProjectPart part="project header"><ProjectHeaderContent {...props} /></ProjectPart>;
}

function ProjectHeaderContent({ onChooseNewProject, buildShareUrl }: ProjectHeaderProps) {
  const { project } = useProjectFiles();
  const { currentFile } = useProjectSelection();
  const [showShareDialog, setShowShareDialog] = useState(false);
  const shareableUrl = currentFile && buildShareUrl ? buildShareUrl(currentFile.path) : undefined;
  if (project === null) return <PartPlaceholder part="project header" state="connecting" />;

  return (
    <div className="qh-scope project-header">
      <ProjectTopBar
        projectName={project.description}
        onChooseNewProject={onChooseNewProject}
        onShare={buildShareUrl ? () => setShowShareDialog(true) : undefined}
      />
      {showShareDialog && buildShareUrl && (
        <ShareDialog
          isOpen
          shareableUrl={shareableUrl}
          onClose={() => setShowShareDialog(false)}
        />
      )}
    </div>
  );
}

export interface ProjectDocumentHeaderProps {
  sidebarOpen?: boolean;
  onToggleSidebar?: () => void;
  sidebarToggleRef?: RefObject<HTMLButtonElement | null>;
  sidebarDrawerId?: string;
  viewMode?: ViewMode;
  onViewModeChange?: (mode: ViewMode) => void;
  /** @deprecated Use `viewMode` instead. */
  splitFraction?: number;
  /** @deprecated Use `onViewModeChange` instead. */
  onSetSplit?: (fraction: number) => void;
  isFullscreenPreview?: boolean;
  onToggleFullscreenPreview?: () => void;
  fullscreenToggleRef?: RefObject<HTMLButtonElement | null>;
  onOpenPrintable?: (path: string, format: string | null) => void | Promise<void>;
}

export function ProjectDocumentHeader(props: ProjectDocumentHeaderProps) {
  return <ProjectPart part="document header"><ProjectDocumentHeaderContent {...props} /></ProjectPart>;
}

function ProjectDocumentHeaderContent({
  sidebarOpen,
  onToggleSidebar,
  sidebarToggleRef,
  sidebarDrawerId,
  viewMode,
  onViewModeChange,
  splitFraction,
  onSetSplit,
  isFullscreenPreview = false,
  onToggleFullscreenPreview,
  fullscreenToggleRef,
  onOpenPrintable,
}: ProjectDocumentHeaderProps) {
  const { currentFile } = useProjectSelection();
  const { format: currentFormat } = useProjectPreviewStatus();
  const currentFileIsImage = currentFile !== null && isImageExtension(currentFile.path);
  const textFile = currentFile !== null && !isBinaryExtension(currentFile.path) ? currentFile : null;
  const currentFileIsPlainText = textFile !== null && !isSourceFile(textFile.path);

  return (
    <div className="qh-scope project-document-header">
      <DocumentTopBar
        currentFilePath={currentFile?.path ?? null}
        currentFormat={currentFormat}
        onToggleFullscreenPreview={onToggleFullscreenPreview}
        fullscreenToggleRef={fullscreenToggleRef}
        isFullscreenPreview={isFullscreenPreview}
        sidebarOpen={sidebarOpen}
        onToggleSidebar={onToggleSidebar}
        sidebarToggleRef={sidebarToggleRef}
        sidebarDrawerId={sidebarDrawerId}
        viewMode={viewMode}
        onViewModeChange={onViewModeChange}
        splitFraction={splitFraction}
        onSetSplit={onSetSplit}
        splitDisabled={currentFile === null || currentFileIsImage || currentFileIsPlainText}
        downloadControl={<ProjectDownloadAsControl />}
        printingEnabled={onOpenPrintable !== undefined}
        onOpenPrintable={onOpenPrintable}
      />
    </div>
  );
}

function ProjectDownloadAsControl() {
  const { currentFile } = useProjectSelection();
  const { content } = useProjectContent();
  const { captures, identities } = useProjectFiles();
  const { state: replayState } = useProjectReplay();
  const { previewMode, wasmStatus } = useProjectPreviewStatus();
  const displayContent = replayState.isActive ? replayState.currentContent : content;
  const downloadAs = useDownloadAs(
    currentFile?.path ?? null,
    displayContent,
    wasmStatus === 'ready',
    captures,
    identities,
  );
  if (!downloadAs.available || !currentFile || !isSourceFile(currentFile.path)) return null;

  return (
    <DownloadAsControl
      formats={downloadAs.formats}
      status={downloadAs.status}
      disabledReason={previewMode.mode === 'neither' ? downloadStrings.neitherDescription(previewMode.formatKey) : undefined}
      onSelect={downloadAs.start}
      book={downloadAs.book}
      onOpen={downloadAs.refreshBook}
      onCancel={downloadAs.cancel}
      onDismiss={downloadAs.dismiss}
    />
  );
}

function ProjectStandardSidebar({ adapters }: { adapters: ProjectEditorAdapters }) {
  const { project, isOnline } = useProjectFiles();
  const { remoteUsers } = useProjectPresence();
  const { wasmStatus, wasmError } = useProjectPreviewStatus();
  const { state: replayState } = useProjectReplay();
  if (project === null) return null;

  return (
    <ProjectSidebar disabled={replayState.isActive}>
      <ProjectSidebarSection
        id="files"
        title={sections.files}
        defaultExpanded
        headerActions={adapters.syncStatusEnabled ? <ProjectSyncStatus scope="project" dotPosition="end" /> : undefined}
      >
        <ProjectFileSidebar />
      </ProjectSidebarSection>
      <ProjectSidebarSection id="outline" title={sections.outline} defaultExpanded>
        <ProjectOutline />
      </ProjectSidebarSection>
      <ProjectSidebarSection id="project" title={sections.project}>
        <ProjectTab
          project={project}
          onExportZip={adapters.onExportProject ?? exportProjectAsZip}
          showSyncServer={!!adapters.collaborationEnabled}
        />
      </ProjectSidebarSection>
      <ProjectSidebarSection id="status" title={sections.status}>
        <StatusTab
          wasmStatus={wasmStatus}
          wasmError={wasmError}
          userCount={remoteUsers.length}
          remoteUsers={remoteUsers}
          isOnline={isOnline}
          showCollaborators={!!adapters.collaborationEnabled}
        />
      </ProjectSidebarSection>
      <ProjectSidebarSection id="settings" title={sections.settings}>
        <ProjectSettings />
      </ProjectSidebarSection>
      <ProjectSidebarSection id="about" title={sections.about}>
        <AboutTab wasmStatus={wasmStatus} />
      </ProjectSidebarSection>
    </ProjectSidebar>
  );
}

function ReplayBanner() {
  const { state: replayState } = useProjectReplay();
  return replayState.isActive ? <div className="replay-mode-banner">REPLAY MODE</div> : null;
}

function DiagnosticsBanner() {
  const { diagnostics } = useProjectPreviewData();
  const { unlocatedDiagnostics } = useMemo(() => diagnosticsToMarkers(diagnostics), [diagnostics]);
  if (unlocatedDiagnostics.length === 0) return null;
  return (
    <div className="diagnostics-banner">
      {unlocatedDiagnostics.map((diagnostic, index) => (
        <div key={index} className={`diagnostic-item diagnostic-${diagnostic.kind}`}>
          {diagnostic.code && <span className="diagnostic-code">[{diagnostic.code}]</span>}
          <span className="diagnostic-title">{diagnostic.title}</span>
          {diagnostic.problem && <span className="diagnostic-problem">: {diagnostic.problem}</span>}
        </div>
      ))}
    </div>
  );
}

export default memo(function ProjectEditor({ adapters, sessionEphemeral = false, banner, mainContentId }: ProjectEditorProps) {
  const generatedMainContentId = useId();
  const mainId = mainContentId ?? `project-main-${generatedMainContentId}`;
  const { project, error } = useProjectFiles();
  const { currentFile } = useProjectSelection();
  const { previewFocusRef } = useProjectEditorRegistration();
  const [editorPaneFraction, setEditorPaneFraction] = useState(0.5);
  const view = useViewMode();
  const [isEditorDragOver, setIsEditorDragOver] = useState(false);
  const [isFullscreenPreview, setIsFullscreenPreview] = useState(false);
  const fullscreenToggleRef = useRef<HTMLButtonElement>(null);
  const fullscreenExitRef = useRef<HTMLButtonElement>(null);
  const wasFullscreenPreviewRef = useRef(false);
  const initialUrlSyncRef = useRef(false);
  const editorRef = useRef<HTMLDivElement>(null);
  const sidebarDrawer = useSidebarDrawer(editorRef);

  const fileActionAdapters = useMemo<FileActionAdapters>(() => ({
    ...adapters.fileActions,
    onEditorDragOverChange: (over) => {
      adapters.fileActions?.onEditorDragOverChange?.(over);
      setIsEditorDragOver(over);
    },
  }), [adapters.fileActions]);

  const handleEditorPaneFractionChange = useCallback((fraction: number) => {
    setEditorPaneFraction(fraction);
  }, []);
  const handleToggleFullscreenPreview = useCallback(() => {
    setIsFullscreenPreview((value) => !value);
  }, []);

  useEffect(() => {
    if (initialUrlSyncRef.current) return;
    initialUrlSyncRef.current = true;
    if (adapters.route?.type === 'project' && currentFile) {
      adapters.onNavigateToFile?.(currentFile.path, { replace: true });
    }
  }, [adapters, currentFile]);
  useEffect(() => {
    const wasFullscreen = wasFullscreenPreviewRef.current;
    wasFullscreenPreviewRef.current = isFullscreenPreview;
    if (isFullscreenPreview) {
      if (!previewFocusRef.current?.()) fullscreenExitRef.current?.focus();
    } else if (wasFullscreen) {
      fullscreenToggleRef.current?.focus();
    }
  }, [isFullscreenPreview, previewFocusRef]);
  useDocumentTitle(editorDocumentTitle(project?.description ?? 'Project', currentFile?.path));

  const historyStatusSlot = useMemo(
    () => <ProjectSyncStatus scope="document" verbose enabled={!!adapters.syncStatusEnabled} />,
    [adapters.syncStatusEnabled],
  );

  if (project === null) {
    return (
      <div ref={editorRef} className="qh-scope editor-container">
        <PartPlaceholder part="project" state={error !== null ? 'error' : 'connecting'} />
      </div>
    );
  }

  return (
    <div ref={editorRef} className="qh-scope editor-container">
      <FileActionsProvider adapters={fileActionAdapters}>
        <div className="editor-columns">
          {!isFullscreenPreview && (
            <SidebarDrawer drawer={sidebarDrawer}>
              <div className="project-column">
                <ProjectHeader onChooseNewProject={adapters.onDisconnect} buildShareUrl={adapters.buildShareUrl} />
                <ProjectStandardSidebar adapters={adapters} />
              </div>
            </SidebarDrawer>
          )}
          <div className="document-column">
            {!isFullscreenPreview && (
              <div className="header-wrapper">
                <ProjectDocumentHeader
                  sidebarOpen={sidebarDrawer.sidebarVisible}
                  onToggleSidebar={sidebarDrawer.toggle}
                  sidebarToggleRef={sidebarDrawer.toggleRef}
                  sidebarDrawerId={sidebarDrawer.drawerId}
                  viewMode={view.viewMode}
                  onViewModeChange={view.setViewMode}
                  isFullscreenPreview={isFullscreenPreview}
                  onToggleFullscreenPreview={handleToggleFullscreenPreview}
                  fullscreenToggleRef={fullscreenToggleRef}
                  onOpenPrintable={adapters.onOpenPrintable}
                />
                <ReplayBanner />
              </div>
            )}
            {!isFullscreenPreview && sessionEphemeral && <EphemeralSessionBanner />}
            {!isFullscreenPreview && banner}
            {!isFullscreenPreview && <DiagnosticsBanner />}
            <main id={mainId} tabIndex={-1} className="editor-main">
              <ProjectContent
                isFullscreenPreview={isFullscreenPreview}
                isEditorDragOver={isEditorDragOver}
                splitFrameRef={view.splitFrameRef}
                viewMode={view.viewMode}
                defaultFraction={editorPaneFraction}
                onFractionChange={handleEditorPaneFractionChange}
                onToggleFullscreenPreview={handleToggleFullscreenPreview}
                fullscreenExitRef={fullscreenExitRef}
                presenceEnabled={!!adapters.presenceEnabled}
                onContentOperations={adapters.onContentOperations}
                execution={adapters.execution}
              />
            </main>
            <div className="document-bottom-bar">
              <ProjectHistory statusSlot={historyStatusSlot} />
            </div>
          </div>
        </div>
      </FileActionsProvider>
    </div>
  );
});
