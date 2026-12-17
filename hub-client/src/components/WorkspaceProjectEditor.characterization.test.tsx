/**
 * Characterization tests for Editor-internal state transitions refactored in
 * Phase 3 of the useEffect audit (bd-cp9wzu6o; plan:
 * claude-notes/plans/2026-10-24-hub-client-useeffect-refactor.md).
 *
 * Heavy leaves (Monaco, the preview router, the sync/presence/intelligence
 * hooks) are mocked. The suite pins current selection, navigation, replay,
 * import/drop, diagnostics, compare, capability, and deletion behavior so
 * refactors can move where computation happens without changing what users see.
 *
 * @vitest-environment jsdom
 */

import '@testing-library/jest-dom/vitest';
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, fireEvent, act, cleanup, waitFor, within } from '@testing-library/react';
import type { Diagnostic, RenderComment } from '@quarto/preview-renderer/types/diagnostic';
import type { FileEntry } from '@quarto/preview-renderer/types/project';
import type { Symbol as IntelligenceSymbol } from '@quarto/preview-renderer/types/intelligence';
import type { Route } from '../utils/routing';
import type { ImportFormats } from '../pandoc/importService';
import type { DroppedEntries } from '../utils/droppedEntries';

// ---- shared mock state ----------------------------------------------------

const h = vi.hoisted(() => ({
  /** Props Editor last handed to the PreviewRouter mock. */
  previewPropsRef: { current: null as Record<string, unknown> | null },
  previewMounts: 0,
  monacoMounts: 0,
  /** Props Editor last handed to the Monaco DiffEditor mock. */
  diffProps: { current: null as Record<string, unknown> | null },
  /** Selected object Editor last handed to the Automerge sync mock. */
  currentFile: null as FileEntry | null,
  syncArgs: null as Record<string, unknown> | null,
  rewriteContent: vi.fn(),
  createFile: vi.fn(),
  createBinaryFile: vi.fn(),
  renameFile: vi.fn(),
  createFolder: vi.fn(),
  deleteFolder: vi.fn(),
  executeEdits: vi.fn(),
  editorDomNode: null as HTMLElement | null,
  editorPosition: { lineNumber: 3, column: 7 },
  vfsAddFile: vi.fn(),
  getBinaryFileContent: vi.fn(),
  wasmReady: false,
  modelSetValue: vi.fn(),
  modelApplyEdits: vi.fn(),
  revealLineInCenter: vi.fn(),
  updateOptions: vi.fn(),
  cursorPositionListener: null as ((event: { position: { lineNumber: number } }) => void) | null,
  replayContent: '',
  automergeContent: 'main-branch-content',
  replayIndex: 0,
  replayHeads: null as string[] | null,
  slideForLine: null as ((line: number) => number | null) | null,
  cursorAst: null as string | null,
  thumbnailOptions: null as Record<string, unknown> | null,
  thumbnails: new Map<number, string>(),
  emptyThumbnails: new Map<number, string>(),
  symbols: [] as IntelligenceSymbol[],
  /** Backing state for the useDocBranches mock. */
  branches: {
    branches: [] as Array<{ id: string; name: string; createdAt: number }>,
    activeBranchId: null as string | null,
  },
  /** Backing store for the usePreference mock (keyed). */
  prefs: {} as Record<string, unknown>,
  /** Monaco marker write spy (the fake monaco instance forwards here). */
  setModelMarkers: vi.fn(),
  deleteFile: vi.fn(),
  reclaimOpenLocalFile: vi.fn(),
  localEditor: false,
  importAvailable: false,
  importFormats: { formats: [], maxSourceBytes: 25 * 1024 * 1024 } as ImportFormats,
  downloadAvailable: false,
  replayActive: false,
  windowDrop: null as ((entries: DroppedEntries) => void) | null,
  windowDropEnabled: false,
  presenceEnabled: null as boolean | null,
}));

// ---- module mocks ----------------------------------------------------------

// jsdom lacks matchMedia, which ThemeProvider reads for 'auto' mode.
// (The shared stub in test-utils/setup.ts is only wired into the
// integration config, not the unit config.)
vi.stubGlobal('matchMedia', (query: string) => ({
  matches: false,
  media: query,
  onchange: null,
  addListener: vi.fn(),
  removeListener: vi.fn(),
  addEventListener: vi.fn(),
  removeEventListener: vi.fn(),
  dispatchEvent: vi.fn(),
}));

// Side-effect import that bundles Monaco + workers; nothing to run in jsdom.
vi.mock('../monacoSetup', () => ({}));

vi.mock('@monaco-editor/react', async () => {
  const React = await import('react');
  const fakeModel = {
    getValue: () => h.replayContent,
    setValue: (...args: unknown[]) => h.modelSetValue(...args),
    applyEdits: (...args: unknown[]) => h.modelApplyEdits(...args),
  };
  const fakeEditor = {
    getModel: () => fakeModel,
    addAction: () => undefined,
    getLayoutInfo: () => ({ width: 800, height: 400 }),
    getScrollHeight: () => 1000,
    getScrollTop: () => 300,
    revealLineInCenter: (...args: unknown[]) => h.revealLineInCenter(...args),
    onDidLayoutChange: () => undefined,
    onDidFocusEditorText: () => undefined,
    onDidBlurEditorText: () => undefined,
    onKeyDown: () => undefined,
    onDidChangeCursorPosition: (listener: (event: { position: { lineNumber: number } }) => void) => {
      h.cursorPositionListener = listener;
    },
    getDomNode: () => h.editorDomNode,
    getContainerDomNode: () => h.editorDomNode,
    getTargetAtClientPoint: () => ({ position: h.editorPosition }),
    getPosition: () => h.editorPosition,
    saveViewState: () => null,
    restoreViewState: () => undefined,
    executeEdits: (...args: unknown[]) => h.executeEdits(...args),
    updateOptions: (...args: unknown[]) => h.updateOptions(...args),
  };
  const fakeMonaco = {
    KeyMod: { CtrlCmd: 1 },
    KeyCode: { KeyB: 1 },
    editor: {
      setModelMarkers: (...args: unknown[]) => h.setModelMarkers(...args),
    },
  };
  function MonacoEditorStub(props: {
    onMount?: (e: unknown, m: unknown) => void;
    defaultValue?: string;
    language?: string;
  }) {
    React.useEffect(() => {
      h.monacoMounts += 1;
      h.editorDomNode = document.createElement('div');
      props.onMount?.(fakeEditor, fakeMonaco);
      // Mount once per component instance, mirroring @monaco-editor/react
      // (Editor remounts Monaco per file via `key`).
      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    return React.createElement(
      'div',
      { 'data-testid': 'monaco-editor', 'data-language': props.language },
      props.defaultValue,
    );
  }
  return {
    __esModule: true,
    default: MonacoEditorStub,
    DiffEditor: (props: Record<string, unknown>) => {
      h.diffProps.current = props;
      return React.createElement('div', { 'data-testid': 'diff-editor' });
    },
  };
});

vi.mock('@quarto/preview-runtime', () => ({
  createFile: h.createFile,
  createBinaryFile: h.createBinaryFile,
  deleteFile: h.deleteFile,
  renameFile: h.renameFile,
  createFolder: h.createFolder,
  deleteFolder: h.deleteFolder,
  exportProjectAsZip: vi.fn(),
  vfsAddFile: h.vfsAddFile,
  isWasmReady: () => h.wasmReady,
  clearCapture: vi.fn(),
  getFileContent: () => h.automergeContent,
  getBinaryFileContent: (...args: unknown[]) => h.getBinaryFileContent(...args),
  vfsListFiles: () => ({ success: true, files: [] }),
  // SyncStatusBadge (rendered in the document top bar) reads these.
  getFileHandle: () => null,
  getIndexHandle: () => null,
  getConnectionInfo: () => ({ connected: false }),
  getAuthorId: () => 'test-actor',
}));

// The Automerge sync hook reports content per current file so tests can tell
// which file Editor believes is selected from the Monaco stub's defaultValue.
vi.mock('../hooks/useAutomergeSync', async () => {
  const React = await import('react');
  return {
    useAutomergeSync: (args: {
      currentFile: FileEntry | null;
      onContentChange?: (content: string) => void;
    }) => {
      h.currentFile = args.currentFile;
      h.syncArgs = args as unknown as Record<string, unknown>;
      const content = `content-for-${args.currentFile?.path ?? 'none'}`;
      const { onContentChange } = args;
      React.useEffect(() => {
        onContentChange?.(content);
      }, [onContentChange, content]);
      return {
        content,
        setContent: vi.fn(),
        applyingRemoteRef: { current: false },
        handleEditorChange: vi.fn(),
        handleContentRewrite: h.rewriteContent,
        onEditorMount: vi.fn(),
      };
    },
  };
});

// `remoteUsers` must keep its identity across renders, as the real hook's
// state does: DocumentEditor reports it up to Editor from an effect keyed on
// it, so a fresh array per render re-renders forever.
vi.mock('../hooks/usePresence', () => {
  const remoteUsers: never[] = [];
  return {
    usePresence: (_path: string | null, options: { enabled: boolean }) => {
      h.presenceEnabled = options.enabled;
      return { remoteUsers, userCount: 0, onEditorMount: vi.fn() };
    },
  };
});

vi.mock('../hooks/useIntelligence', () => ({
  useIntelligence: () => ({ symbols: h.symbols, loading: false, error: null, refresh: vi.fn() }),
}));

vi.mock('../hooks/useCursorToSlide', () => ({
  useCursorToSlide: (astJson: string | null) => {
    h.cursorAst = astJson;
    return (line: number) => h.slideForLine?.(line) ?? null;
  },
}));

vi.mock('../hooks/useReplayMode', () => ({
  useReplayMode: () => ({
    state: {
      isActive: h.replayActive,
      historyLength: 0,
      currentIndex: h.replayIndex,
      isPlaying: false,
      playbackSpeed: 1,
      currentContent: h.replayContent,
      currentHeads: h.replayHeads,
      timestamp: null,
      actor: null,
      chunkActors: [],
    },
    controls: {
      enter: vi.fn(),
      exit: () => {
        h.replayActive = false;
        h.replayHeads = null;
      },
      apply: vi.fn(),
      seekTo: vi.fn(),
      seekToStart: vi.fn(),
      seekToEnd: vi.fn(),
      play: vi.fn(),
      pause: vi.fn(),
      stepForward: vi.fn(),
      stepBackward: vi.fn(),
      cycleSpeed: vi.fn(),
      getTimestampAtIndex: vi.fn(),
    },
    isActiveRef: { current: h.replayActive },
  }),
}));

vi.mock('../hooks/useSidebarDrawer', () => ({
  useSidebarDrawer: () => ({
    sidebarVisible: true,
    toggle: vi.fn(),
    toggleRef: { current: null },
  }),
}));

vi.mock('../hooks/useDocBranches', () => ({
  useDocBranches: () => ({
    branches: h.branches.branches,
    activeBranchId: h.branches.activeBranchId,
  }),
}));

vi.mock('../hooks/usePreference', () => ({
  usePreference: (key: string) => [h.prefs[key] ?? false, vi.fn()],
}));

vi.mock('../hooks/useIntelligenceProviders', () => ({
  useIntelligenceProviders: () => vi.fn(),
}));

vi.mock('../hooks/useWindowFileDrop', () => ({
  useWindowFileDrop: ({
    enabled,
    onDrop,
  }: {
    enabled: boolean;
    onDrop: (entries: DroppedEntries) => void;
  }) => {
    h.windowDropEnabled = enabled;
    h.windowDrop = onDrop;
  },
}));

vi.mock('../hooks/useSlideThumbnails', () => ({
  useSlideThumbnails: (options: Record<string, unknown>) => {
    h.thumbnailOptions = options;
    return options.enabled ? h.thumbnails : h.emptyThumbnails;
  },
}));

vi.mock('../services/search', () => ({ useProjectSearch: () => vi.fn() }));

vi.mock('../pandoc/importService', () => ({
  importAvailable: () => h.importAvailable,
  getImportService: () => ({
    validateImportSource: vi.fn().mockResolvedValue([]),
  }),
}));
vi.mock('../pandoc/useImportFormats', () => ({ useImportFormats: () => h.importFormats }));
vi.mock('../pandoc/useDownloadAs', () => ({
  useDownloadAs: () => h.downloadAvailable
    ? {
        available: true,
        formats: [{ key: 'docx', label: 'DOCX' }],
        status: { phase: 'idle' },
        start: vi.fn(),
        cancel: vi.fn(),
        dismiss: vi.fn(),
      }
    : { available: false },
}));

vi.mock('../services/branchService', () => ({
  setActiveBranch: vi.fn(),
  createBranch: vi.fn(),
  mergeBranchToMain: vi.fn(),
  deleteBranch: vi.fn(),
}));

vi.mock('../services/localDurability', () => ({
  isLocalEditor: () => h.localEditor,
}));

vi.mock('../services/localReclamationRuntime', () => ({
  reclaimOpenLocalFile: h.reclaimOpenLocalFile,
}));

// Capture PreviewRouter props so tests can drive Editor the way the preview
// does (diagnostics, wasm status) without the WASM render pipeline.
vi.mock('./render/PreviewRouter', async () => {
  const React = await import('react');
  function PreviewRouterStub(props: Record<string, unknown>) {
    React.useLayoutEffect(() => {
      h.previewPropsRef.current = props;
    });
    React.useEffect(() => {
      h.previewMounts += 1;
    }, []);
    return React.createElement('div', { 'data-testid': 'preview-router' });
  }
  return {
    __esModule: true,
    default: PreviewRouterStub,
  };
});

// ---- render helper ----------------------------------------------------------

import WorkspaceProjectEditor from './WorkspaceProjectEditor';
import { ThemeProvider } from './ThemeProvider';
import { ProjectProvider } from '../embed/ProjectProvider';

const indexQmd: FileEntry = { path: 'index.qmd', docId: 'doc-index' };
const otherQmd: FileEntry = { path: 'other.qmd', docId: 'doc-other' };
const nestedQmd: FileEntry = { path: 'notes/index.qmd', docId: 'doc-nested-index' };
const indexMd: FileEntry = { path: 'index.md', docId: 'doc-index-md' };
const otherMd: FileEntry = { path: 'guide.md', docId: 'doc-guide-md' };
const plainText: FileEntry = { path: 'notes.txt', docId: 'doc-notes' };
const imageFile: FileEntry = { path: 'diagram.png', docId: 'doc-diagram' };

function editorProps(overrides: Record<string, unknown> = {}) {
  return {
    project: {
      id: 'p1',
      indexDocId: 'idx1',
      syncServer: 'wss://sync.example.com',
      description: 'Test project',
      createdAt: '2026-01-01T00:00:00.000Z',
      lastAccessed: '2026-01-01T00:00:00.000Z',
    },
    files: [indexQmd] as FileEntry[],
    folders: [] as string[],
    fileContents: new Map<string, string>(),
    binaryFileVersions: new Map<string, number>(),
    identities: {},
    captures: {},
    onDisconnect: vi.fn(),
    onContentOperations: vi.fn(),
    route: { type: 'project', projectId: 'p1' } as Route,
    onNavigateToFile: vi.fn(),
    isOnline: true,
    ...overrides,
  };
}

function editorElement(props: ReturnType<typeof editorProps>) {
  const {
    project,
    files,
    folders,
    fileContents,
    binaryFileVersions,
    identities,
    captures,
    isOnline,
    ...workspaceProps
  } = props;
  const connection = {
    project,
    files,
    folders,
    fileContents,
    binaryFileVersions,
    identities,
    captures,
    isOnline,
    error: null,
  };
  return (
    <ThemeProvider>
      <ProjectProvider
        connection={connection}
        filePath={props.route.type === 'file' ? props.route.filePath : null}
        anchor={props.route.type === 'file' ? props.route.anchor : undefined}
        onNavigateToFile={props.onNavigateToFile}
      >
        <WorkspaceProjectEditor {...workspaceProps} />
      </ProjectProvider>
    </ThemeProvider>
  );
}

function renderEditor(overrides: Record<string, unknown> = {}) {
  const props = editorProps(overrides);
  const utils = render(editorElement(props));
  return {
    ...utils,
    props,
    rerenderWith(next: Record<string, unknown>) {
      Object.assign(props, next);
      utils.rerender(editorElement(props));
    },
  };
}

function makeDiagnostic(overrides: Partial<Diagnostic>): Diagnostic {
  return {
    kind: 'error',
    title: 'Diagnostic title',
    details: [],
    hints: [],
    ...overrides,
  } as Diagnostic;
}

function fileRoute(filePath: string): Route {
  return { type: 'file', projectId: 'p1', filePath };
}

function enableDocumentImport() {
  h.importAvailable = true;
  h.importFormats = {
    formats: [{ id: 'docx', label: 'Word document', extensions: ['.docx'], mimeTypes: [] }],
    maxSourceBytes: 25 * 1024 * 1024,
  };
}

function droppedEntries(...files: File[]): DroppedEntries {
  return {
    files: files.map((file) => ({ file, relativePath: file.name })),
    folders: [],
  };
}

function dropFilesOnTree(files: File[]) {
  fireEvent.drop(screen.getByRole('tree'), {
    dataTransfer: {
      files,
      items: [],
      types: ['Files'],
      getData: () => '',
    },
  });
}

function cancelOpenDialog() {
  fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Cancel' }));
}

beforeEach(() => {
  localStorage.removeItem('qh-view-mode');
  h.previewPropsRef.current = null;
  h.previewMounts = 0;
  h.monacoMounts = 0;
  h.diffProps.current = null;
  h.currentFile = null;
  h.syncArgs = null;
  h.rewriteContent.mockReset();
  h.createFile.mockReset();
  h.createBinaryFile.mockReset();
  h.createBinaryFile.mockImplementation((path: string) => Promise.resolve({ path }));
  h.renameFile.mockReset();
  h.createFolder.mockReset();
  h.deleteFolder.mockReset();
  h.executeEdits.mockReset();
  h.editorDomNode = null;
  h.editorPosition = { lineNumber: 3, column: 7 };
  h.vfsAddFile.mockReset();
  h.getBinaryFileContent.mockReset();
  h.wasmReady = false;
  h.modelSetValue.mockReset();
  h.modelApplyEdits.mockReset();
  h.revealLineInCenter.mockReset();
  h.updateOptions.mockReset();
  h.cursorPositionListener = null;
  h.replayContent = '';
  h.automergeContent = 'main-branch-content';
  h.replayIndex = 0;
  h.replayHeads = null;
  h.slideForLine = null;
  h.cursorAst = null;
  h.thumbnailOptions = null;
  h.thumbnails = new Map();
  h.symbols = [];
  h.branches.branches = [];
  h.branches.activeBranchId = null;
  h.prefs = {};
  h.setModelMarkers.mockClear();
  h.deleteFile.mockReset();
  h.reclaimOpenLocalFile.mockReset();
  h.reclaimOpenLocalFile.mockResolvedValue({ reclaimedDocumentIds: [] });
  h.localEditor = false;
  h.importAvailable = false;
  h.importFormats = { formats: [], maxSourceBytes: 25 * 1024 * 1024 };
  h.downloadAvailable = false;
  h.replayActive = false;
  h.windowDrop = null;
  h.windowDropEnabled = false;
  h.presenceEnabled = null;
});

afterEach(cleanup);

// ---- 1. default file selection ---------------------------------------------

describe('Editor application integration', () => {
  it('preserves the application SkipLink target', () => {
    renderEditor();

    expect(document.querySelector('main.editor-main')).toHaveAttribute('id', 'main-content');
  });
});

describe('Editor default file selection', () => {
  it('selects late-arriving default files without replaying initial route replacement', () => {
    const { props, rerenderWith } = renderEditor({ files: [] });

    // Nothing to select yet: no file is current, so no editor buffer.
    expect(screen.queryByTestId('monaco-editor')).toBeNull();

    rerenderWith({ files: [otherQmd, indexQmd] });

    // index.qmd is the preferred default.
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-index.qmd');
    expect(props.onNavigateToFile).not.toHaveBeenCalled();
  });

  it.each([
    {
      label: 'any .qmd ahead of index.md, other Markdown, and the first file',
      files: [plainText, otherMd, indexMd, otherQmd],
      expected: 'other.qmd',
    },
    {
      label: 'index.md ahead of other Markdown and the first file',
      files: [plainText, otherMd, indexMd],
      expected: 'index.md',
    },
    {
      label: 'any .md ahead of the first file',
      files: [plainText, otherMd],
      expected: 'guide.md',
    },
    {
      label: 'the first file when no Quarto or Markdown source exists',
      files: [plainText, { path: 'other.txt', docId: 'doc-other-text' }],
      expected: 'notes.txt',
    },
  ])('selects $label', ({ files, expected }) => {
    renderEditor({ files });

    expect(screen.getByTestId('monaco-editor').textContent).toBe(`content-for-${expected}`);
  });

  it('uses an explicit initial file route instead of a higher-priority default', () => {
    const { props } = renderEditor({
      files: [plainText, otherMd, indexMd, otherQmd, indexQmd],
      route: fileRoute(otherMd.path),
    });

    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-guide.md');
    expect(props.onNavigateToFile).not.toHaveBeenCalled();
  });

  it('keeps the first late-arriving selection as higher-priority defaults arrive', () => {
    const { props, rerenderWith } = renderEditor({ files: [] });

    rerenderWith({ files: [plainText] });
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-notes.txt');

    rerenderWith({ files: [plainText, otherMd, indexMd] });
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-notes.txt');

    rerenderWith({ files: [plainText, otherMd, indexMd, otherQmd, indexQmd] });
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-notes.txt');
    expect(props.onNavigateToFile).not.toHaveBeenCalled();
  });

  it('retains the selected object until deletion, then falls back to the default', () => {
    const { rerenderWith } = renderEditor({ files: [otherQmd] });
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-other.qmd');
    expect(h.currentFile).toBe(otherQmd);

    const refreshedOtherQmd = { ...otherQmd, docId: 'doc-refreshed-other' };
    rerenderWith({ files: [refreshedOtherQmd, indexQmd] });
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-other.qmd');
    expect(h.currentFile).toBe(otherQmd);

    rerenderWith({ files: [indexQmd] });
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-index.qmd');
    expect(h.currentFile).toBe(indexQmd);
  });
});

// ---- route navigation ------------------------------------------------------

describe('Editor route navigation', () => {
  it('replaces a project-only route with the initial default file exactly once', () => {
    const { props, rerenderWith } = renderEditor();

    expect(props.onNavigateToFile).toHaveBeenCalledTimes(1);
    expect(props.onNavigateToFile).toHaveBeenCalledWith('index.qmd', { replace: true });

    rerenderWith({ route: { type: 'project', projectId: 'p1' } as Route });
    expect(props.onNavigateToFile).toHaveBeenCalledTimes(1);
  });

  it('uses replace without anchor intent for sidebar selection', () => {
    const { props } = renderEditor({
      files: [indexQmd, otherQmd],
      route: fileRoute('index.qmd'),
    });

    fireEvent.click(screen.getByRole('treeitem', { name: /other.qmd/ }));

    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-other.qmd');
    expect(props.onNavigateToFile).toHaveBeenCalledTimes(1);
    expect(props.onNavigateToFile).toHaveBeenCalledWith('other.qmd', { replace: true });
  });

  it('uses push history and forwards anchor intent for preview link navigation', () => {
    const { props } = renderEditor({
      files: [indexQmd, otherQmd],
      route: fileRoute('index.qmd'),
    });

    act(() => {
      (h.previewPropsRef.current as {
        onFileChange: (file: FileEntry, anchor?: string) => void;
      }).onFileChange(otherQmd, 'results');
    });

    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-other.qmd');
    expect(props.onNavigateToFile).toHaveBeenCalledTimes(1);
    expect(props.onNavigateToFile).toHaveBeenCalledWith('other.qmd', {
      anchor: 'results',
      replace: false,
    });
  });

  it('applies browser route changes without navigating the route again', async () => {
    const { props, rerenderWith } = renderEditor({
      files: [indexQmd, otherQmd],
      route: fileRoute('index.qmd'),
    });

    rerenderWith({ route: fileRoute('other.qmd') });

    await waitFor(() => {
      expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-other.qmd');
    });
    expect(props.onNavigateToFile).not.toHaveBeenCalled();
  });

  it('falls back for a missing initial route and switches when that target arrives later', () => {
    const { props, rerenderWith } = renderEditor({
      files: [indexQmd],
      route: fileRoute('other.qmd'),
    });
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-index.qmd');

    rerenderWith({ files: [indexQmd, otherQmd] });

    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-other.qmd');
    expect(props.onNavigateToFile).not.toHaveBeenCalled();
  });
});

// ---- replay navigation guards ----------------------------------------------

describe('Editor replay navigation guards', () => {
  it('ignores sidebar file selection during replay', () => {
    h.replayActive = true;
    const { props } = renderEditor({
      files: [indexQmd, otherQmd],
      route: fileRoute('index.qmd'),
    });

    fireEvent.click(screen.getByRole('treeitem', { name: /other.qmd/ }));

    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-index.qmd');
    expect(props.onNavigateToFile).not.toHaveBeenCalled();
  });

  it('still allows preview link navigation with push history during replay', () => {
    h.replayActive = true;
    const { props } = renderEditor({
      files: [indexQmd, otherQmd],
      route: fileRoute('index.qmd'),
    });

    act(() => {
      (h.previewPropsRef.current as {
        onFileChange: (file: FileEntry, anchor?: string) => void;
      }).onFileChange(otherQmd, 'replay-target');
    });

    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-other.qmd');
    expect(props.onNavigateToFile).toHaveBeenCalledWith('other.qmd', {
      anchor: 'replay-target',
      replace: false,
    });
  });

  it('still applies browser route changes during replay', async () => {
    h.replayActive = true;
    const { props, rerenderWith } = renderEditor({
      files: [indexQmd, otherQmd],
      route: fileRoute('index.qmd'),
    });

    rerenderWith({ route: fileRoute('other.qmd') });

    await waitFor(() => {
      expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-other.qmd');
    });
    expect(props.onNavigateToFile).not.toHaveBeenCalled();
  });

  it('disables the import picker and ignores picked files during replay', () => {
    enableDocumentImport();
    h.replayActive = true;
    renderEditor({ route: fileRoute('index.qmd') });

    expect(
      screen.getByRole('button', { name: 'Import document' }).getAttribute('aria-disabled'),
    ).toBe('true');
    fireEvent.change(screen.getByTestId('import-file-input'), {
      target: { files: [new File(['doc'], 'report.docx')] },
    });

    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('takes and ignores window drops during replay', () => {
    enableDocumentImport();
    h.replayActive = true;
    renderEditor({ route: fileRoute('index.qmd') });
    expect(h.windowDropEnabled).toBe(true);

    act(() => {
      h.windowDrop!(droppedEntries(new File(['doc'], 'report.docx')));
    });

    expect(screen.queryByRole('dialog')).toBeNull();
  });
});

// ---- import and drop queues -------------------------------------------------

describe('Editor import and drop queues', () => {
  it('queues picked imports one dialog at a time in the current file folder', async () => {
    enableDocumentImport();
    renderEditor({ files: [nestedQmd], route: fileRoute(nestedQmd.path) });
    const first = new File(['first'], 'first.docx');
    const second = new File(['second'], 'second.docx');

    fireEvent.change(screen.getByTestId('import-file-input'), {
      target: { files: [first, second] },
    });

    const firstDialog = await screen.findByRole('dialog', { name: 'Import first.docx' });
    expect(
      within(firstDialog).getByRole('button', { name: 'Choose folder' }).textContent,
    ).toBe('notes');
    cancelOpenDialog();

    const secondDialog = await screen.findByRole('dialog', { name: 'Import second.docx' });
    expect(
      within(secondDialog).getByRole('button', { name: 'Choose folder' }).textContent,
    ).toBe('notes');
    cancelOpenDialog();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('queues dropped imports before a conflicting asset, one dialog at a time', async () => {
    enableDocumentImport();
    renderEditor({ files: [indexQmd, otherQmd], route: fileRoute('index.qmd') });

    dropFilesOnTree([
      new File(['first'], 'first.docx'),
      new File(['second'], 'second.docx'),
      new File(['conflict'], 'index.qmd'),
    ]);

    expect(await screen.findByRole('dialog', { name: 'Import first.docx' })).toBeTruthy();
    cancelOpenDialog();
    expect(await screen.findByRole('dialog', { name: 'Import second.docx' })).toBeTruthy();
    cancelOpenDialog();
    expect(await screen.findByRole('dialog', { name: 'Add index.qmd' })).toBeTruthy();
    cancelOpenDialog();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('routes a window drop into the import queue beside the current file', async () => {
    enableDocumentImport();
    renderEditor({ files: [nestedQmd], route: fileRoute(nestedQmd.path) });

    act(() => {
      h.windowDrop!(droppedEntries(new File(['doc'], 'report.docx')));
    });

    const dialog = await screen.findByRole('dialog', { name: 'Import report.docx' });
    expect(within(dialog).getByRole('button', { name: 'Choose folder' }).textContent).toBe('notes');
  });
});

describe('Editor file creation and renaming', () => {
  function createFileNamed(name: string) {
    fireEvent.click(screen.getByRole('button', { name: 'New file' }));
    const dialog = screen.getByRole('dialog', { name: 'New file' });
    fireEvent.change(within(dialog).getByLabelText('Filename:'), { target: { value: name } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create' }));
  }

  function renameCurrentFile(name: string) {
    fireEvent.contextMenu(screen.getByRole('treeitem', { name: /index.qmd/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    const input = screen.getByDisplayValue('index.qmd');
    fireEvent.change(input, { target: { value: name } });
    fireEvent.keyDown(input, { key: 'Enter' });
  }

  it('creates a text file beside the current file and opens it without navigating the route', async () => {
    const { props } = renderEditor({ files: [nestedQmd], route: fileRoute(nestedQmd.path) });

    createFileNamed('draft');

    await waitFor(() => {
      expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-notes/draft.qmd');
    });
    expect(h.createFile).toHaveBeenCalledExactlyOnceWith('notes/draft.qmd', '');
    expect(h.currentFile).toEqual({ path: 'notes/draft.qmd', docId: '' });
    expect(props.onNavigateToFile).not.toHaveBeenCalled();
  });

  it('keeps the current file open and shows a create failure in its dialog', async () => {
    h.createFile.mockRejectedValue(new Error('create failed'));
    renderEditor({ files: [nestedQmd], route: fileRoute(nestedQmd.path) });

    createFileNamed('draft');

    const dialog = await screen.findByRole('dialog', { name: 'New file' });
    expect(await within(dialog).findByText('create failed')).toHaveClass('qh-error', 'inline');
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-notes/index.qmd');
  });

  it('renames the current file in place without navigating the route', () => {
    const { props } = renderEditor({ route: fileRoute(indexQmd.path) });

    renameCurrentFile('renamed.qmd');

    expect(h.renameFile).toHaveBeenCalledExactlyOnceWith('index.qmd', 'renamed.qmd');
    expect(h.currentFile).toEqual({ ...indexQmd, path: 'renamed.qmd' });
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-renamed.qmd');
    expect(props.onNavigateToFile).not.toHaveBeenCalled();
  });

  it('keeps the current path and reports a rename failure in a persistent notification', () => {
    h.renameFile.mockImplementation(() => { throw new Error('rename failed'); });
    const nativeAlert = vi.spyOn(window, 'alert').mockImplementation(() => { throw new Error('native alert'); });
    renderEditor({ route: fileRoute(indexQmd.path) });

    renameCurrentFile('renamed.qmd');

    expect(screen.getByRole('alert')).toHaveTextContent('Failed to rename file: rename failed');
    expect(nativeAlert).not.toHaveBeenCalled();
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-index.qmd');
    nativeAlert.mockRestore();
  });
});

describe('Editor folder moves', () => {
  function dropFolderOn(folder: string, target: Element) {
    fireEvent.drop(target, {
      dataTransfer: {
        files: [],
        items: [],
        types: ['application/x-hub-folder'],
        getData: (type: string) => type === 'application/x-hub-folder' ? folder : '',
      },
    });
  }

  it('renames folder contents, moves explicit folder markers, and keeps the current file open', () => {
    const { props } = renderEditor({
      files: [nestedQmd],
      folders: ['archive', 'notes/empty'],
      route: fileRoute(nestedQmd.path),
    });

    dropFolderOn('notes', screen.getByRole('treeitem', { name: /archive/ }));

    expect(h.renameFile).toHaveBeenCalledExactlyOnceWith('notes/index.qmd', 'archive/notes/index.qmd');
    expect(h.createFolder.mock.calls).toEqual([
      ['archive/notes'],
      ['archive/notes/empty'],
    ]);
    expect(h.deleteFolder.mock.calls).toEqual([
      ['notes'],
      ['notes/empty'],
    ]);
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-archive/notes/index.qmd');
    expect(props.onNavigateToFile).not.toHaveBeenCalled();
  });

  it('reports a destination conflict without moving files or folder markers', () => {
    const archivedIndex: FileEntry = { path: 'archive/notes/index.qmd', docId: 'doc-archived' };
    const nativeAlert = vi.spyOn(window, 'alert').mockImplementation(() => { throw new Error('native alert'); });
    renderEditor({
      files: [nestedQmd, archivedIndex],
      folders: ['archive', 'archive/notes', 'notes/empty'],
      route: fileRoute(nestedQmd.path),
    });

    dropFolderOn('notes', screen.getByRole('treeitem', { name: /archive/ }));

    expect(screen.getByRole('alert')).toHaveTextContent(
      "Can't move folder: files already exist at archive/notes/…",
    );
    expect(nativeAlert).not.toHaveBeenCalled();
    expect(h.renameFile).not.toHaveBeenCalled();
    expect(h.createFolder).not.toHaveBeenCalled();
    expect(h.deleteFolder).not.toHaveBeenCalled();
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-notes/index.qmd');
    nativeAlert.mockRestore();
  });
});

describe('Editor asset uploads and editor drops', () => {
  function uploadThroughDialog(file: File) {
    fireEvent.click(screen.getByRole('button', { name: 'Add asset' }));
    const dialog = screen.getByRole('dialog', { name: 'Add asset to project' });
    fireEvent.change(dialog.querySelector('input[type="file"]')!, { target: { files: [file] } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Upload' }));
  }

  it('uploads a binary asset beside the current file without opening it', async () => {
    renderEditor({ files: [nestedQmd], route: fileRoute(nestedQmd.path) });
    const file = new File([new Uint8Array([1, 2, 3])], 'diagram.png', { type: 'image/png' });

    uploadThroughDialog(file);

    await waitFor(() => {
      expect(h.createBinaryFile).toHaveBeenCalledExactlyOnceWith(
        'notes/diagram.png',
        new Uint8Array([1, 2, 3]),
        'image/png',
      );
    });
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-notes/index.qmd');
  });

  it('shows an upload failure and keeps the asset dialog open', async () => {
    h.createBinaryFile.mockRejectedValue(new Error('upload failed'));
    renderEditor({ files: [nestedQmd], route: fileRoute(nestedQmd.path) });

    uploadThroughDialog(new File(['image'], 'diagram.png', { type: 'image/png' }));

    const dialog = await screen.findByRole('dialog', { name: 'Add asset to project' });
    expect(await within(dialog).findByText('upload failed')).toHaveClass('qh-error', 'inline');
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-notes/index.qmd');
  });

  it('inserts a relative image link for an internal editor drop', () => {
    renderEditor({ files: [nestedQmd, imageFile], route: fileRoute(nestedQmd.path) });

    fireEvent.drop(h.editorDomNode!, {
      clientX: 40,
      clientY: 60,
      dataTransfer: {
        files: [],
        items: [],
        types: ['application/x-hub-file'],
        getData: (type: string) => type === 'application/x-hub-file'
          ? JSON.stringify({ path: imageFile.path, type: 'image' })
          : '',
      },
    });

    expect(h.executeEdits).toHaveBeenCalledExactlyOnceWith('file-drop', [{
      range: {
        startLineNumber: 3,
        startColumn: 7,
        endLineNumber: 3,
        endColumn: 7,
      },
      text: '![](../diagram.png)',
      forceMoveMarkers: true,
    }]);
    expect(h.createBinaryFile).not.toHaveBeenCalled();
  });

  it('uploads an external editor image drop and inserts the final returned path', async () => {
    h.createBinaryFile.mockResolvedValueOnce({ path: 'notes/diagram-final.png' });
    renderEditor({ files: [nestedQmd], route: fileRoute(nestedQmd.path) });
    const file = new File(['image'], 'diagram.png', { type: 'image/png' });

    fireEvent.drop(h.editorDomNode!, {
      clientX: 40,
      clientY: 60,
      dataTransfer: { files: [file], items: [], types: ['Files'], getData: () => '' },
    });

    await waitFor(() => expect(h.createBinaryFile).toHaveBeenCalledWith(
      'notes/diagram.png',
      expect.any(Uint8Array),
      'image/png',
    ));
    await waitFor(() => expect(h.executeEdits).toHaveBeenCalledExactlyOnceWith('image-drop', [{
      range: {
        startLineNumber: 3,
        startColumn: 7,
        endLineNumber: 3,
        endColumn: 7,
      },
      text: '![](diagram-final.png)',
      forceMoveMarkers: true,
    }]));
  });

  it('uploads valid window drops beside the current file and aggregates skipped files', async () => {
    enableDocumentImport();
    renderEditor({ files: [nestedQmd], route: fileRoute(nestedQmd.path) });
    const oversized = new File(['image'], 'oversized.png', { type: 'image/png' });
    Object.defineProperty(oversized, 'size', { value: 11 * 1024 * 1024 });

    act(() => {
      h.windowDrop!(droppedEntries(
        new File(['image'], 'diagram.png', { type: 'image/png' }),
        oversized,
      ));
    });

    await waitFor(() => expect(h.createBinaryFile).toHaveBeenCalledWith(
      'notes/diagram.png',
      expect.any(Uint8Array),
      'image/png',
    ));
    expect(screen.getByRole('alert')).toHaveTextContent('Skipped 1 dropped file: oversized.png:');
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});

// ---- no file selected ------------------------------------------------------

describe('Editor with no file selected (GH #957)', () => {
  it('shows an empty state instead of an editable buffer and the preview', () => {
    renderEditor({ files: [] });

    expect(screen.queryByTestId('monaco-editor')).toBeNull();
    expect(screen.queryByTestId('preview-router')).toBeNull();
    expect(screen.getByText(/This project has no files yet/)).toBeTruthy();
  });

  it('opens the new-file dialog from the empty state', () => {
    renderEditor({ files: [] });

    // Scoped: the Files panel has its own "New file" button.
    const emptyState = screen.getByTestId('no-file-empty-state');
    expect(screen.queryByRole('dialog')).toBeNull();
    fireEvent.click(within(emptyState).getByRole('button', { name: 'New file' }));
    expect(screen.getByRole('dialog')).toBeTruthy();
  });

  it('replaces the empty state with the editor once a file exists', () => {
    const { rerenderWith } = renderEditor({ files: [] });

    rerenderWith({ files: [indexQmd] });
    expect(screen.queryByText(/This project has no files yet/)).toBeNull();
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-index.qmd');
    expect(screen.getByTestId('preview-router')).toBeTruthy();
  });
});

// ---- image and plain-text documents ----------------------------------------

describe('Editor non-preview document layouts', () => {
  it('shows image bytes in the viewer, re-reads them by version, and unmounts text panes', () => {
    h.getBinaryFileContent.mockReturnValue({
      content: new Uint8Array([1, 2, 3]),
      mimeType: 'image/png',
    });
    const { rerenderWith } = renderEditor({
      files: [imageFile],
      binaryFileVersions: new Map([[imageFile.path, 1]]),
    });

    expect(screen.getByTestId('image-viewer')).toBeTruthy();
    expect(screen.getByRole('img', { name: imageFile.path }).getAttribute('src')).toBe(
      'data:image/png;base64,AQID',
    );
    expect(screen.getByText('3 B')).toBeTruthy();
    expect(screen.queryByTestId('monaco-editor')).toBeNull();
    expect(screen.queryByTestId('preview-router')).toBeNull();
    expect(screen.queryByRole('separator')).toBeNull();
    expect(h.currentFile).toBeNull();
    expect(screen.getByRole('button', { name: 'Split view' }).getAttribute('disabled')).not.toBeNull();
    expect(screen.getByRole('button', { name: 'Hide comments' }).getAttribute('disabled')).not.toBeNull();

    rerenderWith({ binaryFileVersions: new Map([[imageFile.path, 2]]) });
    expect(h.getBinaryFileContent).toHaveBeenCalledTimes(2);
    expect(h.getBinaryFileContent).toHaveBeenLastCalledWith(imageFile.path);
  });

  it('keeps a plain-text file in a single editor pane with preview controls disabled', () => {
    renderEditor({ files: [plainText] });

    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-notes.txt');
    expect(screen.queryByTestId('preview-router')).toBeNull();
    expect(screen.queryByRole('separator')).toBeNull();
    expect(document.querySelectorAll('.editor-pane')).toHaveLength(1);
    expect(document.querySelector('.preview-pane')).toBeNull();
    expect(screen.getByRole('button', { name: 'Split view' }).getAttribute('disabled')).not.toBeNull();
    expect(screen.getByRole('button', { name: 'Hide comments' }).getAttribute('disabled')).not.toBeNull();
    expect(screen.getByRole('button', { name: 'Editing unavailable for this format' }).getAttribute('disabled')).not.toBeNull();
    expect(screen.queryByRole('button', { name: /Authors overlay/ })).toBeNull();
  });

  it('keeps Split selected at both keyboard limits and recenters on repeated Split clicks', () => {
    renderEditor();
    const separator = screen.getByRole('separator', { name: 'Resize editor and preview panes' });
    const split = screen.getByRole('button', { name: 'Split view' });

    fireEvent.keyDown(separator, { key: 'End' });
    expect(separator).toHaveAttribute('aria-valuenow', '85');
    expect(split).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(split);
    expect(separator).toHaveAttribute('aria-valuenow', '50');

    fireEvent.keyDown(separator, { key: 'Home' });
    expect(separator).toHaveAttribute('aria-valuenow', '15');
    expect(split).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(split);
    fireEvent.click(split);
    expect(separator).toHaveAttribute('aria-valuenow', '50');
    expect(split).toHaveAttribute('aria-pressed', 'true');
  });

  it('hides panes semantically without moving the divider or remounting either subtree', () => {
    renderEditor();
    const separator = screen.getByRole('separator', { name: 'Resize editor and preview panes' });
    const editor = screen.getByTestId('monaco-editor');
    const preview = screen.getByTestId('preview-router');
    fireEvent.keyDown(separator, { key: 'End' });

    fireEvent.click(screen.getByRole('button', { name: 'Markup view' }));
    expect(document.querySelector('.split-frame')).toHaveClass('split-frame--markup');
    expect(screen.getByRole('button', { name: 'Markup view' })).toHaveAttribute('aria-pressed', 'true');
    expect(separator).toHaveAttribute('aria-valuenow', '85');
    expect((document.querySelector('.editor-pane') as HTMLElement).style.flex).toBe('0.85 1 0%');

    fireEvent.click(screen.getByRole('button', { name: 'Preview view' }));
    expect(document.querySelector('.split-frame')).toHaveClass('split-frame--preview');
    expect(screen.getByRole('button', { name: 'Preview view' })).toHaveAttribute('aria-pressed', 'true');
    expect(separator).toHaveAttribute('aria-valuenow', '85');
    expect((document.querySelector('.editor-pane') as HTMLElement).style.flex).toBe('0.85 1 0%');
    expect(screen.getByTestId('monaco-editor')).toBe(editor);
    expect(screen.getByTestId('preview-router')).toBe(preview);
    expect(h.monacoMounts).toBe(1);
    expect(h.previewMounts).toBe(1);

    fireEvent.click(screen.getByRole('button', { name: 'Split view' }));
    expect(document.querySelector('.split-frame')).not.toHaveClass('split-frame--markup', 'split-frame--preview');
    expect(separator).toHaveAttribute('aria-valuenow', '50');
  });

  it('preserves the semantic mode and split fraction through empty, image, plain-text, and source layouts', async () => {
    h.getBinaryFileContent.mockReturnValue({
      content: new Uint8Array([1, 2, 3]),
      mimeType: 'image/png',
    });
    const { rerenderWith } = renderEditor({ files: [indexQmd] });
    const previewMode = () => screen.getByRole('button', { name: 'Preview view' });
    const expectPreviewMode = () => {
      expect(previewMode()).toHaveAttribute('aria-pressed', 'true');
    };

    fireEvent.keyDown(screen.getByRole('separator', { name: 'Resize editor and preview panes' }), { key: 'End' });
    fireEvent.click(previewMode());
    expectPreviewMode();
    expect(document.querySelector('.split-frame')).toHaveClass('split-frame--preview');
    expect((document.querySelector('.editor-pane') as HTMLElement).style.flex).toBe('0.85 1 0%');
    expect((document.querySelector('.preview-pane') as HTMLElement).style.flex).toBe('0.15000000000000002 1 0%');

    const confirmation = vi.spyOn(window, 'confirm').mockReturnValue(true);
    fireEvent.contextMenu(screen.getByRole('treeitem', { name: /index.qmd/ }));
    rerenderWith({ files: [] });
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete' }));
    confirmation.mockRestore();

    expect(screen.getByTestId('no-file-empty-state')).toBeTruthy();
    expect(screen.queryByRole('separator')).toBeNull();
    expectPreviewMode();
    expect(previewMode()).toBeDisabled();

    rerenderWith({ files: [imageFile, plainText] });
    expect(screen.getByTestId('image-viewer')).toBeTruthy();
    expect(screen.queryByRole('separator')).toBeNull();
    expectPreviewMode();
    expect(previewMode()).toBeDisabled();

    fireEvent.click(screen.getByRole('treeitem', { name: /notes.txt/ }));
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-notes.txt');
    expect(screen.queryByTestId('preview-router')).toBeNull();
    expect(screen.queryByRole('separator')).toBeNull();
    expect(document.querySelector('.split-frame')).not.toHaveClass('split-frame--preview');
    expectPreviewMode();
    expect(previewMode()).toBeDisabled();

    rerenderWith({ files: [imageFile, plainText, indexQmd] });
    fireEvent.click(screen.getByRole('treeitem', { name: /index.qmd/ }));
    expect(screen.getByTestId('preview-router')).toBeTruthy();
    expect(screen.getByRole('separator')).toBeTruthy();
    expectPreviewMode();
    expect(document.querySelector('.split-frame')).toHaveClass('split-frame--preview');
    expect(screen.getByRole('separator')).toHaveAttribute('aria-valuenow', '85');
  });
});

describe('Editor fullscreen preview', () => {
  it('unmounts and remounts the editor and header without remounting the preview', () => {
    renderEditor();
    const preview = screen.getByTestId('preview-router');
    expect(document.querySelector('.header-wrapper')).not.toBeNull();
    expect(h.monacoMounts).toBe(1);
    expect(h.previewMounts).toBe(1);

    fireEvent.click(screen.getByRole('button', { name: 'Fullscreen preview' }));

    expect(screen.queryByTestId('monaco-editor')).toBeNull();
    expect(document.querySelector('.editor-pane')).toBeNull();
    expect(document.querySelector('.header-wrapper')).toBeNull();
    expect(screen.getByTestId('preview-router')).toBe(preview);
    expect(h.monacoMounts).toBe(1);
    expect(h.previewMounts).toBe(1);

    fireEvent.click(screen.getByRole('button', { name: 'Exit fullscreen preview' }));

    expect(screen.getByTestId('monaco-editor')).toBeTruthy();
    expect(document.querySelector('.editor-pane')).not.toBeNull();
    expect(document.querySelector('.header-wrapper')).not.toBeNull();
    expect(screen.getByTestId('preview-router')).toBe(preview);
    expect(h.monacoMounts).toBe(2);
    expect(h.previewMounts).toBe(1);
  });

  it('focuses a framed preview on entry and restores the header button on exit', () => {
    renderEditor();
    const frame = document.createElement('iframe');
    screen.getByTestId('preview-router').appendChild(frame);
    const focusPreview = vi.fn(() => {
      frame.focus();
      return document.activeElement === frame;
    });
    act(() => {
      (h.previewPropsRef.current as {
        onRegisterFocus: (fn: () => boolean) => void;
      }).onRegisterFocus(focusPreview);
    });
    const enter = screen.getByRole('button', { name: 'Fullscreen preview' });
    enter.focus();

    fireEvent.click(enter);

    expect(focusPreview).toHaveBeenCalledOnce();
    expect(document.activeElement).toBe(frame);
    fireEvent.click(screen.getByRole('button', { name: 'Exit fullscreen preview' }));

    const remountedEnter = screen.getByRole('button', { name: 'Fullscreen preview' });
    expect(remountedEnter).not.toBe(enter);
    expect(document.activeElement).toBe(remountedEnter);
  });

  it('focuses the exit button for an unframed preview', () => {
    renderEditor();
    const focusPreview = vi.fn(() => false);
    act(() => {
      (h.previewPropsRef.current as {
        onRegisterFocus: (fn: () => boolean) => void;
      }).onRegisterFocus(focusPreview);
    });

    fireEvent.click(screen.getByRole('button', { name: 'Fullscreen preview' }));

    expect(focusPreview).toHaveBeenCalledOnce();
    expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Exit fullscreen preview' }));
  });
});

// ---- share links -------------------------------------------------------------

describe('Editor file sidebar "Copy share link"', () => {
  let writeText: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });
  });

  async function copyLinkFor(path: string): Promise<string> {
    fireEvent.contextMenu(screen.getByRole('treeitem', { name: new RegExp(path) }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Copy share link' }));
    await waitFor(() => expect(writeText).toHaveBeenCalled());
    return writeText.mock.calls[0][0] as string;
  }

  it('copies a #/share/ URL for the clicked file, not the browser-local #/p/ URL', async () => {
    renderEditor({ files: [indexQmd, otherQmd], userName: 'Ada Lovelace' });

    const copied = await copyLinkFor('other.qmd');

    expect(copied).toContain('#/share/idx1?');
    expect(copied).not.toContain('#/p/');
    const params = new URLSearchParams(copied.split('?')[1]);
    expect(params.get('server')).toBe('wss://sync.example.com');
    expect(params.get('file')).toBe('other.qmd');
    expect(params.get('name')).toBe('Test project');
    expect(params.get('from')).toBe('Ada Lovelace');
  });

  it('matches the "Share this project" URL when the clicked file is the current one', async () => {
    renderEditor({ files: [indexQmd, otherQmd], userName: 'Ada Lovelace' });

    const copied = await copyLinkFor('index.qmd');

    fireEvent.click(screen.getByRole('button', { name: 'Share this project' }));
    expect(screen.getByRole<HTMLInputElement>('textbox').value).toBe(copied);
  });
});

// ---- 2. diagnostics ----------------------------------------------------------

describe('Editor diagnostics', () => {
  it('keeps hidden-preview diagnostics flowing to Monaco markers and the banner in Markup mode', async () => {
    renderEditor();
    const preview = screen.getByTestId('preview-router');
    fireEvent.click(screen.getByRole('button', { name: 'Markup view' }));
    expect(document.querySelector('.split-frame')).toHaveClass('split-frame--markup');
    expect(screen.getByTestId('preview-router')).toBe(preview);
    expect(h.previewMounts).toBe(1);
    await waitFor(() => expect(h.previewPropsRef.current).toBeTruthy());

    const unlocated = makeDiagnostic({ title: 'Render failed globally', problem: 'boom' });
    const located = makeDiagnostic({
      title: 'Located problem',
      kind: 'warning',
      start_line: 3,
      start_column: 5,
    });

    act(() => {
      (h.previewPropsRef.current as { onDiagnosticsChange: (d: Diagnostic[]) => void })
        .onDiagnosticsChange([unlocated, located]);
    });

    // The unlocated diagnostic appears in the banner...
    expect(screen.getByText('Render failed globally')).toBeDefined();
    // ...and only the located one becomes a Monaco marker.
    const markersCalls = h.setModelMarkers.mock.calls;
    expect(markersCalls.length).toBeGreaterThan(0);
    const markers = markersCalls[markersCalls.length - 1][2] as Array<{
      startLineNumber: number;
      startColumn: number;
      message: string;
    }>;
    expect(markers).toHaveLength(1);
    expect(markers[0].startLineNumber).toBe(3);
    expect(markers[0].startColumn).toBe(5);
    expect(markers[0].message).toContain('Located problem');

    // Clearing diagnostics clears both the banner and the markers.
    act(() => {
      (h.previewPropsRef.current as { onDiagnosticsChange: (d: Diagnostic[]) => void })
        .onDiagnosticsChange([]);
    });
    expect(screen.queryByText('Render failed globally')).toBeNull();
    const cleared = h.setModelMarkers.mock.calls.at(-1)![2] as unknown[];
    expect(cleared).toHaveLength(0);
  });
});

// ---- 3. compare-with-main reset ----------------------------------------------

describe('Editor compare-with-main', () => {
  function setupBranches() {
    h.prefs.documentBranches = true;
    h.branches.branches = [{ id: 'b1', name: 'b1', createdAt: 0 }];
    h.branches.activeBranchId = 'b1';
  }

  async function enterCompareMode() {
    fireEvent.click(await screen.findByRole('button', { name: /compare with main/i }));
    expect(screen.getByTestId('diff-editor')).toBeDefined();
    expect(screen.queryByTestId('monaco-editor')).toBeNull();
  }

  it('leaves compare mode when switching files', async () => {
    setupBranches();
    const { rerenderWith } = renderEditor({ files: [indexQmd, otherQmd] });
    await enterCompareMode();

    // Browser back/forward navigation switches the file through the route.
    rerenderWith({ route: { type: 'file', projectId: 'p1', filePath: 'other.qmd' } as Route });

    await waitFor(() => expect(screen.queryByTestId('diff-editor')).toBeNull());
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-other.qmd');
  });

  it('leaves compare mode when the active branch changes', async () => {
    setupBranches();
    const { rerenderWith } = renderEditor();
    await enterCompareMode();

    // Merging or deleting the branch resets the active branch to main.
    h.branches.activeBranchId = null;
    rerenderWith({}); // force a render with the new branch state

    await waitFor(() => expect(screen.queryByTestId('diff-editor')).toBeNull());
    expect(screen.getByTestId('monaco-editor')).toBeDefined();
  });
});

// ---- document/preview coordination ------------------------------------------

describe('Editor comments and attribution', () => {
  it('maps preview comments to the badge and forwards the selected display mode', () => {
    renderEditor();
    const comments: RenderComment[] = [
      { text: 'First comment' },
      { text: 'Second comment', author: 'Ada' },
    ];

    act(() => {
      (h.previewPropsRef.current as { onCommentsChange: (comments: RenderComment[]) => void })
        .onCommentsChange(comments);
    });

    expect(screen.getByLabelText('2 outstanding comments').textContent).toBe('2');
    fireEvent.click(screen.getByRole('button', { name: 'Expand comments' }));
    expect(h.previewPropsRef.current?.commentsMode).toBe('expand');
    fireEvent.click(screen.getByRole('button', { name: 'Hide comments' }));
    expect(h.previewPropsRef.current?.commentsMode).toBe('hide');
    fireEvent.click(screen.getByRole('button', { name: 'Show comments' }));
    expect(h.previewPropsRef.current?.commentsMode).toBe('show');

    act(() => {
      (h.previewPropsRef.current as { onCommentsChange: (comments: RenderComment[]) => void })
        .onCommentsChange([]);
    });
    expect(screen.queryByLabelText(/outstanding comment/)).toBeNull();
  });

  it('enables attribution for a React preview and wires toggle, identities, and generating state', () => {
    const identities = { actor1: { name: 'Ada Lovelace', color: '#123456' } };
    renderEditor({ identities });
    fireEvent.click(screen.getByRole('button', { name: 'Markup view' }));

    expect(screen.queryByRole('button', { name: /Authors overlay/ })).toBeNull();
    act(() => {
      (h.previewPropsRef.current as { onFormatChange: (format: string) => void })
        .onFormatChange('q2-preview');
    });

    const authors = screen.getByRole('button', { name: 'Authors overlay off' });
    fireEvent.click(authors);
    expect(h.previewPropsRef.current?.attributionOn).toBe(true);
    expect(h.previewPropsRef.current?.identities).toBe(identities);
    expect(screen.getByRole('button', { name: 'Authors overlay on' }).getAttribute('aria-pressed')).toBe('true');

    act(() => {
      (h.previewPropsRef.current as { onAttributionGeneratingChange: (generating: boolean) => void })
        .onAttributionGeneratingChange(true);
    });
    const generating = screen.getByRole('button', { name: 'Authors overlay on' });
    expect(generating.getAttribute('aria-busy')).toBe('true');
    expect(generating.className).toContain('replay-drawer__attribution--generating');

    act(() => {
      (h.previewPropsRef.current as { onAttributionGeneratingChange: (generating: boolean) => void })
        .onAttributionGeneratingChange(false);
    });
    expect(screen.getByRole('button', { name: 'Authors overlay on' }).getAttribute('aria-busy')).toBeNull();
  });
});

describe('Editor slides and thumbnails', () => {
  it('feeds AST, readiness, format, and content versions to thumbnails shown in the outline', () => {
    const range = {
      start: { line: 5, character: 0 },
      end: { line: 5, character: 7 },
    };
    h.symbols = [{
      name: 'Results',
      kind: 'string',
      range,
      selectionRange: range,
      children: [],
    }];
    h.thumbnails = new Map([[5, 'data:image/png;base64,slide']]);
    renderEditor();
    fireEvent.click(screen.getByRole('button', { name: 'Markup view' }));

    expect(screen.queryByRole('img', { name: 'Thumbnail for Results' })).toBeNull();
    act(() => {
      const props = h.previewPropsRef.current as {
        onWasmStatusChange: (status: 'ready', error: null) => void;
        onFormatChange: (format: string) => void;
        onAstChange: (ast: string) => void;
      };
      props.onWasmStatusChange('ready', null);
      props.onFormatChange('revealjs');
      props.onAstChange('deck-json');
    });

    expect(h.thumbnailOptions).toMatchObject({
      astJson: 'deck-json',
      currentFilePath: 'index.qmd',
      previewReady: true,
      contentVersion: 1,
      enabled: true,
    });
    expect(h.cursorAst).toBe('deck-json');
    expect(screen.getByRole('img', { name: 'Thumbnail for Results' }).getAttribute('src')).toBe(
      'data:image/png;base64,slide',
    );

    act(() => {
      (h.previewPropsRef.current as { onAstChange: (ast: string) => void })
        .onAstChange('updated-deck-json');
    });
    expect(h.thumbnailOptions).toMatchObject({
      astJson: 'updated-deck-json',
      contentVersion: 2,
      enabled: true,
    });
  });

  it('maps Monaco cursor lines and manual preview navigation to the current slide', () => {
    h.slideForLine = vi.fn((line: number) => line === 7 ? 4 : null);
    renderEditor();

    act(() => {
      (h.previewPropsRef.current as { onAstChange: (ast: string) => void })
        .onAstChange('deck-json');
    });
    expect(h.cursorAst).toBe('deck-json');

    act(() => {
      h.cursorPositionListener!({ position: { lineNumber: 8 } });
    });
    expect(h.slideForLine).toHaveBeenCalledWith(7);
    expect(h.previewPropsRef.current?.currentSlideIndex).toBe(4);

    act(() => {
      (h.previewPropsRef.current as { onSlideChange: (index: number) => void }).onSlideChange(2);
    });
    expect(h.previewPropsRef.current?.currentSlideIndex).toBe(2);
  });
});

describe('Editor branch preview and compare wiring', () => {
  it('binds the active branch to sync and attribution and compares its content with main', async () => {
    h.prefs.documentBranches = true;
    h.branches.branches = [{ id: 'b1', name: 'draft', createdAt: 0 }];
    h.branches.activeBranchId = 'b1';
    renderEditor();

    expect(h.syncArgs?.activeBranchId).toBe('b1');
    expect(h.presenceEnabled).toBe(false);
    expect(h.previewPropsRef.current?.attributionBranchId).toBe('b1');

    fireEvent.click(await screen.findByRole('button', { name: /compare with main/i }));

    expect(screen.getByTestId('diff-editor')).toBeTruthy();
    expect(screen.queryByTestId('monaco-editor')).toBeNull();
    expect(h.diffProps.current).toMatchObject({
      original: 'main-branch-content',
      modified: 'content-for-index.qmd',
      language: 'qmd',
      options: { readOnly: true, renderSideBySide: true },
    });
  });
});

describe('Editor preview content rewriting', () => {
  it('forwards a preview AST rewrite through the mounted document editor handle', () => {
    renderEditor();

    act(() => {
      (h.previewPropsRef.current as { onContentRewrite: (content: string) => void })
        .onContentRewrite('# Rewritten from preview');
    });

    expect(h.rewriteContent).toHaveBeenCalledExactlyOnceWith('# Rewritten from preview');
  });
});

describe('Editor replay document and preview restoration', () => {
  it('applies replay steps to Monaco and VFS, scrolls through registered callbacks, and restores live VFS on exit', async () => {
    h.wasmReady = true;
    const fileContents = new Map([[indexQmd.path, 'live-content']]);
    const { rerenderWith } = renderEditor({ fileContents });
    const replayScroll = vi.fn();
    const setScrollRatio = vi.fn();
    act(() => {
      const props = h.previewPropsRef.current as {
        onRegisterReplayScroll: (fn: (line: number) => void) => void;
        onRegisterSetScrollRatio: (fn: (ratio: number) => void) => void;
      };
      props.onRegisterReplayScroll(replayScroll);
      props.onRegisterSetScrollRatio(setScrollRatio);
    });

    h.replayActive = true;
    h.replayContent = 'first\nold\nlast';
    h.replayIndex = 1;
    h.replayHeads = ['head-1'];
    rerenderWith({});

    expect(h.modelSetValue).toHaveBeenCalledExactlyOnceWith('first\nold\nlast');
    expect(h.modelApplyEdits).not.toHaveBeenCalled();
    expect(h.updateOptions).toHaveBeenLastCalledWith({ readOnly: true, domReadOnly: true });
    expect(h.previewPropsRef.current?.content).toBe('first\nold\nlast');
    expect(h.previewPropsRef.current?.attributionHeads).toEqual(['head-1']);
    expect(h.vfsAddFile).toHaveBeenLastCalledWith(indexQmd.path, 'first\nold\nlast');
    expect(replayScroll).toHaveBeenLastCalledWith(1);

    h.replayContent = 'first\nnew\nlast';
    h.replayIndex = 2;
    h.replayHeads = ['head-2'];
    rerenderWith({});

    expect(h.modelSetValue).toHaveBeenCalledTimes(1);
    expect(h.modelApplyEdits).toHaveBeenCalledTimes(1);
    expect(h.revealLineInCenter).toHaveBeenLastCalledWith(2);
    expect(h.previewPropsRef.current?.content).toBe('first\nnew\nlast');
    expect(h.previewPropsRef.current?.attributionHeads).toEqual(['head-2']);
    expect(h.vfsAddFile).toHaveBeenLastCalledWith(indexQmd.path, 'first\nnew\nlast');
    expect(replayScroll).toHaveBeenLastCalledWith(2);
    await waitFor(() => expect(setScrollRatio).toHaveBeenCalledWith(0.5));

    h.automergeContent = 'live-content';
    fireEvent.click(screen.getByRole('button', { name: 'Close replay' }));
    rerenderWith({});

    expect(h.vfsAddFile).toHaveBeenLastCalledWith(indexQmd.path, 'live-content');
    expect(h.syncArgs?.replayIsActive).toBe(false);
    expect(h.updateOptions).toHaveBeenLastCalledWith({ readOnly: false, domReadOnly: false });
    expect(h.previewPropsRef.current?.content).toBe('content-for-index.qmd');
    expect(h.previewPropsRef.current?.attributionHeads).toBeNull();
  });
});

describe('Editor split layout with retired view-mode storage', () => {
  it.each(['markup', 'preview'])('ignores a stale %s value without rewriting storage', (viewMode) => {
    localStorage.setItem('qh-view-mode', viewMode);
    renderEditor();

    expect(document.querySelector('.editor-main')!.classList.contains(`view-mode-${viewMode}`)).toBe(false);
    expect((document.querySelector('.editor-pane') as HTMLElement).style.flex).toBe('0.5 1 0%');
    expect((document.querySelector('.preview-pane') as HTMLElement).style.flex).toBe('0.5 1 0%');
    expect(screen.getByTestId('monaco-editor')).toBeTruthy();
    expect(screen.getByTestId('preview-router')).toBeTruthy();
    expect(screen.getByRole('separator')).toBeTruthy();
    expect(document.querySelector('.markdown-summary')).toBeNull();
    expect(localStorage.getItem('qh-view-mode')).toBe(viewMode);
  });
});

describe('Editor project chrome composition', () => {
  it('keeps project navigation, independent sidebar sections, and share chrome in the project column', () => {
    const onDisconnect = vi.fn();
    renderEditor({ onDisconnect });

    expect(screen.getByRole('button', { name: /FILES/ })).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByRole('button', { name: /OUTLINE/ })).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByRole('button', { name: /PROJECT/ })).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByRole('button', { name: 'Export ZIP' })).toBeNull();
    expect(document.querySelectorAll('.project-column .sync-status-badge')).toHaveLength(1);

    fireEvent.click(screen.getByRole('button', { name: /PROJECT/ }));
    expect(screen.getByRole('button', { name: 'Export ZIP' })).toBeTruthy();
    expect(screen.getByRole('tree')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /PROJECT/ }));
    expect(screen.queryByRole('button', { name: 'Export ZIP' })).toBeNull();
    expect(screen.getByRole('tree')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Switch project' }));
    expect(onDisconnect).toHaveBeenCalledOnce();

    fireEvent.click(screen.getByRole('button', { name: 'Share this project' }));
    expect(screen.getByRole<HTMLInputElement>('textbox').value).toContain('#/share/idx1?');
  });

  it('disables sidebar disclosures during replay without unmounting the history chrome', () => {
    h.replayActive = true;
    renderEditor();

    expect(document.querySelector('.sidebar-sections')).toHaveClass('sidebar-sections--disabled');
    expect(screen.getByText('REPLAY MODE')).toBeTruthy();
    expect(document.querySelector('.document-bottom-bar')).not.toBeNull();
  });

  it('shows preview-embed session chrome in the hub and suppresses it in fullscreen', () => {
    renderEditor({
      sessionEphemeral: true,
      banner: <div>Invite welcome</div>,
    });

    expect(screen.getByText(/Ephemeral session/)).toBeTruthy();
    expect(screen.getByText('Invite welcome')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Fullscreen preview' }));

    expect(screen.queryByText(/Ephemeral session/)).toBeNull();
    expect(screen.queryByText('Invite welcome')).toBeNull();
    expect(document.querySelector('.header-wrapper')).toBeNull();
    expect(screen.getByTestId('preview-router')).toBeTruthy();
  });

  it.each(['authenticated hub', 'auth-disabled hub'])('retains hub capabilities in the %s', () => {
    renderEditor();

    expect(screen.getByRole('button', { name: 'Share this project' })).toBeTruthy();
    expect(document.querySelectorAll('.sync-status-badge')).toHaveLength(2);
    expect(h.presenceEnabled).toBe(true);
  });
});

describe('Editor local capabilities', () => {
  const captures = {
    'index.qmd': { captureDocId: 'automerge:capture-1', state: 'done' },
  };

  it('hides server and collaboration controls without disabling local editing features', async () => {
    h.localEditor = true;
    h.importAvailable = true;
    h.downloadAvailable = true;
    h.prefs.documentBranches = true;
    renderEditor({
      executorsOnline: true,
      onRequestExecution: vi.fn(),
      captures,
      sessionEphemeral: true,
      banner: <div>Remote invite welcome</div>,
    });

    expect(screen.getByTestId('monaco-editor')).toBeTruthy();
    expect(screen.getByTestId('preview-router')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'New file' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'New folder' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Add asset' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Import document' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Download as' })).toBeTruthy();
    expect(screen.getByRole('toolbar', { name: 'Document branches' })).toBeTruthy();
    expect(screen.getByRole('group', { name: 'Comment display mode' })).toBeTruthy();

    expect(screen.queryByRole('button', { name: 'Share this project' })).toBeNull();
    expect(screen.queryByRole('group', { name: 'Execution status' })).toBeNull();
    expect(screen.queryByText('Remote invite welcome')).toBeNull();
    expect(screen.queryByText(/Ephemeral session/)).toBeNull();
    expect(document.querySelectorAll('.sync-status-badge')).toHaveLength(0);
    expect(h.presenceEnabled).toBe(false);

    fireEvent.click(screen.getByRole('button', { name: /STATUS/ }));
    expect(screen.queryByText('Collaborators')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /PROJECT/ }));
    expect(screen.getByRole('button', { name: 'Export ZIP' })).toBeTruthy();
    expect(screen.queryByText('Sync Server')).toBeNull();

    await waitFor(() => expect(h.previewPropsRef.current).toBeTruthy());
    act(() => {
      (h.previewPropsRef.current as { onFormatChange: (format: string) => void })
        .onFormatChange('q2-preview');
    });
    expect(screen.queryByRole('button', { name: 'Open printable version in a new tab' })).toBeNull();
  });

  it('omits file sharing and new-tab actions from local file menus', async () => {
    h.localEditor = true;
    renderEditor({ files: [indexQmd, otherQmd] });

    fireEvent.contextMenu(screen.getByRole('treeitem', { name: /other.qmd/ }));
    expect(await screen.findByRole('menuitem', { name: 'Rename' })).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: 'Delete' })).toBeTruthy();
    expect(screen.queryByRole('menuitem', { name: 'Copy share link' })).toBeNull();
    expect(screen.queryByRole('menuitem', { name: 'Open in new tab' })).toBeNull();
  });

  it('retains remote controls for the ordinary hub', async () => {
    renderEditor({ executorsOnline: true, captures });

    expect(screen.getByRole('button', { name: 'Share this project' })).toBeTruthy();
    expect(screen.getByRole('group', { name: 'Execution status' })).toBeTruthy();
    expect(document.querySelectorAll('.sync-status-badge')).toHaveLength(2);
    expect(h.presenceEnabled).toBe(true);

    fireEvent.click(screen.getByRole('button', { name: /STATUS/ }));
    expect(screen.getByText('Collaborators')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: /PROJECT/ }));
    expect(screen.getByText('Sync Server')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Markup view' }));

    await waitFor(() => expect(h.previewPropsRef.current).toBeTruthy());
    act(() => {
      (h.previewPropsRef.current as { onFormatChange: (format: string) => void })
        .onFormatChange('q2-preview');
    });
    expect(screen.getByRole('button', { name: 'Open printable version in a new tab' })).toBeTruthy();

    fireEvent.contextMenu(screen.getByRole('treeitem', { name: /index.qmd/ }));
    expect(await screen.findByRole('menuitem', { name: 'Copy share link' })).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: 'Open in new tab' })).toBeTruthy();
  });
});

describe('Editor file deletion', () => {
  async function deleteCurrentFile(path = 'index.qmd') {
    const confirmation = vi.spyOn(window, 'confirm').mockImplementation(() => { throw new Error('native confirm'); });
    fireEvent.contextMenu(screen.getByRole('treeitem', { name: new RegExp(path) }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete' }));
    const dialog = await screen.findByRole('dialog', { name: `Delete ${path}?` });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete' }));
    expect(confirmation).not.toHaveBeenCalled();
    confirmation.mockRestore();
  }

  it('awaits local reclamation before selecting another current file', async () => {
    h.localEditor = true;
    let finish!: (value: { reclaimedDocumentIds: string[] }) => void;
    h.reclaimOpenLocalFile.mockReturnValue(new Promise((resolve) => { finish = resolve; }));
    renderEditor({ files: [indexQmd, otherQmd] });

    await deleteCurrentFile();

    expect(h.reclaimOpenLocalFile).toHaveBeenCalledWith('index.qmd');
    expect(h.deleteFile).not.toHaveBeenCalled();
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-index.qmd');

    await act(async () => finish({ reclaimedDocumentIds: ['doc-index'] }));
    await waitFor(() => {
      expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-other.qmd');
    });
  });

  it('keeps the current file selected and shows local reclamation failure in the confirmation', async () => {
    h.localEditor = true;
    h.reclaimOpenLocalFile.mockRejectedValue(new Error('reclamation failed'));
    renderEditor({ files: [indexQmd, otherQmd] });

    await deleteCurrentFile();

    const dialog = await screen.findByRole('dialog', { name: 'Delete index.qmd?' });
    expect(await within(dialog).findByText('reclamation failed')).toHaveClass('qh-error', 'inline');
    expect(h.deleteFile).not.toHaveBeenCalled();
    expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-index.qmd');
  });

  it('deletes through the ordinary hub without local reclamation', async () => {
    renderEditor({ files: [indexQmd, otherQmd] });

    await deleteCurrentFile();

    expect(h.deleteFile).toHaveBeenCalledWith('index.qmd');
    expect(h.reclaimOpenLocalFile).not.toHaveBeenCalled();
    await waitFor(() => {
      expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-other.qmd');
    });
  });

  it('uses the default order for the fallback after deleting the current file', async () => {
    renderEditor({ files: [plainText, otherMd, indexMd, indexQmd] });

    await deleteCurrentFile();

    expect(h.deleteFile).toHaveBeenCalledWith('index.qmd');
    await waitFor(() => {
      expect(screen.getByTestId('monaco-editor').textContent).toBe('content-for-index.md');
    });
  });
});
