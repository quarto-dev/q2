/**
 * @vitest-environment jsdom
 */

import '@testing-library/jest-dom/vitest';
import { act, cleanup, render, screen } from '@testing-library/react';
import { useLayoutEffect, type ComponentProps } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type * as Monaco from 'monaco-editor';
import type { Symbol } from '@quarto/preview-renderer/types/intelligence';
import type { DocumentEditorHandle } from '../components/DocumentEditor';
import type OutlinePanel from '../components/OutlinePanel';
import type { ReplayControls, ReplayState } from '../hooks/useReplayMode';
import { ProjectOutline } from './parts';
import { ProjectProvider, type ProjectEditorRegistration } from './ProjectProvider';
import { useProjectEditorRegistration } from './projectContext';
import type { ProjectConnection } from './useProjectConnection';

type OutlinePanelProps = ComponentProps<typeof OutlinePanel>;

const h = vi.hoisted(() => ({
  outlineProps: null as OutlinePanelProps | null,
  intelligenceOptions: null as { path: string | null; enableSymbols: boolean } | null,
  refresh: vi.fn(),
  symbols: [] as Symbol[],
  thumbnailOptions: null as {
    astJson: string | null;
    currentFilePath: string;
    previewReady: boolean;
    contentVersion: number;
    enabled: boolean;
  } | null,
  thumbnails: new Map<number, string>(),
}));

vi.mock('@quarto/preview-runtime', () => ({
  applyEditorOperations: vi.fn(),
  diffToEditorChanges: vi.fn(),
  getFileContent: vi.fn(),
  isWasmReady: () => false,
  vfsAddFile: vi.fn(),
}));

vi.mock('../components/DocumentEditor', () => ({ default: () => null }));
vi.mock('../components/render/PreviewRouter', () => ({ default: () => null }));

vi.mock('../components/OutlinePanel', () => ({
  default: (props: OutlinePanelProps) => {
    h.outlineProps = props;
    return <div data-testid="outline-panel" />;
  },
}));

vi.mock('../hooks/useIntelligence', () => ({
  useIntelligence: (options: { path: string | null; enableSymbols: boolean }) => {
    h.intelligenceOptions = options;
    return {
      symbols: h.symbols,
      loading: false,
      error: null,
      refresh: h.refresh,
    };
  },
}));

vi.mock('../hooks/useSlideThumbnails', () => ({
  useSlideThumbnails: (options: NonNullable<typeof h.thumbnailOptions>) => {
    h.thumbnailOptions = options;
    return h.thumbnails;
  },
}));

vi.mock('../hooks/useReplayMode', () => {
  const state: ReplayState = {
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
  const controls: ReplayControls = {
    enter: vi.fn(), exit: vi.fn(), apply: vi.fn(), seekTo: vi.fn(), seekToStart: vi.fn(),
    seekToEnd: vi.fn(), play: vi.fn(), pause: vi.fn(), stepForward: vi.fn(), stepBackward: vi.fn(),
    cycleSpeed: vi.fn(), getTimestampAtIndex: vi.fn(() => null),
  };
  return { useReplayMode: () => ({ state, controls, isActiveRef: { current: false } }) };
});

const project = {
  id: 'project-outline',
  indexDocId: 'project-outline-index',
  syncServer: '/ws',
  description: 'Outline project',
  createdAt: '2026-12-09T00:00:00.000Z',
  lastAccessed: '2026-12-09T00:00:00.000Z',
};

function connectionWith(
  path: string | null,
  { connecting = false, error = null }: { connecting?: boolean; error?: string | null } = {},
): ProjectConnection {
  const files = path === null ? [] : [{ path, docId: `doc-${path}` }];
  return {
    project: connecting || error !== null ? null : project,
    files,
    folders: [],
    fileContents: new Map(path === null ? [] : [[path, '# Live']]),
    binaryFileVersions: new Map(),
    identities: {},
    captures: {},
    isOnline: !connecting,
    error,
  };
}

let registration: ProjectEditorRegistration | null = null;

function SessionCapture() {
  const nextRegistration = useProjectEditorRegistration();
  useLayoutEffect(() => { registration = nextRegistration; });
  return null;
}

function renderOutline(
  path: string | null = 'index.qmd',
  state: { connecting?: boolean; error?: string | null } = {},
) {
  return render(
    <ProjectProvider connection={connectionWith(path, state)}>
      <SessionCapture />
      <ProjectOutline />
    </ProjectProvider>,
  );
}

function registerEditor(editor: Monaco.editor.IStandaloneCodeEditor) {
  const handle: DocumentEditorHandle = {
    editor,
    applyingRemoteRef: { current: false },
    setContent: vi.fn(),
    rewriteContent: vi.fn(),
  };
  act(() => registration?.registerEditor(editor, handle, { filePath: 'index.qmd', branchId: null }));
}

beforeEach(() => {
  h.outlineProps = null;
  h.intelligenceOptions = null;
  h.thumbnailOptions = null;
  h.symbols = [];
  h.thumbnails = new Map([[4, 'data:image/png;base64,slide']]);
  h.refresh.mockReset();
  registration = null;
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe('ProjectOutline', () => {
  it('disables intelligence and thumbnails for a binary file', () => {
    renderOutline('figure.png');

    expect(h.intelligenceOptions).toEqual({ path: null, enableSymbols: true });
    expect(h.thumbnailOptions?.enabled).toBe(false);
    expect(screen.queryByTestId('outline-panel')).not.toBeInTheDocument();
    expect(screen.getByLabelText(/outline/i)).toHaveTextContent(/no|empty|unavailable/i);
  });

  it('refreshes intelligence from live document content', () => {
    renderOutline();
    const initialCalls = h.refresh.mock.calls.length;

    act(() => registration?.setContent('# Changed'));

    expect(h.intelligenceOptions).toEqual({ path: 'index.qmd', enableSymbols: true });
    expect(h.refresh).toHaveBeenCalledTimes(initialCalls + 1);
  });

  it('navigates the registered editor to a one-based symbol position', () => {
    const editor = {
      saveViewState: vi.fn(() => null),
      setPosition: vi.fn(),
      revealLineInCenter: vi.fn(),
      focus: vi.fn(),
    } as unknown as Monaco.editor.IStandaloneCodeEditor;
    const symbol = {
      name: 'Methods',
      kind: 'string',
      range: { start: { line: 4, character: 2 }, end: { line: 4, character: 10 } },
    } as Symbol;
    h.symbols = [symbol];
    renderOutline();
    registerEditor(editor);
    const cancelRestore = vi.spyOn(registration!, 'cancelEditorViewStateRestore');

    act(() => (h.outlineProps as OutlinePanelProps).onSymbolClick(symbol));

    expect(cancelRestore).toHaveBeenCalledOnce();
    expect(editor.setPosition).toHaveBeenCalledExactlyOnceWith({ lineNumber: 5, column: 3 });
    expect(editor.revealLineInCenter).toHaveBeenCalledExactlyOnceWith(5);
    expect(editor.focus).toHaveBeenCalledOnce();
  });

  it('binds thumbnails to AST, path, readiness, content version, and slide format', () => {
    renderOutline();
    expect(h.thumbnailOptions).toEqual({
      astJson: null,
      currentFilePath: 'index.qmd',
      previewReady: false,
      contentVersion: 0,
      enabled: false,
    });

    act(() => {
      registration?.setAstJson('{"blocks":[]}');
      registration?.setWasmStatus('ready', null);
      registration?.setFormat('revealjs');
    });
    expect(h.thumbnailOptions).toEqual({
      astJson: '{"blocks":[]}',
      currentFilePath: 'index.qmd',
      previewReady: false,
      contentVersion: 1,
      enabled: true,
    });

    registerEditor({ saveViewState: vi.fn(() => null) } as unknown as Monaco.editor.IStandaloneCodeEditor);
    expect(h.thumbnailOptions?.previewReady).toBe(true);
    expect((h.outlineProps as OutlinePanelProps).thumbnails).toBe(h.thumbnails);

    act(() => registration?.setAstJson('{"blocks":[1]}'));
    expect(h.thumbnailOptions?.contentVersion).toBe(2);

    act(() => registration?.setFormat('q2-preview'));
    expect(h.thumbnailOptions?.enabled).toBe(false);
  });

  it('drops slide AST and format state when navigation selects plain text', () => {
    const index = { path: 'index.qmd', docId: 'shared-index' };
    const notes = { path: 'notes.txt', docId: 'shared-notes' };
    const connection = {
      ...connectionWith('index.qmd'),
      files: [index, notes],
      fileContents: new Map([['index.qmd', '# Deck'], ['notes.txt', 'Notes']]),
    };
    const view = render(
      <ProjectProvider connection={connection} filePath="index.qmd">
        <SessionCapture />
        <ProjectOutline />
      </ProjectProvider>,
    );
    act(() => {
      registration?.setAstJson('{"blocks":[{"t":"Div"}]}');
      registration?.setFormat('revealjs');
    });
    expect(h.thumbnailOptions?.enabled).toBe(true);

    view.rerender(
      <ProjectProvider connection={connection} filePath="notes.txt">
        <SessionCapture />
        <ProjectOutline />
      </ProjectProvider>,
    );

    expect(h.thumbnailOptions).toEqual({
      astJson: null,
      currentFilePath: 'notes.txt',
      previewReady: false,
      contentVersion: 0,
      enabled: false,
    });
  });

  it('shows a labelled empty placeholder without a file', () => {
    renderOutline(null);

    expect(screen.queryByTestId('outline-panel')).not.toBeInTheDocument();
    expect(h.intelligenceOptions?.path).toBeNull();
    expect(screen.getByLabelText(/outline/i)).toHaveTextContent(/no|empty/i);
  });

  it('shows a labelled connecting placeholder', () => {
    renderOutline(null, { connecting: true });

    expect(screen.queryByTestId('outline-panel')).not.toBeInTheDocument();
    expect(screen.getByRole('status', { name: /outline/i })).toHaveTextContent(/loading|connecting/i);
  });

  it('keeps a connection error quiet in the outline part', () => {
    renderOutline(null, { error: 'Could not open project' });

    expect(screen.queryByTestId('outline-panel')).not.toBeInTheDocument();
    expect(screen.getByLabelText(/outline/i)).toHaveTextContent(/loading|connecting|unavailable/i);
    expect(screen.queryByText('Could not open project')).not.toBeInTheDocument();
  });

  it('names ProjectProvider when mounted without its required provider', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});

    expect(() => render(<ProjectOutline />)).toThrow(/ProjectProvider/);
  });
});
