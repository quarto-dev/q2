/**
 * @vitest-environment jsdom
 */

import '@testing-library/jest-dom/vitest';
import { act, cleanup, render, screen } from '@testing-library/react';
import { useLayoutEffect, type ComponentProps } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { FileEntry } from '@quarto/preview-runtime';
import type { Diagnostic, RenderComment } from '@quarto/preview-renderer/types/diagnostic';
import type PreviewRouter from '../components/render/PreviewRouter';
import type { DocumentEditorHandle } from '../components/DocumentEditor';
import type { ReplayControls, ReplayState } from '../hooks/useReplayMode';
import { ProjectPreview } from './parts';
import {
  ProjectProvider,
  type ProjectContextValue,
  type ProjectEditorRegistration,
} from './ProjectProvider';
import { useProject, useProjectEditorRegistration } from './projectContext';
import { FileActionsProvider } from './useFileActions';
import type { ProjectConnection } from './useProjectConnection';

type PreviewRouterProps = ComponentProps<typeof PreviewRouter>;

const h = vi.hoisted(() => ({
  props: null as PreviewRouterProps | null,
  renderCount: 0,
  publishOnPath: null as string | null,
  replayState: null as ReplayState | null,
  replayActiveRef: { current: false },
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
  createFile: vi.fn(),
  createBinaryFile: vi.fn(),
  createFolder: vi.fn(),
  deleteFile: vi.fn(),
  deleteFolder: vi.fn(),
  renameFile: vi.fn(),
  isWasmReady: () => false,
  vfsAddFile: vi.fn(),
}));

vi.mock('../components/DocumentEditor', () => ({ default: () => null }));

function MockPreviewRouter(props: PreviewRouterProps) {
  useLayoutEffect(() => {
    h.props = props;
    h.renderCount += 1;
  });
  const path = props.currentFile?.path ?? null;
  const {
    onDiagnosticsChange,
    onCommentsChange,
    onFormatChange,
    onPreviewModeChange,
    onAstChange,
    onSlideChange,
    onAttributionGeneratingChange,
  } = props;
  useLayoutEffect(() => {
    if (h.publishOnPath !== path) return;
    onDiagnosticsChange?.([{ title: 'New file diagnostic' } as Diagnostic]);
    onCommentsChange?.([{ id: 'new-comment' }] as unknown as RenderComment[]);
    onFormatChange?.('q2-preview');
    onPreviewModeChange?.({ mode: 'dom' });
    onAstChange?.('{"new":true}');
    onSlideChange?.(2);
    onAttributionGeneratingChange?.(true);
  }, [
    path,
    onDiagnosticsChange,
    onCommentsChange,
    onFormatChange,
    onPreviewModeChange,
    onAstChange,
    onSlideChange,
    onAttributionGeneratingChange,
  ]);
  return <div data-testid="preview-router" />;
}

vi.mock('../components/render/PreviewRouter', () => ({
  default: MockPreviewRouter,
}));

vi.mock('../components/NewFileDialog', () => ({
  default: ({ initialFilename }: { initialFilename: string }) => (
    <div role="dialog" aria-label="New file">{initialFilename}</div>
  ),
}));

vi.mock('../hooks/useReplayMode', () => {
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
  return {
    useReplayMode: () => ({
      state: h.replayState,
      controls,
      isActiveRef: h.replayActiveRef,
    }),
  };
});

const project = {
  id: 'project-preview',
  indexDocId: 'project-preview-index',
  syncServer: '/ws',
  description: 'Preview project',
  createdAt: '2026-12-09T00:00:00.000Z',
  lastAccessed: '2026-12-09T00:00:00.000Z',
};

const indexFile = { path: 'index.qmd', docId: 'doc-index' };
const nextFile = { path: 'next.qmd', docId: 'doc-next' };

function connectionWith(files: FileEntry[] = [indexFile, nextFile]): ProjectConnection {
  return {
    project,
    files,
    folders: [],
    fileContents: new Map(files.map((file) => [file.path, `# ${file.path}`])),
    binaryFileVersions: new Map(),
    identities: { actor: { name: 'A. Author', color: '#123456' } },
    captures: {},
    isOnline: true,
    error: null,
  };
}

let session: ProjectContextValue | null = null;
let registration: ProjectEditorRegistration | null = null;

function SessionCapture() {
  const nextSession = useProject();
  const nextRegistration = useProjectEditorRegistration();
  useLayoutEffect(() => {
    session = nextSession;
    registration = nextRegistration;
  });
  return null;
}

function renderPreview(
  connection = connectionWith(),
  options: { fileActions?: boolean; attributionBranchId?: string | null } = {},
) {
  const parts = (
    <>
      <SessionCapture />
      <ProjectPreview {...{ attributionBranchId: options.attributionBranchId }} />
    </>
  );
  return render(
    <ProjectProvider connection={connection}>
      {options.fileActions ? <FileActionsProvider>{parts}</FileActionsProvider> : parts}
    </ProjectProvider>,
  );
}

function inactiveReplay(): ReplayState {
  return {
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
}

beforeEach(() => {
  h.props = null;
  h.renderCount = 0;
  h.publishOnPath = null;
  h.replayState = inactiveReplay();
  h.replayActiveRef.current = false;
  session = null;
  registration = null;
  localStorage.clear();
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe('ProjectPreview production wiring', () => {
  it('routes render diagnostics, comments, format, mode, WASM, AST, slide, and attribution updates through the session', () => {
    const hostComments = vi.fn();
    const hostFormat = vi.fn();
    render(
      <ProjectProvider connection={connectionWith()}>
        <SessionCapture />
        <ProjectPreview onCommentsChange={hostComments} onFormatChange={hostFormat} />
      </ProjectProvider>,
    );
    const props = h.props as PreviewRouterProps;
    const diagnostics = [{ title: 'Bad input', kind: 'error' } as Diagnostic];
    const comments = [{ id: 'comment-1' }, { id: 'comment-2' }] as unknown as RenderComment[];

    act(() => props.onDiagnosticsChange(diagnostics));
    expect(session?.diagnostics).toBe(diagnostics);

    act(() => props.onCommentsChange?.(comments));
    expect(session?.comments).toBe(comments);
    expect(session?.outstandingCommentCount).toBe(2);
    expect(hostComments).toHaveBeenCalledExactlyOnceWith(comments);

    act(() => props.onFormatChange?.('q2-preview'));
    expect(session?.format).toBe('q2-preview');
    expect(hostFormat).toHaveBeenCalledExactlyOnceWith('q2-preview');

    act(() => props.onPreviewModeChange?.({ mode: 'react', format: 'q2-preview' }));
    expect(session?.previewMode).toEqual({ mode: 'react', format: 'q2-preview' });

    act(() => props.onWasmStatusChange?.('error', 'renderer failed'));
    expect(session?.wasmStatus).toBe('error');
    expect(session?.wasmError).toBe('renderer failed');

    act(() => props.onAstChange?.('{"blocks":[]}'));
    expect(session?.astJson).toBe('{"blocks":[]}');

    act(() => props.onSlideChange?.(4));
    expect(session?.currentSlideIndex).toBe(4);

    act(() => props.onAttributionGeneratingChange?.(true));
    expect(session?.attributionGenerating).toBe(true);
  });

  it('registers replay, restore, ratio, and focus functions in the shared refs', () => {
    renderPreview();
    const props = h.props as PreviewRouterProps;
    const replayScroll = vi.fn();
    const restoreScroll = vi.fn();
    const setRatio = vi.fn();
    const focus = vi.fn(() => true);

    act(() => {
      props.onRegisterReplayScroll?.(replayScroll);
      props.onRegisterRestoreScroll?.(restoreScroll);
      props.onRegisterScrollToLine?.(restoreScroll);
      props.onRegisterSetScrollRatio?.(setRatio);
      props.onRegisterFocus?.(focus);
    });

    expect(registration?.previewReplayScrollRef.current).toBe(replayScroll);
    expect(registration?.previewRestoreScrollRef.current).toBe(restoreScroll);
    expect(registration?.previewSetScrollRatioRef.current).toBe(setRatio);
    expect(registration?.previewFocusRef.current).toBe(focus);
    expect(props.editorHasFocusRef).toBe(registration?.editorHasFocusRef);
  });

  it('preserves link anchors, pushes history, and synchronizes the selected content immediately', () => {
    const onNavigateToFile = vi.fn();
    render(
      <ProjectProvider connection={connectionWith()} onNavigateToFile={onNavigateToFile}>
        <SessionCapture />
        <ProjectPreview />
      </ProjectProvider>,
    );

    act(() => (h.props as PreviewRouterProps).onFileChange(nextFile, 'section-2'));

    expect(onNavigateToFile).toHaveBeenCalledExactlyOnceWith('next.qmd', {
      anchor: 'section-2',
      replace: false,
    });
    expect(session?.currentFile).toBe(nextFile);
    expect(session?.content).toBe('# next.qmd');
    expect((h.props as PreviewRouterProps).content).toBe('# next.qmd');
  });

  it('clears diagnostics when preview navigation changes the file', () => {
    renderPreview();
    const diagnostic = { title: 'Old file diagnostic' } as Diagnostic;
    act(() => (h.props as PreviewRouterProps).onDiagnosticsChange([diagnostic]));
    expect(session?.diagnostics).toEqual([diagnostic]);

    act(() => (h.props as PreviewRouterProps).onFileChange(nextFile));

    expect(session?.currentFile).toBe(nextFile);
    expect(session?.diagnostics).toEqual([]);
  });

  it('resets file-scoped preview state on navigation while retaining WASM state and preferences', () => {
    renderPreview();
    const props = h.props as PreviewRouterProps;
    const comments = [{ id: 'old-comment' }] as unknown as RenderComment[];
    act(() => {
      props.onDiagnosticsChange([{ title: 'Old diagnostic' } as Diagnostic]);
      props.onCommentsChange?.(comments);
      props.onFormatChange?.('revealjs');
      props.onPreviewModeChange?.({ mode: 'react', format: 'revealjs' });
      props.onAstChange?.('{"old":true}');
      props.onSlideChange?.(4);
      props.onAttributionGeneratingChange?.(true);
      props.onWasmStatusChange?.('error', 'renderer unavailable');
      registration?.setAttributionOn(true);
      registration?.setCommentsMode('hide');
    });
    expect(session?.contentVersion).toBe(1);

    act(() => (h.props as PreviewRouterProps).onFileChange(nextFile));

    expect(session?.currentFile).toBe(nextFile);
    expect(session?.diagnostics).toEqual([]);
    expect(session?.comments).toEqual([]);
    expect(session?.outstandingCommentCount).toBe(0);
    expect(session?.astJson).toBeNull();
    expect(session?.contentVersion).toBe(0);
    expect(session?.format).toBeNull();
    expect(session?.previewMode).toEqual({ mode: 'dom' });
    expect(session?.currentSlideIndex).toBe(0);
    expect(session?.attributionGenerating).toBe(false);
    expect(session?.wasmStatus).toBe('error');
    expect(session?.wasmError).toBe('renderer unavailable');
    expect(session?.replay.attributionOn).toBe(true);
    expect(session?.replay.commentsMode).toBe('hide');
  });

  it('retains output published by the new file during its mount effects', () => {
    renderPreview();
    h.publishOnPath = nextFile.path;

    act(() => (h.props as PreviewRouterProps).onFileChange(nextFile));

    expect(session?.currentFile).toBe(nextFile);
    expect(session?.diagnostics).toEqual([{ title: 'New file diagnostic' }]);
    expect(session?.comments).toEqual([{ id: 'new-comment' }]);
    expect(session?.format).toBe('q2-preview');
    expect(session?.astJson).toBe('{"new":true}');
    expect(session?.currentSlideIndex).toBe(2);
    expect(session?.attributionGenerating).toBe(true);
  });

  it('does not re-render the preview for diagnostics, comments, or AST updates', () => {
    render(
      <ProjectProvider connection={connectionWith()}>
        <ProjectPreview />
      </ProjectProvider>,
    );
    const props = h.props as PreviewRouterProps;
    const before = h.renderCount;

    act(() => {
      props.onDiagnosticsChange([{ title: 'New diagnostic' } as Diagnostic]);
      props.onCommentsChange?.([{ id: 'new-comment' }] as unknown as RenderComment[]);
      props.onAstChange?.('{"new":true}');
    });

    expect(h.renderCount).toBe(before);

    act(() => props.onSlideChange?.(3));
    expect(h.renderCount).toBe(before + 1);
    expect((h.props as PreviewRouterProps).currentSlideIndex).toBe(3);
  });

  it('forwards the session slide index and the active attribution branch', () => {
    renderPreview(connectionWith(), { attributionBranchId: 'branch-draft' });
    expect((h.props as PreviewRouterProps).attributionBranchId).toBe('branch-draft');
    expect((h.props as PreviewRouterProps).currentSlideIndex).toBe(0);

    act(() => (h.props as PreviewRouterProps).onSlideChange?.(3));

    expect((h.props as PreviewRouterProps).currentSlideIndex).toBe(3);
  });

  it('reuses Monaco undo history for content rewrites when an editor is registered', () => {
    renderPreview();
    const rewriteContent = vi.fn();
    registration!.editorHandleRef.current = {
      editor: {} as DocumentEditorHandle['editor'],
      applyingRemoteRef: { current: false },
      setContent: vi.fn(),
      rewriteContent,
    };

    act(() => (h.props as PreviewRouterProps).onContentRewrite('# Rewritten'));

    expect(rewriteContent).toHaveBeenCalledExactlyOnceWith('# Rewritten');
  });

  it('writes content through the runtime when Monaco is not mounted', async () => {
    const runtime = await import('@quarto/preview-runtime');
    const changes = [{ insert: ' rewritten' }];
    vi.mocked(runtime.getFileContent).mockReturnValue('# index.qmd');
    vi.mocked(runtime.diffToEditorChanges).mockReturnValue(changes as never);
    renderPreview();

    act(() => (h.props as PreviewRouterProps).onContentRewrite('# index.qmd rewritten'));

    expect(runtime.getFileContent).toHaveBeenCalledExactlyOnceWith('index.qmd');
    expect(runtime.diffToEditorChanges).toHaveBeenCalledExactlyOnceWith('# index.qmd', '# index.qmd rewritten');
    expect(runtime.applyEditorOperations).toHaveBeenCalledExactlyOnceWith('index.qmd', changes);
  });

  it('does not write an unmounted branch preview rewrite through the main document', async () => {
    const runtime = await import('@quarto/preview-runtime');
    vi.mocked(runtime.getFileContent).mockReturnValue('# Branch');
    vi.mocked(runtime.diffToEditorChanges).mockReturnValue([{ insert: ' rewrite' }] as never);
    renderPreview(connectionWith(), { attributionBranchId: 'branch-draft' });

    act(() => (h.props as PreviewRouterProps).onContentRewrite('# Branch rewrite'));

    expect(runtime.getFileContent).not.toHaveBeenCalled();
    expect(runtime.applyEditorOperations).not.toHaveBeenCalled();
  });

  it('omits the unresolved-link create callback without FileActionsProvider', () => {
    renderPreview();

    expect((h.props as PreviewRouterProps).onOpenNewFileDialog).toBeUndefined();
  });

  it('opens the provider-owned create dialog for an unresolved project link', async () => {
    renderPreview(connectionWith(), { fileActions: true });
    const openNewFile = (h.props as PreviewRouterProps).onOpenNewFileDialog;
    expect(openNewFile).toBeTypeOf('function');

    act(() => openNewFile?.('missing.qmd'));

    expect(await screen.findByRole('dialog', { name: 'New file' })).toHaveTextContent('missing.qmd');
  });

  it.each(['figure.png', 'notes.txt'])('keeps %s out of the preview renderer and shows an empty placeholder', (path) => {
    renderPreview(connectionWith([{ path, docId: `doc-${path}` }]));

    expect(screen.queryByTestId('preview-router')).not.toBeInTheDocument();
    expect(screen.getByLabelText(/preview/i)).toHaveTextContent(/no|empty|unavailable/i);
  });
});
