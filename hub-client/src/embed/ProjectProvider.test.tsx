/**
 * Characterization tests for the current self-connecting ProjectProvider.
 *
 * @vitest-environment jsdom
 */

import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactNode } from 'react';
import type { FileEntry } from '@quarto/preview-runtime';
import { useReplayMode, type ReplayControls, type ReplayState } from '../hooks/useReplayMode';
import { ProjectProvider, useProject } from './ProjectProvider';
import {
  useProjectConnection,
  type ProjectConnection,
  type ProjectConnectionOptions,
} from './useProjectConnection';

vi.mock('@quarto/preview-runtime', () => ({
  isWasmReady: () => false,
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

function connectionWith(files: FileEntry[]): ProjectConnection {
  return {
    project: null,
    files,
    folders: [],
    fileContents: new Map(),
    binaryFileVersions: new Map(),
    identities: {},
    captures: {},
    isOnline: false,
    error: null,
  };
}

function renderProvider(initialFiles: FileEntry[], initialFile?: string) {
  let connection = connectionWith(initialFiles);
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

beforeEach(() => {
  mockUseProjectConnection.mockReset();
  mockUseReplayMode.mockReset();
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

  it('falls back to the first file without an index.md preference', () => {
    const { result } = renderProvider(files('notes.txt', 'index.md'));

    expect(result.current.currentFile).toEqual(file('notes.txt'));
  });

  it('falls back to the first file without an any-.md preference', () => {
    const { result } = renderProvider(files('notes.txt', 'chapter.md'));

    expect(result.current.currentFile).toEqual(file('notes.txt'));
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

  it('falls back when the selected file is deleted and reselects it if it returns', () => {
    const { result, setFiles } = renderProvider(
      files('index.qmd', 'chapter.qmd'),
      'chapter.qmd',
    );

    setFiles(files('index.qmd'));
    expect(result.current.currentFile).toEqual(file('index.qmd'));

    setFiles(files('index.qmd', 'chapter.qmd'));
    expect(result.current.currentFile).toEqual(file('chapter.qmd'));
  });

  it('re-derives defaults through staggered arrivals instead of latching the first fallback', () => {
    const { result, setFiles } = renderProvider([]);

    expect(result.current.currentFile).toBeNull();

    setFiles(files('notes.txt', 'index.md'));
    expect(result.current.currentFile).toEqual(file('notes.txt'));

    setFiles(files('notes.txt', 'index.md', 'chapter.qmd'));
    expect(result.current.currentFile).toEqual(file('chapter.qmd'));

    setFiles(files('notes.txt', 'index.md', 'chapter.qmd', 'index.qmd'));
    expect(result.current.currentFile).toEqual(file('index.qmd'));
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
});
