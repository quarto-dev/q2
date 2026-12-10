/**
 * @vitest-environment jsdom
 */

import { act, cleanup, render } from '@testing-library/react';
import { useLayoutEffect } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { FileEntry } from '@quarto/preview-runtime';
import type { Diagnostic } from '@quarto/preview-renderer/types/diagnostic';
import type { PresenceState } from '../services/presenceService';
import type { DocumentEditorHandle, DocumentEditorProps } from '../components/DocumentEditor';
import type { ReplayControls, ReplayState } from '../hooks/useReplayMode';
import { ProjectDocument } from './parts';
import { ProjectProvider, type ProjectEditorRegistration } from './ProjectProvider';
import {
  useProjectContent,
  useProjectEditorRegistration,
  useProjectFiles,
  useProjectPresence,
  useProjectPreviewData,
  useProjectPreviewOutput,
  useProjectPreviewStatus,
  useProjectReplay,
  useProjectSelection,
  useProjectSlide,
} from './projectContext';
import type { ProjectConnection } from './useProjectConnection';

const documentHarness = vi.hoisted(() => ({
  props: null as DocumentEditorProps | null,
}));

vi.mock('@quarto/preview-runtime', () => ({
  applyEditorOperations: vi.fn(),
  diffToEditorChanges: vi.fn(),
  getFileContent: vi.fn(),
  isWasmReady: () => false,
  vfsAddFile: vi.fn(),
}));

vi.mock('../components/themeContext', () => ({
  useTheme: () => ({ effectiveTheme: 'light' }),
}));

vi.mock('../components/render/PreviewRouter', () => ({
  default: () => null,
}));

vi.mock('../components/DocumentEditor', async () => {
  const React = await import('react');
  return {
    default: React.forwardRef<DocumentEditorHandle, DocumentEditorProps>((props, ref) => {
      React.useLayoutEffect(() => {
        documentHarness.props = props;
      });
      React.useImperativeHandle(ref, () => ({
        editor: null,
        applyingRemoteRef: { current: false },
        setContent: vi.fn(),
        rewriteContent: vi.fn(),
      }));
      return null;
    }),
  };
});

vi.mock('../hooks/useReplayMode', async () => {
  const React = await import('react');
  const initial: ReplayState = {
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
  return {
    useReplayMode: () => {
      const [state, setState] = React.useState(initial);
      const isActiveRef = React.useRef(false);
      const controls = React.useMemo<ReplayControls>(() => ({
        enter: vi.fn(),
        exit: vi.fn(),
        apply: vi.fn(),
        seekTo: (currentIndex) => {
          isActiveRef.current = true;
          setState((previous) => ({
            ...previous,
            isActive: true,
            currentIndex,
            currentContent: `Historical ${currentIndex}`,
          }));
        },
        seekToStart: vi.fn(),
        seekToEnd: vi.fn(),
        play: vi.fn(),
        pause: vi.fn(),
        stepForward: vi.fn(),
        stepBackward: vi.fn(),
        cycleSpeed: vi.fn(),
        getTimestampAtIndex: vi.fn(() => null),
      }), []);
      return { state, controls, isActiveRef };
    },
  };
});

const counts = {
  files: 0,
  selection: 0,
  content: 0,
  presence: 0,
  replay: 0,
  status: 0,
  output: 0,
  slide: 0,
};

let registration: ProjectEditorRegistration | null = null;
let replay: ReturnType<typeof useProjectReplay> | null = null;
let previewStatus: ReturnType<typeof useProjectPreviewStatus> | null = null;
let publicSlideIndex: number | undefined;

function useCount(slice: keyof typeof counts) {
  useLayoutEffect(() => {
    counts[slice] += 1;
  });
}

function FilesConsumer() { useProjectFiles(); useCount('files'); return null; }
function SelectionConsumer() { useProjectSelection(); useCount('selection'); return null; }
function ContentConsumer() { useProjectContent(); useCount('content'); return null; }
function PresenceConsumer() { useProjectPresence(); useCount('presence'); return null; }
function ReplayConsumer() { useProjectReplay(); useCount('replay'); return null; }
function StatusConsumer() { useProjectPreviewStatus(); useCount('status'); return null; }
function OutputConsumer() { useProjectPreviewData(); useCount('output'); return null; }
function SlideConsumer() { useProjectSlide(); useCount('slide'); return null; }
function PublicOutputConsumer() {
  const output = useProjectPreviewOutput() as ReturnType<typeof useProjectPreviewOutput> & {
    currentSlideIndex: number;
  };
  useLayoutEffect(() => {
    publicSlideIndex = output.currentSlideIndex;
  }, [output.currentSlideIndex]);
  return null;
}

const consumers = {
  files: FilesConsumer,
  selection: SelectionConsumer,
  content: ContentConsumer,
  presence: PresenceConsumer,
  replay: ReplayConsumer,
  status: StatusConsumer,
  output: OutputConsumer,
  slide: SlideConsumer,
};

function Consumer({ slice }: { slice: keyof typeof counts }) {
  const Component = consumers[slice];
  return <Component />;
}

function SessionCapture() {
  const nextRegistration = useProjectEditorRegistration();
  const nextReplay = useProjectReplay();
  const nextPreviewStatus = useProjectPreviewStatus();
  useLayoutEffect(() => {
    registration = nextRegistration;
    replay = nextReplay;
    previewStatus = nextPreviewStatus;
  }, [nextRegistration, nextReplay, nextPreviewStatus]);
  return null;
}

function connectionWith(files: FileEntry[]): ProjectConnection {
  return {
    project: {
      id: 'project-slices',
      indexDocId: 'project-slices-index',
      syncServer: '/ws',
      description: 'Slice project',
      createdAt: '2026-12-09T00:00:00.000Z',
      lastAccessed: '2026-12-09T00:00:00.000Z',
    },
    files,
    folders: [],
    fileContents: new Map([['index.qmd', '# Live']]),
    binaryFileVersions: new Map(),
    identities: {},
    captures: {},
    isOnline: true,
    error: null,
  };
}

function renderSession() {
  return render(
    <ProjectProvider connection={connectionWith([{ path: 'index.qmd', docId: 'doc-index' }])}>
      <SessionCapture />
      <ProjectDocument />
      <Consumer slice="files" />
      <Consumer slice="selection" />
      <Consumer slice="content" />
      <Consumer slice="presence" />
      <Consumer slice="replay" />
      <Consumer slice="status" />
      <Consumer slice="output" />
      <Consumer slice="slide" />
    </ProjectProvider>,
  );
}

function snapshot() {
  return { ...counts };
}

function expectDelta(before: ReturnType<typeof snapshot>, slice: keyof typeof counts, expected: number) {
  expect(counts[slice] - before[slice], slice).toBe(expected);
}

beforeEach(() => {
  for (const key of Object.keys(counts) as Array<keyof typeof counts>) counts[key] = 0;
  registration = null;
  replay = null;
  previewStatus = null;
  publicSlideIndex = undefined;
  documentHarness.props = null;
});

afterEach(cleanup);

describe('ProjectProvider session slice render contracts', () => {
  it('typing re-renders only live-content consumers', () => {
    renderSession();
    const before = snapshot();

    act(() => documentHarness.props?.onContentChange?.('# Edited'));

    expectDelta(before, 'content', 1);
    for (const slice of ['files', 'selection', 'presence', 'replay', 'status', 'output', 'slide'] as const) {
      expectDelta(before, slice, 0);
    }
  });

  it('a peer cursor move re-renders only presence consumers', () => {
    renderSession();
    const before = snapshot();
    const users = [{ peerId: 'peer-1' } as PresenceState];

    act(() => documentHarness.props?.onPresenceChange?.(users));

    expectDelta(before, 'presence', 1);
    for (const slice of ['files', 'selection', 'content', 'replay', 'status', 'output', 'slide'] as const) {
      expectDelta(before, slice, 0);
    }
  });

  it('a replay scrub leaves live and unrelated slices untouched', () => {
    renderSession();
    const before = snapshot();

    act(() => replay?.controls.seekTo(1));

    expectDelta(before, 'replay', 1);
    for (const slice of ['files', 'selection', 'content', 'presence', 'status', 'output', 'slide'] as const) {
      expectDelta(before, slice, 0);
    }
  });

  it('a replay scrub updates changed output but not live content or equal preview status', () => {
    renderSession();
    const previousStatus = previewStatus;
    const before = snapshot();
    const diagnostics = [{ title: 'Historical diagnostic' } as Diagnostic];

    act(() => {
      replay?.controls.seekTo(1);
      registration?.setDiagnostics(diagnostics);
      registration?.setAstJson('{"blocks":[]}');
      registration?.setComments([]);
      registration?.setPreviewMode({ mode: 'dom' });
    });

    expectDelta(before, 'replay', 1);
    expectDelta(before, 'output', 1);
    for (const slice of ['files', 'selection', 'content', 'presence', 'status', 'slide'] as const) {
      expectDelta(before, slice, 0);
    }
    expect(previewStatus).toBe(previousStatus);
  });

  it('re-renders preview-status consumers only for a discrete status change', () => {
    renderSession();
    const before = snapshot();

    act(() => registration?.setFormat('q2-preview'));

    expectDelta(before, 'status', 1);
    for (const slice of ['files', 'selection', 'content', 'presence', 'replay', 'output', 'slide'] as const) {
      expectDelta(before, slice, 0);
    }
  });

  it('preserves currentSlideIndex on the public preview-output contract', () => {
    render(
      <ProjectProvider connection={connectionWith([{ path: 'index.qmd', docId: 'doc-index' }])}>
        <SessionCapture />
        <PublicOutputConsumer />
      </ProjectProvider>,
    );

    act(() => registration?.setCurrentSlideIndex(3));

    expect(publicSlideIndex).toBe(3);
  });

  it('re-renders only slide consumers when the current slide changes', () => {
    renderSession();
    const before = snapshot();

    act(() => registration?.setCurrentSlideIndex(3));

    expectDelta(before, 'slide', 1);
    for (const slice of ['files', 'selection', 'content', 'presence', 'replay', 'status', 'output'] as const) {
      expectDelta(before, slice, 0);
    }
  });
});
