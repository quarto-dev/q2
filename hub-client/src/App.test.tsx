/**
 * App-level regression tests (bd-lsf2v5n0 — Phase 1 of the hub-client
 * useEffect refactor). Heavy leaves (Editor, home screens, the sync
 * runtime, IndexedDB stores) are mocked; the tests drive App's own state
 * machine through the seams a real session would use.
 *
 * @vitest-environment jsdom
 */

import { describe, it, expect, vi, beforeAll, beforeEach, afterEach } from 'vitest';
import { render, act, waitFor, cleanup, fireEvent } from '@testing-library/react';
import { StrictMode } from 'react';
import type { ComponentProps, ReactNode } from 'react';
import { ThemeProvider } from './components/ThemeProvider';
import { useProjectContent, useProjectFiles } from './embed/projectContext';
import type { AuthState } from './services/authService';
import type { FileEntry, ProjectEntry } from '@quarto/preview-renderer/types/project';
import type { Route } from './utils/routing';
import { persistenceReporter } from './services/indexedDbPersistence';

interface EditorStubProps {
  isOnline?: boolean;
  banner?: ReactNode;
  onDisconnect?: () => Promise<void>;
  files?: FileEntry[];
  fileContents?: Map<string, string>;
  route?: Route;
  onNavigateToFile?: (
    filePath: string,
    options?: { anchor?: string; replace?: boolean },
  ) => void;
}

interface WorkspaceSyncHandlers {
  onConnectionChange: (online: boolean) => void;
  onFilesChange: (files: FileEntry[]) => void;
  onFileContent: (path: string, content: string, patches: unknown[]) => void;
}

const mocks = vi.hoisted(() => {
  const identity = {
    userId: 'user-1',
    userName: 'Anonymous Badger',
    userColor: '#447099',
    createdAt: '2026-10-01T00:00:00.000Z',
    updatedAt: '2026-10-01T00:00:00.000Z',
  };
  const collectionSetsActions = {
    createProjectSet: vi.fn(async () => {}),
    linkProjectSet: vi.fn(async () => {}),
    migrateProjects: vi.fn(async () => {}),
    mergeIntoProjectSet: vi.fn(async () => {}),
    retry: vi.fn(async () => {}),
    addProject: vi.fn(),
    removeProject: vi.fn(),
    updateProjectDescription: vi.fn(),
    updateProjectSummary: vi.fn(),
    touchProject: vi.fn(),
    importProjects: vi.fn(),
    getProjectSetDocId: () => 'root-doc-id',
    getSyncServer: () => 'ws://sync.example',
    createCollection: vi.fn(async () => 'collection-1'),
    subscribeCollection: vi.fn(async () => {}),
    unsubscribeCollection: vi.fn(),
    renameCollection: vi.fn(),
    addProjectToCollection: vi.fn(),
    removeProjectFromCollection: vi.fn(),
    moveProjectBetweenCollections: vi.fn(),
  };
  return {
    auth: { auth: null as AuthState | null, loading: true },
    identity,
    collectionStatus: 'connected',
    collectionError: null as string | null,
    syncHandlers: { current: null as WorkspaceSyncHandlers | null },
    realEditorComposition: false,
    projectEditorProps: { current: null as Record<string, unknown> | null },
    adapterChanges: [] as string[],
    renderCounts: {
      projectHeader: 0,
      documentHeader: 0,
      sidebar: 0,
      fileTree: 0,
      history: 0,
      document: 0,
      preview: 0,
      outline: 0,
    },
    editorProps: { current: null as EditorStubProps | null },
    homeProps: {
      current: null as {
        error?: string | null;
        onRetry?: () => void;
        onSelectProject: (p: ProjectEntry) => Promise<void>;
        onProjectCreated: (
          files: Array<{ path: string; content_type: 'text'; content: string }>,
          title: string,
          projectType: string,
          syncServer: string,
        ) => Promise<void>;
      } | null,
    },
    loginProps: { current: null as { onContinueOffline?: () => void } | null },
    inviteProps: { current: null as { signedIn: boolean; onCta: () => void } | null },
    connect: vi.fn(),
    createNewProject: vi.fn(),
    storageAdapter: vi.fn(),
    branchInitialize: vi.fn(),
    projectFlush: vi.fn(),
    projectInventory: vi.fn(),
    projectDisconnect: vi.fn(),
    projectStopNetwork: vi.fn(),
    collectionFlush: vi.fn(),
    collectionDisconnect: vi.fn(),
    collectionSets: vi.fn(),
    useAuth: vi.fn(),
    previewSession: vi.fn(),
    executionChannel: vi.fn(),
    requestExecution: vi.fn(),
    startWatchdog: vi.fn(),
    debugInstall: vi.fn(),
    setSyncHandlers: vi.fn(),
    getFileContent: vi.fn(),
    getUserIdentity: vi.fn(),
    updateUserName: vi.fn(),
    resolveAuthorId: vi.fn(),
    projectStorageGet: vi.fn(),
    projectStorageAdd: vi.fn(),
    seedExampleProjects: vi.fn(),
    collectionSetsActions,
  };
});

vi.mock('@quarto/preview-runtime', () => ({
  connect: (...args: unknown[]) => mocks.connect(...args),
  disconnect: (...args: unknown[]) => mocks.projectDisconnect(...args),
  stopNetwork: () => mocks.projectStopNetwork(),
  setSyncHandlers: (handlers: WorkspaceSyncHandlers) => {
    mocks.setSyncHandlers(handlers);
    mocks.syncHandlers.current = handlers;
  },
  getFileContent: (path: string) => mocks.getFileContent(path),
  getDocInventory: () => mocks.projectInventory(),
  flush: () => mocks.projectFlush(),
  applyEditorOperations: vi.fn(),
  createNewProject: (...args: unknown[]) => mocks.createNewProject(...args),
  getProjectChoices: vi.fn(async () => []),
  createProject: vi.fn(),
  diffToEditorChanges: vi.fn(),
  isWasmReady: () => false,
  vfsAddFile: vi.fn(),
  clearCapture: vi.fn(),
  deleteFile: vi.fn(),
  exportProjectAsZip: vi.fn(() => new Uint8Array()),
  createFile: vi.fn(async () => ({})),
  createBinaryFile: vi.fn(),
  createFolder: vi.fn(),
  deleteFolder: vi.fn(),
  renameFile: vi.fn(),
  getBinaryFileContent: vi.fn(() => null),
  getFileHandle: () => null,
  getIndexHandle: () => null,
  getConnectionInfo: () => ({ connected: true }),
  getAuthorId: () => 'test-author',
}));

vi.mock('./services/projectStorage', () => ({
  addProject: (...args: unknown[]) => mocks.projectStorageAdd(...args),
  listProjects: vi.fn(async () => []),
  getProject: (id: string) => mocks.projectStorageGet(id),
  getProjectByIndexDocId: vi.fn(),
}));

vi.mock('./services/ephemeralStorage', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./services/ephemeralStorage')>()),
  repoStorageAdapter: () => mocks.storageAdapter(),
}));

vi.mock('./services/branchService', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./services/branchService')>()),
  initializeBranchService: () => mocks.branchInitialize(),
}));

vi.mock('./services/projectSetService', () => ({
  flush: (...args: unknown[]) => mocks.collectionFlush(...args),
  disconnect: (...args: unknown[]) => mocks.collectionDisconnect(...args),
  listCollections: vi.fn(() => []),
}));

vi.mock('./services/seedExamples', () => ({
  seedExampleProjects: (...args: unknown[]) => mocks.seedExampleProjects(...args),
}));

vi.mock('./services/debugApi', () => ({ installDebugApi: (...args: unknown[]) => mocks.debugInstall(...args) }));
vi.mock('./services/ephemeralServerWatchdog', () => ({
  probeHealth: vi.fn(),
  startEphemeralServerWatchdog: (...args: unknown[]) => mocks.startWatchdog(...args),
}));

vi.mock('./services/userSettings', () => ({
  getUserIdentity: () => mocks.getUserIdentity(),
  updateUserName: (name: string) => mocks.updateUserName(name),
  authorIdFromUserId: (userId: string) => `author-${userId}`,
}));

vi.mock('./services/authService', () => ({
  resolveAuthorId: (...args: unknown[]) => mocks.resolveAuthorId(...args),
}));

vi.mock('./hooks/useCollectionSets', () => ({
  useCollectionSets: () => {
    mocks.collectionSets();
    return [
      {
        status: mocks.collectionStatus,
        collections: [],
        projects: [],
        unreachable: [],
        error: mocks.collectionError,
        legacyProjects: [],
      },
      mocks.collectionSetsActions,
    ];
  },
}));

vi.mock('./hooks/useAuth', () => ({
  useAuth: () => {
    mocks.useAuth();
    return {
      auth: mocks.auth.auth,
      loading: mocks.auth.loading,
      logout: vi.fn(),
      sessionExpired: false,
      expireSession: vi.fn(),
      applyAuth: vi.fn(),
    };
  },
}));

vi.mock('./hooks/useAuthProbe', () => ({ useAuthProbe: vi.fn() }));
vi.mock('./hooks/useSessionKeepAlive', () => ({ useSessionKeepAlive: vi.fn() }));
vi.mock('./hooks/useExecutionChannel', () => ({
  useExecutionChannel: (...args: unknown[]) => {
    mocks.executionChannel(...args);
    return { executors: [], requestExecution: mocks.requestExecution };
  },
}));
vi.mock('./hooks/usePreviewSession', () => ({
  usePreviewSession: (enabled?: boolean) => mocks.previewSession(enabled),
}));

vi.mock('./components/LocalWorkspaceGate', () => ({
  default: ({ children }: { children: ReactNode }) => (
    <div data-testid="local-workspace-gate-stub">{children}</div>
  ),
}));

vi.mock('./auth/authProviderContext', () => ({
  useAuthProvider: () => ({
    SignInButton: () => <div data-testid="sign-in-cta-stub" />,
  }),
}));

vi.mock('./components/WorkspaceProjectEditor', async (importOriginal) => {
  const actual = await importOriginal<typeof import('./components/WorkspaceProjectEditor')>();
  const ActualEditor = actual.default;
  return {
    default: function WorkspaceProjectEditorStub(props: ComponentProps<typeof ActualEditor>) {
      const sessionFiles = useProjectFiles();
      const sessionContent = useProjectContent();
      mocks.editorProps.current = {
        ...props,
        isOnline: sessionFiles.isOnline,
        files: sessionFiles.files,
        fileContents: sessionContent.fileContents,
      };
      if (mocks.realEditorComposition) {
        return <ThemeProvider><ActualEditor {...props} /></ThemeProvider>;
      }
      return <div data-testid="editor-stub" />;
    },
  };
});

vi.mock('./embed/ProjectEditor', async (importOriginal) => {
  const actual = await importOriginal<typeof import('./embed/ProjectEditor')>();
  const ActualProjectEditor = actual.default;
  return {
    ...actual,
    default: (props: ComponentProps<typeof ActualProjectEditor>) => {
      const previous = mocks.projectEditorProps.current;
      const nextAdapters = props.adapters as Record<string, unknown>;
      if (previous && previous !== nextAdapters) {
        for (const key of Object.keys(nextAdapters)) {
          if (previous[key] !== nextAdapters[key]) mocks.adapterChanges.push(key);
        }
      }
      mocks.projectEditorProps.current = nextAdapters;
      return <ActualProjectEditor {...props} />;
    },
  };
});

vi.mock('./components/ProjectTopBar', () => ({
  default: () => {
    mocks.renderCounts.projectHeader += 1;
    return <div data-testid="project-top-bar" />;
  },
}));

vi.mock('./components/DocumentTopBar', () => ({
  default: () => {
    mocks.renderCounts.documentHeader += 1;
    return <div data-testid="document-top-bar" />;
  },
}));

vi.mock('./embed/ProjectSidebar', async (importOriginal) => {
  const actual = await importOriginal<typeof import('./embed/ProjectSidebar')>();
  return {
    ...actual,
    ProjectSidebar: ({ children }: { children: ReactNode }) => {
      mocks.renderCounts.sidebar += 1;
      return <div className="qh-scope sidebar-sections">{children}</div>;
    },
  };
});

vi.mock('./components/FileTree', () => ({
  default: () => {
    mocks.renderCounts.fileTree += 1;
    return <div data-testid="file-tree" />;
  },
}));

vi.mock('./components/ReplayDrawer', () => ({
  default: () => {
    mocks.renderCounts.history += 1;
    return <div data-testid="replay-drawer" />;
  },
}));

vi.mock('./components/OutlinePanel', () => ({
  default: () => {
    mocks.renderCounts.outline += 1;
    return <div data-testid="outline-panel" />;
  },
}));

vi.mock('./components/render/PreviewRouter', () => ({
  default: () => {
    mocks.renderCounts.preview += 1;
    return <div data-testid="preview-router" />;
  },
}));

vi.mock('./components/DocumentEditor', async () => {
  const React = await import('react');
  return {
    default: React.forwardRef((_props, ref) => {
      mocks.renderCounts.document += 1;
      React.useImperativeHandle(ref, () => ({
        editor: null,
        applyingRemoteRef: { current: false },
        setContent: vi.fn(),
        rewriteContent: vi.fn(),
      }));
      return <div data-testid="document-editor" />;
    }),
  };
});

vi.mock('./hooks/useSidebarDrawer', () => ({
  useSidebarDrawer: () => ({
    isDrawer: false,
    drawerOpen: false,
    visible: true,
    sidebarVisible: true,
    toggle: vi.fn(),
    close: vi.fn(),
    toggleRef: { current: null },
    drawerRef: { current: null },
    drawerKeyDown: vi.fn(),
  }),
}));

vi.mock('./hooks/useDocBranches', () => ({
  useDocBranches: () => ({ branches: [], activeBranchId: null }),
}));

vi.mock('./hooks/usePreference', () => ({ usePreference: () => [false, vi.fn()] }));
vi.mock('./hooks/useIntelligence', () => ({
  useIntelligence: () => ({ symbols: [], loading: false, error: null, refresh: vi.fn() }),
}));
vi.mock('./hooks/useCursorToSlide', () => ({ useCursorToSlide: () => () => null }));
vi.mock('./hooks/useSlideThumbnails', () => ({ useSlideThumbnails: () => new Map() }));
vi.mock('./pandoc/useDownloadAs', () => ({ useDownloadAs: () => ({ available: false }) }));
vi.mock('./pandoc/importService', () => ({ importAvailable: () => false }));

vi.mock('./hooks/useReplayMode', () => {
  const replayActiveRef = { current: false };
  const state = {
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
  const controls = {
    enter: vi.fn(), exit: vi.fn(), apply: vi.fn(), seekTo: vi.fn(), seekToStart: vi.fn(),
    seekToEnd: vi.fn(), play: vi.fn(), pause: vi.fn(), stepForward: vi.fn(), stepBackward: vi.fn(),
    cycleSpeed: vi.fn(), getTimestampAtIndex: vi.fn(() => null),
  };
  return { useReplayMode: () => ({ state, controls, isActiveRef: replayActiveRef }) };
});

vi.stubGlobal('matchMedia', (query: string) => ({
  matches: false,
  media: query,
  addEventListener: vi.fn(),
  removeEventListener: vi.fn(),
}));

vi.mock('./components/ProjectsHome', () => ({
  default: (props: {
    error?: string | null;
    onRetry?: () => void;
    onSelectProject: (p: ProjectEntry) => Promise<void>;
    onProjectCreated: (
      files: Array<{ path: string; content_type: 'text'; content: string }>,
      title: string,
      projectType: string,
      syncServer: string,
    ) => Promise<void>;
  }) => {
    mocks.homeProps.current = props;
    return <div data-testid="projects-home-stub">{props.error ?? ''}</div>;
  },
}));

vi.mock('./components/ProjectSelector', () => ({
  default: (props: { error?: string | null }) => <div data-testid="project-selector-stub">{props.error}</div>,
}));

vi.mock('./components/InviteLanding', () => ({
  default: (props: { signedIn: boolean; signInCta?: ReactNode; onCta: () => void }) => {
    mocks.inviteProps.current = props;
    return <div data-testid="invite-landing-stub">{props.signInCta}</div>;
  },
}));

vi.mock('./components/demo/DemoGallery', () => ({
  default: () => <div data-testid="demo-gallery-stub" />,
}));

vi.mock('./components/auth/LoginScreen', () => ({
  LoginScreen: (props: { onContinueOffline?: () => void }) => {
    mocks.loginProps.current = props;
    return (
      <div data-testid="login-screen-stub">
        {props.onContinueOffline ? <button data-testid="continue-offline-stub" /> : null}
      </div>
    );
  },
}));

const ADA: AuthState = {
  email: 'ada@example.com',
  name: 'Ada Lovelace',
  picture: null,
  expiresAt: Date.now() + 3_600_000,
  credential: 'session',
};

const ENTRY: ProjectEntry = {
  id: 'p1',
  indexDocId: 'doc-1',
  syncServer: 'ws://sync.example',
  description: 'Project One',
  createdAt: '2026-10-01T00:00:00.000Z',
  lastAccessed: '2026-10-01T00:00:00.000Z',
};

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function expectNoWorkspace() {
  expect(mocks.collectionSets).not.toHaveBeenCalled();
  expect(mocks.previewSession).not.toHaveBeenCalled();
  expect(mocks.getUserIdentity).not.toHaveBeenCalled();
  expect(mocks.connect).not.toHaveBeenCalled();
}

let App: typeof import('./App').default;
let Workspace: typeof import('./Workspace').default;

beforeAll(async () => {
  vi.stubEnv('VITE_GOOGLE_CLIENT_ID', 'test-client-id');
  App = (await import('./App')).default;
  Workspace = (await import('./Workspace')).default;
});

beforeEach(() => {
  vi.clearAllMocks();
  persistenceReporter.clear();
  vi.stubEnv('VITE_GOOGLE_CLIENT_ID', 'test-client-id');
  window.location.hash = '';
  mocks.auth.auth = null;
  mocks.auth.loading = true;
  mocks.collectionStatus = 'connected';
  mocks.collectionError = null;
  mocks.identity.userName = 'Anonymous Badger';
  mocks.identity.updatedAt = mocks.identity.createdAt;
  mocks.syncHandlers.current = null;
  mocks.realEditorComposition = false;
  mocks.projectEditorProps.current = null;
  mocks.adapterChanges = [];
  Object.keys(mocks.renderCounts).forEach((key) => {
    mocks.renderCounts[key as keyof typeof mocks.renderCounts] = 0;
  });
  mocks.editorProps.current = null;
  mocks.homeProps.current = null;
  mocks.loginProps.current = null;
  mocks.inviteProps.current = null;
  mocks.connect.mockResolvedValue([]);
  mocks.createNewProject.mockResolvedValue({ indexDocId: 'new-index', files: [] });
  mocks.storageAdapter.mockImplementation(() => ({ id: Symbol('storage-adapter') }));
  mocks.branchInitialize.mockResolvedValue(undefined);
  mocks.projectFlush.mockResolvedValue(undefined);
  mocks.projectInventory.mockReturnValue([]);
  mocks.projectDisconnect.mockResolvedValue(undefined);
  mocks.collectionFlush.mockResolvedValue(undefined);
  mocks.collectionDisconnect.mockResolvedValue(undefined);
  mocks.getUserIdentity.mockImplementation(async () => ({ ...mocks.identity }));
  mocks.updateUserName.mockImplementation(async (name: string) => {
    mocks.identity.userName = name;
    mocks.identity.updatedAt = '2026-10-02T00:00:00.000Z';
    return { ...mocks.identity };
  });
  mocks.resolveAuthorId.mockResolvedValue('author-1');
  mocks.projectStorageAdd.mockResolvedValue(ENTRY);
  mocks.seedExampleProjects.mockResolvedValue(null);
  mocks.previewSession.mockReturnValue(null);
});

afterEach(() => {
  cleanup();
  localStorage.removeItem('quartoDebug');
  localStorage.removeItem('qh-ui-variant');
  vi.unstubAllEnvs();
});

describe('identity seeding (auth)', () => {
  it('seeds the authenticated identity when auth resolves', async () => {
    mocks.auth.auth = ADA;
    const { rerender } = render(<App />);
    expect(mocks.getUserIdentity).not.toHaveBeenCalled();

    mocks.auth.loading = false;
    rerender(<App />);
    await waitFor(() => expect(mocks.getUserIdentity).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(mocks.updateUserName).toHaveBeenCalledWith('Ada Lovelace'));
  });

  it('does not rewrite IndexedDB when the same session re-resolves', async () => {
    mocks.auth.loading = false;
    mocks.auth.auth = ADA;
    const { rerender } = render(<App />);
    await waitFor(() => expect(mocks.updateUserName).toHaveBeenCalledWith('Ada Lovelace'));
    expect(mocks.updateUserName).toHaveBeenCalledTimes(1);

    mocks.auth.auth = { ...ADA };
    rerender(<App />);
    await waitFor(() => expect(mocks.getUserIdentity).toHaveBeenCalledTimes(2));
    expect(mocks.updateUserName).toHaveBeenCalledTimes(1);
  });
});

describe('authentication gate', () => {
  it('does not mount a connected project workspace while signed out', async () => {
    mocks.auth.loading = false;
    const view = render(<App />);

    await waitFor(() => expect(view.getByTestId('login-screen-stub')).toBeTruthy());
    expect(view.queryByTestId('projects-home-stub')).toBeNull();
    expect(view.queryByTestId('project-selector-stub')).toBeNull();
    expect(view.queryByTestId('editor-stub')).toBeNull();
    expectNoWorkspace();
  });

  it('does not offer the offline workspace bypass', async () => {
    mocks.auth.loading = false;
    mocks.collectionStatus = 'needs-setup';
    const view = render(<App />);

    await waitFor(() => expect(view.getByTestId('login-screen-stub')).toBeTruthy());
    expect(view.queryByTestId('continue-offline-stub')).toBeNull();
    expect(mocks.loginProps.current?.onContinueOffline).toBeUndefined();
    expectNoWorkspace();
  });

  it('keeps a signed-out project invite behind sign-in without mounting the workspace', async () => {
    mocks.auth.loading = false;
    window.location.hash =
      '#/share/doc-1?server=wss%3A%2F%2Fsync.example&file=index.qmd&name=Project+One&from=Grace';
    const view = render(<App />);

    await waitFor(() => expect(view.getByTestId('invite-landing-stub')).toBeTruthy());
    expect(view.getByTestId('sign-in-cta-stub')).toBeTruthy();
    expect(mocks.inviteProps.current?.signedIn).toBe(false);
    expect(view.queryByTestId('login-screen-stub')).toBeNull();
    expect(window.location.hash).toBe('#/');
    expect(sessionStorage.getItem('quarto-hub-pre-auth-hash')).toBe(
      '#/share/doc-1?server=wss%3A%2F%2Fsync.example&file=index.qmd&name=Project+One&from=Grace',
    );
    expectNoWorkspace();
  });

  it('keeps a signed-out collection invite behind sign-in without mounting the workspace', async () => {
    mocks.auth.loading = false;
    window.location.hash =
      '#/join-collection/collection-1?name=Team+Docs&from=Grace&server=wss%3A%2F%2Fsync.example';
    const view = render(<App />);

    await waitFor(() => expect(view.getByTestId('invite-landing-stub')).toBeTruthy());
    expect(view.getByTestId('sign-in-cta-stub')).toBeTruthy();
    expect(mocks.inviteProps.current?.signedIn).toBe(false);
    expect(view.queryByTestId('login-screen-stub')).toBeNull();
    expectNoWorkspace();
  });

  it('still reaches the workspace when authentication is disabled', async () => {
    vi.stubEnv('VITE_GOOGLE_CLIENT_ID', '');
    mocks.auth.loading = false;
    const view = render(<App />);

    await waitFor(() => expect(view.getByTestId('projects-home-stub')).toBeTruthy());
    expect(view.queryByTestId('login-screen-stub')).toBeNull();
    expect(mocks.collectionSets).toHaveBeenCalled();
    expect(mocks.useAuth).not.toHaveBeenCalled();
  });

  it('mounts the hosted-local workspace inside its lock without authentication', async () => {
    vi.stubEnv('VITE_LOCAL_EDITOR', '1');
    vi.stubEnv('VITE_PREVIEW_EMBED', '0');
    vi.stubEnv('VITE_GOOGLE_CLIENT_ID', '');
    mocks.auth.loading = false;
    const view = render(<App />);

    await waitFor(() => expect(view.getByTestId('projects-home-stub')).toBeTruthy());
    expect(view.getByTestId('local-workspace-gate-stub')).toBeTruthy();
    expect(view.queryByTestId('login-screen-stub')).toBeNull();
    expect(mocks.useAuth).not.toHaveBeenCalled();
    expect(mocks.previewSession).toHaveBeenCalledWith(false);
    expect(mocks.executionChannel).toHaveBeenCalledWith(false, null);
    expect(mocks.startWatchdog).not.toHaveBeenCalled();
  });

  it('disconnects an open project and collections before showing the login gate', async () => {
    mocks.auth.loading = false;
    mocks.auth.auth = ADA;
    mocks.connect.mockResolvedValue([{ path: 'a.qmd', docId: 'file-doc-1' }]);
    mocks.getFileContent.mockReturnValue('# Hello');
    const collectionTeardown = deferred<void>();
    mocks.collectionDisconnect.mockReturnValue(collectionTeardown.promise);
    const view = render(<App />);
    await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());
    await act(async () => {
      await mocks.homeProps.current!.onSelectProject(ENTRY);
    });
    await waitFor(() => expect(view.getByTestId('editor-stub')).toBeTruthy());

    mocks.auth.auth = null;
    view.rerender(<App />);

    await waitFor(() => expect(mocks.collectionDisconnect).toHaveBeenCalledTimes(1));
    expect(mocks.projectDisconnect).toHaveBeenCalledTimes(1);
    expect(view.queryByTestId('editor-stub')).toBeNull();
    expect(view.queryByTestId('login-screen-stub')).toBeNull();

    collectionTeardown.resolve();
    await waitFor(() => expect(view.getByTestId('login-screen-stub')).toBeTruthy());
  });

  it('consumes example seeding cancellation after session loss', async () => {
    mocks.auth.loading = false;
    mocks.auth.auth = ADA;
    mocks.collectionStatus = 'needs-setup';
    const seeding = deferred<null>();
    mocks.seedExampleProjects.mockReturnValue(seeding.promise);
    const view = render(<App />);
    await waitFor(() =>
      expect(mocks.collectionSetsActions.createProjectSet).toHaveBeenCalledTimes(1),
    );

    mocks.collectionStatus = 'connected';
    view.rerender(<App />);
    await waitFor(() => expect(mocks.seedExampleProjects).toHaveBeenCalledTimes(1));

    mocks.auth.auth = null;
    view.rerender(<App />);
    await waitFor(() => expect(view.getByTestId('login-screen-stub')).toBeTruthy());

    const cancelled = new Error('Workspace operation was cancelled');
    cancelled.name = 'AbortError';
    await act(async () => {
      seeding.reject(cancelled);
      await Promise.resolve();
    });

    expect(view.getByTestId('login-screen-stub')).toBeTruthy();
  });

  it('ignores route changes while workspace teardown is pending', async () => {
    mocks.auth.loading = false;
    mocks.auth.auth = ADA;
    mocks.connect.mockResolvedValue([{ path: 'a.qmd', docId: 'file-doc-1' }]);
    mocks.getFileContent.mockReturnValue('# Hello');
    const collectionTeardown = deferred<void>();
    mocks.collectionDisconnect.mockReturnValue(collectionTeardown.promise);
    const view = render(<App />);
    await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());
    await act(async () => {
      await mocks.homeProps.current!.onSelectProject(ENTRY);
    });
    await waitFor(() => expect(view.getByTestId('editor-stub')).toBeTruthy());

    mocks.auth.auth = null;
    view.rerender(<App />);
    await waitFor(() => expect(mocks.collectionDisconnect).toHaveBeenCalledTimes(1));
    expect(mocks.projectDisconnect).toHaveBeenCalledTimes(1);

    await act(async () => {
      window.location.hash = '#/';
      window.dispatchEvent(new HashChangeEvent('hashchange'));
      await Promise.resolve();
    });

    expect(mocks.projectDisconnect).toHaveBeenCalledTimes(1);
    collectionTeardown.resolve();
    await waitFor(() => expect(view.getByTestId('login-screen-stub')).toBeTruthy());
  });

  it('invalidates a pending project open on session loss', async () => {
    mocks.auth.loading = false;
    mocks.auth.auth = ADA;
    const pendingConnect = deferred<[]>();
    mocks.connect.mockReturnValue(pendingConnect.promise);
    const view = render(<App />);
    await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());

    let openPromise!: Promise<void>;
    act(() => {
      openPromise = mocks.homeProps.current!.onSelectProject(ENTRY);
    });
    await waitFor(() => expect(mocks.connect).toHaveBeenCalledTimes(1));

    mocks.auth.auth = null;
    view.rerender(<App />);
    await waitFor(() => expect(mocks.collectionDisconnect).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(view.getByTestId('login-screen-stub')).toBeTruthy());

    pendingConnect.resolve([]);
    await openPromise;
    expect(view.queryByTestId('editor-stub')).toBeNull();
    expect(view.getByTestId('login-screen-stub')).toBeTruthy();
    expect(mocks.connect).toHaveBeenCalledTimes(1);
  });

  it('holds the gate while pending collection initialization tears down', async () => {
    mocks.auth.loading = false;
    mocks.auth.auth = ADA;
    mocks.collectionStatus = 'connecting';
    const collectionTeardown = deferred<void>();
    mocks.collectionDisconnect.mockReturnValue(collectionTeardown.promise);
    const view = render(<App />);
    await waitFor(() => expect(view.getByTestId('projects-home-stub')).toBeTruthy());

    mocks.auth.auth = null;
    view.rerender(<App />);

    await waitFor(() => expect(mocks.collectionDisconnect).toHaveBeenCalledTimes(1));
    expect(view.queryByTestId('login-screen-stub')).toBeNull();
    collectionTeardown.resolve();
    await waitFor(() => expect(view.getByTestId('login-screen-stub')).toBeTruthy());
  });

  it('keeps reauthentication inactive until the prior teardown finishes', async () => {
    mocks.auth.loading = false;
    mocks.auth.auth = ADA;
    const collectionTeardown = deferred<void>();
    mocks.collectionDisconnect.mockReturnValue(collectionTeardown.promise);
    const view = render(<App />);
    await waitFor(() => expect(view.getByTestId('projects-home-stub')).toBeTruthy());

    mocks.auth.auth = null;
    view.rerender(<App />);
    await waitFor(() => expect(mocks.collectionDisconnect).toHaveBeenCalledTimes(1));

    mocks.auth.auth = { ...ADA, email: 'returning@example.com' };
    view.rerender(<App />);
    expect(view.queryByTestId('projects-home-stub')).toBeNull();
    expect(view.queryByTestId('login-screen-stub')).toBeNull();

    collectionTeardown.resolve();
    await waitFor(() => expect(view.getByTestId('projects-home-stub')).toBeTruthy());
    expect(mocks.collectionDisconnect).toHaveBeenCalledTimes(1);
  });

  it('reloads identity when reauthentication follows a delayed initial load', async () => {
    mocks.auth.loading = false;
    mocks.auth.auth = ADA;
    const initialIdentity = deferred<typeof mocks.identity>();
    mocks.getUserIdentity.mockReturnValueOnce(initialIdentity.promise);
    const collectionTeardown = deferred<void>();
    mocks.collectionDisconnect.mockReturnValue(collectionTeardown.promise);
    const view = render(<App />);
    await waitFor(() => expect(mocks.getUserIdentity).toHaveBeenCalledTimes(1));

    mocks.auth.auth = null;
    view.rerender(<App />);
    await waitFor(() => expect(mocks.collectionDisconnect).toHaveBeenCalledTimes(1));
    initialIdentity.resolve({ ...mocks.identity });

    mocks.auth.auth = { ...ADA, email: 'returning@example.com', name: 'Returning User' };
    view.rerender(<App />);
    collectionTeardown.resolve();

    await waitFor(() => expect(view.getByTestId('projects-home-stub')).toBeTruthy());
    expect(mocks.getUserIdentity).toHaveBeenCalledTimes(2);
    expect(mocks.updateUserName).toHaveBeenCalledWith('Returning User');
    expect(mocks.updateUserName).not.toHaveBeenCalledWith('Ada Lovelace');
  });
});

describe('project share routes', () => {
  it('opens an accepted invite and renders its welcome banner', async () => {
    vi.stubEnv('VITE_GOOGLE_CLIENT_ID', '');
    mocks.auth.loading = false;
    mocks.connect.mockResolvedValue([{ path: 'index.qmd', docId: 'file-doc-1' }]);
    mocks.getFileContent.mockReturnValue('# Hello');
    window.location.hash =
      '#/share/doc-1?server=ws%3A%2F%2Fsync.example&file=index.qmd&name=Project+One&from=Grace';
    const view = render(<App />);
    await waitFor(() => expect(view.getByTestId('invite-landing-stub')).toBeTruthy());

    await act(async () => {
      mocks.inviteProps.current!.onCta();
      await Promise.resolve();
    });

    await waitFor(() => expect(view.getByTestId('editor-stub')).toBeTruthy());
    expect(mocks.editorProps.current?.banner).toBeTruthy();
  });
});

describe('preview share routes', () => {
  it('does not disconnect an ephemeral share while scrubbing its boot URL', async () => {
    vi.stubEnv('VITE_GOOGLE_CLIENT_ID', '');
    window.location.hash =
      '#/share/doc-1?server=%2Fws&file=index.qmd&name=Preview&ephemeral=true';
    const pendingConnect = deferred<[]>();
    mocks.connect.mockReturnValue(pendingConnect.promise);

    const view = render(
      <StrictMode>
        <App />
      </StrictMode>,
    );
    await waitFor(() => expect(mocks.connect).toHaveBeenCalledTimes(1));

    expect(window.location.hash).toBe('#/');
    expect(view.queryByTestId('invite-landing-stub')).toBeNull();
    expect(mocks.projectDisconnect).not.toHaveBeenCalled();

    await act(async () => {
      pendingConnect.resolve([]);
      await pendingConnect.promise;
    });
    await waitFor(() => expect(view.getByTestId('editor-stub')).toBeTruthy());
    expect(window.location.hash).toBe('#/p/p1/file/index.qmd');
    expect(mocks.connect).toHaveBeenCalledTimes(1);
    expect(mocks.projectDisconnect).not.toHaveBeenCalled();

    await act(async () => {
      window.location.hash = '#/';
      window.dispatchEvent(new HashChangeEvent('hashchange'));
      await Promise.resolve();
    });
    await waitFor(() => expect(mocks.projectDisconnect).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(view.getByTestId('projects-home-stub')).toBeTruthy());
    expect(view.queryByTestId('editor-stub')).toBeNull();
  });

  it('keeps the editor open when the preview server goes away', async () => {
    vi.stubEnv('VITE_GOOGLE_CLIENT_ID', '');
    vi.stubEnv('VITE_PREVIEW_EMBED', '1');
    vi.stubEnv('VITE_EPHEMERAL_STORAGE', '1');
    window.location.hash =
      '#/share/doc-1?server=%2Fws&file=index.qmd&name=Preview&ephemeral=true';
    mocks.connect.mockResolvedValue([{ path: 'index.qmd', docId: 'file-doc-1' }]);
    mocks.getFileContent.mockReturnValue('# Hello');

    const view = render(<App />);
    await waitFor(() => expect(view.getByTestId('editor-stub')).toBeTruthy());
    await waitFor(() => expect(mocks.startWatchdog).toHaveBeenCalled());
    const { teardown } = mocks.startWatchdog.mock.lastCall![0] as {
      teardown: () => void | Promise<void>;
    };

    await act(async () => {
      await teardown();
    });

    expect(mocks.projectStopNetwork).toHaveBeenCalledOnce();
    expect(mocks.projectDisconnect).not.toHaveBeenCalled();
    expect(view.getByTestId('editor-stub')).toBeTruthy();
    expect(view.queryByTestId('projects-home-stub')).toBeNull();
    expect(mocks.editorProps.current!.fileContents?.get('index.qmd')).toBe('# Hello');
  });
});

describe('sync handler registration', () => {
  it('drives isOnline from onConnectionChange and denormalizes the project summary', async () => {
    mocks.auth.loading = false;
    mocks.auth.auth = ADA;
    mocks.connect.mockResolvedValue([{ path: 'a.qmd', docId: 'file-doc-1' }]);
    mocks.getFileContent.mockReturnValue('# Hello');
    mocks.projectStorageGet.mockResolvedValue(ENTRY);

    render(<App />);
    await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());

    await act(async () => {
      await mocks.homeProps.current!.onSelectProject(ENTRY);
    });
    await waitFor(() => expect(mocks.editorProps.current).toBeTruthy());
    expect(mocks.syncHandlers.current).toBeTruthy();
    expect(mocks.setSyncHandlers).toHaveBeenCalledTimes(2);

    const handlers = mocks.syncHandlers.current!;
    act(() => handlers.onConnectionChange(false));
    expect(mocks.editorProps.current!.isOnline).toBe(false);
    act(() => handlers.onConnectionChange(true));
    expect(mocks.editorProps.current!.isOnline).toBe(true);

    await waitFor(() =>
      expect(mocks.collectionSetsActions.updateProjectSummary).toHaveBeenCalledWith(
        ENTRY.indexDocId,
        expect.objectContaining({ fileCount: 1, topFiles: ['a.qmd'] }),
      ),
    );
  });
});

async function renderHostedProject() {
  mocks.auth.loading = false;
  mocks.auth.auth = ADA;
  mocks.connect.mockResolvedValue([{ path: 'index.qmd', docId: 'file-doc-1' }]);
  mocks.getFileContent.mockReturnValue('# Hello');
  mocks.projectStorageGet.mockResolvedValue(ENTRY);
  const view = render(<App />);
  await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());
  await act(async () => {
    await mocks.homeProps.current!.onSelectProject(ENTRY);
  });
  await waitFor(() => expect(view.getByTestId('editor-stub')).toBeTruthy());
  return view;
}

describe('workspace routing and connection lifecycle', () => {
  it('replaces project and sidebar routes but pushes anchored preview navigation', async () => {
    const replaceState = vi.spyOn(window.history, 'replaceState');
    const pushState = vi.spyOn(window.history, 'pushState');
    await renderHostedProject();

    expect(window.location.hash).toBe('#/p/p1');
    expect(replaceState).toHaveBeenLastCalledWith(
      { route: { type: 'project', projectId: 'p1' } },
      '',
      '/#/p/p1',
    );
    expect(pushState).not.toHaveBeenCalled();
    const replacedHistoryLength = window.history.length;

    act(() => {
      mocks.editorProps.current!.onNavigateToFile!('index.qmd', { replace: true });
    });
    expect(window.location.hash).toBe('#/p/p1/file/index.qmd');
    expect(window.history.length).toBe(replacedHistoryLength);
    expect(mocks.editorProps.current!.route).toEqual({
      type: 'file',
      projectId: 'p1',
      filePath: 'index.qmd',
    });

    act(() => {
      mocks.editorProps.current!.onNavigateToFile!('other.qmd', {
        anchor: 'results',
        replace: false,
      });
    });
    expect(window.location.hash).toBe('#/p/p1/file/other.qmd#results');
    expect(window.history.length).toBe(replacedHistoryLength + 1);
    expect(pushState).toHaveBeenCalledOnce();
    expect(pushState).toHaveBeenLastCalledWith(
      {
        route: {
          type: 'file',
          projectId: 'p1',
          filePath: 'other.qmd',
          anchor: 'results',
        },
      },
      '',
      '/#/p/p1/file/other.qmd#results',
    );
    expect(mocks.editorProps.current!.route).toEqual({
      type: 'file',
      projectId: 'p1',
      filePath: 'other.qmd',
      anchor: 'results',
    });

    replaceState.mockRestore();
    pushState.mockRestore();
  });

  it('routes browser back and forward between files without reconnecting', async () => {
    await renderHostedProject();
    act(() => {
      mocks.editorProps.current!.onNavigateToFile!('index.qmd', { replace: true });
    });
    act(() => {
      mocks.editorProps.current!.onNavigateToFile!('other.qmd', {
        anchor: 'results',
        replace: false,
      });
    });

    await act(async () => {
      window.history.back();
    });
    await waitFor(() => expect(window.location.hash).toBe('#/p/p1/file/index.qmd'));
    expect(mocks.editorProps.current!.route).toEqual({
      type: 'file',
      projectId: 'p1',
      filePath: 'index.qmd',
    });

    await act(async () => {
      window.history.forward();
    });
    await waitFor(() =>
      expect(window.location.hash).toBe('#/p/p1/file/other.qmd#results'),
    );
    expect(mocks.editorProps.current!.route).toEqual({
      type: 'file',
      projectId: 'p1',
      filePath: 'other.qmd',
      anchor: 'results',
    });
    expect(mocks.connect).toHaveBeenCalledOnce();
    expect(mocks.projectDisconnect).not.toHaveBeenCalled();
  });

  it('tears down on browser navigation home and reconnects on back', async () => {
    const view = await renderHostedProject();

    await act(async () => {
      window.location.hash = '#/';
      window.dispatchEvent(new HashChangeEvent('hashchange'));
      await Promise.resolve();
    });
    await waitFor(() => expect(mocks.projectDisconnect).toHaveBeenCalledOnce());
    await waitFor(() => expect(view.getByTestId('projects-home-stub')).toBeTruthy());
    expect(view.queryByTestId('editor-stub')).toBeNull();

    await act(async () => {
      window.history.back();
    });
    await waitFor(() => expect(view.getByTestId('editor-stub')).toBeTruthy());
    expect(window.location.hash).toBe('#/p/p1');
    expect(mocks.connect).toHaveBeenCalledTimes(2);
    expect(mocks.projectDisconnect).toHaveBeenCalledOnce();

    await act(async () => {
      window.history.forward();
    });
    await waitFor(() => expect(mocks.projectDisconnect).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(view.getByTestId('projects-home-stub')).toBeTruthy());
    expect(view.queryByTestId('editor-stub')).toBeNull();
  });

  it('forwards late-arriving files and content through Workspace', async () => {
    await renderHostedProject();
    const lateFiles = [
      { path: 'index.qmd', docId: 'file-doc-1' },
      { path: 'late.qmd', docId: 'file-doc-late' },
    ];

    act(() => {
      mocks.syncHandlers.current!.onFilesChange(lateFiles);
    });
    expect(mocks.editorProps.current!.files).toEqual(lateFiles);

    act(() => {
      mocks.syncHandlers.current!.onFileContent('late.qmd', '# Arrived late', []);
    });
    expect(mocks.editorProps.current!.fileContents?.get('index.qmd')).toBe('# Hello');
    expect(mocks.editorProps.current!.fileContents?.get('late.qmd')).toBe('# Arrived late');
  });

  it('shows a failed URL open on the projects home with a Retry that reopens it', async () => {
    const unavailable = 'project index document doc-1 is unavailable on the sync server';
    mocks.auth.loading = false;
    mocks.auth.auth = ADA;
    mocks.projectStorageGet.mockResolvedValue(ENTRY);
    mocks.connect.mockRejectedValueOnce(new Error(unavailable));
    window.location.hash = '#/p/p1';
    const view = render(<App />);

    await waitFor(() => expect(view.getByTestId('projects-home-stub').textContent).toBe(unavailable));
    expect(window.location.hash).toBe('#/');
    // The route disconnect after the redirect must not erase the error.
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(view.getByTestId('projects-home-stub').textContent).toBe(unavailable);
    expect(mocks.homeProps.current!.onRetry).toBeTypeOf('function');

    mocks.connect.mockResolvedValue([{ path: 'index.qmd', docId: 'file-doc-1' }]);
    mocks.getFileContent.mockReturnValue('# Hello');
    await act(async () => {
      mocks.homeProps.current!.onRetry!();
    });
    await waitFor(() => expect(view.getByTestId('editor-stub')).toBeTruthy());
    expect(mocks.connect).toHaveBeenCalledTimes(2);
    expect(mocks.connect.mock.calls[1].slice(0, 2)).toEqual([ENTRY.syncServer, ENTRY.indexDocId]);
    expect(window.location.hash).toBe('#/p/p1');
  });

  it('shows "Project not found" without a Retry after leaving an open project', async () => {
    const view = await renderHostedProject();
    mocks.projectStorageGet.mockImplementation(async (id: string) => (id === 'p1' ? ENTRY : undefined));

    await act(async () => {
      window.location.hash = '#/p/missing';
      window.dispatchEvent(new HashChangeEvent('hashchange'));
      await Promise.resolve();
    });
    await waitFor(() => expect(mocks.projectDisconnect).toHaveBeenCalledOnce());
    await waitFor(() =>
      expect(view.getByTestId('projects-home-stub').textContent).toBe(
        'Project not found. It may have been deleted.',
      ),
    );
    expect(mocks.homeProps.current!.onRetry).toBeUndefined();
  });

  it('keeps the project-list error and its Retry when a URL project is missing', async () => {
    const listError = 'Could not reach the sync server.';
    mocks.auth.loading = false;
    mocks.auth.auth = ADA;
    mocks.collectionStatus = 'error';
    mocks.collectionError = listError;
    mocks.projectStorageGet.mockResolvedValue(undefined);
    window.location.hash = '#/p/missing';
    const view = render(<App />);

    await waitFor(() => expect(window.location.hash).toBe('#/'));
    // The list error shows before the URL is handled too: let the
    // not-found report and its route disconnect settle, then assert once.
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(view.getByTestId('projects-home-stub').textContent).toBe(listError);
    act(() => {
      mocks.homeProps.current!.onRetry!();
    });
    expect(mocks.collectionSetsActions.retry).toHaveBeenCalledOnce();
  });

  // The classic selector has no Retry, so the list error has nothing to
  // offer over the reason the link failed.
  it('keeps "Project not found" on the classic selector when the project list failed too', async () => {
    localStorage.setItem('qh-ui-variant', 'classic');
    mocks.auth.loading = false;
    mocks.auth.auth = ADA;
    mocks.collectionStatus = 'error';
    mocks.collectionError = 'Could not reach the sync server.';
    mocks.projectStorageGet.mockResolvedValue(undefined);
    window.location.hash = '#/p/missing';
    const view = render(<App />);

    await waitFor(() => expect(window.location.hash).toBe('#/'));
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(view.getByTestId('project-selector-stub').textContent).toBe(
      'Project not found. It may have been deleted.',
    );
  });
});

function renderLocalWorkspace(onTeardown?: (teardown: () => Promise<void>) => void) {
  vi.stubEnv('VITE_LOCAL_EDITOR', '1');
  vi.stubEnv('VITE_PREVIEW_EMBED', '');
  return render(
    <Workspace
      session={{ kind: 'unauthenticated', auth: null }}
      pendingShare={null}
      onPendingShareChange={vi.fn()}
      onTeardown={onTeardown}
    />,
  );
}

const scaffold = [{ path: 'index.qmd', content_type: 'text' as const, content: '# Durable' }];

describe('hosted-local workspace policy', () => {
  it('creates projects with the local sentinel, fresh IndexedDB adapter, and no network', async () => {
    vi.stubEnv('VITE_EPHEMERAL_STORAGE', '1');
    renderLocalWorkspace();
    await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());

    await act(async () => {
      await mocks.homeProps.current!.onProjectCreated(
        scaffold,
        'Local project',
        'default',
        'wss://remote.example',
      );
    });

    expect(mocks.createNewProject).toHaveBeenCalledOnce();
    const options = mocks.createNewProject.mock.calls[0][0] as Record<string, unknown>;
    expect(options).toMatchObject({
      syncServer: 'local://browser',
      storage: 'indexeddb',
      network: 'none',
      storageAdapter: mocks.storageAdapter.mock.results[0].value,
    });
    expect(mocks.projectStorageAdd).toHaveBeenCalledWith(
      'new-index',
      'local://browser',
      'Local project',
    );
  });

  it('opens remote-looking metadata with stable local authorship and no server resolution', async () => {
    renderLocalWorkspace();
    await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());

    await act(async () => {
      await mocks.homeProps.current!.onSelectProject(ENTRY);
    });

    expect(mocks.resolveAuthorId).not.toHaveBeenCalled();
    expect(mocks.connect).toHaveBeenCalledOnce();
    const args = mocks.connect.mock.calls[0];
    expect(args[0]).toBe('local://browser');
    expect(args[2]).toBe('author-user-1');
    expect(args[5]).toMatchObject({
      storage: 'indexeddb',
      network: 'none',
      storageAdapter: mocks.storageAdapter.mock.results[0].value,
    });
  });

  it('forces ProjectsHome, redirects collaboration routes, and never installs debug APIs', async () => {
    localStorage.setItem('qh-ui-variant', 'classic');
    localStorage.setItem('quartoDebug', '1');
    window.location.hash = '#/join-collection/collection-1?name=Team&from=Grace';
    const view = renderLocalWorkspace();

    await waitFor(() => expect(view.getByTestId('projects-home-stub')).toBeTruthy());
    await waitFor(() => expect(window.location.hash).toBe('#/'));
    expect(view.queryByTestId('project-selector-stub')).toBeNull();
    expect(view.queryByTestId('invite-landing-stub')).toBeNull();
    expect(mocks.debugInstall).not.toHaveBeenCalled();
  });

  it.each(['#/classic', '#/debug'])('redirects unknown local route %s to the projects home', async (hash) => {
    window.location.hash = hash;
    const view = renderLocalWorkspace();

    await waitFor(() => expect(view.getByTestId('projects-home-stub')).toBeTruthy());
    await waitFor(() => expect(window.location.hash).toBe('#/'));
  });

  it('redirects an unknown local hash that parses to the same home route', async () => {
    window.location.hash = '#/';
    const view = renderLocalWorkspace();
    await waitFor(() => expect(view.getByTestId('projects-home-stub')).toBeTruthy());

    act(() => {
      window.location.hash = '#/classic';
      window.dispatchEvent(new HashChangeEvent('hashchange'));
    });

    await waitFor(() => expect(window.location.hash).toBe('#/'));
  });

  it('shows an actionable storage error instead of an identity-loading spinner', async () => {
    mocks.getUserIdentity.mockRejectedValue(new Error('IndexedDB is unavailable'));
    const view = renderLocalWorkspace();

    await waitFor(() => expect(view.getByRole('alert')).toBeTruthy());
    expect(view.getByRole('alert').textContent).toMatch(/IndexedDB|browser storage/i);
    expect(view.getByRole('button', { name: /reload/i })).toBeTruthy();
    expect(view.queryByTestId('projects-home-stub')).toBeNull();
  });

  it('preloads local branch records before mounting the workspace', async () => {
    const preload = deferred<void>();
    mocks.branchInitialize.mockReturnValue(preload.promise);
    const view = renderLocalWorkspace();

    await waitFor(() => expect(mocks.branchInitialize).toHaveBeenCalledOnce());
    expect(view.queryByTestId('projects-home-stub')).toBeNull();
    await act(async () => preload.resolve());
    await waitFor(() => expect(view.getByTestId('projects-home-stub')).toBeTruthy());
  });

  it('surfaces corrupt local branch storage instead of mounting the editor', async () => {
    mocks.branchInitialize.mockRejectedValue(new Error('Branch store is corrupt'));
    const view = renderLocalWorkspace();

    await waitFor(() => expect(view.getByRole('alert').textContent).toMatch(/Branch store is corrupt/i));
    expect(view.queryByTestId('projects-home-stub')).toBeNull();
    expect(mocks.connect).not.toHaveBeenCalled();
  });

  it('does not clear a branch preload failure when identity loading finishes later', async () => {
    const identity = deferred<typeof mocks.identity>();
    mocks.getUserIdentity.mockReturnValue(identity.promise);
    mocks.branchInitialize.mockRejectedValue(new Error('Branch store is corrupt'));
    const view = renderLocalWorkspace();
    await waitFor(() => expect(view.getByRole('alert').textContent).toMatch(/Branch store is corrupt/i));

    await act(async () => identity.resolve({ ...mocks.identity }));

    expect(view.getByRole('alert').textContent).toMatch(/Branch store is corrupt/i);
    expect(view.queryByTestId('projects-home-stub')).toBeNull();
  });

  it('shows browser persistence status and keeps save failures sticky', async () => {
    const view = renderLocalWorkspace();
    await waitFor(() => expect(view.getByText('Stored in this browser')).toBeTruthy());

    act(() => {
      persistenceReporter.report({ operation: 'save', error: new Error('Quota exceeded') });
    });
    await waitFor(() => expect(view.getByRole('alert').textContent).toMatch(/may not survive reload/i));

    fireEvent.keyDown(window, { key: 's', ctrlKey: true });
    await waitFor(() => expect(mocks.projectFlush).toHaveBeenCalled());
    expect(view.getByRole('alert').textContent).toMatch(/may not survive reload/i);
  });

  it('shows the storage explanation only on the project selector', async () => {
    const view = renderLocalWorkspace();
    await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());
    expect(view.getByText('Stored in this browser')).toBeTruthy();

    await act(async () => {
      await mocks.homeProps.current!.onSelectProject(ENTRY);
    });
    await waitFor(() => expect(view.getByTestId('editor-stub')).toBeTruthy());

    expect(view.queryByText('Stored in this browser')).toBeNull();
    expect(view.queryByText('Keep a ZIP backup of projects you cannot afford to lose.')).toBeNull();

    act(() => {
      persistenceReporter.report({ operation: 'save', error: new Error('Quota exceeded') });
    });
    await waitFor(() => expect(view.getByRole('alert').textContent).toMatch(/may not survive reload/i));
    expect(view.queryByText('Stored in this browser')).toBeNull();
  });
});

describe('local workspace durability completion', () => {
  it('does not finish creation until metadata and the project-set barrier finish', async () => {
    const completion = deferred<void>();
    mocks.collectionFlush.mockReturnValue(completion.promise);
    const view = renderLocalWorkspace();
    await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());
    let settled = false;
    let creating!: Promise<void>;

    act(() => {
      creating = mocks.homeProps.current!.onProjectCreated(
        scaffold,
        'Durable project',
        'default',
        'local://browser',
      ).then(() => {
        settled = true;
      });
    });
    await waitFor(() => expect(mocks.collectionFlush).toHaveBeenCalledOnce());

    expect(mocks.projectStorageAdd).toHaveBeenCalledWith(
      'new-index',
      'local://browser',
      'Durable project',
    );
    expect(settled).toBe(false);
    expect(view.queryByTestId('editor-stub')).toBeNull();

    await act(async () => completion.resolve());
    await creating;
    expect(view.getByTestId('editor-stub')).toBeTruthy();
  });

  it('waits for the metadata commit before starting the project-set barrier', async () => {
    const metadata = deferred<ProjectEntry>();
    mocks.projectStorageAdd.mockReturnValue(metadata.promise);
    renderLocalWorkspace();
    await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());
    let creating!: Promise<void>;

    act(() => {
      creating = mocks.homeProps.current!.onProjectCreated(
        scaffold,
        'Durable project',
        'default',
        'local://browser',
      );
    });
    await waitFor(() => expect(mocks.createNewProject).toHaveBeenCalledOnce());
    expect(mocks.collectionFlush).not.toHaveBeenCalled();

    await act(async () => metadata.resolve(ENTRY));
    await waitFor(() => expect(mocks.collectionFlush).toHaveBeenCalledOnce());
    await creating;
  });

  it('rejects a failed creation barrier without opening the project', async () => {
    const failure = new Error('project-set flush failed');
    mocks.collectionFlush.mockRejectedValue(failure);
    const view = renderLocalWorkspace();
    await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());
    let creating!: Promise<void>;

    act(() => {
      creating = mocks.homeProps.current!.onProjectCreated(
        scaffold,
        'Durable project',
        'default',
        'local://browser',
      );
    });

    await expect(creating).rejects.toBe(failure);
    expect(view.queryByTestId('editor-stub')).toBeNull();
    expect(window.location.hash).not.toContain('/p/');
  });

  it('flushes collections before workspace teardown and does not tear down after a failure', async () => {
    let teardown!: () => Promise<void>;
    const completion = deferred<void>();
    const failure = new Error('collection flush failed');
    mocks.collectionFlush.mockReturnValue(completion.promise);
    renderLocalWorkspace((callback) => {
      teardown = callback;
    });
    await waitFor(() => expect(teardown).toBeTruthy());

    const tearingDown = teardown();
    const rejection = tearingDown.catch((error: unknown) => error);
    await waitFor(() => expect(mocks.collectionFlush).toHaveBeenCalledOnce());
    expect(mocks.projectDisconnect).toHaveBeenCalledWith({ flush: true });
    expect(mocks.collectionFlush).toHaveBeenCalledWith(true);
    expect(mocks.collectionDisconnect).not.toHaveBeenCalled();

    await act(async () => completion.reject(failure));
    expect(await rejection).toBe(failure);
    expect(mocks.collectionDisconnect).not.toHaveBeenCalled();
  });

  it('keeps Ctrl+S dirty when heads change during the local flush', async () => {
    const completion = deferred<void>();
    mocks.projectFlush.mockReturnValue(completion.promise);
    let heads = ['head-a'];
    mocks.projectInventory.mockImplementation(() => [{
      docId: 'index-1',
      role: 'index',
      path: null,
      handleState: 'ready',
      heads,
      unavailableMarker: false,
    }]);
    const view = renderLocalWorkspace();
    await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());

    fireEvent.keyDown(window, { key: 's', ctrlKey: true });
    expect(view.queryByText('Auto-saved')).toBeNull();
    await waitFor(() => expect(mocks.projectFlush).toHaveBeenCalledOnce());
    heads = ['head-b'];
    await act(async () => completion.resolve());
    await act(async () => Promise.resolve());

    expect(view.queryByText('Auto-saved')).toBeNull();
  });

  it('shows preview save completion only after an unchanged local flush', async () => {
    const completion = deferred<void>();
    mocks.projectFlush.mockReturnValue(completion.promise);
    const view = renderLocalWorkspace();
    await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());

    fireEvent(window, new MessageEvent('message', { data: { type: 'hub-client-save' } }));
    expect(view.queryByText('Auto-saved')).toBeNull();
    await waitFor(() => expect(mocks.projectFlush).toHaveBeenCalledOnce());
    await act(async () => completion.resolve());

    await waitFor(() => expect(view.getByText('Auto-saved')).toBeTruthy());
  });

  it('uses a flushing disconnect and keeps the project open when it fails', async () => {
    const view = renderLocalWorkspace();
    await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());
    await act(async () => {
      await mocks.homeProps.current!.onProjectCreated(
        scaffold,
        'Durable project',
        'default',
        'local://browser',
      );
    });
    await waitFor(() => expect(mocks.editorProps.current?.onDisconnect).toBeTruthy());
    mocks.projectDisconnect.mockRejectedValueOnce(new Error('disconnect flush failed'));

    await act(async () => {
      await mocks.editorProps.current!.onDisconnect!();
    });

    expect(mocks.projectDisconnect).toHaveBeenLastCalledWith({ flush: true });
    expect(view.getByTestId('editor-stub')).toBeTruthy();
  });
});

describe('production project composition', () => {
  it('re-renders only content-derived parts when Workspace receives edited content', async () => {
    mocks.realEditorComposition = true;
    mocks.auth.loading = false;
    mocks.auth.auth = ADA;
    mocks.connect.mockResolvedValue([{ path: 'index.qmd', docId: 'file-doc-1' }]);
    mocks.getFileContent.mockReturnValue('# Hello');
    mocks.projectStorageGet.mockResolvedValue(ENTRY);
    const view = render(<App />);
    await waitFor(() => expect(mocks.homeProps.current).toBeTruthy());
    await act(async () => {
      await mocks.homeProps.current!.onSelectProject(ENTRY);
    });
    await waitFor(() => expect(view.getByTestId('document-editor')).toBeTruthy());
    await waitFor(() => expect(mocks.syncHandlers.current).toBeTruthy());
    await waitFor(() => expect(mocks.editorProps.current?.route?.type).toBe('file'));

    Object.keys(mocks.renderCounts).forEach((key) => {
      mocks.renderCounts[key as keyof typeof mocks.renderCounts] = 0;
    });
    mocks.adapterChanges = [];
    act(() => {
      mocks.syncHandlers.current!.onFileContent('index.qmd', '# Updated', []);
    });

    await waitFor(() => {
      expect(mocks.renderCounts.document).toBeGreaterThan(0);
      expect(mocks.renderCounts.preview).toBeGreaterThan(0);
      expect(mocks.renderCounts.outline).toBeGreaterThan(0);
    });
    expect(mocks.adapterChanges).toEqual([]);
    expect(mocks.renderCounts.projectHeader).toBe(0);
    expect(mocks.renderCounts.documentHeader).toBe(0);
    expect(mocks.renderCounts.sidebar).toBe(0);
    expect(mocks.renderCounts.fileTree).toBe(0);
    expect(mocks.renderCounts.history).toBe(0);
  });
});
