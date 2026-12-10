/**
 * @vitest-environment jsdom
 */

import '@testing-library/jest-dom/vitest';
import { act, cleanup, render, screen } from '@testing-library/react';
import { useLayoutEffect } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type * as Monaco from 'monaco-editor';
import type { FileEntry } from '@quarto/preview-runtime';
import type { Diagnostic } from '@quarto/preview-renderer/types/diagnostic';
import type { PresenceState } from '../services/presenceService';
import type { DocumentEditorHandle, DocumentEditorProps } from '../components/DocumentEditor';
import type { ReplayControls, ReplayState } from '../hooks/useReplayMode';
import { ProjectDocument } from './parts';
import {
  ProjectProvider,
  type ProjectContextValue,
  type ProjectEditorRegistration,
} from './ProjectProvider';
import { useProject, useProjectEditorRegistration } from './projectContext';
import { FileActionsProvider } from './useFileActions';
import { useFileActions, type FileActions } from './fileActionsContext';
import type { ProjectConnection } from './useProjectConnection';

const h = vi.hoisted(() => ({
  props: null as DocumentEditorProps | null,
  handle: null as DocumentEditorHandle | null,
  replayState: null as ReplayState | null,
  replayActiveRef: { current: false },
  astJson: undefined as string | null | undefined,
  getSlideForLine: vi.fn(),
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
      React.useLayoutEffect(() => { h.props = props; });
      React.useImperativeHandle(ref, () => h.handle as DocumentEditorHandle);
      return <div data-testid="document-editor" />;
    }),
  };
});

vi.mock('../hooks/useCursorToSlide', () => ({
  useCursorToSlide: (astJson: string | null) => {
    h.astJson = astJson;
    return h.getSlideForLine;
  },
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
  id: 'project-document',
  indexDocId: 'project-document-index',
  syncServer: '/ws',
  description: 'Document project',
  createdAt: '2026-12-09T00:00:00.000Z',
  lastAccessed: '2026-12-09T00:00:00.000Z',
};

function connectionWith(files: FileEntry[]): ProjectConnection {
  return {
    project,
    files,
    folders: [],
    fileContents: new Map(files.map((file) => [file.path, '# Live'])),
    binaryFileVersions: new Map(),
    identities: {},
    captures: {},
    isOnline: true,
    error: null,
  };
}

function replayState(isActive: boolean): ReplayState {
  return {
    isActive,
    historyLength: isActive ? 2 : 0,
    currentIndex: isActive ? 1 : 0,
    isPlaying: false,
    playbackSpeed: 1,
    currentContent: isActive ? '# Historical' : '',
    currentHeads: isActive ? ['head-1'] : null,
    timestamp: null,
    actor: null,
    chunkActors: [],
  };
}

let session: ProjectContextValue | null = null;
let registration: ProjectEditorRegistration | null = null;
let fileActions: FileActions | null = null;

function SessionCapture() {
  const nextSession = useProject();
  const nextRegistration = useProjectEditorRegistration();
  useLayoutEffect(() => {
    session = nextSession;
    registration = nextRegistration;
  });
  return null;
}

function FileActionsCapture() {
  const nextActions = useFileActions();
  useLayoutEffect(() => { fileActions = nextActions; });
  return null;
}

function renderDocument(
  children = <ProjectDocument />,
  files: FileEntry[] = [{ path: 'index.qmd', docId: 'doc-index' }],
  withFileActions = false,
) {
  const parts = <>{children}</>;
  return render(
    <ProjectProvider connection={connectionWith(files)}>
      <SessionCapture />
      {withFileActions ? (
        <FileActionsProvider>
          <FileActionsCapture />
          {parts}
        </FileActionsProvider>
      ) : parts}
    </ProjectProvider>,
  );
}

interface EditorListeners {
  focus: (() => void) | null;
  blur: (() => void) | null;
  cursor: ((event: { position: { lineNumber: number } }) => void) | null;
}

function fakeEditor() {
  const listeners: EditorListeners = { focus: null, blur: null, cursor: null };
  const domNode = {
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  };
  const container = document.createElement('div');
  const editor = {
    saveViewState: vi.fn(() => null),
    getContainerDomNode: vi.fn(() => container),
    getDomNode: vi.fn(() => domNode),
    onDidFocusEditorText: vi.fn((listener: () => void) => { listeners.focus = listener; }),
    onDidBlurEditorText: vi.fn((listener: () => void) => { listeners.blur = listener; }),
    onDidChangeCursorPosition: vi.fn((listener: EditorListeners['cursor']) => { listeners.cursor = listener; }),
  } as unknown as Monaco.editor.IStandaloneCodeEditor;
  return { editor, listeners, domNode, monaco: {} as typeof Monaco };
}

function mountFakeEditor(fake: ReturnType<typeof fakeEditor>) {
  Object.assign(h.handle!, { editor: fake.editor });
  act(() => (h.props as DocumentEditorProps).onMount?.(fake.editor, fake.monaco));
}

beforeEach(() => {
  session = null;
  registration = null;
  fileActions = null;
  h.props = null;
  h.astJson = undefined;
  h.getSlideForLine.mockReset();
  h.replayState = replayState(false);
  h.replayActiveRef.current = false;
  h.handle = {
    editor: null,
    applyingRemoteRef: { current: false },
    setContent: vi.fn(),
    rewriteContent: vi.fn(),
  };
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe('ProjectDocument callback composition', () => {
  it('composes host mount, content, and presence callbacks with session registration', () => {
    const onMount = vi.fn();
    const onUnmount = vi.fn();
    const onContentChange = vi.fn();
    const onPresenceChange = vi.fn();
    renderDocument(
      <ProjectDocument
        onMount={onMount}
        onUnmount={onUnmount}
        onContentChange={onContentChange}
        onPresenceChange={onPresenceChange}
      />,
    );
    const fake = fakeEditor();

    mountFakeEditor(fake);
    expect(onMount).toHaveBeenCalledExactlyOnceWith(fake.editor, fake.monaco);
    expect(session?.editor).toBe(fake.editor);
    expect(session?.editorReady).toBe(true);

    act(() => (h.props as DocumentEditorProps).onContentChange?.('# Edited'));
    expect(onContentChange).toHaveBeenCalledExactlyOnceWith('# Edited');
    expect(session?.content).toBe('# Edited');

    const presence = [{ peerId: 'peer-1' } as PresenceState];
    act(() => (h.props as DocumentEditorProps).onPresenceChange?.(presence));
    expect(onPresenceChange).toHaveBeenCalledExactlyOnceWith(presence);
    expect(session?.remoteUsers).toBe(presence);

    act(() => (h.props as DocumentEditorProps).onUnmount?.(fake.editor, fake.monaco));
    expect(onUnmount).toHaveBeenCalledExactlyOnceWith(fake.editor, fake.monaco);
    expect(session?.editor).toBeNull();
    expect(session?.editorReady).toBe(false);
  });

  it('forwards the active branch and registers that branch identity', () => {
    renderDocument(<ProjectDocument activeBranchId="branch-draft" />);
    const register = vi.spyOn(registration!, 'registerEditor');
    const fake = fakeEditor();

    mountFakeEditor(fake);

    expect((h.props as DocumentEditorProps).activeBranchId).toBe('branch-draft');
    expect(register).toHaveBeenCalledExactlyOnceWith(fake.editor, h.handle, {
      filePath: 'index.qmd',
      branchId: 'branch-draft',
    });
  });

  it('derives Monaco markers from preview diagnostics', () => {
    renderDocument();
    const diagnostic = {
      title: 'Broken heading',
      kind: 'error',
      code: 'Q-1-1',
      details: [],
      hints: [],
      start_line: 2,
      start_column: 3,
      end_line: 2,
      end_column: 8,
    } as Diagnostic;

    act(() => registration?.setDiagnostics([diagnostic]));

    expect((h.props as DocumentEditorProps).markers).toEqual([expect.objectContaining({
      severity: 8,
      message: 'Broken heading',
      startLineNumber: 2,
      startColumn: 3,
      endLineNumber: 2,
      endColumn: 8,
      code: 'Q-1-1',
      source: 'quarto',
    })]);
  });

  it('forwards preview WASM status to language providers', () => {
    renderDocument();

    act(() => registration?.setWasmStatus('ready', null));

    expect((h.props as DocumentEditorProps).wasmStatus).toBe('ready');
  });

  it('tracks Monaco text focus in the shared preview-scroll ref', () => {
    renderDocument();
    const fake = fakeEditor();
    mountFakeEditor(fake);

    expect(fake.listeners.focus).toBeTypeOf('function');
    expect(fake.listeners.blur).toBeTypeOf('function');
    act(() => fake.listeners.focus?.());
    expect(registration?.editorHasFocusRef.current).toBe(true);
    act(() => fake.listeners.blur?.());
    expect(registration?.editorHasFocusRef.current).toBe(false);
  });

  it('maps zero-based AST source lines from Monaco cursor events to the current slide', () => {
    h.getSlideForLine.mockReturnValue(2);
    renderDocument();
    act(() => registration?.setAstJson('{"deck":true}'));
    const fake = fakeEditor();
    mountFakeEditor(fake);

    expect(h.astJson).toBe('{"deck":true}');
    expect(fake.listeners.cursor).toBeTypeOf('function');
    act(() => fake.listeners.cursor?.({ position: { lineNumber: 4 } }));

    expect(h.getSlideForLine).toHaveBeenCalledExactlyOnceWith(3);
    expect(session?.currentSlideIndex).toBe(2);
  });

  it('adds and removes editor drop listeners when FileActionsProvider is present', () => {
    renderDocument(<ProjectDocument />, undefined, true);
    const fake = fakeEditor();
    mountFakeEditor(fake);

    expect(fake.domNode.addEventListener).toHaveBeenCalledWith('dragover', fileActions?.onEditorDragOver);
    expect(fake.domNode.addEventListener).toHaveBeenCalledWith('dragleave', fileActions?.onEditorDragLeave);
    expect(fake.domNode.addEventListener).toHaveBeenCalledWith('drop', fileActions?.onEditorDrop);

    act(() => (h.props as DocumentEditorProps).onUnmount?.(fake.editor, fake.monaco));

    expect(fake.domNode.removeEventListener).toHaveBeenCalledWith('dragover', fileActions?.onEditorDragOver);
    expect(fake.domNode.removeEventListener).toHaveBeenCalledWith('dragleave', fileActions?.onEditorDragLeave);
    expect(fake.domNode.removeEventListener).toHaveBeenCalledWith('drop', fileActions?.onEditorDrop);
  });

  it('passes replay state and its synchronous guard to DocumentEditor', () => {
    h.replayState = replayState(true);
    h.replayActiveRef.current = true;
    renderDocument();

    expect((h.props as DocumentEditorProps).readOnly).toBe(true);
    expect((h.props as DocumentEditorProps).replayIsActive).toBe(true);
    expect((h.props as DocumentEditorProps).replayActiveRef).toBe(h.replayActiveRef);
  });

  it('mounts no Monaco without a file and shows a labelled empty placeholder', () => {
    renderDocument(<ProjectDocument />, []);

    expect(screen.queryByTestId('document-editor')).not.toBeInTheDocument();
    expect(h.props).toBeNull();
    expect(screen.getByLabelText(/document/i)).toHaveTextContent(/no|empty/i);
  });
});
