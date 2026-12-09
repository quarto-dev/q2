/**
 * @vitest-environment jsdom
 */

import '@testing-library/jest-dom/vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ReplayControls, ReplayState } from '../hooks/useReplayMode';
import FileActionHostFixture from './FileActionHostFixture';

vi.stubGlobal('matchMedia', (query: string) => ({
  matches: false,
  media: query,
  addEventListener: vi.fn(),
  removeEventListener: vi.fn(),
}));

vi.mock('@quarto/preview-runtime', () => ({
  createFile: vi.fn(async () => ({})),
  createBinaryFile: vi.fn(),
  createFolder: vi.fn(),
  deleteFile: vi.fn(),
  deleteFolder: vi.fn(),
  renameFile: vi.fn(),
  isWasmReady: () => false,
  vfsAddFile: vi.fn(),
}));

vi.mock('../components/DocumentEditor', () => ({ default: () => null }));
vi.mock('../components/render/PreviewRouter', () => ({ default: () => null }));

vi.mock('../services/templateService', () => ({
  discoverTemplates: vi.fn(async () => []),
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
});
