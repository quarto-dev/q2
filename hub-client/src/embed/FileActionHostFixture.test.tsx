/**
 * @vitest-environment jsdom
 */

import '@testing-library/jest-dom/vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { vfsAddFile } from '@quarto/preview-runtime';
import type { ReplayControls, ReplayState } from '../hooks/useReplayMode';
import FileActionHostFixture from './FileActionHostFixture';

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
  getFileHandle: vi.fn(() => null),
  getIndexHandle: vi.fn(() => null),
  getConnectionInfo: vi.fn(() => null),
  createFile: vi.fn(async () => ({})),
  createBinaryFile: vi.fn(),
  createFolder: vi.fn(),
  deleteFile: vi.fn(),
  deleteFolder: vi.fn(),
  renameFile: vi.fn(),
  exportProjectAsZip: vi.fn(() => new Uint8Array()),
  getAuthorId: () => 'test-author',
  initWasm: vi.fn().mockResolvedValue(undefined),
  isWasmReady: () => false,
  vfsAddFile: vi.fn(),
}));

vi.mock('../components/DocumentEditor', () => ({ default: () => null }));
vi.mock('../components/render/PreviewRouter', () => ({ default: () => null }));

vi.mock('../services/templateService', () => ({
  discoverTemplates: vi.fn(async () => []),
}));

vi.mock('../pandoc/useDownloadAs', () => ({
  useDownloadAs: () => ({ available: false }),
}));

vi.mock('../hooks/useDocBranches', () => ({
  useDocBranches: () => ({ branches: [], activeBranchId: null }),
}));

vi.mock('../hooks/useIntelligence', () => ({
  useIntelligence: () => ({ symbols: [], loading: false, error: null, refresh: vi.fn() }),
}));

vi.mock('../hooks/useCursorToSlide', () => ({ useCursorToSlide: () => () => null }));
vi.mock('../hooks/useSlideThumbnails', () => ({ useSlideThumbnails: () => new Map() }));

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

afterEach(cleanup);

describe('selective file-action host', () => {
  it('mounts only the toolbar and gets one provider-owned dialog queue and notification root', async () => {
    render(<FileActionHostFixture />);

    expect(screen.queryByRole('tree')).not.toBeInTheDocument();
    expect(screen.getAllByTestId('file-action-notifications')).toHaveLength(1);

    fireEvent.click(screen.getByRole('button', { name: 'New file' }));

    expect(await screen.findAllByRole('dialog')).toHaveLength(1);
    expect(screen.getByRole('dialog', { name: 'New file' })).toBeInTheDocument();
    expect(screen.getAllByTestId('file-action-notifications')).toHaveLength(1);
  });

  it('composes only host-selected sidebar sections in host-selected order', async () => {
    render(<FileActionHostFixture variant="custom" />);

    expect(Array.from(document.querySelectorAll('.section-label')).map((node) => node.textContent)).toEqual([
      'Settings',
      'Files',
    ]);
    expect(screen.getByRole('tree')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'New file' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /OUTLINE/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /PROJECT/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /STATUS/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /ABOUT/ })).not.toBeInTheDocument();
    expect(document.querySelector('.editor-container')).toBeNull();

    fireEvent.contextMenu(screen.getByRole('treeitem', { name: /index.qmd/ }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete' }));

    expect(await screen.findAllByRole('dialog')).toHaveLength(1);
    expect(screen.getByRole('dialog', { name: 'Delete index.qmd?' })).toBeInTheDocument();
    expect(screen.getAllByTestId('file-action-notifications')).toHaveLength(1);
  });

  it('mounts the full composition without a second file-action owner', async () => {
    render(<FileActionHostFixture variant="editor" />);

    expect(await screen.findByRole('button', { name: /FILES/ })).toBeInTheDocument();
    expect(document.querySelector('.editor-container')).toBeInTheDocument();
    expect(vfsAddFile).toHaveBeenCalledWith('index.qmd', '# Host');
    expect(screen.getByRole('button', { name: /OUTLINE/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /PROJECT/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /STATUS/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /SETTINGS/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /ABOUT/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Share this project' })).toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: /Offline — not synced/ })).toHaveLength(2);
    expect(screen.getAllByTestId('file-action-notifications')).toHaveLength(1);
  });
});
