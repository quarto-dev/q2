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

import { useCallback, useEffect, useRef, type ReactNode } from 'react';
import {
  applyEditorOperations,
  diffToEditorChanges,
  getFileContent,
} from '@quarto/preview-runtime';
import type { RenderComment } from '@quarto/preview-renderer/types/diagnostic';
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
import SettingsTab from '../components/tabs/SettingsTab';
import { useTheme } from '../components/ThemeContext';
import { useIntelligence } from '../hooks/useIntelligence';
import { usePreference } from '../hooks/usePreference';
import { diffToMonacoEdits } from '../utils/diffToMonacoEdits';
import { useProject } from './ProjectProvider';
import { useFileActions } from './useFileActions';

const noop = () => {};

/**
 * The New file / New folder / Add asset / Search buttons. Independent of
 * `ProjectFileTree`: place it anywhere, or leave it out.
 */
export function ProjectFileToolbar(props: Partial<FileSidebarToolbarProps>) {
  const { currentFile } = useProject();
  const { actions, dialogs } = useFileActions();
  return (
    <>
      <FileSidebarToolbar
        currentFile={currentFile}
        onNewFile={actions.onNewFile}
        onNewFolder={actions.onNewFolder}
        onUploadFiles={actions.onUploadFiles}
        onOpenSearch={actions.onOpenSearch}
        {...props}
      />
      {dialogs}
    </>
  );
}

/**
 * The file tree. Selecting opens the file; creating, uploading, dropping,
 * moving, renaming and deleting act on the project (`useFileActions`).
 *
 * "Open in new tab" and "Copy link" appear in a file's menu only when the
 * host passes `onOpenInNewTab` / `onCopyLink`: what a link to a file looks
 * like is the host's to say.
 */
export function ProjectFileTree(props: Partial<FileTreeProps>) {
  const { files, folders, currentFile, openFile } = useProject();
  const { actions, dialogs } = useFileActions();
  // `onNewFile` and `onOpenSearch` are the toolbar's; the tree has no use for them.
  const { onNewFile: _onNewFile, onOpenSearch: _onOpenSearch, ...treeActions } = actions;
  return (
    <>
      <FileTree
        files={files}
        folders={folders}
        currentFile={currentFile}
        onSelectFile={(file) => openFile(file.path)}
        {...treeActions}
        {...props}
      />
      {dialogs}
    </>
  );
}

/**
 * The Monaco editor on the open file, with sync, cursors and the qmd
 * language. During replay it shows the version on show and is disabled:
 * no focus, cursor, selection or scrolling by hand (it scrolls itself to
 * each change). Its container then has the class
 * `project-document--replaying`, for a host to style the disabled look.
 */
export function ProjectDocument(props: Partial<DocumentEditorProps>) {
  const { currentFile, fileContents, editor, replay, internals } = useProject();
  const { effectiveTheme } = useTheme();
  const { setEditor } = internals;
  // Binary files have no text to edit.
  const file = currentFile !== null && !isBinaryExtension(currentFile.path) ? currentFile : null;

  // The Monaco instance is gone once this part (or its file) is.
  useEffect(() => () => setEditor(null), [setEditor, file?.path]);

  // Replay: put the version on show into Monaco (the sync puts the live
  // text back on exit), and scroll the editor and the preview to the
  // first line that changed. As in `Editor.tsx`.
  const { isActive: replaying, currentContent: replayContent, currentIndex: replayIndex } = replay.state;
  const shown = useRef({ content: '', index: 0 });
  useEffect(() => {
    if (replaying === false) {
      shown.current = { content: '', index: 0 };
      return;
    }
    const previous = shown.current;
    shown.current = { content: replayContent, index: replayIndex };
    const model = editor?.getModel() ?? null;
    const handle = internals.editorHandleRef.current;
    if (editor === null || model === null || handle === null || previous.content === replayContent) return;

    handle.applyingRemoteRef.current = true;
    if (Math.abs(replayIndex - previous.index) === 1 && previous.content !== '') {
      // One step: minimal edits keep tokenization and layout elsewhere.
      const edits = diffToMonacoEdits(previous.content, replayContent);
      if (edits.length > 0) model.applyEdits(edits);
    } else {
      // Entering, or a jump of the scrubber.
      model.setValue(replayContent);
    }
    handle.applyingRemoteRef.current = false;

    let changedLine = 1;
    const shared = Math.min(previous.content.length, replayContent.length);
    for (let i = 0; i < shared && previous.content[i] === replayContent[i]; i++) {
      if (replayContent[i] === '\n') changedLine++;
    }
    editor.revealLineInCenter(changedLine);
    internals.previewReplayScrollRef.current?.(changedLine);
    requestAnimationFrame(() => {
      const maxScroll = editor.getScrollHeight() - editor.getLayoutInfo().height;
      if (maxScroll > 0) internals.previewSetScrollRatioRef.current?.(editor.getScrollTop() / maxScroll);
    });
  }, [replaying, replayContent, replayIndex, editor, internals]);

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
      ref={internals.editorHandleRef}
      file={file}
      fileContents={fileContents}
      onContentOperations={applyEditorOperations}
      theme={effectiveTheme}
      readOnly={replaying}
      replayActiveRef={internals.replayActiveRef}
      replayIsActive={replaying}
      onContentChange={internals.setContent}
      onPresenceChange={internals.setRemoteUsers}
      onMount={(editor) => setEditor(editor)}
      {...props}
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
  const { project, currentFile, files, fileContents, identities, captures, content, editor, openFile, replay, internals } =
    useProject();
  const replaying = replay.state.isActive;
  const editorHasFocusRef = useRef(false);
  const path = currentFile?.path ?? null;

  // In-preview edits arrive as the whole rewritten file.
  const rewrite = useCallback(
    (newContent: string) => {
      // A past version is not editable.
      if (internals.replayActiveRef.current === true) return;
      const handle = internals.editorHandleRef.current;
      if (handle !== null && handle.editor !== null) {
        // Through the editor, so its undo stack stays right.
        handle.rewriteContent(newContent);
      } else if (path !== null) {
        const changes = diffToEditorChanges(getFileContent(path) ?? '', newContent);
        if (changes.length > 0) applyEditorOperations(path, changes);
      }
    },
    [internals.editorHandleRef, internals.replayActiveRef, path],
  );

  const { previewReplayScrollRef, previewSetScrollRatioRef } = internals;
  const registerReplayScroll = useCallback(
    (scroll: (line: number) => void) => {
      previewReplayScrollRef.current = scroll;
    },
    [previewReplayScrollRef],
  );
  const registerSetScrollRatio = useCallback(
    (setRatio: (ratio: number) => void) => {
      previewSetScrollRatioRef.current = setRatio;
    },
    [previewSetScrollRatioRef],
  );

  if (currentFile === null) return null;
  return (
    <PreviewRouter
      projectKey={project?.id}
      // With no editor mounted nothing mirrors the text into `content`.
      content={
        replaying ? replay.state.currentContent : editor !== null ? content : fileContents.get(currentFile.path) ?? ''
      }
      currentFile={currentFile}
      files={files}
      fileContents={fileContents}
      scrollSyncEnabled={editor !== null && scrollSync}
      editorRef={internals.editorRef}
      editorReady={editor !== null}
      editorHasFocusRef={editorHasFocusRef}
      onFileChange={(file) => openFile(file.path)}
      onOpenNewFileDialog={noop}
      onDiagnosticsChange={noop}
      onContentRewrite={rewrite}
      identities={identities}
      captures={captures}
      attributionOn={authors}
      attributionHeads={replaying ? replay.state.currentHeads : null}
      onRegisterReplayScroll={registerReplayScroll}
      onRegisterSetScrollRatio={registerSetScrollRatio}
      commentsMode={commentsMode}
      renderComponents={renderComponents}
      onCommentsChange={onCommentsChange}
      onFormatChange={onFormatChange}
    />
  );
}

/** The open file's outline. Clicking an entry moves the editor there, if one is mounted. */
export function ProjectOutline() {
  const { currentFile, content, editor } = useProject();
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
 * The preference toggles of the editor's Settings tab. They are persisted
 * preferences, so the parts that read them follow at once.
 */
export function ProjectSettings() {
  const [scrollSync, setScrollSync] = usePreference('scrollSyncEnabled');
  return <SettingsTab scrollSyncEnabled={scrollSync} onScrollSyncChange={setScrollSync} />;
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
  const { currentFile, identities, replay } = useProject();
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

/** The sync indicator; clicking it opens the connection status dialog. */
export function ProjectSyncStatus({ scope = 'project' }: { scope?: 'project' | 'document' }) {
  const { currentFile } = useProject();
  return <SyncStatusBadge scope={scope} currentFilePath={currentFile?.path ?? null} />;
}

/**
 * What the sync indicator's dialog shows — connection state, sync times
 * for the project and the open file, recent remote changes, the
 * connection log — without the dialog, for a host with its own chrome.
 */
export function ProjectConnectionStatus() {
  const { currentFile } = useProject();
  return <ConnectionStatusPanel currentFilePath={currentFile?.path ?? null} />;
}
