/**
 * App-level regression tests (bd-lsf2v5n0 — Phase 1 of the hub-client
 * useEffect refactor). Heavy leaves (Editor, home screens, the sync
 * runtime, IndexedDB stores) are mocked; the tests drive App's own state
 * machine through the seams a real session would use.
 *
 * @vitest-environment jsdom
 */

import { describe, it, expect, vi, beforeAll, beforeEach, afterEach } from 'vitest';
import { render, act, waitFor, cleanup } from '@testing-library/react';
import type { ReactNode } from 'react';
import type { AuthState } from './services/authService';
import type { ProjectEntry } from '@quarto/preview-renderer/types/project';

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
    syncHandlers: { current: null as Record<string, (arg: never) => void> | null },
    editorProps: { current: null as { isOnline?: boolean } | null },
    homeProps: {
      current: null as {
        error?: string | null;
        onSelectProject: (p: ProjectEntry) => Promise<void>;
      } | null,
    },
    loginProps: { current: null as { onContinueOffline?: () => void } | null },
    inviteProps: { current: null as { signedIn: boolean } | null },
    connect: vi.fn(),
    projectDisconnect: vi.fn(),
    collectionDisconnect: vi.fn(),
    collectionSets: vi.fn(),
    useAuth: vi.fn(),
    previewSession: vi.fn(),
    getFileContent: vi.fn(),
    getUserIdentity: vi.fn(),
    updateUserName: vi.fn(),
    resolveAuthorId: vi.fn(),
    projectStorageGet: vi.fn(),
    seedExampleProjects: vi.fn(),
    collectionSetsActions,
  };
});

vi.mock('@quarto/preview-runtime', () => ({
  connect: (...args: unknown[]) => mocks.connect(...args),
  disconnect: (...args: unknown[]) => mocks.projectDisconnect(...args),
  setSyncHandlers: (handlers: Record<string, (arg: never) => void>) => {
    mocks.syncHandlers.current = handlers;
  },
  getFileContent: (path: string) => mocks.getFileContent(path),
  applyEditorOperations: vi.fn(),
  createNewProject: vi.fn(),
  getProjectChoices: vi.fn(async () => []),
  createProject: vi.fn(),
}));

vi.mock('./services/projectStorage', () => ({
  addProject: vi.fn(),
  listProjects: vi.fn(async () => []),
  getProject: (id: string) => mocks.projectStorageGet(id),
  getProjectByIndexDocId: vi.fn(),
}));

vi.mock('./services/projectSetService', () => ({
  disconnect: (...args: unknown[]) => mocks.collectionDisconnect(...args),
}));

vi.mock('./services/seedExamples', () => ({
  seedExampleProjects: (...args: unknown[]) => mocks.seedExampleProjects(...args),
}));

vi.mock('./services/debugApi', () => ({ installDebugApi: vi.fn(() => undefined) }));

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
        error: null,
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
  useExecutionChannel: () => ({ executors: [], requestExecution: vi.fn() }),
}));
vi.mock('./hooks/usePreviewSession', () => ({
  usePreviewSession: () => mocks.previewSession(),
}));

vi.mock('./auth/AuthProvider', () => ({
  useAuthProvider: () => ({
    SignInButton: () => <div data-testid="sign-in-cta-stub" />,
  }),
}));

vi.mock('./components/Editor', () => ({
  default: (props: { isOnline?: boolean }) => {
    mocks.editorProps.current = props;
    return <div data-testid="editor-stub" />;
  },
}));

vi.mock('./components/ProjectsHome', () => ({
  default: (props: {
    error?: string | null;
    onSelectProject: (p: ProjectEntry) => Promise<void>;
  }) => {
    mocks.homeProps.current = props;
    return <div data-testid="projects-home-stub">{props.error ?? ''}</div>;
  },
}));

vi.mock('./components/ProjectSelector', () => ({
  default: () => <div data-testid="project-selector-stub" />,
}));

vi.mock('./components/InviteLanding', () => ({
  default: (props: { signedIn: boolean; signInCta?: ReactNode }) => {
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

beforeAll(async () => {
  vi.stubEnv('VITE_GOOGLE_CLIENT_ID', 'test-client-id');
  App = (await import('./App')).default;
});

beforeEach(() => {
  vi.clearAllMocks();
  vi.stubEnv('VITE_GOOGLE_CLIENT_ID', 'test-client-id');
  window.location.hash = '';
  mocks.auth.auth = null;
  mocks.auth.loading = true;
  mocks.collectionStatus = 'connected';
  mocks.identity.userName = 'Anonymous Badger';
  mocks.identity.updatedAt = mocks.identity.createdAt;
  mocks.syncHandlers.current = null;
  mocks.editorProps.current = null;
  mocks.homeProps.current = null;
  mocks.loginProps.current = null;
  mocks.inviteProps.current = null;
  mocks.connect.mockResolvedValue([]);
  mocks.projectDisconnect.mockResolvedValue(undefined);
  mocks.collectionDisconnect.mockResolvedValue(undefined);
  mocks.getUserIdentity.mockImplementation(async () => ({ ...mocks.identity }));
  mocks.updateUserName.mockImplementation(async (name: string) => {
    mocks.identity.userName = name;
    mocks.identity.updatedAt = '2026-10-02T00:00:00.000Z';
    return { ...mocks.identity };
  });
  mocks.resolveAuthorId.mockResolvedValue('author-1');
  mocks.seedExampleProjects.mockResolvedValue(null);
  mocks.previewSession.mockReturnValue(null);
});

afterEach(() => {
  cleanup();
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
