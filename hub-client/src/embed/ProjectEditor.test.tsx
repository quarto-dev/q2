/**
 * @vitest-environment jsdom
 */

import '@testing-library/jest-dom/vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DocumentEditorHandle, DocumentEditorProps } from '../components/DocumentEditor';
import type { FileEntry } from '@quarto/preview-renderer/types/project';
import type { ReplayControls, ReplayState } from '../hooks/useReplayMode';
import { ThemeProvider } from '../components/ThemeProvider';
import ProjectEditor, { ProjectDocumentHeader, ProjectHeader } from './ProjectEditor';
import type { ProjectEditorAdapters } from './ProjectEditor';
import { ProjectContent, ProjectDocumentPane, ProjectPreviewPane } from './ProjectContent';
import { ProjectProvider } from './ProjectProvider';
import { FileActionsProvider } from './useFileActions';
import type { ProjectConnection } from './useProjectConnection';

const h = vi.hoisted(() => ({
  documentProps: null as DocumentEditorProps | null,
}));

vi.stubGlobal('matchMedia', (query: string) => ({
  matches: false,
  media: query,
  addEventListener: vi.fn(),
  removeEventListener: vi.fn(),
}));

vi.mock('@quarto/preview-runtime', () => ({
  applyEditorOperations: vi.fn(),
  diffToEditorChanges: vi.fn(),
  getFileContent: vi.fn(() => ''),
  getBinaryFileContent: vi.fn(() => null),
  isWasmReady: () => false,
  vfsAddFile: vi.fn(),
  createFile: vi.fn(async () => ({})),
  createBinaryFile: vi.fn(),
  createFolder: vi.fn(),
  deleteFile: vi.fn(),
  deleteFolder: vi.fn(),
  renameFile: vi.fn(),
  clearCapture: vi.fn(),
  exportProjectAsZip: vi.fn(() => new Uint8Array()),
  getFileHandle: () => null,
  getIndexHandle: () => null,
  getConnectionInfo: () => ({ connected: true }),
  getAuthorId: () => 'test-author',
}));

vi.mock('../components/DocumentEditor', async () => {
  const React = await import('react');
  return {
    default: React.forwardRef<DocumentEditorHandle, DocumentEditorProps>((props, ref) => {
      h.documentProps = props;
      React.useImperativeHandle(ref, () => ({
        editor: null,
        applyingRemoteRef: { current: false },
        setContent: vi.fn(),
        rewriteContent: vi.fn(),
      }));
      return <div data-testid="document-editor" />;
    }),
  };
});

vi.mock('../components/render/PreviewRouter', () => ({
  default: () => <div data-testid="preview-router" />,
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
  return { useReplayMode: () => ({ state, controls, isActiveRef: { current: false } }) };
});

vi.mock('../hooks/useSidebarDrawer', () => ({
  useSidebarDrawer: () => ({
    sidebarVisible: true,
    toggle: vi.fn(),
    toggleRef: { current: null },
  }),
}));

vi.mock('../hooks/useDocBranches', () => ({
  useDocBranches: () => ({ branches: [], activeBranchId: null }),
}));

vi.mock('../hooks/usePreference', () => ({
  usePreference: () => [false, vi.fn()],
}));

vi.mock('../hooks/useIntelligence', () => ({
  useIntelligence: () => ({ symbols: [], loading: false, error: null, refresh: vi.fn() }),
}));

vi.mock('../hooks/useCursorToSlide', () => ({ useCursorToSlide: () => () => null }));
vi.mock('../hooks/useSlideThumbnails', () => ({ useSlideThumbnails: () => new Map() }));
vi.mock('../pandoc/useDownloadAs', () => ({
  useDownloadAs: () => ({ available: false }),
}));
vi.mock('../services/templateService', () => ({ discoverTemplates: vi.fn(async () => []) }));

const indexQmd: FileEntry = { path: 'index.qmd', docId: 'doc-index' };

function connection(files: FileEntry[] = [indexQmd]): ProjectConnection {
  return {
    project: {
      id: 'project-editor-host',
      indexDocId: 'project-editor-index',
      syncServer: '/ws',
      description: 'Composable project',
      createdAt: '2026-12-09T00:00:00.000Z',
      lastAccessed: '2026-12-09T00:00:00.000Z',
    },
    files,
    folders: [],
    fileContents: new Map(files.map((file) => [file.path, '# Host'])),
    binaryFileVersions: new Map(),
    identities: {},
    captures: {},
    isOnline: true,
    error: null,
  };
}

function renderSession(
  ui: ReactNode,
  { files = [indexQmd], fileActions = true, error = null }: {
    files?: FileEntry[];
    fileActions?: boolean;
    error?: string | null;
  } = {},
) {
  const content = fileActions ? <FileActionsProvider>{ui}</FileActionsProvider> : ui;
  return render(
    <ThemeProvider>
      <ProjectProvider connection={{ ...connection(files), error }}>{content}</ProjectProvider>
    </ThemeProvider>,
  );
}

function adapters(overrides: Partial<ProjectEditorAdapters> = {}): ProjectEditorAdapters {
  return {
    onDisconnect: vi.fn(),
    onContentOperations: vi.fn(),
    buildShareUrl: (path) => `https://host.test/share?file=${encodeURIComponent(path)}`,
    presenceEnabled: true,
    syncStatusEnabled: true,
    collaborationEnabled: true,
    onExportProject: vi.fn(() => new Uint8Array()),
    ...overrides,
  };
}

beforeEach(() => {
  h.documentProps = null;
  localStorage.clear();
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe('ProjectHeader', () => {
  it('binds project navigation and owns its share dialog', () => {
    const onDisconnect = vi.fn();
    renderSession(
      <ProjectHeader
        onChooseNewProject={onDisconnect}
        buildShareUrl={(path) => `https://host.test/${path}`}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Switch project' }));
    expect(onDisconnect).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole('button', { name: 'Share this project' }));
    expect(screen.getByRole<HTMLInputElement>('textbox').value).toBe('https://host.test/index.qmd');
  });

  it('omits sharing without the host capability', () => {
    renderSession(<ProjectHeader onChooseNewProject={vi.fn()} />);
    expect(screen.queryByRole('button', { name: 'Share this project' })).not.toBeInTheDocument();
  });
});

describe('ProjectDocumentHeader', () => {
  it('binds the selected path and split presets', () => {
    const onSetSplit = vi.fn();
    renderSession(<ProjectDocumentHeader splitFraction={0.5} onSetSplit={onSetSplit} />);

    expect(screen.getByText('index.qmd')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Preview view' }));
    expect(onSetSplit).toHaveBeenCalledWith(0.15);
  });

  it('binds semantic view callbacks independently of legacy presets', () => {
    const onViewModeChange = vi.fn();
    const onSetSplit = vi.fn();
    renderSession(
      <ProjectDocumentHeader
        viewMode="markup"
        onViewModeChange={onViewModeChange}
        splitFraction={0.15}
        onSetSplit={onSetSplit}
      />,
    );

    expect(screen.getByRole('button', { name: 'Markup view' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Preview view' }));
    expect(onViewModeChange).toHaveBeenCalledExactlyOnceWith('preview');
    expect(onSetSplit).not.toHaveBeenCalled();
  });

  it('disables the view toggle while no file is open', () => {
    const viewButtons = () => ['Markup view', 'Split view', 'Preview view']
      .map((name) => screen.getByRole('button', { name }));
    const session = (files: FileEntry[]) => (
      <ThemeProvider>
        <ProjectProvider connection={connection(files)}>
          <ProjectDocumentHeader splitFraction={0.5} onSetSplit={vi.fn()} />
        </ProjectProvider>
      </ThemeProvider>
    );

    const { rerender } = render(session([]));
    for (const button of viewButtons()) expect(button).toBeDisabled();

    rerender(session([indexQmd]));
    for (const button of viewButtons()) expect(button).toBeEnabled();

    rerender(session([]));
    for (const button of viewButtons()) expect(button).toBeDisabled();
  });
});

describe('ProjectContent and panes', () => {
  it('renders the empty state without mounting inappropriate document or preview parts', () => {
    renderSession(<ProjectContent />, { files: [] });

    expect(screen.getByTestId('no-file-empty-state')).toBeInTheDocument();
    expect(screen.queryByTestId('document-editor')).not.toBeInTheDocument();
    expect(screen.queryByTestId('preview-router')).not.toBeInTheDocument();
  });

  it('renders plain text in one document pane', () => {
    renderSession(<ProjectContent />, { files: [{ path: 'notes.txt', docId: 'doc-notes' }] });

    expect(screen.getByTestId('document-editor')).toBeInTheDocument();
    expect(screen.queryByTestId('preview-router')).not.toBeInTheDocument();
    expect(screen.queryByRole('separator')).not.toBeInTheDocument();
  });

  it('renders source and preview panes through SplitFrame', () => {
    renderSession(<ProjectContent />);

    expect(screen.getByTestId('document-editor')).toBeInTheDocument();
    expect(screen.getByTestId('preview-router')).toBeInTheDocument();
    expect(screen.getByRole('separator')).toBeInTheDocument();
  });

  it('forwards semantic modes to SplitFrame without unmounting either source pane', () => {
    const session = (viewMode: 'markup' | 'split' | 'preview') => (
      <ThemeProvider>
        <ProjectProvider connection={connection()}>
          <FileActionsProvider>
            <ProjectContent viewMode={viewMode} />
          </FileActionsProvider>
        </ProjectProvider>
      </ThemeProvider>
    );
    const { container, rerender } = render(session('markup'));
    const editor = screen.getByTestId('document-editor');
    const preview = screen.getByTestId('preview-router');

    expect(container.querySelector('.split-frame')).toHaveClass('split-frame--markup');
    rerender(session('preview'));
    expect(container.querySelector('.split-frame')).toHaveClass('split-frame--preview');
    expect(screen.getByTestId('document-editor')).toBe(editor);
    expect(screen.getByTestId('preview-router')).toBe(preview);
    rerender(session('split'));
    expect(container.querySelector('.split-frame')).not.toHaveClass('split-frame--markup', 'split-frame--preview');
  });

  it('ignores Preview mode for a single plain-text editor pane', () => {
    const { container } = renderSession(<ProjectContent viewMode="preview" />, {
      files: [{ path: 'notes.txt', docId: 'doc-notes' }],
    });

    expect(screen.getByTestId('document-editor')).toBeInTheDocument();
    expect(container.querySelector('.split-frame')).not.toHaveClass('split-frame--preview');
  });

  it('exposes the bound document and preview panes independently', () => {
    renderSession(
      <>
        <ProjectDocumentPane />
        <ProjectPreviewPane />
      </>,
    );

    expect(screen.getByTestId('document-editor')).toBeInTheDocument();
    expect(screen.getByTestId('preview-router')).toBeInTheDocument();
  });
});

describe('ProjectEditor', () => {
  it('wires semantic header modes to the frame without changing geometry', () => {
    const { container } = renderSession(<ProjectEditor adapters={adapters()} />, { fileActions: false });
    const separator = screen.getByRole('separator', { name: 'Resize editor and preview panes' });

    expect(screen.getByRole('button', { name: 'Split view' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.keyDown(separator, { key: 'End' });
    expect(screen.getByRole('button', { name: 'Split view' })).toHaveAttribute('aria-pressed', 'true');

    fireEvent.click(screen.getByRole('button', { name: 'Markup view' }));
    expect(container.querySelector('.split-frame')).toHaveClass('split-frame--markup');
    expect(separator).toHaveAttribute('aria-valuenow', '85');
    fireEvent.click(screen.getByRole('button', { name: 'Preview view' }));
    expect(container.querySelector('.split-frame')).toHaveClass('split-frame--preview');
    expect(separator).toHaveAttribute('aria-valuenow', '85');
    fireEvent.click(screen.getByRole('button', { name: 'Split view' }));
    expect(separator).toHaveAttribute('aria-valuenow', '50');
  });

  it('composes the complete project screen with one file-action owner', () => {
    renderSession(<ProjectEditor adapters={adapters()} />, { fileActions: false });

    expect(document.querySelector('.editor-container')).toBeInTheDocument();
    expect(document.querySelector('.project-column')).toBeInTheDocument();
    expect(document.querySelector('.document-column')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /FILES/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /OUTLINE/ })).toBeInTheDocument();
    expect(screen.getByTestId('document-editor')).toBeInTheDocument();
    expect(screen.getByTestId('preview-router')).toBeInTheDocument();
    expect(document.querySelector('.document-bottom-bar')).toBeInTheDocument();
    expect(screen.getAllByTestId('file-action-notifications')).toHaveLength(1);

    fireEvent.click(screen.getByRole('button', { name: 'New file' }));
    expect(screen.getAllByRole('dialog', { name: 'New file' })).toHaveLength(1);
  });

  it('keeps a loaded project and its bound parts usable through transient sync errors', () => {
    renderSession(<ProjectEditor adapters={adapters()} />, {
      error: 'Connection lost - working offline',
      fileActions: false,
    });

    expect(screen.queryByLabelText('project unavailable')).not.toBeInTheDocument();
    expect(screen.getByTestId('document-editor')).toBeInTheDocument();
    expect(screen.getByTestId('preview-router')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /FILES/ })).toBeInTheDocument();
  });

  it('uses unique generated main ids for standalone editor instances', () => {
    renderSession(
      <>
        <ProjectEditor adapters={adapters()} />
        <ProjectEditor adapters={adapters()} />
      </>,
      { fileActions: false },
    );

    const mains = screen.getAllByRole('main');
    expect(mains).toHaveLength(2);
    expect(new Set(mains.map((main) => main.id)).size).toBe(2);
    mains.forEach((main) => expect(main.id).not.toBe('main-content'));
  });

  it('honors a host-provided main content id', () => {
    renderSession(
      <ProjectEditor adapters={adapters()} mainContentId="main-content" />,
      { fileActions: false },
    );

    expect(screen.getByRole('main')).toHaveAttribute('id', 'main-content');
  });

  it('omits optional host capabilities without leaving dead chrome', () => {
    renderSession(
      <ProjectEditor adapters={adapters({
        buildShareUrl: undefined,
        presenceEnabled: false,
        syncStatusEnabled: false,
        collaborationEnabled: false,
      })} />,
      { fileActions: false },
    );

    expect(screen.queryByRole('button', { name: 'Share this project' })).not.toBeInTheDocument();
    expect(screen.queryByRole('group', { name: 'Execution status' })).not.toBeInTheDocument();
    expect(document.querySelectorAll('.sync-status-badge')).toHaveLength(0);
    expect(h.documentProps?.presenceEnabled).toBe(false);
  });
});
