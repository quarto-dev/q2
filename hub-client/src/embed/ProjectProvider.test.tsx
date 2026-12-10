/**
 * Characterization tests for the current self-connecting ProjectProvider.
 *
 * @vitest-environment jsdom
 */

import { act, cleanup, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useEffect, useLayoutEffect, type ReactNode } from 'react';
import { getFileContent, isWasmReady, vfsAddFile, type FileEntry } from '@quarto/preview-runtime';
import { useReplayMode, type ReplayControls, type ReplayState } from '../hooks/useReplayMode';
import { ProjectProvider } from './ProjectProvider';
import { useProject, useProjectEditorRegistration } from './projectContext';
import type { DocumentEditorHandle } from '../components/DocumentEditor';
import { diffToMonacoEdits } from '../utils/diffToMonacoEdits';
import type * as Monaco from 'monaco-editor';
import {
  useProjectConnection,
  type ProjectConnection,
  type ProjectConnectionOptions,
} from './useProjectConnection';

vi.mock('@quarto/preview-runtime', () => ({
  getFileContent: vi.fn(() => null),
  isWasmReady: vi.fn(() => false),
  vfsAddFile: vi.fn(),
}));

vi.mock('../hooks/useReplayMode', () => ({
  useReplayMode: vi.fn(),
}));

vi.mock('./useProjectConnection', () => ({
  useProjectConnection: vi.fn(),
}));

const mockUseProjectConnection = vi.mocked(useProjectConnection);
const mockUseReplayMode = vi.mocked(useReplayMode);

const connectionOptions: ProjectConnectionOptions = {
  syncServer: '/ws',
  indexDocId: 'project-id',
  name: 'Project',
};

const inactiveReplayState: ReplayState = {
  isActive: false,
  historyLength: 0,
  currentIndex: 0,
  isPlaying: false,
  playbackSpeed: 1,
  currentContent: '',
  currentHeads: null,
  timestamp: null,
  actor: null,
  chunkActors: [],
};

let replayControls: ReplayControls;

function file(path: string): FileEntry {
  return { path, docId: `doc-${path}` };
}

function files(...paths: string[]): FileEntry[] {
  return paths.map(file);
}

function connectionWith(files: FileEntry[], fileContents = new Map<string, string>()): ProjectConnection {
  return {
    project: null,
    files,
    folders: [],
    fileContents,
    binaryFileVersions: new Map(),
    identities: {},
    captures: {},
    isOnline: false,
    error: null,
  };
}

function renderProvider(
  initialFiles: FileEntry[],
  initialFile?: string,
  fileContents?: Map<string, string>,
) {
  let connection = connectionWith(initialFiles, fileContents);
  mockUseProjectConnection.mockImplementation(() => connection);

  const wrapper = ({ children }: { children: ReactNode }) => (
    <ProjectProvider {...connectionOptions} initialFile={initialFile}>
      {children}
    </ProjectProvider>
  );
  const view = renderHook(() => useProject(), { wrapper });

  return {
    ...view,
    setFiles(nextFiles: FileEntry[]) {
      connection = { ...connection, files: nextFiles };
      view.rerender();
    },
  };
}

function renderControlledProvider(
  initialFiles: FileEntry[],
  initialPath?: string,
  fileContents?: Map<string, string>,
  onCommit?: (path: string | null) => void,
) {
  let connection = connectionWith(initialFiles, fileContents);
  let filePath = initialPath ?? null;
  const onNavigateToFile = vi.fn();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ProjectProvider connection={connection} filePath={filePath} onNavigateToFile={onNavigateToFile}>
      {children}
    </ProjectProvider>
  );
  const view = renderHook(() => {
    const project = useProject();
    useLayoutEffect(() => {
      onCommit?.(project.currentFile?.path ?? null);
    });
    return project;
  }, { wrapper });

  return {
    ...view,
    onNavigateToFile,
    setFiles(nextFiles: FileEntry[]) {
      connection = { ...connection, files: nextFiles };
      view.rerender();
    },
    setFilePath(nextPath: string | null) {
      filePath = nextPath;
      view.rerender();
    },
    setRouteAndFiles(nextPath: string | null, nextFiles: FileEntry[]) {
      filePath = nextPath;
      connection = { ...connection, files: nextFiles };
      view.rerender();
    },
  };
}

function renderEditorRegistration() {
  let connection = connectionWith(files('index.qmd', 'other.qmd'));
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ProjectProvider connection={connection}>{children}</ProjectProvider>
  );
  const view = renderHook(() => ({
    session: useProject(),
    registration: useProjectEditorRegistration(),
  }), { wrapper });
  return {
    ...view,
    setFiles(nextFiles: FileEntry[]) {
      connection = { ...connection, files: nextFiles };
      view.rerender();
    },
  };
}

beforeEach(() => {
  mockUseProjectConnection.mockReset();
  mockUseReplayMode.mockReset();
  vi.mocked(getFileContent).mockReset().mockReturnValue(null);
  vi.mocked(isWasmReady).mockReset().mockReturnValue(false);
  vi.mocked(vfsAddFile).mockReset();
  replayControls = {
    enter: vi.fn(),
    exit: vi.fn(),
    apply: vi.fn(),
    seekTo: vi.fn(),
    seekToStart: vi.fn(),
    seekToEnd: vi.fn(),
    play: vi.fn(),
    pause: vi.fn(),
    stepForward: vi.fn(),
    stepBackward: vi.fn(),
    cycleSpeed: vi.fn(),
    getTimestampAtIndex: vi.fn(() => null),
  };
  mockUseReplayMode.mockReturnValue({
    state: inactiveReplayState,
    controls: replayControls,
    isActiveRef: { current: false },
  });
});

afterEach(cleanup);

describe('ProjectProvider selection characterization', () => {
  it('selects index.qmd before any other file, regardless of arrival order', () => {
    const { result } = renderProvider(
      files('notes.txt', 'chapter.qmd', 'index.md', 'index.qmd', 'later.qmd'),
    );

    expect(result.current.currentFile).toEqual(file('index.qmd'));
    expect(mockUseProjectConnection).toHaveBeenCalledWith(connectionOptions);
  });

  it('selects the first .qmd before index.md and any other Markdown file', () => {
    const { result } = renderProvider(
      files('index.md', 'first.md', 'chapter.qmd', 'later.qmd'),
    );

    expect(result.current.currentFile).toEqual(file('chapter.qmd'));
  });

  it('selects index.md ahead of other Markdown and the first file', () => {
    const { result } = renderProvider(files('notes.txt', 'chapter.md', 'index.md'));

    expect(result.current.currentFile).toEqual(file('index.md'));
  });

  it('selects any Markdown file ahead of the first non-source file', () => {
    const { result } = renderProvider(files('notes.txt', 'chapter.md'));

    expect(result.current.currentFile).toEqual(file('chapter.md'));
  });

  it('returns null while the project has no files', () => {
    const { result } = renderProvider([]);

    expect(result.current.currentFile).toBeNull();
  });

  it('honors an explicit initialFile instead of the default', () => {
    const { result } = renderProvider(files('index.qmd', 'chapter.qmd'), 'chapter.qmd');

    expect(result.current.currentFile).toEqual(file('chapter.qmd'));
  });

  it('uses the default for a missing initialFile, then derives the requested file when it arrives', () => {
    const { result, setFiles } = renderProvider(
      files('index.qmd', 'chapter.qmd'),
      'draft.qmd',
    );

    expect(result.current.currentFile).toEqual(file('index.qmd'));

    setFiles(files('index.qmd', 'chapter.qmd', 'draft.qmd'));

    expect(result.current.currentFile).toEqual(file('draft.qmd'));
  });

  it('falls back when the selected file is deleted without resurrecting it later', () => {
    const { result, setFiles } = renderProvider(
      files('index.qmd', 'chapter.qmd'),
      'chapter.qmd',
    );

    setFiles(files('index.qmd'));
    expect(result.current.currentFile).toEqual(file('index.qmd'));

    setFiles(files('index.qmd', 'chapter.qmd'));
    expect(result.current.currentFile).toEqual(file('index.qmd'));
  });

  it('latches the first late-arriving selection as higher-priority defaults arrive', () => {
    const { result, setFiles } = renderProvider([]);

    expect(result.current.currentFile).toBeNull();

    setFiles(files('notes.txt'));
    expect(result.current.currentFile).toEqual(file('notes.txt'));

    setFiles(files('notes.txt', 'index.md'));
    expect(result.current.currentFile).toEqual(file('notes.txt'));

    setFiles(files('notes.txt', 'index.md', 'chapter.qmd', 'index.qmd'));
    expect(result.current.currentFile).toEqual(file('notes.txt'));
  });

  it('opens an available file and exits replay', () => {
    const { result } = renderProvider(files('index.qmd', 'chapter.qmd'));

    act(() => result.current.openFile('chapter.qmd'));

    expect(result.current.currentFile).toEqual(file('chapter.qmd'));
    expect(replayControls.exit).toHaveBeenCalledOnce();
  });

  it('keeps a missing openFile target pending behind the fallback until it arrives', () => {
    const { result, setFiles } = renderProvider(files('index.qmd'));

    act(() => result.current.openFile('draft.qmd'));
    expect(result.current.currentFile).toEqual(file('index.qmd'));
    expect(replayControls.exit).toHaveBeenCalledOnce();

    setFiles(files('index.qmd', 'draft.qmd'));
    expect(result.current.currentFile).toEqual(file('draft.qmd'));
  });

  it('restores the replayed VFS path after replay-A, open-B, and reopen-A navigation', () => {
    const live = new Map([
      ['index.qmd', '# Live A'],
      ['chapter.qmd', '# Live B'],
    ]);
    const vfs = new Map<string, string>();
    vi.mocked(isWasmReady).mockReturnValue(true);
    vi.mocked(vfsAddFile).mockImplementation((path, content) => {
      vfs.set(path, content);
    });
    let replayState: ReplayState = {
      ...inactiveReplayState,
      isActive: true,
      historyLength: 2,
      currentIndex: 1,
      currentContent: '# Historical A',
      currentHeads: ['head-a'],
    };
    const replayActiveRef = { current: true };
    vi.mocked(replayControls.exit).mockImplementation(() => {
      replayActiveRef.current = false;
      replayState = inactiveReplayState;
    });
    mockUseReplayMode.mockImplementation(() => ({
      state: replayState,
      controls: replayControls,
      isActiveRef: replayActiveRef,
    }));
    const { result } = renderProvider(files('index.qmd', 'chapter.qmd'), undefined, live);

    expect(vfs).toEqual(new Map([['index.qmd', '# Historical A']]));

    act(() => result.current.openFile('chapter.qmd'));
    expect(result.current.currentFile).toEqual(file('chapter.qmd'));
    expect(vfs).toEqual(new Map([['index.qmd', '# Live A']]));

    vi.mocked(vfsAddFile).mockClear();
    act(() => result.current.openFile('index.qmd'));
    expect(result.current.currentFile).toEqual(file('index.qmd'));
    expect(vfs.get('index.qmd')).toBe('# Live A');
    expect(vfsAddFile).not.toHaveBeenCalled();
  });

  it('restores replayed VFS content when a project identity change unmounts the session', () => {
    vi.mocked(isWasmReady).mockReturnValue(true);
    mockUseProjectConnection.mockReturnValue(connectionWith(
      files('index.qmd'),
      new Map([['index.qmd', '# Live A']]),
    ));
    let replayState: ReplayState = {
      ...inactiveReplayState,
      isActive: true,
      currentContent: '# Historical A',
    };
    const replayActiveRef = { current: true };
    mockUseReplayMode.mockImplementation(() => ({
      state: replayState,
      controls: replayControls,
      isActiveRef: replayActiveRef,
    }));
    let options = connectionOptions;
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ProjectProvider {...options}>{children}</ProjectProvider>
    );
    const view = renderHook(() => useProject(), { wrapper });
    expect(vfsAddFile).toHaveBeenCalledExactlyOnceWith('index.qmd', '# Historical A');

    vi.mocked(vfsAddFile).mockClear();
    replayState = inactiveReplayState;
    replayActiveRef.current = false;
    options = { ...connectionOptions, indexDocId: 'project-b' };
    view.rerender();

    expect(vfsAddFile).toHaveBeenCalledExactlyOnceWith('index.qmd', '# Live A');
  });

  it('restores replayed VFS content before a controlled project snapshot clears', () => {
    vi.mocked(isWasmReady).mockReturnValue(true);
    const project = {
      id: 'project-a',
      indexDocId: 'document-a',
      syncServer: '/ws',
      description: 'Project A',
      createdAt: '2026-12-10T00:00:00.000Z',
      lastAccessed: '2026-12-10T00:00:00.000Z',
    };
    let connection: ProjectConnection = {
      ...connectionWith(files('index.qmd'), new Map([['index.qmd', '# Live A']])),
      project,
    };
    const replayState: ReplayState = {
      ...inactiveReplayState,
      isActive: true,
      currentContent: '# Historical A',
    };
    mockUseReplayMode.mockReturnValue({
      state: replayState,
      controls: replayControls,
      isActiveRef: { current: true },
    });
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ProjectProvider connection={connection}>{children}</ProjectProvider>
    );
    const view = renderHook(() => useProject(), { wrapper });
    expect(vfsAddFile).toHaveBeenCalledExactlyOnceWith('index.qmd', '# Historical A');

    vi.mocked(vfsAddFile).mockClear();
    connection = { ...connection, project: null, files: [], fileContents: new Map() };
    view.rerender();

    expect(vfsAddFile).toHaveBeenCalledExactlyOnceWith('index.qmd', '# Live A');
  });

  it('restores live VFS before preview effects observe replay exit', () => {
    vi.mocked(isWasmReady).mockReturnValue(true);
    const vfs = new Map<string, string>();
    vi.mocked(vfsAddFile).mockImplementation((path, content) => {
      vfs.set(path, content);
    });
    let replayState: ReplayState = {
      ...inactiveReplayState,
      isActive: true,
      currentContent: '# Historical',
    };
    const replayActiveRef = { current: true };
    mockUseReplayMode.mockImplementation(() => ({
      state: replayState,
      controls: replayControls,
      isActiveRef: replayActiveRef,
    }));
    vi.mocked(replayControls.exit).mockImplementation(() => {
      replayState = inactiveReplayState;
      replayActiveRef.current = false;
    });
    const connection = connectionWith(files('index.qmd'), new Map([['index.qmd', '# Live']]));
    const observed: Array<{ content: string | undefined; vfs: string | undefined }> = [];
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ProjectProvider connection={connection}>{children}</ProjectProvider>
    );
    const view = renderHook(() => {
      const session = useProject();
      const isActive = session.replay.state.isActive;
      const path = session.currentFile?.path ?? null;
      const displayed = isActive
        ? session.replay.state.currentContent
        : session.editorReady
          ? session.content
          : session.fileContents.get(path ?? '');
      useEffect(() => {
        if (!isActive && path !== null) {
          observed.push({ content: displayed, vfs: vfs.get(path) });
        }
      }, [displayed, isActive, path]);
      return session;
    }, { wrapper });
    expect(vfs.get('index.qmd')).toBe('# Historical');

    act(() => view.result.current.replay.controls.exit());
    view.rerender();

    expect(observed).toEqual([{ content: '# Live', vfs: '# Live' }]);
  });

  it('restores current Automerge text instead of a cached content snapshot', () => {
    vi.mocked(isWasmReady).mockReturnValue(true);
    vi.mocked(getFileContent).mockReturnValue('# Latest Automerge');
    const vfs = new Map<string, string>();
    vi.mocked(vfsAddFile).mockImplementation((path, content) => {
      vfs.set(path, content);
    });
    let replayState: ReplayState = {
      ...inactiveReplayState,
      isActive: true,
      currentContent: '# Historical',
    };
    const replayActiveRef = { current: true };
    mockUseReplayMode.mockImplementation(() => ({
      state: replayState,
      controls: replayControls,
      isActiveRef: replayActiveRef,
    }));
    vi.mocked(replayControls.exit).mockImplementation(() => {
      replayState = inactiveReplayState;
      replayActiveRef.current = false;
    });
    const view = renderProvider(
      files('index.qmd'),
      undefined,
      new Map([['index.qmd', '# Cached snapshot']]),
    );
    expect(vfs.get('index.qmd')).toBe('# Historical');

    act(() => view.result.current.replay.controls.exit());
    view.rerender();

    expect(vfs.get('index.qmd')).toBe('# Latest Automerge');
  });

  it('synchronizes VFS before preview effects during scrub and live updates, then restores live text on exit', () => {
    vi.mocked(isWasmReady).mockReturnValue(true);
    const vfs = new Map<string, string>();
    vi.mocked(vfsAddFile).mockImplementation((path, content) => {
      vfs.set(path, content);
    });
    let replayState: ReplayState = {
      ...inactiveReplayState,
      isActive: true,
      currentContent: '# Historical',
    };
    const replayActiveRef = { current: true };
    mockUseReplayMode.mockImplementation(() => ({
      state: replayState,
      controls: replayControls,
      isActiveRef: replayActiveRef,
    }));
    vi.mocked(replayControls.exit).mockImplementation(() => {
      replayState = inactiveReplayState;
      replayActiveRef.current = false;
    });
    let connection = connectionWith(files('index.qmd'), new Map([['index.qmd', '# Before replay']]));
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ProjectProvider connection={connection}>{children}</ProjectProvider>
    );
    const observed: Array<{ displayed: string | undefined; vfs: string | undefined }> = [];
    const view = renderHook(() => {
      const session = useProject();
      const isActive = session.replay.state.isActive;
      const live = session.fileContents.get('index.qmd');
      const displayed = isActive ? session.replay.state.currentContent : live;
      useEffect(() => {
        observed.push({ displayed, vfs: vfs.get('index.qmd') });
      }, [displayed, isActive, live]);
      return session;
    }, { wrapper });
    expect(vfs.get('index.qmd')).toBe('# Historical');

    replayState = { ...replayState, currentContent: '# Earlier revision' };
    view.rerender();
    expect(observed[observed.length - 1]).toEqual({
      displayed: '# Earlier revision',
      vfs: '# Earlier revision',
    });

    vfs.set('index.qmd', '# Live edit');
    connection = {
      ...connection,
      fileContents: new Map([['index.qmd', '# Live edit']]),
    };
    view.rerender();
    expect(observed[observed.length - 1]).toEqual({
      displayed: '# Earlier revision',
      vfs: '# Earlier revision',
    });

    act(() => view.result.current.replay.controls.exit());
    view.rerender();
    expect(vfs.get('index.qmd')).toBe('# Live edit');
  });

  it('applies the displayed replay revision when Monaco registers late', () => {
    const replayState: ReplayState = {
      ...inactiveReplayState,
      isActive: true,
      currentContent: '# Historical',
    };
    mockUseReplayMode.mockReturnValue({
      state: replayState,
      controls: replayControls,
      isActiveRef: { current: true },
    });
    const { result } = renderEditorRegistration();
    const model = {
      getValue: vi.fn(() => '# Live'),
      setValue: vi.fn(),
      applyEdits: vi.fn(),
    } as unknown as Monaco.editor.ITextModel;
    const { editor, handle } = fakeEditor({ cursorState: [], viewState: {} });
    Object.assign(editor, {
      getModel: vi.fn(() => model),
      revealLineInCenter: vi.fn(),
      getScrollHeight: vi.fn(() => 0),
      getLayoutInfo: vi.fn(() => ({ height: 0 })),
    });

    act(() => result.current.registration.registerEditor(editor, handle, {
      filePath: 'index.qmd',
      branchId: null,
    }));

    expect(model.setValue).toHaveBeenCalledExactlyOnceWith('# Historical');
    expect(handle.applyingRemoteRef.current).toBe(false);
  });

  it.each(['exit', 'apply'] as const)('restores current Automerge text to a mounted editor synchronously on %s', (control) => {
    vi.mocked(getFileContent).mockReturnValue('# Current');
    const replayState: ReplayState = {
      ...inactiveReplayState,
      isActive: true,
      currentContent: '# Historical',
    };
    const replayActiveRef = { current: true };
    mockUseReplayMode.mockReturnValue({
      state: replayState,
      controls: replayControls,
      isActiveRef: replayActiveRef,
    });
    vi.mocked(replayControls[control]).mockImplementation(() => {
      replayActiveRef.current = false;
    });
    const { result } = renderEditorRegistration();
    const { editor, handle, model } = fakeReplayEditor();
    act(() => result.current.registration.registerEditor(editor, handle, {
      filePath: 'index.qmd',
      branchId: null,
    }));

    act(() => result.current.session.replay.controls[control]());

    expect(model.applyEdits).toHaveBeenCalledExactlyOnceWith(
      diffToMonacoEdits('# Historical', '# Current'),
    );
    expect(handle.setContent).toHaveBeenCalledExactlyOnceWith('# Current');
    expect(handle.applyingRemoteRef.current).toBe(false);
  });

  it('uses a full snapshot when a replacement editor appears on a one-step replay seek', () => {
    let replayState: ReplayState = {
      ...inactiveReplayState,
      isActive: true,
      currentIndex: 0,
      currentContent: 'first\nold\nlast',
    };
    mockUseReplayMode.mockImplementation(() => ({
      state: replayState,
      controls: replayControls,
      isActiveRef: { current: true },
    }));
    const { result } = renderEditorRegistration();
    const first = fakeReplayEditor();
    act(() => result.current.registration.registerEditor(first.editor, first.handle, {
      filePath: 'index.qmd',
      branchId: null,
    }));
    act(() => result.current.registration.unregisterEditor(first.editor));
    replayState = { ...replayState, currentIndex: 1, currentContent: 'first\nnew\nlast' };
    const replacement = fakeReplayEditor();

    act(() => result.current.registration.registerEditor(replacement.editor, replacement.handle, {
      filePath: 'index.qmd',
      branchId: null,
    }));

    expect(replacement.model.setValue).toHaveBeenCalledExactlyOnceWith('first\nnew\nlast');
    expect(replacement.model.applyEdits).not.toHaveBeenCalled();
  });
});

describe('ProjectProvider controlled selection', () => {
  it('commits a controlled route and its selection together', () => {
    const committedPaths: Array<string | null> = [];
    const { setFilePath } = renderControlledProvider(
      files('index.qmd', 'chapter.qmd'),
      'index.qmd',
      undefined,
      (path) => committedPaths.push(path),
    );
    expect(committedPaths).toEqual(['index.qmd']);

    setFilePath('chapter.qmd');

    expect(committedPaths).toEqual(['index.qmd', 'chapter.qmd']);
  });

  it('opens optimistically with navigation intent and follows later route changes', async () => {
    const { result, onNavigateToFile, setFilePath } = renderControlledProvider(
      files('index.qmd', 'chapter.qmd'),
      'chapter.qmd',
    );

    expect(result.current.currentFile).toEqual(file('chapter.qmd'));
    act(() => result.current.openFile('index.qmd', { anchor: 'results', replace: false }));

    expect(result.current.currentFile).toEqual(file('index.qmd'));
    expect(onNavigateToFile).toHaveBeenCalledExactlyOnceWith('index.qmd', {
      anchor: 'results',
      replace: false,
    });

    setFilePath('index.qmd');
    await waitFor(() => expect(result.current.currentFile).toEqual(file('index.qmd')));
    setFilePath('chapter.qmd');
    await waitFor(() => expect(result.current.currentFile).toEqual(file('chapter.qmd')));
    expect(onNavigateToFile).toHaveBeenCalledOnce();
  });

  it('rejects unsupported binaries but opens images', () => {
    const { result, onNavigateToFile } = renderControlledProvider(
      files('index.qmd', 'report.pdf', 'diagram.png'),
      'index.qmd',
    );

    act(() => result.current.openFile('report.pdf'));
    expect(result.current.currentFile).toEqual(file('index.qmd'));
    expect(onNavigateToFile).not.toHaveBeenCalled();

    act(() => result.current.openFile('diagram.png'));
    expect(result.current.currentFile).toEqual(file('diagram.png'));
    expect(onNavigateToFile).toHaveBeenCalledExactlyOnceWith('diagram.png', {});
  });

  it('falls back to the unified default when the selected file is deleted', () => {
    const { result, setFiles } = renderControlledProvider(
      files('notes.txt', 'chapter.md', 'index.md', 'chapter.qmd'),
      'chapter.qmd',
    );

    setFiles(files('notes.txt', 'chapter.md', 'index.md'));
    expect(result.current.currentFile).toEqual(file('index.md'));
  });

  it('keeps an initially absent controlled target pending until its FileEntry arrives', () => {
    const { result, setFiles } = renderControlledProvider(files('index.qmd'), 'draft.qmd');

    expect(result.current.currentFile).toEqual(file('index.qmd'));

    setFiles(files('index.qmd', 'draft.qmd'));
    expect(result.current.currentFile).toEqual(file('draft.qmd'));
  });

  it('keeps a later absent controlled target pending until its FileEntry arrives', () => {
    const { result, setFiles, setFilePath } = renderControlledProvider(files('index.qmd'), 'index.qmd');

    setFilePath('draft.qmd');
    expect(result.current.currentFile).toEqual(file('index.qmd'));

    setFiles(files('index.qmd', 'draft.qmd'));
    expect(result.current.currentFile).toEqual(file('draft.qmd'));
  });

  it('exits replay before a late controlled target becomes current', () => {
    vi.mocked(isWasmReady).mockReturnValue(true);
    const vfs = new Map<string, string>();
    vi.mocked(vfsAddFile).mockImplementation((path, content) => {
      vfs.set(path, content);
    });
    let replayState: ReplayState = {
      ...inactiveReplayState,
      isActive: true,
      currentContent: '# Historical A',
    };
    const replayActiveRef = { current: true };
    vi.mocked(replayControls.exit).mockImplementation(() => {
      replayActiveRef.current = false;
      replayState = inactiveReplayState;
    });
    mockUseReplayMode.mockImplementation(() => ({
      state: replayState,
      controls: replayControls,
      isActiveRef: replayActiveRef,
    }));
    const live = new Map([
      ['index.qmd', '# Live A'],
      ['draft.qmd', '# Live draft'],
    ]);
    const { result, setFiles } = renderControlledProvider(files('index.qmd'), 'draft.qmd', live);
    expect(vfs).toEqual(new Map([['index.qmd', '# Historical A']]));

    setFiles(files('index.qmd', 'draft.qmd'));
    setFiles(files('index.qmd', 'draft.qmd'));

    expect(result.current.currentFile).toEqual(file('draft.qmd'));
    expect(replayControls.exit).toHaveBeenCalledTimes(1);
    expect(vfs).toEqual(new Map([['index.qmd', '# Live A']]));
  });

  it.each([
    ['withdrawn', null],
    ['returned to the fallback', 'index.qmd'],
    ['replaced by an unsupported binary', 'report.pdf'],
  ])('cancels a pending controlled target when its route is %s', (_case, nextPath) => {
    const { result, setFiles, setFilePath } = renderControlledProvider(
      files('index.qmd', 'report.pdf'),
      'index.qmd',
    );
    setFilePath('draft.qmd');
    expect(result.current.currentFile).toEqual(file('index.qmd'));

    setFilePath(nextPath);
    setFiles(files('index.qmd', 'report.pdf', 'draft.qmd'));

    expect(result.current.currentFile).toEqual(file('index.qmd'));
  });

  it.each([
    ['withdrawn', null],
    ['returned to the fallback', 'index.qmd'],
    ['replaced by an unsupported binary', 'report.pdf'],
  ])('atomically cancels a pending controlled target when its route is %s', (_case, nextPath) => {
    const { result, setFilePath, setRouteAndFiles } = renderControlledProvider(
      files('index.qmd', 'report.pdf'),
      'index.qmd',
    );
    setFilePath('draft.qmd');

    setRouteAndFiles(nextPath, files('index.qmd', 'report.pdf', 'draft.qmd'));

    expect(result.current.currentFile).toEqual(file('index.qmd'));
  });
});

describe('ProjectProvider editor registration', () => {
  it('derives readiness from the registered instance and ignores stale cleanup', () => {
    const { result } = renderEditorRegistration();
    const first = {
      id: 'first',
      saveViewState: vi.fn(() => null),
      restoreViewState: vi.fn(),
    } as unknown as Monaco.editor.IStandaloneCodeEditor;
    const second = {
      id: 'second',
      saveViewState: vi.fn(() => null),
      restoreViewState: vi.fn(),
    } as unknown as Monaco.editor.IStandaloneCodeEditor;
    const handle = { editor: first } as DocumentEditorHandle;
    const identity = { filePath: 'index.qmd', branchId: null };

    expect(result.current.session.editorReady).toBe(false);
    act(() => result.current.registration.registerEditor(first, handle, identity));
    expect(result.current.session.editor).toBe(first);
    expect(result.current.session.editorReady).toBe(true);

    act(() => result.current.registration.registerEditor(second, handle, identity));
    act(() => result.current.registration.unregisterEditor(first));
    expect(result.current.session.editor).toBe(second);
    expect(result.current.session.editorReady).toBe(true);

    act(() => result.current.registration.unregisterEditor(second));
    expect(result.current.session.editor).toBeNull();
    expect(result.current.session.editorReady).toBe(false);
    expect(result.current.registration.editorHandleRef.current).toBe(handle);
  });
});

function fakeEditor(viewState: Monaco.editor.ICodeEditorViewState) {
  const editor = {
    saveViewState: vi.fn(() => viewState),
    restoreViewState: vi.fn(),
    getPosition: vi.fn(() => null),
    getModel: vi.fn(() => null),
    getContribution: vi.fn(() => null),
  } as unknown as Monaco.editor.IStandaloneCodeEditor;
  const handle = {
    editor,
    applyingRemoteRef: { current: false },
    setContent: vi.fn(),
    rewriteContent: vi.fn(),
  } satisfies DocumentEditorHandle;
  return { editor, handle };
}

function fakeReplayEditor() {
  const model = {
    getValue: vi.fn(() => '# Historical'),
    setValue: vi.fn(),
    applyEdits: vi.fn(),
  } as unknown as Monaco.editor.ITextModel;
  const { editor, handle } = fakeEditor({ cursorState: [], viewState: {} });
  Object.assign(editor, {
    getModel: vi.fn(() => model),
    executeEdits: vi.fn(),
    revealLineInCenter: vi.fn(),
    getScrollHeight: vi.fn(() => 0),
    getLayoutInfo: vi.fn(() => ({ height: 0 })),
  });
  return { editor, handle, model };
}

async function flushViewStateRestore() {
  await act(async () => {
    await new Promise<void>((resolve) => {
      requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
    });
  });
}

describe('ProjectProvider editor view-state bookkeeping', () => {
  const viewState = { cursorState: [], viewState: { scrollTop: 240 } } as Monaco.editor.ICodeEditorViewState;

  it('saves and restores the file-path key across a file switch', async () => {
    const { result } = renderEditorRegistration();
    const index = fakeEditor(viewState);
    const other = fakeEditor(viewState);
    const restored = fakeEditor(viewState);

    act(() => result.current.registration.registerEditor(index.editor, index.handle, { filePath: 'index.qmd', branchId: null }));
    act(() => result.current.registration.unregisterEditor(index.editor));
    expect(index.editor.saveViewState).toHaveBeenCalledOnce();

    act(() => result.current.registration.registerEditor(other.editor, other.handle, { filePath: 'other.qmd', branchId: null }));
    expect(other.editor.restoreViewState).not.toHaveBeenCalled();
    act(() => result.current.registration.unregisterEditor(other.editor));
    act(() => result.current.registration.registerEditor(restored.editor, restored.handle, { filePath: 'index.qmd', branchId: null }));

    await waitFor(() => expect(restored.editor.restoreViewState).toHaveBeenCalledExactlyOnceWith({ ...viewState, contributionsState: {} }));
  });

  it('keeps branch keys separate and restores main after a branch switch', async () => {
    const { result } = renderEditorRegistration();
    const main = fakeEditor(viewState);
    const branch = fakeEditor(viewState);
    const restored = fakeEditor(viewState);

    act(() => result.current.registration.registerEditor(main.editor, main.handle, { filePath: 'index.qmd', branchId: null }));
    act(() => result.current.registration.unregisterEditor(main.editor));
    act(() => result.current.registration.registerEditor(branch.editor, branch.handle, { filePath: 'index.qmd', branchId: 'draft' }));
    expect(branch.editor.restoreViewState).not.toHaveBeenCalled();
    act(() => result.current.registration.unregisterEditor(branch.editor));
    act(() => result.current.registration.registerEditor(restored.editor, restored.handle, { filePath: 'index.qmd', branchId: null }));

    await waitFor(() => expect(restored.editor.restoreViewState).toHaveBeenCalledExactlyOnceWith({ ...viewState, contributionsState: {} }));
  });

  it('restores the same instance key after a fullscreen unmount', async () => {
    const { result } = renderEditorRegistration();
    const before = fakeEditor(viewState);
    const after = fakeEditor(viewState);
    const identity = { filePath: 'index.qmd', branchId: null };

    act(() => result.current.registration.registerEditor(before.editor, before.handle, identity));
    act(() => result.current.registration.unregisterEditor(before.editor));
    act(() => result.current.registration.registerEditor(after.editor, after.handle, identity));

    await waitFor(() => expect(after.editor.restoreViewState).toHaveBeenCalledExactlyOnceWith({ ...viewState, contributionsState: {} }));
  });

  it('does not save the historical editor during replay', () => {
    const { result } = renderEditorRegistration();
    const historical = fakeEditor(viewState);

    act(() => result.current.registration.registerEditor(historical.editor, historical.handle, { filePath: 'index.qmd', branchId: null }));
    result.current.registration.replayActiveRef.current = true;
    act(() => result.current.registration.unregisterEditor(historical.editor));

    expect(historical.editor.saveViewState).not.toHaveBeenCalled();
  });

  it('does not save after navigation exits replay before the old editor unmounts', () => {
    const { result } = renderEditorRegistration();
    const historical = fakeEditor(viewState);
    const replayActiveRef = result.current.registration.replayActiveRef;

    act(() => result.current.registration.registerEditor(historical.editor, historical.handle, { filePath: 'index.qmd', branchId: null }));
    replayActiveRef.current = true;
    vi.mocked(replayControls.exit).mockImplementation(() => {
      replayActiveRef.current = false;
    });
    act(() => result.current.session.openFile('other.qmd'));
    act(() => result.current.registration.unregisterEditor(historical.editor));

    expect(historical.editor.saveViewState).not.toHaveBeenCalled();
  });

  it('lets explicit anchor navigation cancel a pending restore', async () => {
    const { result } = renderEditorRegistration();
    const original = fakeEditor(viewState);
    const remounted = fakeEditor(viewState);
    const identity = { filePath: 'index.qmd', branchId: null };

    act(() => result.current.registration.registerEditor(original.editor, original.handle, identity));
    act(() => result.current.registration.unregisterEditor(original.editor));
    act(() => result.current.registration.registerEditor(remounted.editor, remounted.handle, identity));
    act(() => result.current.session.openFile('index.qmd', { anchor: 'deep-section' }));
    await flushViewStateRestore();

    expect(remounted.editor.restoreViewState).not.toHaveBeenCalled();
  });

  it('skips a folding memento whose line count no longer fits the content', async () => {
    const { result } = renderEditorRegistration();
    const staleState = {
      ...viewState,
      contributionsState: { 'editor.contrib.folding': { lineCount: 122 } },
    } as Monaco.editor.ICodeEditorViewState;
    const original = fakeEditor(staleState);
    const shortened = fakeEditor(staleState);
    const identity = { filePath: 'index.qmd', branchId: null };
    shortened.editor.getModel = vi.fn(() => ({ getLineCount: () => 3 })) as unknown as Monaco.editor.IStandaloneCodeEditor['getModel'];

    act(() => result.current.registration.registerEditor(original.editor, original.handle, identity));
    act(() => result.current.registration.unregisterEditor(original.editor));
    act(() => result.current.registration.registerEditor(shortened.editor, shortened.handle, identity));
    await flushViewStateRestore();

    expect(shortened.editor.restoreViewState).toHaveBeenCalledExactlyOnceWith({ ...staleState, contributionsState: {} });
    expect(shortened.editor.getContribution).not.toHaveBeenCalled();
  });

  it('drops a deleted file key before a deferred restore can run', async () => {
    const { result, setFiles } = renderEditorRegistration();
    const deleted = fakeEditor(viewState);
    const remounted = fakeEditor(viewState);
    const identity = { filePath: 'index.qmd', branchId: null };

    act(() => result.current.registration.registerEditor(deleted.editor, deleted.handle, identity));
    act(() => result.current.registration.unregisterEditor(deleted.editor));
    expect(deleted.editor.saveViewState).toHaveBeenCalledOnce();
    setFiles(files('other.qmd'));
    act(() => result.current.registration.registerEditor(remounted.editor, remounted.handle, identity));
    await flushViewStateRestore();

    expect(remounted.editor.restoreViewState).not.toHaveBeenCalled();
  });

  it('moves every branch key when the current file is renamed', async () => {
    const { result } = renderEditorRegistration();
    const draftState = { cursorState: [], viewState: { scrollTop: 480 } } as Monaco.editor.ICodeEditorViewState;
    const originalMain = fakeEditor(viewState);
    const originalDraft = fakeEditor(draftState);
    const renamedMain = fakeEditor(viewState);
    const renamedDraft = fakeEditor(draftState);

    act(() => result.current.registration.registerEditor(originalMain.editor, originalMain.handle, { filePath: 'index.qmd', branchId: null }));
    act(() => result.current.registration.unregisterEditor(originalMain.editor));
    act(() => result.current.registration.registerEditor(originalDraft.editor, originalDraft.handle, { filePath: 'index.qmd', branchId: 'draft' }));
    act(() => result.current.registration.unregisterEditor(originalDraft.editor));
    act(() => result.current.session.openFile({ ...file('index.qmd'), path: 'renamed.qmd' }, { navigate: false }));

    act(() => result.current.registration.registerEditor(renamedMain.editor, renamedMain.handle, { filePath: 'renamed.qmd', branchId: null }));
    await waitFor(() => expect(renamedMain.editor.restoreViewState).toHaveBeenCalledExactlyOnceWith({ ...viewState, contributionsState: {} }));
    act(() => result.current.registration.unregisterEditor(renamedMain.editor));
    act(() => result.current.registration.registerEditor(renamedDraft.editor, renamedDraft.handle, { filePath: 'renamed.qmd', branchId: 'draft' }));
    await waitFor(() => expect(renamedDraft.editor.restoreViewState).toHaveBeenCalledExactlyOnceWith({ ...draftState, contributionsState: {} }));
  });
});
