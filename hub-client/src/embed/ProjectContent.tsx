import { memo, useCallback, useState } from 'react';
import type { RefObject } from 'react';
import { DiffEditor } from '@monaco-editor/react';
import { getFileContent } from '@quarto/preview-runtime';
import type { EditorContentChange } from '@quarto/preview-runtime';
import { isBinaryExtension, isImageExtension, isSourceFile } from '@quarto/preview-renderer/types/project';
import BranchBar from '../components/BranchBar';
import ImageViewer from '../components/ImageViewer';
import { PreviewStatusBar } from '../components/render/PreviewStatusBar';
import SplitFrame from '../components/SplitFrame';
import type { SplitFrameHandle } from '../components/SplitFrame';
import Tooltip from '../components/Tooltip';
import { PreviewIcon } from '../components/icons';
import { useTheme } from '../components/themeContext';
import { useDocBranches } from '../hooks/useDocBranches';
import { usePreference } from '../hooks/usePreference';
import type { ViewMode } from '../hooks/useViewMode';
import { createBranch, deleteBranch, mergeBranchToMain, setActiveBranch } from '../services/branchService';
import type { BranchMeta } from '../services/branchService';
import { hasExecutableCells } from '../services/executableCells';
import { getLanguageForFile } from '../utils/monacoLanguage';
import { PartPlaceholder, ProjectPart } from './ProjectPart';
import { useProjectContent, useProjectFiles, useProjectReplay, useProjectSelection } from './projectContext';
import { ProjectDocument, ProjectPreview } from './parts';
import { useFileActions } from './fileActionsContext';

export interface ProjectExecutionAdapter {
  executorsOnline?: boolean;
  onRun?: (path: string) => void;
  onClear: (path: string) => void;
}

export interface ProjectDocumentPaneProps {
  branches?: BranchMeta[];
  activeBranchId?: string | null;
  documentBranchesEnabled?: boolean;
  comparingWithMain?: boolean;
  onToggleCompare?: () => void;
  presenceEnabled?: boolean;
  onContentOperations?: (path: string, changes: EditorContentChange[]) => void;
}

export const ProjectDocumentPane = memo(function ProjectDocumentPane(props: ProjectDocumentPaneProps) {
  return <ProjectPart part="document pane"><ProjectDocumentPaneContent {...props} /></ProjectPart>;
});

function ProjectDocumentPaneContent({
  branches = [],
  activeBranchId = null,
  documentBranchesEnabled = false,
  comparingWithMain = false,
  onToggleCompare,
  presenceEnabled = false,
  onContentOperations,
}: ProjectDocumentPaneProps) {
  const { currentFile } = useProjectSelection();
  const { content } = useProjectContent();
  const { state: replayState } = useProjectReplay();
  const { effectiveTheme } = useTheme();
  if (currentFile === null) return <PartPlaceholder part="document" state="empty" />;

  return (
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
          onToggleCompare={onToggleCompare}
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
            presenceEnabled={presenceEnabled && activeBranchId === null}
            onContentOperations={onContentOperations}
          />
        )}
      </div>
    </>
  );
}

export interface ProjectPreviewPaneProps {
  attributionBranchId?: string | null;
  isFullscreenPreview?: boolean;
  onToggleFullscreenPreview?: () => void;
  fullscreenExitRef?: RefObject<HTMLButtonElement | null>;
  execution?: ProjectExecutionAdapter;
}

export const ProjectPreviewPane = memo(function ProjectPreviewPane(props: ProjectPreviewPaneProps) {
  return <ProjectPart part="preview pane"><ProjectPreviewPaneContent {...props} /></ProjectPart>;
});

function ProjectPreviewPaneContent({
  attributionBranchId = null,
  isFullscreenPreview = false,
  onToggleFullscreenPreview,
  fullscreenExitRef,
  execution,
}: ProjectPreviewPaneProps) {
  const { currentFile } = useProjectSelection();
  const { content } = useProjectContent();
  const { captures } = useProjectFiles();
  const handleRun = useCallback((path: string) => execution?.onRun?.(path), [execution]);
  if (currentFile === null) return <PartPlaceholder part="preview" state="empty" />;

  return (
    <>
      {isFullscreenPreview && onToggleFullscreenPreview && (
        <Tooltip content="Exit fullscreen preview" block>
          <button
            ref={fullscreenExitRef}
            className="qh-icon-btn boxed fullscreen-close-btn"
            onClick={onToggleFullscreenPreview}
            aria-label="Exit fullscreen preview"
          >
            <PreviewIcon />
          </button>
        </Tooltip>
      )}
      {!isFullscreenPreview && execution && (
        <PreviewStatusBar
          path={currentFile.path}
          executorsOnline={!!execution.executorsOnline && !!execution.onRun}
          hasExecutableCells={hasExecutableCells(content)}
          capture={captures?.[currentFile.path]}
          onRun={handleRun}
          onClear={execution.onClear}
        />
      )}
      <ProjectPreview attributionBranchId={attributionBranchId} />
    </>
  );
}

export interface ProjectContentProps {
  isFullscreenPreview?: boolean;
  isEditorDragOver?: boolean;
  splitFrameRef?: RefObject<SplitFrameHandle | null>;
  viewMode?: ViewMode;
  defaultFraction?: number;
  onFractionChange?: (fraction: number) => void;
  onToggleFullscreenPreview?: () => void;
  fullscreenExitRef?: RefObject<HTMLButtonElement | null>;
  presenceEnabled?: boolean;
  onContentOperations?: (path: string, changes: EditorContentChange[]) => void;
  execution?: ProjectExecutionAdapter;
}

export const ProjectContent = memo(function ProjectContent(props: ProjectContentProps) {
  return <ProjectPart part="content"><ProjectContentBody {...props} /></ProjectPart>;
});

function ProjectContentBody({
  isFullscreenPreview = false,
  isEditorDragOver = false,
  splitFrameRef,
  viewMode,
  defaultFraction = 0.5,
  onFractionChange,
  onToggleFullscreenPreview,
  fullscreenExitRef,
  presenceEnabled = false,
  onContentOperations,
  execution,
}: ProjectContentProps) {
  const { currentFile } = useProjectSelection();
  const { binaryFileVersions } = useProjectFiles();
  const fileActions = useFileActions();
  const [documentBranchesEnabled] = usePreference('documentBranches');
  const currentFileIsImage = currentFile !== null && isImageExtension(currentFile.path);
  const textFile = currentFile !== null && !isBinaryExtension(currentFile.path) ? currentFile : null;
  const currentFileIsPlainText = textFile !== null && !isSourceFile(textFile.path);
  const { branches, activeBranchId: rawActiveBranchId } = useDocBranches(textFile?.path ?? null);
  const activeBranchId = documentBranchesEnabled ? rawActiveBranchId : null;
  const [comparingWithMain, setComparingWithMain] = useState(false);
  const [prevCompareContext, setPrevCompareContext] = useState({
    branch: activeBranchId,
    path: currentFile?.path,
  });
  if (prevCompareContext.branch !== activeBranchId || prevCompareContext.path !== currentFile?.path) {
    setPrevCompareContext({ branch: activeBranchId, path: currentFile?.path });
    if (comparingWithMain) setComparingWithMain(false);
  }
  const handleToggleCompare = useCallback(() => setComparingWithMain((value) => !value), []);

  if (currentFile === null) {
    return (
      <div className="no-file-empty-state" data-testid="no-file-empty-state">
        <p>This project has no files yet. Create a file or pick one from the Files panel.</p>
        <button type="button" className="qh-btn primary" onClick={fileActions.onNewFile}>
          New file
        </button>
      </div>
    );
  }
  if (currentFileIsImage) {
    return (
      <ImageViewer
        key={currentFile.path}
        path={currentFile.path}
        version={binaryFileVersions?.get(currentFile.path) ?? 0}
      />
    );
  }

  return (
    <SplitFrame
      ref={splitFrameRef}
      viewMode={viewMode}
      defaultFraction={defaultFraction}
      onFractionChange={onFractionChange}
      dividerLabel="Resize editor and preview panes"
      leftClassName={`pane editor-pane${isEditorDragOver ? ' drag-over' : ''}`}
      rightClassName={`pane preview-pane${isFullscreenPreview ? ' fullscreen' : ''}`}
      dividerClassName="pane-divider"
      left={(!isFullscreenPreview || currentFileIsPlainText) ? (
        <ProjectDocumentPane
          branches={branches}
          activeBranchId={activeBranchId}
          documentBranchesEnabled={documentBranchesEnabled}
          comparingWithMain={comparingWithMain}
          onToggleCompare={handleToggleCompare}
          presenceEnabled={presenceEnabled}
          onContentOperations={onContentOperations}
        />
      ) : null}
      right={!currentFileIsPlainText ? (
        <ProjectPreviewPane
          attributionBranchId={activeBranchId}
          isFullscreenPreview={isFullscreenPreview}
          onToggleFullscreenPreview={onToggleFullscreenPreview}
          fullscreenExitRef={fullscreenExitRef}
          execution={execution}
        />
      ) : null}
    />
  );
}
