/**
 * @vitest-environment jsdom
 */

import '@testing-library/jest-dom/vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReplayControls, ReplayState } from '../hooks/useReplayMode';
import { ProjectConnectionStatus } from './parts';
import { ProjectProvider } from './ProjectProvider';
import type { ProjectConnection } from './useProjectConnection';

const h = vi.hoisted(() => ({
  currentFilePath: undefined as string | null | undefined,
  mounts: 0,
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

vi.mock('../components/ConnectionStatusDialog', () => ({
  ConnectionStatusPanel: ({ currentFilePath }: { currentFilePath?: string | null }) => {
    h.currentFilePath = currentFilePath;
    h.mounts += 1;
    return <output data-testid="connection-status-panel">Connection details</output>;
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
  return { useReplayMode: () => ({ state, controls, isActiveRef: { current: false } }) };
});

const project = {
  id: 'project-connection-status',
  indexDocId: 'project-connection-status-index',
  syncServer: '/ws',
  description: 'Connection status project',
  createdAt: '2026-12-09T00:00:00.000Z',
  lastAccessed: '2026-12-09T00:00:00.000Z',
};

function connection({
  path = 'chapter.qmd',
  connecting = false,
  error = null,
}: {
  path?: string | null;
  connecting?: boolean;
  error?: string | null;
} = {}): ProjectConnection {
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

function renderStatus(connectionValue = connection()) {
  return render(
    <ProjectProvider connection={connectionValue}>
      <ProjectConnectionStatus />
    </ProjectProvider>,
  );
}

beforeEach(() => {
  h.currentFilePath = undefined;
  h.mounts = 0;
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('ProjectConnectionStatus', () => {
  it('renders only the panel for external-host chrome and binds the selected document', () => {
    const { container } = renderStatus();

    expect(screen.getByTestId('connection-status-panel')).toHaveTextContent('Connection details');
    expect(h.currentFilePath).toBe('chapter.qmd');
    expect(container.querySelector('[role="dialog"]')).toBeNull();
  });

  it('shows a labelled connecting placeholder without mounting the panel', () => {
    renderStatus(connection({ path: null, connecting: true }));

    expect(h.mounts).toBe(0);
    expect(screen.getByRole('status', { name: /connection/i })).toHaveTextContent(/loading|connecting/i);
  });

  it('keeps the connection-error state quiet and leaves the message to host chrome', () => {
    renderStatus(connection({ path: null, error: 'Could not open project' }));

    expect(h.mounts).toBe(0);
    expect(screen.getByLabelText(/connection/i)).toHaveTextContent(/unavailable|loading|connecting/i);
    expect(screen.queryByText('Could not open project')).not.toBeInTheDocument();
  });

  it('shows a labelled empty placeholder when there is no document', () => {
    renderStatus(connection({ path: null }));

    expect(h.mounts).toBe(0);
    expect(screen.getByLabelText(/connection/i)).toHaveTextContent(/no|empty/i);
  });

  it('names ProjectProvider when mounted without its required provider', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});

    expect(() => render(<ProjectConnectionStatus />)).toThrow(/ProjectProvider/);
  });
});
