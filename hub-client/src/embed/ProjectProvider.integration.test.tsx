import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
import { useLayoutEffect } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type {
  ActorIdentity,
  CaptureRef,
  FileEntry,
  setSyncHandlers,
} from '@quarto/preview-runtime';
import { generateColorFromId } from '../services/storage/utils';
import type { DocumentEditorHandle } from '../components/DocumentEditor';
import {
  ProjectProvider,
  type ProjectContextValue,
  type ProjectEditorRegistration,
  type ProjectProviderProps,
} from './ProjectProvider';
import { useProject, useProjectEditorRegistration } from './projectContext';
import type { ProjectConnection } from './useProjectConnection';

type SyncHandlers = Parameters<typeof setSyncHandlers>[0];

const mocks = vi.hoisted(() => ({
  connect: vi.fn(),
  disconnect: vi.fn(),
  getFileContent: vi.fn(),
  setSyncHandlers: vi.fn(),
  updateUserName: vi.fn(),
  updateUserColor: vi.fn(),
  authorIdFromUserId: vi.fn(),
  settings: {
    key: 'identity',
    userId: 'host-user',
    userName: 'Host User',
    userColor: '#447099',
    createdAt: '2026-12-01T00:00:00.000Z',
    updatedAt: '2026-12-01T00:00:00.000Z',
  },
}));

vi.mock('@quarto/preview-runtime', () => ({
  connect: mocks.connect,
  disconnect: mocks.disconnect,
  getFileContent: mocks.getFileContent,
  setSyncHandlers: mocks.setSyncHandlers,
  getFileHandle: vi.fn(() => null),
  updateFileContent: vi.fn(),
  isWasmReady: () => false,
  vfsAddFile: vi.fn(),
}));

vi.mock('../services/userSettings', () => ({
  updateUserName: mocks.updateUserName,
  updateUserColor: mocks.updateUserColor,
  authorIdFromUserId: mocks.authorIdFromUserId,
}));

let current: ProjectContextValue | null = null;
let registration: ProjectEditorRegistration | null = null;

function HostChild() {
  const value = useProject();
  const editorRegistration = useProjectEditorRegistration();
  useLayoutEffect(() => {
    current = value;
    registration = editorRegistration;
  }, [value, editorRegistration]);
  return <output data-testid="host-child">{value.project?.description ?? 'loading'}</output>;
}

function context(): ProjectContextValue {
  if (current === null) throw new Error('Host child did not render');
  return current;
}

function registrationApi(): ProjectEditorRegistration {
  if (registration === null) throw new Error('Host child did not render');
  return registration;
}

function file(path: string): FileEntry {
  return { path, docId: `doc-${path}` };
}

function controlledConnection(overrides: Partial<ProjectConnection> = {}): ProjectConnection {
  return {
    project: {
      id: 'controlled-project',
      indexDocId: 'controlled-index',
      syncServer: '/controlled-ws',
      description: 'Controlled project',
      createdAt: '2026-12-09T00:00:00.000Z',
      lastAccessed: '2026-12-09T00:00:00.000Z',
    },
    files: [file('index.qmd'), file('chapter.qmd')],
    folders: [],
    fileContents: new Map(),
    binaryFileVersions: new Map(),
    identities: {},
    captures: {},
    isOnline: true,
    error: null,
    ...overrides,
  };
}

function renderProvider(overrides: Partial<Omit<ProjectProviderProps, 'children'>> = {}) {
  return render(
    <ProjectProvider syncServer="/ws" indexDocId="index-doc" name="Host project" {...overrides}>
      <HostChild />
    </ProjectProvider>,
  );
}

function handlers(): SyncHandlers {
  expect(mocks.setSyncHandlers).toHaveBeenCalledOnce();
  return mocks.setSyncHandlers.mock.calls[0][0] as SyncHandlers;
}

async function waitForOpen() {
  await waitFor(() => expect(context().project).not.toBeNull());
}

beforeEach(() => {
  current = null;
  registration = null;
  mocks.connect.mockReset().mockResolvedValue([]);
  mocks.disconnect.mockReset().mockResolvedValue(undefined);
  mocks.getFileContent.mockReset().mockReturnValue(null);
  mocks.setSyncHandlers.mockReset();
  mocks.updateUserName.mockReset().mockImplementation(async (name: string) => {
    mocks.settings.userName = name;
    return { ...mocks.settings };
  });
  mocks.updateUserColor.mockReset().mockImplementation(async (color: string) => {
    mocks.settings.userColor = color;
    return { ...mocks.settings };
  });
  mocks.authorIdFromUserId.mockReset().mockImplementation((userId: string) => `author-${userId}`);
  mocks.settings.userName = 'Host User';
  mocks.settings.userColor = '#447099';
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('ProjectProvider controlled connection contract', () => {
  it('never owns connection setup, sync handlers, or teardown', async () => {
    const connection = controlledConnection();
    const view = render(
      <ProjectProvider connection={connection} filePath="chapter.qmd" onNavigateToFile={vi.fn()}>
        <HostChild />
      </ProjectProvider>,
    );

    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(mocks.setSyncHandlers).not.toHaveBeenCalled();
    expect(mocks.connect).not.toHaveBeenCalled();
    expect(context().project).toBe(connection.project);
    expect(context().currentFile).toEqual(file('chapter.qmd'));

    view.unmount();
    expect(mocks.disconnect).not.toHaveBeenCalled();
  });

  it('preserves the session when controlled project metadata first arrives', () => {
    const selected = file('index.qmd');
    const connecting = controlledConnection({ project: null, files: [selected] });
    const loaded = controlledConnection({ files: [selected] });
    const view = render(
      <ProjectProvider connection={connecting}>
        <HostChild />
      </ProjectProvider>,
    );
    act(() => {
      registrationApi().setContent('Draft while metadata loads');
      registrationApi().setDiagnostics([{ title: 'Current draft diagnostic' } as never]);
    });

    view.rerender(
      <ProjectProvider connection={loaded}>
        <HostChild />
      </ProjectProvider>,
    );

    expect(context().currentFile).toBe(selected);
    expect(context().content).toBe('Draft while metadata loads');
    expect(context().diagnostics).toEqual([{ title: 'Current draft diagnostic' }]);
  });

  it('remounts per-project session state when controlled project identity changes', () => {
    const base = controlledConnection();
    const firstFile = { path: 'index.qmd', docId: 'shared-doc' };
    const secondFile = { path: 'index.qmd', docId: 'shared-doc' };
    const first = controlledConnection({
      project: { ...base.project!, id: 'project-a', indexDocId: 'project-a' },
      files: [firstFile],
    });
    const second = controlledConnection({
      project: { ...base.project!, id: 'project-b', indexDocId: 'project-b' },
      files: [secondFile],
    });
    const view = render(
      <ProjectProvider connection={first}>
        <HostChild />
      </ProjectProvider>,
    );
    act(() => {
      registrationApi().setContent('Project A draft');
      registrationApi().setDiagnostics([{ title: 'Project A diagnostic' } as never]);
      registrationApi().setComments([{ id: 'Project A comment' } as never]);
      registrationApi().setAstJson('{"project":"a"}');
      registrationApi().setCurrentSlideIndex(4);
      registrationApi().setFormat('revealjs');
      registrationApi().setPreviewMode({ mode: 'react', format: 'revealjs' });
      registrationApi().setAttributionGenerating(true);
      registrationApi().setWasmStatus('ready', null);
      registrationApi().setAttributionOn(true);
      registrationApi().setCommentsMode('hide');
    });
    expect(context().currentFile).toBe(firstFile);

    view.rerender(
      <ProjectProvider connection={second}>
        <HostChild />
      </ProjectProvider>,
    );

    expect(context().currentFile).toBe(secondFile);
    expect(context().content).toBe('');
    expect(context().diagnostics).toEqual([]);
    expect(context().comments).toEqual([]);
    expect(context().outstandingCommentCount).toBe(0);
    expect(context().astJson).toBeNull();
    expect(context().currentSlideIndex).toBe(0);
    expect(context().format).toBeNull();
    expect(context().previewMode).toEqual({ mode: 'dom' });
    expect(context().attributionGenerating).toBe(false);
    expect(context().wasmStatus).toBe('ready');
    expect(context().wasmError).toBeNull();
    expect(context().replay.attributionOn).toBe(true);
    expect(context().replay.commentsMode).toBe('hide');
  });

  it('remounts when the controlled Automerge document changes within the same project', () => {
    const base = controlledConnection();
    const first = controlledConnection({
      project: { ...base.project!, id: 'shared-project', indexDocId: 'document-a' },
    });
    const second = controlledConnection({
      project: { ...base.project!, id: 'shared-project', indexDocId: 'document-b' },
    });
    const view = render(
      <ProjectProvider connection={first}>
        <HostChild />
      </ProjectProvider>,
    );
    act(() => registrationApi().setContent('Document A draft'));

    view.rerender(
      <ProjectProvider connection={second}>
        <HostChild />
      </ProjectProvider>,
    );

    expect(context().content).toBe('');
  });
});

describe('ProjectProvider self-connecting host contract', () => {
  it('defers sync-handler registration and forwards resolved options and explicit identity', async () => {
    const connectOptions = { peerTimeoutMs: 15_000 };
    const longName = 'A'.repeat(60);

    renderProvider({
      syncServer: '/socket',
      indexDocId: 'doc-123',
      name: 'Options project',
      identity: { userId: 'host-user', name: longName, color: '#12abef' },
      connectOptions,
    });

    expect(mocks.setSyncHandlers).not.toHaveBeenCalled();
    expect(mocks.connect).not.toHaveBeenCalled();

    await waitFor(() => expect(mocks.connect).toHaveBeenCalledOnce());

    expect(mocks.updateUserName).toHaveBeenCalledWith('A'.repeat(50));
    expect(mocks.updateUserColor).toHaveBeenCalledWith('#12abef');
    expect(mocks.authorIdFromUserId).toHaveBeenCalledWith('host-user');
    expect(mocks.connect).toHaveBeenCalledWith(
      'ws://localhost:3000/socket',
      'doc-123',
      'author-host-user',
      'A'.repeat(50),
      '#12abef',
      connectOptions,
    );
    expect(mocks.setSyncHandlers.mock.invocationCallOrder[0]).toBeLessThan(
      mocks.connect.mock.invocationCallOrder[0],
    );
  });

  it('derives a missing identity color and reads back the stored name and color', async () => {
    const derivedColor = generateColorFromId('host-user');

    renderProvider({ identity: { userId: 'host-user', name: 'Updated Host' } });
    await waitFor(() => expect(mocks.connect).toHaveBeenCalledOnce());

    expect(mocks.updateUserName).toHaveBeenCalledWith('Updated Host');
    expect(mocks.updateUserColor).toHaveBeenCalledWith(derivedColor);
    expect(mocks.connect).toHaveBeenCalledWith(
      'ws://localhost:3000/ws',
      'index-doc',
      'author-host-user',
      'Updated Host',
      derivedColor,
      {},
    );
  });

  it('loads project metadata, files, and available text without host identity overrides', async () => {
    const loaded = [file('index.qmd'), file('notes.txt'), file('empty.txt')];
    mocks.connect.mockResolvedValue(loaded);
    mocks.getFileContent.mockImplementation((path: string) => {
      if (path === 'index.qmd') return '# Loaded';
      if (path === 'notes.txt') return 'Notes';
      return null;
    });

    renderProvider();
    await waitForOpen();

    expect(mocks.updateUserName).not.toHaveBeenCalled();
    expect(mocks.updateUserColor).not.toHaveBeenCalled();
    expect(mocks.connect).toHaveBeenCalledWith(
      'ws://localhost:3000/ws',
      'index-doc',
      undefined,
      undefined,
      undefined,
      {},
    );
    expect(mocks.getFileContent.mock.calls).toEqual([
      ['index.qmd'],
      ['notes.txt'],
      ['empty.txt'],
    ]);
    expect(context().files).toEqual(loaded);
    expect(context().fileContents).toEqual(
      new Map([
        ['index.qmd', '# Loaded'],
        ['notes.txt', 'Notes'],
      ]),
    );
    expect(context().project).toEqual({
      id: 'index-doc',
      indexDocId: 'index-doc',
      syncServer: '/ws',
      description: 'Host project',
      createdAt: expect.any(String),
      lastAccessed: expect.any(String),
    });
    expect(context().project?.createdAt).toBe(context().project?.lastAccessed);
    expect(Date.parse(context().project?.createdAt ?? '')).not.toBeNaN();
    expect(screen.getByTestId('host-child')).toHaveTextContent('Host project');
  });

  it('remounts connection and session state when the requested project identity changes', async () => {
    const firstFile = { path: 'index.qmd', docId: 'shared-doc' };
    const secondFile = { path: 'index.qmd', docId: 'shared-doc' };
    mocks.connect.mockImplementation(async (_url: string, indexDocId: string) => (
      indexDocId === 'project-a' ? [firstFile] : [secondFile]
    ));
    mocks.getFileContent.mockReturnValue('# Live');
    const view = render(
      <ProjectProvider syncServer="/ws" indexDocId="project-a" name="Project A">
        <HostChild />
      </ProjectProvider>,
    );
    await waitFor(() => expect(context().currentFile).toBe(firstFile));
    act(() => {
      registrationApi().setContent('Project A draft');
      registrationApi().setDiagnostics([{ title: 'Project A diagnostic' } as never]);
      registrationApi().setWasmStatus('ready', null);
      registrationApi().setAttributionOn(true);
      registrationApi().setCommentsMode('hide');
    });

    view.rerender(
      <ProjectProvider syncServer="/ws" indexDocId="project-b" name="Project B">
        <HostChild />
      </ProjectProvider>,
    );
    await waitFor(() => expect(context().project?.id).toBe('project-b'));

    expect(context().currentFile).toBe(secondFile);
    expect(context().content).toBe('');
    expect(context().diagnostics).toEqual([]);
    expect(context().wasmStatus).toBe('ready');
    expect(context().wasmError).toBeNull();
    expect(context().replay.attributionOn).toBe(true);
    expect(context().replay.commentsMode).toBe('hide');
  });

  it('applies every sync callback to the corresponding context state', async () => {
    renderProvider();
    await waitForOpen();
    const sync = handlers();
    const nextFiles = [file('chapter.qmd'), file('assets/logo.png')];
    const identities: Record<string, ActorIdentity> = {
      'actor-1': { name: 'Grace Hopper', color: '#123abc' },
    };
    const captures: Record<string, CaptureRef> = {
      'chapter.qmd': { captureDocId: 'capture-1', state: 'running', staleness: true },
    };

    act(() => {
      sync.onFilesChange?.(nextFiles);
      sync.onFoldersChange?.(['assets', 'empty-folder']);
      sync.onIdentitiesChange?.(identities);
      sync.onCapturesChange?.(captures);
      sync.onFileContent?.('chapter.qmd', '# Remote', []);
      sync.onBinaryContent?.('assets/logo.png', new Uint8Array([1, 2]), 'image/png');
      sync.onConnectionChange?.(true);
    });

    expect(context().files).toEqual(nextFiles);
    expect(context().folders).toEqual(['assets', 'empty-folder']);
    expect(context().identities).toEqual(identities);
    expect(context().captures).toEqual(captures);
    expect(context().fileContents).toEqual(new Map([['chapter.qmd', '# Remote']]));
    expect(context().binaryFileVersions).toEqual(new Map([['assets/logo.png', 1]]));
    expect(context().isOnline).toBe(true);

    act(() => {
      sync.onFileContent?.('chapter.qmd', '# Remote edit', []);
      sync.onBinaryContent?.('assets/logo.png', new Uint8Array([3]), 'image/png');
      sync.onConnectionChange?.(false);
    });

    expect(context().fileContents.get('chapter.qmd')).toBe('# Remote edit');
    expect(context().binaryFileVersions.get('assets/logo.png')).toBe(2);
    expect(context().isOnline).toBe(false);
  });

  it('exposes session state and stable registration setters', async () => {
    renderProvider();
    await waitForOpen();
    const presence = {
      peerId: 'peer-1',
      userId: 'remote-user',
      userName: 'Remote User',
      userColor: '#abcdef',
      filePath: 'index.qmd',
      cursor: null,
      selection: null,
      lastSeen: 123,
    };
    const editor = { id: 'editor' } as unknown as NonNullable<ProjectContextValue['editor']>;

    expect(context().content).toBe('');
    expect(context().remoteUsers).toEqual([]);
    expect(context().editor).toBeNull();
    expect(context().replay.state.isActive).toBe(false);

    act(() => {
      registrationApi().setContent('Local draft');
      registrationApi().setRemoteUsers([presence]);
      registrationApi().registerEditor(editor, { editor } as DocumentEditorHandle, {
        filePath: 'index.qmd',
        branchId: null,
      });
    });

    expect(context().content).toBe('Local draft');
    expect(context().remoteUsers).toEqual([presence]);
    expect(context().editor).toBe(editor);
    expect(registrationApi().editorRef.current).toBe(editor);
  });

  it('logs recoverable sync errors without replacing the open project with an error', async () => {
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    renderProvider();
    await waitForOpen();
    const openProject = context().project;
    const recoverable = new Error('temporary sync interruption');

    act(() => handlers().onError?.(recoverable));

    expect(consoleError).toHaveBeenCalledWith('sync error:', recoverable);
    expect(context().error).toBeNull();
    expect(context().project).toBe(openProject);
  });

  it('surfaces connection failures as open errors', async () => {
    mocks.connect.mockRejectedValue(new Error('hub unavailable'));

    renderProvider();
    await waitFor(() => expect(context().error).toBe('hub unavailable'));

    expect(context().project).toBeNull();
    expect(context().files).toEqual([]);
    expect(context().fileContents).toEqual(new Map());
    expect(mocks.disconnect).not.toHaveBeenCalled();
  });

  it('cancels deferred registration when unmounted before its first microtask', async () => {
    const view = renderProvider();

    view.unmount();
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(mocks.setSyncHandlers).not.toHaveBeenCalled();
    expect(mocks.connect).not.toHaveBeenCalled();
    expect(mocks.disconnect).not.toHaveBeenCalled();
  });

  it('ignores a late connection result after unmount and never disconnects', async () => {
    let resolveConnect!: (files: FileEntry[]) => void;
    const pending = new Promise<FileEntry[]>((resolve) => {
      resolveConnect = resolve;
    });
    mocks.connect.mockReturnValue(pending);
    const view = renderProvider();
    await waitFor(() => expect(mocks.connect).toHaveBeenCalledOnce());

    view.unmount();
    await act(async () => {
      resolveConnect([file('late.qmd')]);
      await pending;
      await Promise.resolve();
    });

    expect(mocks.getFileContent).not.toHaveBeenCalled();
    expect(mocks.disconnect).not.toHaveBeenCalled();
  });
});
