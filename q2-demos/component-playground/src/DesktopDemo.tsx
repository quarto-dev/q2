/**
 * desktop.html — the embedded editor as a desktop environment.
 *
 * The host replaces the file tree with folder windows it draws itself
 * from `useProject().files` / `.folders`, and opens one editor window per
 * file. Each editor is hub-client's `DocumentEditor`; whichever editor
 * window was focused last is handed to the provider, so `ProjectPreview`
 * (one window) shows that file and scroll-syncs with it.
 *
 * A fun prototype: windows drag by the title bar, resize from the corner,
 * and close; the Start menu holds sync status, settings and the way out.
 */

import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from 'react';
import type * as Monaco from 'monaco-editor';
import { applyEditorOperations } from '@quarto/preview-runtime';
import { isBinaryExtension } from '@quarto/preview-renderer/types/project';
import {
  DocumentEditor,
  ProjectConnectionStatus,
  ProjectPreview,
  ProjectProvider,
  ProjectSettings,
  ProjectSyncStatus,
  SyncStatusBadge,
  ThemeProvider,
  useProject,
  useProjectContent,
  useProjectEditorRegistration,
  useProjectFiles,
} from 'hub-client/src/embed';
import type { DocumentEditorHandle } from 'hub-client/src/components/DocumentEditor';
import { useTheme } from 'hub-client/src/components/ThemeContext';
import {
  FileTextIcon,
  GearIcon,
  ImageFileIcon,
  PreviewIcon,
  QmdFileIcon,
  QuartoFolderIcon,
  SwitchIcon,
} from 'hub-client/src/components/icons';
import { FILE_PATH, INDEX_DOC_ID, SYNC_SERVER_URL } from './hubProject';
import './DesktopDemo.css';

type WinKind = 'folder' | 'editor' | 'preview' | 'settings' | 'sync';

interface Win {
  id: string;
  kind: WinKind;
  /** Folder path ('' is the project root) or file path; '' for the others. */
  path: string;
  x: number;
  y: number;
  w: number;
  h: number;
  /** Stacking order. Windows keep their place in the array so the DOM (and the preview iframe) never moves. */
  z: number;
}

const SIZES: Record<WinKind, { w: number; h: number }> = {
  folder: { w: 440, h: 300 },
  editor: { w: 560, h: 420 },
  preview: { w: 560, h: 540 },
  settings: { w: 380, h: 320 },
  sync: { w: 520, h: 460 },
};

function winId(kind: WinKind, path: string): string {
  return `${kind}:${path}`;
}

function topZ(wins: Win[]): number {
  return wins.reduce((max, win) => Math.max(max, win.z), 0);
}

function baseName(path: string): string {
  return path.slice(path.lastIndexOf('/') + 1);
}

function parentOf(path: string): string {
  const slash = path.lastIndexOf('/');
  return slash === -1 ? '' : path.slice(0, slash);
}

function FileIcon({ path, size }: { path: string; size: number }) {
  if (path.endsWith('.qmd')) return <QmdFileIcon size={size} />;
  if (isBinaryExtension(path)) return <ImageFileIcon size={size} />;
  return <FileTextIcon size={size} />;
}

/** A draggable, resizable, closeable window. */
function WindowFrame({ win, title, icon, status, active, onFocus, onClose, onMove, children }: {
  win: Win;
  title: string;
  icon: ReactNode;
  active: boolean;
  onFocus: () => void;
  /** A gray status bar along the window's bottom edge. */
  status?: ReactNode;
  onClose: () => void;
  onMove: (x: number, y: number) => void;
  children: ReactNode;
}) {
  // A drag moves the element itself and tells React only where it ended:
  // a state update per pointer event re-renders every editor and the
  // preview, which is what made dragging stutter.
  const frame = useRef<HTMLElement | null>(null);
  const grab = useRef<{ dx: number; dy: number; x: number; y: number } | null>(null);
  const [dragging, setDragging] = useState(false);

  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 || (event.target as HTMLElement).closest('button') !== null) return;
    grab.current = { dx: event.clientX - win.x, dy: event.clientY - win.y, x: win.x, y: win.y };
    event.currentTarget.setPointerCapture(event.pointerId);
    setDragging(true);
  };
  const onPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    const held = grab.current;
    if (held === null || frame.current === null) return;
    held.x = event.clientX - held.dx;
    // Keep the title bar reachable.
    held.y = Math.max(0, event.clientY - held.dy);
    frame.current.style.left = `${held.x}px`;
    frame.current.style.top = `${held.y}px`;
  };
  const onPointerUp = () => {
    const held = grab.current;
    if (held === null) return;
    grab.current = null;
    setDragging(false);
    onMove(held.x, held.y);
  };

  return (
    <section
      ref={frame}
      className={`dt-window${active ? ' dt-window--active' : ''}${dragging ? ' dt-window--dragging' : ''}`}
      style={{ left: win.x, top: win.y, width: win.w, height: win.h, zIndex: win.z }}
      onPointerDownCapture={onFocus}
    >
      <div
        className="dt-titlebar"
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
      >
        <span className="dt-titlebar-icon">{icon}</span>
        <span className="dt-titlebar-text">{title}</span>
        <button type="button" className="dt-close" aria-label={`Close ${title}`} onClick={onClose}>×</button>
      </div>
      <div className="dt-window-body">{children}</div>
      {status !== undefined && status !== false && <div className="dt-statusbar">{status}</div>}
    </section>
  );
}

/** A folder's contents as icons: click a file to edit it, double-click a folder to open it. */
function FolderView({ path, onOpenFolder, onOpenFile }: {
  path: string;
  onOpenFolder: (path: string) => void;
  onOpenFile: (path: string) => void;
}) {
  const { files, folders, currentFile } = useProject();
  // A folder may be listed, or only implied by a file inside it.
  const known = new Set<string>(folders);
  for (const file of files) {
    for (let dir = parentOf(file.path); dir !== ''; dir = parentOf(dir)) known.add(dir);
  }
  const subfolders = [...known].filter((folder) => folder !== '' && parentOf(folder) === path).sort();
  const here = files.filter((file) => parentOf(file.path) === path).sort((a, b) => a.path.localeCompare(b.path));

  if (subfolders.length === 0 && here.length === 0) {
    return <p className="dt-empty">This folder is empty.</p>;
  }
  return (
    <div className="dt-icons">
      {subfolders.map((folder) => (
        <button
          key={folder}
          type="button"
          className="dt-icon"
          title="Double-click to open"
          onDoubleClick={() => onOpenFolder(folder)}
        >
          <QuartoFolderIcon size={40} />
          <span>{baseName(folder)}</span>
        </button>
      ))}
      {here.map((file) => (
        <button
          key={file.path}
          type="button"
          className={`dt-icon${currentFile?.path === file.path ? ' dt-icon--current' : ''}`}
          onClick={() => onOpenFile(file.path)}
        >
          <FileIcon path={file.path} size={40} />
          <span>{baseName(file.path)}</span>
        </button>
      ))}
    </div>
  );
}

/**
 * One file in Monaco. Every editor window syncs its own file; the active
 * one is also registered with the provider (as `ProjectDocument` would
 * be), which is what the preview and its scroll sync read.
 */
function EditorView({ path, active }: { path: string; active: boolean }) {
  const { files } = useProjectFiles();
  const { fileContents } = useProjectContent();
  const registration = useProjectEditorRegistration();
  const { effectiveTheme } = useTheme();
  const handleRef = useRef<DocumentEditorHandle | null>(null);
  const [editor, setEditor] = useState<Monaco.editor.IStandaloneCodeEditor | null>(null);
  const activeRef = useRef(active);
  useEffect(() => {
    activeRef.current = active;
  });

  useEffect(() => {
    if (active === false || editor === null || handleRef.current === null) return;
    registration.registerEditor(editor, handleRef.current, { filePath: path, branchId: null });
    registration.setContent(editor.getValue());
    return () => registration.unregisterEditor(editor);
  }, [active, editor, path, registration]);

  const file = files.find((candidate) => candidate.path === path) ?? null;
  if (file === null) return <p className="dt-empty">{path} is no longer in the project.</p>;
  return (
    <DocumentEditor
      ref={handleRef}
      file={file}
      fileContents={fileContents}
      onContentOperations={applyEditorOperations}
      theme={effectiveTheme}
      onContentChange={(content) => {
        if (activeRef.current && registration.editorRef.current === editor) registration.setContent(content);
      }}
      onPresenceChange={(users) => {
        if (activeRef.current && registration.editorRef.current === editor) registration.setRemoteUsers(users);
      }}
      onMount={(mounted) => setEditor(mounted)}
      onUnmount={(mounted) => registration.unregisterEditor(mounted)}
    />
  );
}

function Clock() {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(new Date()), 10_000);
    return () => window.clearInterval(timer);
  }, []);
  return <span className="dt-clock">{now.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}</span>;
}

function Desktop() {
  const { project, currentFile, openFile, remoteUsers, error } = useProject();
  const [wins, setWins] = useState<Win[]>(() => [
    { id: winId('folder', ''), kind: 'folder', path: '', x: 110, y: 24, ...SIZES.folder, z: 1 },
    {
      id: winId('preview', ''),
      kind: 'preview',
      path: '',
      x: Math.max(420, window.innerWidth - SIZES.preview.w - 32),
      y: 40,
      ...SIZES.preview,
      z: 2,
    },
  ]);
  const [startOpen, setStartOpen] = useState(false);

  /** Open a window, or bring the one already open to the front. */
  const open = (kind: WinKind, path: string = '') => {
    setWins((prev) => {
      const id = winId(kind, path);
      const z = topZ(prev) + 1;
      if (prev.some((win) => win.id === id)) {
        return prev.map((win) => (win.id === id ? { ...win, z } : win));
      }
      const step = (prev.length % 8) * 28;
      return [...prev, { id, kind, path, x: 150 + step, y: 90 + step, ...SIZES[kind], z }];
    });
  };
  const focus = (win: Win) => {
    setWins((prev) => {
      const top = topZ(prev);
      const found = prev.find((candidate) => candidate.id === win.id);
      if (found === undefined || found.z === top) return prev;
      return prev.map((candidate) => (candidate.id === win.id ? { ...candidate, z: top + 1 } : candidate));
    });
    // Also when it is already on top: the preview may have wandered off to another file.
    if (win.kind === 'editor') openFile(win.path);
  };
  const close = (id: string) => setWins((prev) => prev.filter((win) => win.id !== id));
  const move = (id: string, x: number, y: number) =>
    setWins((prev) => prev.map((win) => (win.id === id ? { ...win, x, y } : win)));

  const openFileWindow = (path: string) => {
    openFile(path);
    // Nothing to edit in a binary file; the preview shows it.
    if (isBinaryExtension(path) === false) open('editor', path);
  };

  const top = topZ(wins);
  // The active editor: the editor window nearest the front.
  const activeEditor = wins
    .filter((win) => win.kind === 'editor')
    .reduce<Win | null>((best, win) => (best === null || win.z > best.z ? win : best), null);
  const activePath = activeEditor?.path ?? null;
  const currentPath = currentFile?.path ?? null;

  // The preview follows the active editor (e.g. after the front one closes)...
  useEffect(() => {
    if (activePath !== null) openFile(activePath);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- only when the active editor changes
  }, [activePath]);

  // ...and a file opened some other way (the first file, a link followed
  // in the preview) gets an editor window.
  useEffect(() => {
    if (currentPath !== null && isBinaryExtension(currentPath) === false) open('editor', currentPath);
  }, [currentPath]);

  const projectName = project?.description ?? 'Project';
  const titleOf = (win: Win): string => {
    if (win.kind === 'folder') return win.path === '' ? projectName : baseName(win.path);
    if (win.kind === 'editor') return win.path;
    if (win.kind === 'preview') return currentPath === null ? 'Preview' : `Preview — ${currentPath}`;
    if (win.kind === 'sync') return 'Sync status';
    return 'Settings';
  };
  const iconOf = (win: Win, size: number): ReactNode => {
    if (win.kind === 'folder') return <QuartoFolderIcon size={size} />;
    if (win.kind === 'editor') return <FileIcon path={win.path} size={size} />;
    if (win.kind === 'preview') return <PreviewIcon size={size} />;
    if (win.kind === 'sync') return <SwitchIcon size={size} />;
    return <GearIcon size={size} />;
  };

  return (
    <div className="dt-screen">
      <div className="dt-desktop" onPointerDown={() => setStartOpen(false)}>
        <div className="dt-desktop-icons">
          <button type="button" className="dt-icon dt-icon--desktop" onDoubleClick={() => open('folder')}>
            <QuartoFolderIcon size={44} />
            <span>{projectName}</span>
          </button>
          <button type="button" className="dt-icon dt-icon--desktop" onDoubleClick={() => open('preview')}>
            <PreviewIcon size={44} />
            <span>Preview</span>
          </button>
        </div>

        {error !== null && <p className="dt-error">{error}</p>}

        {wins.map((win) => (
          <WindowFrame
            key={win.id}
            win={win}
            title={titleOf(win)}
            icon={iconOf(win, 16)}
            active={win.z === top}
            onFocus={() => focus(win)}
            status={win.kind === 'editor' && (
              // This file's own sync status. As in the Start menu, the click
              // opens the desktop's window rather than hub-client's modal.
              <span
                className="dt-statusbar-sync"
                onClickCapture={(event) => {
                  event.stopPropagation();
                  open('sync');
                }}
              >
                <SyncStatusBadge scope="document" currentFilePath={win.path} verbose />
              </span>
            )}
            onClose={() => close(win.id)}
            onMove={(x, y) => move(win.id, x, y)}
          >
            {win.kind === 'folder' && (
              <FolderView path={win.path} onOpenFolder={(path) => open('folder', path)} onOpenFile={openFileWindow} />
            )}
            {win.kind === 'editor' && <EditorView path={win.path} active={win.id === activeEditor?.id} />}
            {win.kind === 'preview' && <ProjectPreview />}
            {win.kind === 'sync' && (
              <div className="dt-sync">
                <ProjectConnectionStatus />
              </div>
            )}
            {win.kind === 'settings' && (
              <div className="dt-settings">
                <ProjectSettings />
              </div>
            )}
          </WindowFrame>
        ))}
      </div>

      {startOpen && (
        <div className="dt-start-menu">
          <div className="dt-start-banner">Quarto Hub</div>
          <div className="dt-start-items">
            {/* The badge is hub-client's and would open its modal; the row
                takes the click first and opens the desktop's window instead. */}
            <div
              className="dt-start-status"
              title="Open sync status"
              onClickCapture={(event) => {
                event.stopPropagation();
                open('sync');
                setStartOpen(false);
              }}
            >
              <span>Project</span>
              <ProjectSyncStatus scope="project" />
            </div>
            <hr />
            <button type="button" onClick={() => { open('folder'); setStartOpen(false); }}>
              <QuartoFolderIcon size={20} /> {projectName}
            </button>
            <button type="button" onClick={() => { open('preview'); setStartOpen(false); }}>
              <PreviewIcon size={20} /> Preview
            </button>
            <button type="button" onClick={() => { open('settings'); setStartOpen(false); }}>
              <GearIcon size={20} /> Settings
            </button>
            <hr />
            <a href="index.html">← Back to demos</a>
          </div>
        </div>
      )}

      <footer className="dt-taskbar">
        <button
          type="button"
          className={`dt-start${startOpen ? ' dt-start--open' : ''}`}
          onClick={() => setStartOpen((value) => value === false)}
        >
          Start
        </button>
        <div className="dt-tasks">
          {wins.map((win) => (
            <button
              key={win.id}
              type="button"
              className={`dt-task${win.z === top ? ' dt-task--active' : ''}`}
              onClick={() => focus(win)}
            >
              {iconOf(win, 14)}
              <span>{titleOf(win)}</span>
            </button>
          ))}
        </div>
        <div className="dt-tray">
          {remoteUsers.length > 0 && (
            <span title={remoteUsers.map((user) => user.userName).join(', ')}>👥 {remoteUsers.length}</span>
          )}
          <Clock />
        </div>
      </footer>
    </div>
  );
}

export default function DesktopDemo() {
  return (
    <ThemeProvider>
      <ProjectProvider
        syncServer={SYNC_SERVER_URL}
        indexDocId={INDEX_DOC_ID}
        name="My Project"
        initialFile={FILE_PATH}
      >
        <Desktop />
      </ProjectProvider>
    </ThemeProvider>
  );
}
