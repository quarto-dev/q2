/**
 * @vitest-environment jsdom
 */

import '@testing-library/jest-dom/vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import type { ComponentProps } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { vfsAddFile } from '@quarto/preview-runtime';
import type { PresenceState } from '../services/presenceService';
import type { DocumentEditorHandle, DocumentEditorProps } from '../components/DocumentEditor';
import type PreviewRouter from '../components/render/PreviewRouter';
import type { ReplayControls, ReplayState } from '../hooks/useReplayMode';
import { ThemeProvider } from '../components/ThemeProvider';
import SplitFrame from '../components/SplitFrame';
import DocumentPreviewHostFixture from './DocumentPreviewHostFixture';
import { ProjectDocument, ProjectPreview } from './parts';
import { ProjectSettings } from './ProjectSettings';
import type { ProjectConnection } from './useProjectConnection';

type PreviewRouterProps = ComponentProps<typeof PreviewRouter>;

function createDocumentPreviewConnection({
  connecting = false,
  error = null,
  files = [{ path: 'index.qmd', docId: 'doc-index' }],
}: {
  connecting?: boolean;
  error?: string | null;
  files?: Array<{ path: string; docId: string }>;
} = {}): ProjectConnection {
  return {
    project: connecting || error !== null ? null : {
      id: 'document-preview-host',
      indexDocId: 'document-preview-host-index',
      syncServer: '/ws',
      description: 'Document preview host',
      createdAt: '2026-12-09T00:00:00.000Z',
      lastAccessed: '2026-12-09T00:00:00.000Z',
    },
    files,
    folders: [],
    fileContents: new Map(files.map((file) => [file.path, '# Host'])),
    binaryFileVersions: new Map(),
    identities: {},
    captures: {},
    isOnline: !connecting,
    error,
  };
}

const h = vi.hoisted(() => ({
  documentProps: null as DocumentEditorProps | null,
  previewProps: null as PreviewRouterProps | null,
  documentRenders: 0,
  previewRenders: 0,
  previewShouldThrow: false,
  replayActiveRef: { current: false },
  handle: null as DocumentEditorHandle | null,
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
  getFileContent: vi.fn(),
  initWasm: vi.fn().mockResolvedValue(undefined),
  isWasmReady: () => false,
  vfsAddFile: vi.fn(),
}));

vi.mock('../components/DocumentEditor', async () => {
  const React = await import('react');
  return {
    default: React.forwardRef<DocumentEditorHandle, DocumentEditorProps>((props, ref) => {
      h.documentProps = props;
      h.documentRenders += 1;
      React.useImperativeHandle(ref, () => h.handle as DocumentEditorHandle);
      return <div data-testid="document-editor" />;
    }),
  };
});

vi.mock('../components/render/PreviewRouter', () => ({
  default: (props: PreviewRouterProps) => {
    h.previewProps = props;
    h.previewRenders += 1;
    if (h.previewShouldThrow) throw new Error('Preview render failed');
    return <div data-testid="preview-router" />;
  },
}));

vi.mock('../hooks/useReplayMode', () => {
  const state: ReplayState = {
    isActive: false, historyLength: 0, currentIndex: 0, isPlaying: false, playbackSpeed: 1,
    currentContent: '', currentHeads: null, timestamp: null, actor: null, chunkActors: [],
  };
  const controls: ReplayControls = {
    enter: vi.fn(), exit: vi.fn(), apply: vi.fn(), seekTo: vi.fn(), seekToStart: vi.fn(),
    seekToEnd: vi.fn(), play: vi.fn(), pause: vi.fn(), stepForward: vi.fn(), stepBackward: vi.fn(),
    cycleSpeed: vi.fn(), getTimestampAtIndex: vi.fn(() => null),
  };
  return { useReplayMode: () => ({ state, controls, isActiveRef: h.replayActiveRef }) };
});

beforeEach(() => {
  h.documentProps = null;
  h.previewProps = null;
  h.documentRenders = 0;
  h.previewRenders = 0;
  h.previewShouldThrow = false;
  h.handle = {
    editor: null,
    applyingRemoteRef: { current: false },
    setContent: vi.fn(),
    rewriteContent: vi.fn(),
  };
  localStorage.clear();
});

afterEach(() => {
  cleanup();
  localStorage.clear();
  vi.restoreAllMocks();
});

async function renderHost(connection?: ProjectConnection) {
  const view = render(<DocumentPreviewHostFixture connection={connection} />);
  await act(async () => {});
  return view;
}

describe('document + preview selective host', () => {
  it('seeds controlled documents into the renderer VFS', async () => {
    await renderHost();

    expect(vfsAddFile).toHaveBeenCalledWith('index.qmd', '# Host\n\n[Missing page](missing.qmd)');
  });

  it('leaves omitted chrome, file-action roots, and dead create controls unmounted', async () => {
    const { container } = await renderHost();

    expect(screen.getByTestId('document-editor')).toBeInTheDocument();
    expect(screen.getByTestId('preview-router')).toBeInTheDocument();
    for (const selector of [
      '.editor-container',
      '.editor-columns',
      '.document-bottom-bar',
      '.file-sidebar-shell',
      '.qh-dialog',
      '[role="dialog"]',
      '[data-testid="file-action-notifications"]',
    ]) {
      expect(container.querySelector(selector), selector).toBeNull();
    }
    expect(screen.queryByRole('button', { name: /create|new file/i })).not.toBeInTheDocument();
    expect((h.previewProps as PreviewRouterProps).onOpenNewFileDialog).toBeUndefined();
  });

  it('isolates both parts from a parent rerender with unchanged inputs', async () => {
    const connection = createDocumentPreviewConnection();
    const { rerender } = await renderHost(connection);
    h.documentRenders = 0;
    h.previewRenders = 0;

    rerender(<DocumentPreviewHostFixture connection={connection} />);

    expect(h.documentRenders).toBe(0);
    expect(h.previewRenders).toBe(0);
  });

  it('re-renders only parts subscribed to the changed session slice', async () => {
    await renderHost();
    h.documentRenders = 0;
    h.previewRenders = 0;

    act(() => (h.documentProps as DocumentEditorProps).onContentChange?.('# Edited'));
    expect(h.documentRenders).toBe(1);
    expect(h.previewRenders).toBe(1);

    h.documentRenders = 0;
    h.previewRenders = 0;
    const users = [{ peerId: 'peer-1' } as PresenceState];
    act(() => (h.documentProps as DocumentEditorProps).onPresenceChange?.(users));
    expect(h.documentRenders).toBe(0);
    expect(h.previewRenders).toBe(0);

    act(() => (h.previewProps as PreviewRouterProps).onWasmStatusChange?.('ready', null));
    expect(h.documentRenders).toBe(1);
    expect(h.previewRenders).toBe(0);

    h.documentRenders = 0;
    h.previewRenders = 0;
    act(() => (h.previewProps as PreviewRouterProps).onAstChange?.('{"blocks":[]}'));
    expect(h.documentRenders).toBe(1);
    expect(h.previewRenders).toBe(0);

    h.documentRenders = 0;
    act(() => (h.previewProps as PreviewRouterProps).onSlideChange?.(2));
    expect(h.documentRenders).toBe(0);
    expect(h.previewRenders).toBe(1);
  });

  it('shows labelled connecting placeholders and mounts neither downstream renderer', async () => {
    await renderHost(createDocumentPreviewConnection({ connecting: true, files: [] }));

    expect(screen.getByRole('status', { name: /document/i })).toHaveTextContent(/loading|connecting/i);
    expect(screen.getByRole('status', { name: /preview/i })).toHaveTextContent(/loading|connecting/i);
    expect(h.documentProps).toBeNull();
    expect(h.previewProps).toBeNull();
  });

  it('keeps connection errors quiet in each part', async () => {
    await renderHost(createDocumentPreviewConnection({ error: 'Could not open project', files: [] }));

    expect(screen.getByLabelText(/document/i)).toHaveTextContent(/loading|connecting|unavailable/i);
    expect(screen.getByLabelText(/preview/i)).toHaveTextContent(/loading|connecting|unavailable/i);
    expect(screen.queryByText('Could not open project')).not.toBeInTheDocument();
    expect(h.documentProps).toBeNull();
    expect(h.previewProps).toBeNull();
  });

  it('shows labelled empty placeholders and never mounts Monaco without a file', async () => {
    await renderHost(createDocumentPreviewConnection({ files: [] }));

    expect(screen.getByLabelText(/document/i)).toHaveTextContent(/no|empty/i);
    expect(screen.getByLabelText(/preview/i)).toHaveTextContent(/no|empty/i);
    expect(h.documentProps).toBeNull();
    expect(h.previewProps).toBeNull();
  });

  it.each([
    { name: 'ProjectDocument', Part: ProjectDocument },
    { name: 'ProjectPreview', Part: ProjectPreview },
  ])('$name names its missing ProjectProvider', ({ Part }) => {
    vi.spyOn(console, 'error').mockImplementation(() => {});

    expect(() => render(<ThemeProvider><Part /></ThemeProvider>)).toThrow(/ProjectProvider/);
  });

  it('isolates a downstream preview failure from its sibling and retries only that part', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    h.previewShouldThrow = true;
    await renderHost();
    h.previewShouldThrow = false;

    const documentNode = screen.getByTestId('document-editor');
    expect(screen.getByRole('alert')).toHaveTextContent('Something went wrong');
    expect(screen.getByRole('alert')).toHaveTextContent('Preview render failed');

    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));

    expect(screen.getByTestId('preview-router')).toBeInTheDocument();
    expect(screen.getByTestId('document-editor')).toBe(documentNode);
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('keeps ProjectSettings and generic SplitFrame controls provider-free', () => {
    render(
      <>
        <ProjectSettings />
        <SplitFrame left={<div>Document</div>} right={<div>Preview</div>} />
      </>,
    );

    expect(screen.getAllByRole('checkbox')).toHaveLength(5);
    const separator = screen.getByRole('separator', { name: 'Resize panes' });
    expect(separator).toHaveAttribute('aria-valuenow', '50');
    fireEvent.keyDown(separator, { key: 'ArrowRight' });
    expect(separator).toHaveAttribute('aria-valuenow', '55');
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
  });
});
