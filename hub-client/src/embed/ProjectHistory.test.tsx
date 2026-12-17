/**
 * @vitest-environment jsdom
 */

import '@testing-library/jest-dom/vitest';
import { act, cleanup, render, screen } from '@testing-library/react';
import { useLayoutEffect, type ComponentProps, type ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { RenderComment } from '@quarto/preview-renderer/types/diagnostic';
import type PreviewRouter from '../components/render/PreviewRouter';
import type ReplayDrawer from '../components/ReplayDrawer';
import type { ReplayControls, ReplayState } from '../hooks/useReplayMode';
import { ProjectHistory, ProjectPreview } from './parts';
import { ProjectProvider, type ProjectEditorRegistration } from './ProjectProvider';
import { useProjectEditorRegistration } from './projectContext';
import type { ProjectConnection } from './useProjectConnection';

type ReplayDrawerProps = ComponentProps<typeof ReplayDrawer>;
type PreviewRouterProps = ComponentProps<typeof PreviewRouter>;

const h = vi.hoisted(() => ({
  historyProps: null as ReplayDrawerProps | null,
  previewProps: null as PreviewRouterProps | null,
  replayState: null as ReplayState | null,
  replayControls: null as ReplayControls | null,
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
  isWasmReady: () => false,
  vfsAddFile: vi.fn(),
}));

vi.mock('../components/DocumentEditor', () => ({ default: () => null }));

vi.mock('../components/ReplayDrawer', () => ({
  default: (props: ReplayDrawerProps) => {
    h.historyProps = props;
    return <div data-testid="replay-drawer">{props.statusSlot}</div>;
  },
}));

vi.mock('../components/render/PreviewRouter', () => ({
  default: (props: PreviewRouterProps) => {
    h.previewProps = props;
    return <div data-testid="preview-router" />;
  },
}));

vi.mock('../hooks/useReplayMode', () => ({
  useReplayMode: () => ({
    state: h.replayState,
    controls: h.replayControls,
    isActiveRef: { current: false },
  }),
}));

const project = {
  id: 'project-history',
  indexDocId: 'project-history-index',
  syncServer: '/ws',
  description: 'History project',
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
    identities: { actor: { name: 'A. Author', color: '#123456' } },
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

function renderHistory({
  path = 'index.qmd',
  withPreview = false,
  statusSlot,
  connecting = false,
  error = null,
}: {
  path?: string | null;
  withPreview?: boolean;
  statusSlot?: ReactNode;
  connecting?: boolean;
  error?: string | null;
} = {}) {
  return render(
    <ProjectProvider connection={connectionWith(path, { connecting, error })}>
      <SessionCapture />
      <ProjectHistory statusSlot={statusSlot} />
      {withPreview && <ProjectPreview />}
    </ProjectProvider>,
  );
}

beforeEach(() => {
  h.historyProps = null;
  h.previewProps = null;
  h.replayState = {
    isActive: false,
    historyLength: 3,
    currentIndex: 0,
    isPlaying: false,
    playbackSpeed: 1,
    currentContent: '',
    currentHeads: null,
    timestamp: null,
    actor: null,
    chunkActors: [],
  };
  h.replayControls = {
    enter: vi.fn(), exit: vi.fn(), apply: vi.fn(), seekTo: vi.fn(), seekToStart: vi.fn(),
    seekToEnd: vi.fn(), play: vi.fn(), pause: vi.fn(), stepForward: vi.fn(), stepBackward: vi.fn(),
    cycleSpeed: vi.fn(), getTimestampAtIndex: vi.fn(() => null),
  };
  registration = null;
  localStorage.clear();
});

afterEach(() => {
  cleanup();
  localStorage.clear();
  vi.clearAllMocks();
});

describe('ProjectHistory', () => {
  it('shares attribution and comments-mode state with ProjectPreview', () => {
    renderHistory({ withPreview: true });
    const initial = h.historyProps as ReplayDrawerProps;
    expect(initial.attributionOn).toBe(false);
    expect(initial.commentsMode).toBe('show');

    act(() => initial.onAttributionChange?.(true));
    expect((h.previewProps as PreviewRouterProps).attributionOn).toBe(true);
    expect((h.historyProps as ReplayDrawerProps).attributionOn).toBe(true);

    act(() => (h.historyProps as ReplayDrawerProps).onCommentsModeChange?.('hide'));
    expect((h.previewProps as PreviewRouterProps).commentsMode).toBe('hide');
    expect((h.historyProps as ReplayDrawerProps).commentsMode).toBe('hide');
  });

  it('binds the Edit control to the persisted previewEditing preference', () => {
    renderHistory();
    const initial = h.historyProps as ReplayDrawerProps;
    expect(initial.previewEditing).toBe(true);

    act(() => initial.onPreviewEditingChange?.(false));

    expect((h.historyProps as ReplayDrawerProps).previewEditing).toBe(false);
    expect(JSON.parse(localStorage.getItem('quarto-hub:preferences')!).previewEditing).toBe(false);
  });

  it('binds comments count, attribution generation, and q2-preview control availability', () => {
    renderHistory();
    const comments = [{ id: 'one' }, { id: 'two' }] as unknown as RenderComment[];

    act(() => {
      registration?.setComments(comments);
      registration?.setAttributionGenerating(true);
      registration?.setFormat('q2-preview');
    });

    expect(h.historyProps).toEqual(expect.objectContaining({
      commentsCount: 2,
      attributionGenerating: true,
      attributionDisabled: false,
      commentsDisabled: false,
      previewEditingDisabled: false,
    }));
  });

  it.each([
    { path: 'index.qmd', format: 'revealjs', attributionDisabled: true, commentsDisabled: false, previewEditingDisabled: true, disabled: false },
    { path: 'notes.txt', format: null, attributionDisabled: true, commentsDisabled: true, previewEditingDisabled: true, disabled: false },
    { path: 'figure.png', format: null, attributionDisabled: true, commentsDisabled: true, previewEditingDisabled: true, disabled: true },
  ])('applies format and unavailable gates for $path ($format)', ({ path, format, ...expected }) => {
    renderHistory({ path });

    act(() => registration?.setFormat(format));

    expect(h.historyProps).toEqual(expect.objectContaining(expected));
  });

  it('passes replay state, controls, identities, and statusSlot through', () => {
    const statusSlot = <output data-testid="document-status">Synced</output>;
    renderHistory({ statusSlot });

    expect(h.historyProps?.state).toBe(h.replayState);
    expect(h.historyProps?.controls).toEqual({
      ...h.replayControls,
      exit: expect.any(Function),
      apply: expect.any(Function),
    });
    expect(h.historyProps?.identities).toEqual({ actor: { name: 'A. Author', color: '#123456' } });
    expect(h.historyProps?.statusSlot).toBe(statusSlot);
    expect(screen.getByTestId('document-status')).toHaveTextContent('Synced');
  });

  it('shows a labelled empty placeholder instead of history controls without a file', () => {
    renderHistory({ path: null });

    expect(screen.queryByTestId('replay-drawer')).not.toBeInTheDocument();
    expect(screen.getByLabelText(/history/i)).toHaveTextContent(/no|empty/i);
  });

  it('shows a labelled connecting placeholder', () => {
    renderHistory({ path: null, connecting: true });

    expect(screen.queryByTestId('replay-drawer')).not.toBeInTheDocument();
    expect(screen.getByRole('status', { name: /history/i })).toHaveTextContent(/loading|connecting/i);
  });

  it('keeps a connection error quiet in the history part', () => {
    renderHistory({ path: null, error: 'Could not open project' });

    expect(screen.queryByTestId('replay-drawer')).not.toBeInTheDocument();
    expect(screen.getByLabelText(/history/i)).toHaveTextContent(/loading|connecting|unavailable/i);
    expect(screen.queryByText('Could not open project')).not.toBeInTheDocument();
  });

  it('names ProjectProvider when mounted without its required provider', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});

    expect(() => render(<ProjectHistory />)).toThrow(/ProjectProvider/);
  });
});
