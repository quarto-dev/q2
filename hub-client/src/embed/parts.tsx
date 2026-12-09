/**
 * The editor's parts, each bound to the surrounding `ProjectProvider`.
 *
 * PROTOTYPE. Each is a thin wrapper that feeds a hub-client component from
 * `useProject()`: it takes no required props, fills whatever box the host
 * puts it in, and passes any prop the host does give straight through, so
 * a default can be overridden one prop at a time. The underlying
 * components are exported too (`./index`) for a host that wants to do the
 * wiring itself.
 *
 *   ProjectFileToolbar — the New file / New folder / Add asset / Search buttons
 *   ProjectFileTree   — the file tree and every file action it offers
 *   ProjectDocument   — the Monaco editor on the open file
 *   ProjectPreview    — the rendered preview of the open file
 *   ProjectOutline    — the open file's outline; a click moves the editor
 *   ProjectSyncStatus — the sync indicator and its dialog
 *   ProjectConnectionStatus — that dialog's contents, to place anywhere
 *   ProjectSettings   — the preference toggles of the editor's Settings tab
 *   ProjectHistory    — the version-history bar: replay, scrub, restore
 */

import { memo, useCallback, useEffect, type ReactNode } from 'react';
import {
  applyEditorOperations,
  diffToEditorChanges,
  getFileContent,
} from '@quarto/preview-runtime';
import type { RenderComment } from '@quarto/preview-renderer/types/diagnostic';
import type { PresenceState } from '../services/presenceService';
import { isBinaryExtension } from '@quarto/preview-renderer/types/project';
import DocumentEditor, { type DocumentEditorProps } from '../components/DocumentEditor';
import { ConnectionStatusPanel } from '../components/ConnectionStatusDialog';
import FileSidebarToolbar, { type FileSidebarToolbarProps } from '../components/FileSidebarToolbar';
import FileTree, { type FileTreeProps } from '../components/FileTree';
// The toolbar's styles; `FileTree` loads them too, but the toolbar may be used without it.
import '../components/FileSidebar.css';
import OutlinePanel from '../components/OutlinePanel';
import ReplayDrawer from '../components/ReplayDrawer';
import SyncStatusBadge from '../components/SyncStatusBadge';
import PreviewRouter from '../components/render/PreviewRouter';
import { useTheme } from '../components/ThemeContext';
import { useIntelligence } from '../hooks/useIntelligence';
import { usePreference } from '../hooks/usePreference';
import {
  useProjectContent,
  useProjectEditorRegistration,
  useProjectFiles,
  useProjectReplay,
  useProjectSelection,
} from './ProjectProvider';
import { useFileActionCapabilities, useFileActions } from './useFileActions';

export { ProjectSettings } from './ProjectSettings';

const noop = () => {};

/**
 * The New file / New folder / Add asset / Search buttons. Independent of
 * `ProjectFileTree`: place it anywhere, or leave it out.
 */
export const ProjectFileToolbar = memo(function ProjectFileToolbar(props: Partial<FileSidebarToolbarProps>) {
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
});

/**
 * The file tree. Selecting opens the file; creating, uploading, dropping,
 * moving, renaming and deleting act on the project (`useFileActions`).
 *
 * "Open in new tab" and "Copy link" appear in a file's menu only when the
 * host passes `onOpenInNewTab` / `onCopyLink`: what a link to a file looks
 * like is the host's to say.
 */
export const ProjectFileTree = memo(function ProjectFileTree(props: Partial<FileTreeProps>) {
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
});

/**
 * The Monaco editor on the open file, with sync, cursors and the qmd
 * language. During replay it shows the version on show and is disabled:
 * no focus, cursor, selection or scrolling by hand (it scrolls itself to
 * each change). Its container then has the class
 * `project-document--replaying`, for a host to style the disabled look.
 */
export function ProjectDocument(props: Partial<DocumentEditorProps>) {
  const { currentFile, editor } = useProjectSelection();
  const { fileContents } = useProjectContent();
  const replay = useProjectReplay();
  const registration = useProjectEditorRegistration();
  const { effectiveTheme } = useTheme();
  const { onMount, onUnmount, onContentChange, onPresenceChange, ...documentProps } = props;
  // Binary files have no text to edit.
  const file = currentFile !== null && !isBinaryExtension(currentFile.path) ? currentFile : null;

  const handleMount = useCallback((mounted: Parameters<NonNullable<DocumentEditorProps['onMount']>>[0], monaco: Parameters<NonNullable<DocumentEditorProps['onMount']>>[1]) => {
    if (file !== null && registration.editorHandleRef.current !== null) {
      registration.registerEditor(mounted, registration.editorHandleRef.current, {
        filePath: file.path,
        branchId: documentProps.activeBranchId ?? null,
      });
    }
    onMount?.(mounted, monaco);
  }, [documentProps.activeBranchId, file, onMount, registration]);
  const handleUnmount = useCallback((
    mounted: Parameters<NonNullable<DocumentEditorProps['onUnmount']>>[0],
    monaco: Parameters<NonNullable<DocumentEditorProps['onUnmount']>>[1],
  ) => {
    registration.unregisterEditor(mounted);
    onUnmount?.(mounted, monaco);
  }, [onUnmount, registration]);
  const handleContentChange = useCallback((next: string) => {
    registration.setContent(next);
    onContentChange?.(next);
  }, [onContentChange, registration]);
  const handlePresenceChange = useCallback((users: PresenceState[]) => {
    registration.setRemoteUsers(users);
    onPresenceChange?.(users);
  }, [onPresenceChange, registration]);

  const { isActive: replaying } = replay.state;

  // Disabled outright during replay; `readOnly` alone still takes the
  // cursor and the keyboard.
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

  return (
    <DocumentEditor
      {...documentProps}
      ref={registration.editorHandleRef}
      file={file}
      fileContents={fileContents}
      onContentOperations={applyEditorOperations}
      theme={effectiveTheme}
      readOnly={replaying}
      replayActiveRef={registration.replayActiveRef}
      replayIsActive={replaying}
      onContentChange={handleContentChange}
      onPresenceChange={handlePresenceChange}
      onMount={handleMount}
      onUnmount={handleUnmount}
    />
  );
}

export type CommentsMode = 'expand' | 'show' | 'hide';

export interface ProjectPreviewProps {
  /** How editorial comments show in the preview. Default: `show`. */
  commentsMode?: CommentsMode;
  /**
   * Replace how the preview renders nodes: name → TSX source of a module
   * whose exports override preview registry entries (`Block`, `Inline`,
   * `Para`, …), with the built-ins on `window.__Q2_PREVIEW_RENDERER__`.
   * Pass a stable object; a new identity reloads the components.
   */
  renderComponents?: Record<string, string>;
  /** The open file's editorial comments, on every render. Pass a stable function. */
  onCommentsChange?: (comments: RenderComment[]) => void;
  /** Color the text by who wrote it. Default: false. */
  authors?: boolean;
  /**
   * The open file's preview format (`q2-preview`, `q2-slides`, …; null for
   * one the React preview does not render), on every render. It is what
   * `openPrintableDocument` wants. Pass a stable function.
   */
  onFormatChange?: (format: string | null) => void;
}

/**
 * The rendered preview of the open file. Scroll-syncs with `ProjectDocument`
 * when one is mounted, and works without it. During replay it renders the
 * version on show and takes no edits.
 *
 * Whether blocks can be edited in the preview is not a prop: the preview
 * reads the persisted `previewEditing` preference itself, so a host
 * switches it with `usePreference('previewEditing')`. Scroll sync follows
 * the `scrollSyncEnabled` preference the same way (`ProjectSettings`
 * has its toggle).
 */
export function ProjectPreview({
  commentsMode = 'show',
  authors = false,
  renderComponents,
  onCommentsChange,
  onFormatChange,
}: ProjectPreviewProps) {
  const [scrollSync] = usePreference('scrollSyncEnabled');
  const { project, files, identities, captures } = useProjectFiles();
  const { currentFile, editorReady, openFile } = useProjectSelection();
  const { content, fileContents } = useProjectContent();
  const replay = useProjectReplay();
  const registration = useProjectEditorRegistration();
  const replaying = replay.state.isActive;
  const path = currentFile?.path ?? null;

  // In-preview edits arrive as the whole rewritten file.
  const rewrite = useCallback(
    (newContent: string) => {
      // A past version is not editable.
      if (registration.replayActiveRef.current === true) return;
      const handle = registration.editorHandleRef.current;
      if (handle !== null && handle.editor !== null) {
        // Through the editor, so its undo stack stays right.
        handle.rewriteContent(newContent);
      } else if (path !== null) {
        const changes = diffToEditorChanges(getFileContent(path) ?? '', newContent);
        if (changes.length > 0) applyEditorOperations(path, changes);
      }
    },
    [registration.editorHandleRef, registration.replayActiveRef, path],
  );

  const { previewReplayScrollRef, previewRestoreScrollRef, previewSetScrollRatioRef } = registration;
  const registerReplayScroll = useCallback(
    (scroll: (line: number) => void) => {
      previewReplayScrollRef.current = scroll;
    },
    [previewReplayScrollRef],
  );
  const registerRestoreScroll = useCallback(
    (scroll: (line: number) => void) => {
      previewRestoreScrollRef.current = scroll;
    },
    [previewRestoreScrollRef],
  );
  const registerSetScrollRatio = useCallback(
    (setRatio: (ratio: number) => void) => {
      previewSetScrollRatioRef.current = setRatio;
    },
    [previewSetScrollRatioRef],
  );
  const registerPreviewFocus = useCallback((focus: () => boolean) => {
    registration.previewFocusRef.current = focus;
  }, [registration.previewFocusRef]);
  const handleCommentsChange = useCallback((next: RenderComment[]) => {
    registration.setComments(next);
    onCommentsChange?.(next);
  }, [onCommentsChange, registration]);
  const handleFormatChange = useCallback((next: string | null) => {
    registration.setFormat(next);
    onFormatChange?.(next);
  }, [onFormatChange, registration]);

  if (currentFile === null) return null;
  return (
    <PreviewRouter
      projectKey={project?.id}
      // With no editor mounted nothing mirrors the text into `content`.
      content={
        replaying ? replay.state.currentContent : editorReady ? content : fileContents.get(currentFile.path) ?? ''
      }
      currentFile={currentFile}
      files={files}
      fileContents={fileContents}
      scrollSyncEnabled={editorReady && scrollSync}
      editorRef={registration.editorRef}
      editorReady={editorReady}
      editorHasFocusRef={registration.editorHasFocusRef}
      onExplicitEditorNavigation={registration.cancelEditorViewStateRestore}
      onFileChange={(file, anchor) => openFile(file, { anchor, replace: false })}
      onOpenNewFileDialog={noop}
      onDiagnosticsChange={registration.setDiagnostics}
      onContentRewrite={rewrite}
      identities={identities}
      captures={captures}
      attributionOn={authors}
      attributionHeads={replaying ? replay.state.currentHeads : null}
      onRegisterReplayScroll={registerReplayScroll}
      onRegisterRestoreScroll={registerRestoreScroll}
      onRegisterScrollToLine={registerRestoreScroll}
      onRegisterSetScrollRatio={registerSetScrollRatio}
      onRegisterFocus={registerPreviewFocus}
      onWasmStatusChange={registration.setWasmStatus}
      onPreviewModeChange={registration.setPreviewMode}
      onAstChange={registration.setAstJson}
      onSlideChange={registration.setCurrentSlideIndex}
      onAttributionGeneratingChange={registration.setAttributionGenerating}
      commentsMode={commentsMode}
      renderComponents={renderComponents}
      onCommentsChange={handleCommentsChange}
      onFormatChange={handleFormatChange}
    />
  );
}

/** The open file's outline. Clicking an entry moves the editor there, if one is mounted. */
export function ProjectOutline() {
  const { currentFile, editor } = useProjectSelection();
  const { content } = useProjectContent();
  const registration = useProjectEditorRegistration();
  const { symbols, loading, error, refresh } = useIntelligence({
    path: currentFile?.path ?? null,
    enableSymbols: true,
  });

  useEffect(() => {
    refresh();
  }, [content, refresh]);

  return (
    <OutlinePanel
      symbols={symbols}
      loading={loading}
      error={error}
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

/**
 * The version-history bar of the open file. Collapsed, it is one button
 * that enters replay; expanded, it is the transport, the scrubber over who
 * changed what, and Restore. It drives `useProject().replay`, which a host
 * can also drive from controls of its own.
 *
 * `statusSlot` is rendered on the bar's right: the place for
 * `<ProjectSyncStatus scope="document" />`.
 */
export function ProjectHistory({ statusSlot }: { statusSlot?: ReactNode }) {
  const { identities } = useProjectFiles();
  const { currentFile } = useProjectSelection();
  const replay = useProjectReplay();
  return (
    <ReplayDrawer
      state={replay.state}
      controls={replay.controls}
      disabled={currentFile === null || isBinaryExtension(currentFile.path)}
      identities={identities}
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

/** The sync indicator; clicking it opens the connection status dialog. */
export function ProjectSyncStatus({
  scope = 'project',
  verbose = false,
  dotPosition = 'start',
  enabled = true,
}: ProjectSyncStatusProps) {
  const { currentFile } = useProjectSelection();
  if (!enabled) return null;
  return (
    <SyncStatusBadge
      scope={scope}
      currentFilePath={currentFile?.path ?? null}
      verbose={verbose}
      dotPosition={dotPosition}
    />
  );
}

/**
 * What the sync indicator's dialog shows — connection state, sync times
 * for the project and the open file, recent remote changes, the
 * connection log — without the dialog, for a host with its own chrome.
 */
export function ProjectConnectionStatus() {
  const { currentFile } = useProjectSelection();
  return <ConnectionStatusPanel currentFilePath={currentFile?.path ?? null} />;
}
