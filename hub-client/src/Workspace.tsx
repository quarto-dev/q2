import { useState, useCallback, useEffect, useLayoutEffect, useMemo, useRef, lazy, Suspense } from 'react';
import type { ProjectEntry, FileEntry } from '@quarto/preview-renderer/types/project';
import ProjectSelector from './components/ProjectSelector';
import ProjectsHome from './components/ProjectsHome';
import InviteLanding from './components/InviteLanding';
import EditorWelcomeBanner from './components/EditorWelcomeBanner';

// Lazy-loaded dev harness — only fetched when navigating to #/dev/... routes.
// Dev routes are parsed only in development builds and VITE_E2E=1 test
// builds (see routing.ts). Both flags are compile-time constants, so in
// production and preview-embed builds rollup evaluates DEV_ROUTES_ENABLED
// to false and tree-shakes the dynamic import: no DevHarness chunk is
// emitted at all (it was dead weight in the q2 binary's embedded SPA).
const DEV_ROUTES_ENABLED = import.meta.env.DEV || import.meta.env.VITE_E2E === '1';
const DevHarnessRaw = DEV_ROUTES_ENABLED
  ? lazy(() => import('./components/DevHarness'))
  : null;
function DevHarnessLazy({ page }: { page: string }) {
  // Unreachable when dev routes are disabled (the route never parses);
  // the guard keeps the null union honest.
  if (!DevHarnessRaw) return null;
  return (
    <Suspense fallback={null}>
      <DevHarnessRaw page={page} />
    </Suspense>
  );
}
import WorkspaceProjectEditor from './components/WorkspaceProjectEditor';
import { ProjectProvider, type ProjectOpenFileOptions } from './embed/ProjectProvider';
import { notifications } from './strings';
import { ErrorBoundary } from './components/ErrorBoundary';
import LoadingIndicator from './components/Loading';
import LocalPersistenceStatus from './components/LocalPersistenceStatus';
import SkipLink from './components/SkipLink';
import Toast from './components/Toast';
import { SignInStatusProvider, type SignInStatusValue } from './components/auth/SignInStatus';
import {
  applyEditorOperations,
  createNewProject,
  getProjectChoices,
  createProject as wasmCreateProject,
  stopNetwork,
  type EditorContentChange,
} from '@quarto/preview-runtime';
import * as projectStorage from './services/projectStorage';
import { seedExampleProjects } from './services/seedExamples';
import { installDebugApi } from './services/debugApi';
import { getUserIdentity, updateUserName, authorIdFromUserId } from './services/userSettings';
import { useRouting } from './hooks/useRouting';
import { useCollectionSets } from './hooks/useCollectionSets';
import { useAutoEstablishRoot } from './hooks/useAutoEstablishRoot';
import { useAuthProbe } from './hooks/useAuthProbe';
import { useSessionKeepAlive } from './hooks/useSessionKeepAlive';
import { useExecutionChannel } from './hooks/useExecutionChannel';
import { usePreviewSession } from './hooks/usePreviewSession';
import {
  useWorkspaceProjectLifecycle,
  workspaceOperationCancelled,
} from './hooks/useWorkspaceProjectLifecycle';
import { resolveAuthorId as resolveAuthorIdRequest } from './services/authService';
import type { AuthState } from './services/authService';
import type { Route, ShareRoute, LinkProjectSetRoute, JoinCollectionRoute } from './utils/routing';
import { resolveSyncServerUrl, DEFAULT_SYNC_SERVER, parseHashRoute, hubPath, clearPreAuthHash } from './utils/routing';
import { isEphemeralStorage } from './services/ephemeralStorage';
import { repositoryConnectionPolicy } from './services/repositoryPolicy';
import { resolveEditorRuntime } from './services/editorRuntime';
import { probeHealth, startEphemeralServerWatchdog } from './services/ephemeralServerWatchdog';
import { disconnect as disconnectProjectSet, flush as flushProjectSets } from './services/projectSetService';
import { fetchPreviewSessionConfig } from './services/previewConfig';
import {
  disconnectProjectForRuntime,
  flushLocalSave,
  isLocalEditor,
  reportLocalFlush,
} from './services/localDurability';
import { persistenceReporter } from './services/indexedDbPersistence';
import { initializeBranchService } from './services/branchService';
import './App.css';

export type WorkspaceSession =
  | {
      kind: 'authenticated';
      auth: AuthState;
      logout: () => void;
      expireSession: () => void;
      applyAuth: (auth: AuthState) => void;
    }
  | { kind: 'unauthenticated'; auth: null };

interface WorkspaceProps {
  session: WorkspaceSession;
  active?: boolean;
  pendingShare: ShareRoute | null;
  onPendingShareChange: (share: ShareRoute | null) => void;
  onTeardown?: (teardown: () => Promise<void>) => void;
}

const noop = () => {};

function Workspace({
  session,
  active = true,
  pendingShare,
  onPendingShareChange,
  onTeardown,
}: WorkspaceProps) {
  const auth = session.auth;
  const signedIn = session.kind === 'authenticated';
  const logout = session.kind === 'authenticated' ? session.logout : noop;
  const expireSession = session.kind === 'authenticated' ? session.expireSession : noop;
  const applyAuth = session.kind === 'authenticated' ? session.applyAuth : noop;
  const runtime = resolveEditorRuntime();
  const localEditor = runtime.kind === 'local-editor';
  const [showSaveToast, setShowSaveToast] = useState(false);
  const [localSaving, setLocalSaving] = useState(false);
  const saveRequestGenerationRef = useRef(0);
  const [screenName, setScreenName] = useState<string | undefined>();
  const [identityError, setIdentityError] = useState<string | null>(null);
  const [branchError, setBranchError] = useState<string | null>(null);
  const [branchesReady, setBranchesReady] = useState(() => !localEditor);
  const [cursorColor, setCursorColor] = useState<string | undefined>();
  // Local user id → stable Automerge author when auth is disabled (local-prod).
  const [localAuthorId, setLocalAuthorId] = useState<string | undefined>();

  // Project set management (synced project list)
  const [projectSetState, projectSetActions] = useCollectionSets(active);

  // Keep a ref so callbacks that intentionally omit projectSetState from their
  // dependency arrays (to avoid re-creation churn) can still read the latest status.
  const projectSetStateRef = useRef(projectSetState);
  useLayoutEffect(() => {
    projectSetStateRef.current = projectSetState;
  }, [projectSetState]);

  // Publish the project-set status on <html> so E2E specs can wait for
  // 'connected'. The home renders while the root is still connecting, and
  // the root's doc id exists before its pointers are saved, so neither a
  // visible home nor a non-null getProjectSetDocId() means the set is ready.
  useEffect(() => {
    document.documentElement.dataset.projectSetStatus = projectSetState.status;
  }, [projectSetState.status]);

  // Resolve the per-project author ID before opening a document. See
  // `resolveAuthorIdRequest` for the three-valued contract; callers abandon
  // the open only on `null` (auth failure), proceed on `string`/`undefined`.
  const resolveAuthorId = useCallback(
    async (indexDocId: string) => localEditor
      ? (localAuthorId ?? null)
      : resolveAuthorIdRequest(indexDocId, signedIn, expireSession, localAuthorId),
    [localEditor, signedIn, expireSession, localAuthorId],
  );

  const {
    route,
    hash,
    navigateToProjectSelector,
    navigateToProject,
    navigateToFile,
  } = useRouting();
  const {
    project,
    files,
    folders,
    fileContents,
    binaryFileVersions,
    identities,
    captures,
    isOnline,
    connectionError,
    setConnectionError,
    lastOpenAttempt,
    operationGenerationRef,
    operationIsCurrent,
    openProject,
    disconnectForRoute,
    connectToSharedProject,
    handleSelectProject,
    handleDisconnect,
    handleProjectCreated,
  } = useWorkspaceProjectLifecycle({
    active,
    onTeardown,
    resolveAuthorId,
    screenName,
    cursorColor,
    projectSetStateRef,
    projectSetActions,
    navigateToProject,
    navigateToFile,
    navigateToProjectSelector,
  });

  // bd-sfet3264 (Phase 2D + Phase 4b): track which q2 executors are online for
  // the connected project (via the index-handle capability beacon) and expose
  // a way to ask one to run a document. Beacons come from a connected
  // `q2 provide-hub` (Phase 4).
  const { executors: liveExecutors, requestExecution } = useExecutionChannel(
    active && runtime.serverApis.execution && isOnline,
    project?.indexDocId ?? null,
  );

  // While a project's sync is disconnected, check whether the disconnect is
  // actually an auth rejection (browsers hide the WS upgrade status). Only
  // definitive 401/403 evidence ever clears auth — never network errors.
  // Past the token's exp, useAuth's expiry timer logs out on the first 401
  // (preempting this probe's two-strike); the probe governs earlier drops.
  useAuthProbe({
    enabled: active && runtime.serverApis.auth && signedIn && !!project && !isOnline,
    onAuthRejected: expireSession,
  });

  // Preview sessions: a dead per-run server never returns on this page's
  // port, and a stale tab retrying it starves the next server's
  // WebSocket handshakes in Firefox (bd-ug0doz5q). Stop retrying once
  // /health says it is gone, but leave the open project on screen
  // rather than dropping to the project selector; reload if it comes back.
  useEffect(() => {
    if (!active || !runtime.serverApis.health || !isEphemeralStorage()) return;
    return startEphemeralServerWatchdog({
      checkHealth: probeHealth,
      teardown: async () => {
        stopNetwork();
        await disconnectProjectSet();
      },
      onServerBack: () => window.location.reload(),
    });
  }, [active, runtime.serverApis.health]);

  // While sync is online, keep the sliding session alive: WS traffic
  // never slides the server-side idle window (validate-once at
  // upgrade), so a periodic /auth/me is the keep-alive — and its
  // response carries the slid expiry back into useAuth's schedules.
  useSessionKeepAlive({
    enabled: active && runtime.serverApis.auth && signedIn && isOnline,
    onAuthState: applyAuth,
    onAuthRejected: expireSession,
  });

  // Capture the ephemeral-hub flag from the boot URL (once, before the
  // share handler below clears the hash from the address bar). Only
  // `q2 preview --ui editor` emits it: the serving hub is a throwaway
  // per-session server, so project-set onboarding is skipped entirely
  // (bd-zf4ryvuq). The preview-embed build (VITE_EPHEMERAL_STORAGE=1,
  // bd-sw4xy1vw) only ever serves such a hub, so the flag holds for the
  // whole artifact — including after a reload, when the boot URL's
  // share hash is gone.
  const [ephemeralHub] = useState(() => {
    if (isEphemeralStorage()) return true;
    const bootRoute = parseHashRoute(window.location.hash);
    return bootRoute.type === 'share' && bootRoute.ephemeral === true;
  });

  // First-run onboarding (bd-4h1hv60p): when no project set exists, create
  // the personal root silently against DEFAULT_SYNC_SERVER (or migrate
  // legacy IDB projects into one) and land on the home — there is no setup
  // screen. The one boot URL that owns setup itself is an inbound
  // `#/link-project-set/…` link: its handler in the initial-URL effect
  // links the other browser's set *as the root*, which an auto-created
  // empty root would pre-empt (the linked set would land as a secondary
  // collection). Captured once, like `ephemeralHub` — the address bar is
  // scrubbed before the collections hook resolves.
  const [bootLinksProjectSet] = useState(
    () => parseHashRoute(window.location.hash).type === 'link-project-set',
  );

  // Seed the "Examples / Templates" collection (bd-3fwtdhil) once a
  // brand-new browser has created its root. Skipped for invite boots
  // (share and join-collection links), so an invitee lands on what they
  // were sent and nothing else, and for ephemeral preview hubs, whose
  // project set is throwaway. Every project comes from a registry choice
  // flagged `seed`; failures are per project and logged, never fatal.
  const [bootIsInvite] = useState(() => {
    const type = parseHashRoute(window.location.hash).type;
    return type === 'share' || type === 'join-collection';
  });
  const seedExamples = useCallback(async () => {
    const generation = operationGenerationRef.current;
    if (!operationIsCurrent(generation)) return;
    const result = await seedExampleProjects({
      syncServer: DEFAULT_SYNC_SERVER,
      resolveSyncServerUrl,
      getProjectChoices,
      createProject: wasmCreateProject,
      createNewProject: async (opts) => {
        if (!operationIsCurrent(generation)) throw workspaceOperationCancelled();
        if (isLocalEditor()) await disconnectProjectForRuntime();
        if (!operationIsCurrent(generation)) throw workspaceOperationCancelled();
        const policy = repositoryConnectionPolicy(opts.syncServer);
        return createNewProject(
          {
            ...opts,
            syncServer: policy.resolvedSyncServer,
            storage: policy.storage,
            network: policy.network,
            storageAdapter: policy.storageAdapter,
          },
          undefined,
          screenName,
          cursorColor,
          resolveAuthorId,
        );
      },
      addLocalProject: async (...args) => {
        if (!operationIsCurrent(generation)) throw workspaceOperationCancelled();
        return projectStorage.addProject(...args);
      },
      createCollection: async (name) => {
        if (!operationIsCurrent(generation)) throw workspaceOperationCancelled();
        return projectSetActions.createCollection(name);
      },
      addProjectToCollection: (collectionDocId, entry) => {
        if (!operationIsCurrent(generation)) throw workspaceOperationCancelled();
        projectSetActions.addProjectToCollection(collectionDocId, entry);
      },
      log: (message, detail) => console.warn(`[seedExamples] ${message}`, detail),
    }).catch((error: unknown) => {
      if (error instanceof Error && error.name === 'AbortError') return null;
      throw error;
    });
    if (result) {
      if (isLocalEditor()) await reportLocalFlush(flushProjectSets);
      if (!operationIsCurrent(generation)) return;
      console.log(
        `[seedExamples] seeded ${result.seeded.length} example project(s)` +
          (result.failed.length > 0 ? `, ${result.failed.length} failed` : ''),
      );
    }
  }, [screenName, cursorColor, resolveAuthorId, projectSetActions, operationIsCurrent, operationGenerationRef]);

  useAutoEstablishRoot({
    status: projectSetState.status,
    enabled: active && !bootLinksProjectSet,
    createProjectSet: projectSetActions.createProjectSet,
    migrateProjects: projectSetActions.migrateProjects,
    // E2E builds skip seeding: every Playwright test boots a fresh profile,
    // and four surprise projects break fixtures that assume an empty start
    // (and add connect load that stalls CI). A future e2e test for seeding
    // itself should opt in explicitly rather than un-gate this.
    onFreshRoot:
      bootIsInvite || ephemeralHub || localEditor || import.meta.env.VITE_E2E === '1'
        ? undefined
        : seedExamples,
  });

  // `q2 preview` session config (bd-ov4gqk3m): when the serving server
  // is a preview started without --allow-edit, the editor shows an
  // ephemeral-session banner. Null on a standalone hub (no such
  // endpoint), which never shows the banner. Unlike the boot-URL flag
  // above this survives reloads and works for --join guests, whose
  // proxy splices every connection through to the host.
  const previewSession = usePreviewSession(runtime.serverApis.preview);

  useEffect(() => {
    if (!active || !localEditor) return;
    const generation = operationGenerationRef.current;
    let cancelled = false;
    void initializeBranchService().then(() => {
      if (!cancelled && operationIsCurrent(generation)) {
        setBranchError(null);
        setBranchesReady(true);
      }
    }).catch((error: unknown) => {
      if (!cancelled && operationIsCurrent(generation)) {
        setBranchError(error instanceof Error ? error.message : String(error));
      }
    });
    return () => {
      cancelled = true;
    };
  }, [active, localEditor, operationIsCurrent, operationGenerationRef]);

  useEffect(() => {
    if (!active) return;
    const generation = operationGenerationRef.current;
    void (async () => {
      try {
        const settings = await getUserIdentity();
        if (!operationIsCurrent(generation)) return;
        setIdentityError(null);
        setLocalAuthorId(authorIdFromUserId(settings.userId));
        if (auth?.name && settings.createdAt === settings.updatedAt) {
          const updated = await updateUserName(auth.name);
          if (!operationIsCurrent(generation)) return;
          setScreenName(updated.userName);
          setCursorColor(updated.userColor);
        } else {
          setScreenName(settings.userName);
          setCursorColor(settings.userColor);
        }
      } catch (error) {
        if (!operationIsCurrent(generation)) return;
        if (localEditor) persistenceReporter.report({ operation: 'load', error });
        setIdentityError(error instanceof Error ? error.message : String(error));
      }
    })();
  }, [active, auth, operationIsCurrent, localEditor, operationGenerationRef]);


  const [inviteJoinState, setInviteJoinState] = useState<'idle' | 'joining'>('idle');
  const [inviteError, setInviteError] = useState<string | null>(null);
  // Set after a successful invite join/open; drives the one-time editor
  // welcome banner (dismissal persists per target id inside the banner).
  const [welcomeInvite, setWelcomeInvite] = useState<{
    kind: 'collection' | 'project';
    targetId: string;
    targetName: string;
    inviter: string;
  } | null>(null);
  // Set after joining a collection via an invite: the home screen sorts
  // this collection to the top so the invitee lands looking at what they
  // just accepted. Session-scoped on purpose.
  const [promotedCollectionId, setPromotedCollectionId] = useState<string | null>(null);

  // Track if we've done the initial URL-based navigation
  const initialLoadRef = useRef(false);
  const skipShareScrubDisconnectRef = useRef(false);
  const selectorErrorRef = useRef<{ message: string; keepRetry: boolean } | null>(null);

  // Choose between the collections-based projects home and the classic modal
  // selector. Persisted so the choice survives reloads.
  const [uiVariant, setUiVariant] = useState<'collections' | 'classic'>(() =>
    !localEditor && localStorage.getItem('qh-ui-variant') === 'classic'
      ? 'classic'
      : 'collections',
  );
  const switchUiVariant = useCallback((variant: 'collections' | 'classic') => {
    localStorage.setItem('qh-ui-variant', variant);
    setUiVariant(variant);
  }, []);

  const editorConnection = useMemo(() => ({
    project,
    files,
    folders,
    fileContents,
    binaryFileVersions,
    identities,
    captures,
    isOnline,
    error: connectionError,
  }), [project, files, folders, fileContents, binaryFileVersions, identities, captures, isOnline, connectionError]);
  const editorProjectId = project?.id ?? null;
  const handleEditorNavigateToFile = useCallback((filePath: string, options?: ProjectOpenFileOptions) => {
    if (editorProjectId !== null) navigateToFile(editorProjectId, filePath, options);
  }, [editorProjectId, navigateToFile]);
  const handleWelcomeRename = useCallback(async (name: string) => {
    const updated = await updateUserName(name);
    setScreenName(updated.userName);
  }, []);
  // Whether the welcome banner belongs on the currently open project: a
  // project invite's banner only on that project; a collection
  // invite's banner on the first project opened from that collection.
  const welcomeMatchesProject = useCallback((
    invite: { kind: 'collection' | 'project'; targetId: string },
    proj: ProjectEntry,
  ): boolean => {
    const bare = (id: string) => id.replace(/^automerge:/, '');
    if (invite.kind === 'project') {
      return bare(invite.targetId) === bare(proj.indexDocId);
    }
    const collection = projectSetState.collections.find(
      (c) => bare(c.docId) === bare(invite.targetId),
    );
    return !!collection?.entries.some((e) => bare(e.indexDocId) === bare(proj.indexDocId));
  }, [projectSetState.collections]);

  const editorBanner = useMemo(() => {
    if (!welcomeInvite || !screenName || !project || !welcomeMatchesProject(welcomeInvite, project)) {
      return undefined;
    }
    return (
      <EditorWelcomeBanner
        kind={welcomeInvite.kind}
        targetId={welcomeInvite.targetId}
        targetName={welcomeInvite.targetName}
        inviter={welcomeInvite.inviter}
        userName={screenName}
        onRename={handleWelcomeRename}
      />
    );
  }, [handleWelcomeRename, project, screenName, welcomeInvite, welcomeMatchesProject]);

  const supportedLocalRoute =
    (route.type === 'project-selector' && ['', '#', '#/'].includes(hash)) ||
    route.type === 'project' ||
    route.type === 'file';
  const unsupportedLocalRoute = localEditor && !supportedLocalRoute;
  useEffect(() => {
    if (unsupportedLocalRoute) navigateToProjectSelector({ replace: true });
  }, [unsupportedLocalRoute, navigateToProjectSelector]);

  // Invite-first onboarding (bd-fxdcxbpq): the personal root is established
  // behind the landing screen by useAutoEstablishRoot above (it runs for
  // every boot now), so the invitee only ever sees "join Team docs". The
  // landing's CTA stays disabled until the root is connected.

  // Invite landing CTA (project invite): connect to the shared project
  // and open the editor on the shared file. Connection deliberately
  // happens here, on the click, not on route load (bd-fxdcxbpq).
  const handleShareCta = useCallback(async () => {
    const generation = operationGenerationRef.current;
    if (!pendingShare || !operationIsCurrent(generation)) return;
    setInviteJoinState('joining');
    setInviteError(null);
    const error = await connectToSharedProject(
      {
        indexDocId: pendingShare.indexDocId,
        syncServer: pendingShare.syncServer,
        name: pendingShare.name,
        filePath: pendingShare.filePath,
      },
      { quiet: true },
    );
    if (!operationIsCurrent(generation)) return;
    if (error) {
      setInviteError(error);
      setInviteJoinState('idle');
      return;
    }
    // The invite is consumed — drop the stashed pre-auth hash so a later
    // visit to the app root doesn't bounce back onto the landing card.
    clearPreAuthHash();
    setWelcomeInvite({
      kind: 'project',
      targetId: pendingShare.indexDocId,
      targetName: pendingShare.name,
      inviter: pendingShare.from ?? 'A collaborator',
    });
    onPendingShareChange(null);
    setInviteJoinState('idle');
  }, [pendingShare, connectToSharedProject, operationIsCurrent, onPendingShareChange, operationGenerationRef]);

  // Invite landing CTA (collection invite): subscribe with the identity
  // from the account (no name/color form), then land on the home screen
  // with the joined collection promoted to the top — the invite was to
  // the collection, not to any particular document. The welcome banner
  // shows later, on the first project opened from that collection.
  const handleCollectionCta = useCallback(
    async (inviteRoute: JoinCollectionRoute) => {
      const generation = operationGenerationRef.current;
      if (!operationIsCurrent(generation)) return;
      setInviteJoinState('joining');
      setInviteError(null);
      try {
        await projectSetActions.subscribeCollection(
          inviteRoute.collectionId,
          inviteRoute.syncServer || DEFAULT_SYNC_SERVER,
        );
        if (!operationIsCurrent(generation)) return;
      } catch (err) {
        if (!operationIsCurrent(generation)) return;
        setInviteError(err instanceof Error ? err.message : 'Could not join the collection.');
        setInviteJoinState('idle');
        return;
      }
      clearPreAuthHash();
      setWelcomeInvite({
        kind: 'collection',
        targetId: inviteRoute.collectionId,
        targetName: inviteRoute.collectionName,
        inviter: inviteRoute.inviter,
      });
      setPromotedCollectionId(inviteRoute.collectionId);
      setInviteJoinState('idle');
      navigateToProjectSelector({ replace: true });
    },
    [projectSetActions, navigateToProjectSelector, operationIsCurrent, operationGenerationRef],
  );

  // Ephemeral preview boot (bd-zf4ryvuq): the personal root is established
  // silently by useAutoEstablishRoot above. DEFAULT_SYNC_SERVER is '/ws' in
  // the preview-embed build, i.e. the ephemeral hub itself; the root doc
  // lives in IndexedDB and re-syncs to whatever ephemeral hub serves this
  // origin next.

  // Denormalize a peek summary onto this user's project-set entry while a
  // project is open. Kept current as files and identities change (both are
  // low-frequency: file add/remove/rename, presence join). This is a per-user
  // cache of "the project as I last saw it" — list surfaces (cards, peek)
  // read it so they never need a sync connection per project.
  // The actions object is rebuilt per render but its methods are stable
  // useCallbacks — destructure so the dep is the stable method.
  const updateProjectSummary = projectSetActions.updateProjectSummary;
  useEffect(() => {
    if (!project || projectSetState.status !== 'connected' || files.length === 0) return;
    // You are always a contributor; presence identities fill in everyone else
    // (they can lag connection, so self is added explicitly).
    const seen = screenName ? [{ name: screenName, color: cursorColor ?? '#447099' }] : [];
    for (const i of Object.values(identities)) {
      if (!seen.some((s) => s.name === i.name)) seen.push({ name: i.name, color: i.color });
    }
    updateProjectSummary(project.indexDocId, {
      fileCount: files.length,
      topFiles: files.slice(0, 5).map((f) => f.path),
      contributors: seen.slice(0, 6),
      asOf: new Date().toISOString(),
    });
  }, [project, files, identities, screenName, cursorColor, projectSetState.status, updateProjectSummary]);

  // Live refs for the dev-only console debug API. The API itself
  // is installed once (per the gate below) and reads current state
  // through these refs, so it doesn't churn on every project /
  // route change. See `services/debugApi.ts` and bd-2rv8.
  const projectRef = useRef(project);
  const filesRef = useRef<FileEntry[]>(files);
  const routeRef = useRef<Route>(route);
  const navigateToFileRef = useRef(navigateToFile);
  useLayoutEffect(() => {
    projectRef.current = project;
    filesRef.current = files;
    routeRef.current = route;
    navigateToFileRef.current = navigateToFile;
  }, [project, files, route, navigateToFile]);

  useEffect(() => {
    if (import.meta.env.VITE_LOCAL_EDITOR === '1' || localEditor) return;
    const enabled =
      import.meta.env.DEV ||
      (typeof localStorage !== 'undefined' &&
        localStorage.getItem('quartoDebug') === '1');
    if (!enabled) return;
    return installDebugApi({
      getProject: () => projectRef.current,
      getFiles: () => filesRef.current,
      getActiveFile: () => {
        const r = routeRef.current;
        return r.type === 'file' ? r.filePath : null;
      },
      setActiveFile: (path: string) => {
        const p = projectRef.current;
        if (!p) {
          throw new Error('quartoDebug.setActiveFile: no project loaded');
        }
        navigateToFileRef.current(p.id, path);
      },
    });
  }, [localEditor]);

  // Handle browser back/forward navigation
  // We use a separate effect instead of the onRouteChange callback to avoid
  // circular dependencies (the callback would need navigateToProjectSelector
  // which isn't defined until after useRouting returns).
  const prevRouteRef = useRef<Route>(route);

  // Report a project-route failure on the selector: the route change that
  // follows hands the error to disconnectForRoute, so it survives the
  // disconnect. keepRetry: the failure was an open that Retry can repeat.
  const showErrorOnSelector = useCallback((message: string, { keepRetry }: { keepRetry: boolean }) => {
    setConnectionError(message);
    selectorErrorRef.current = { message, keepRetry };
    navigateToProjectSelector({ replace: true });
  }, [setConnectionError, navigateToProjectSelector]);

  useEffect(() => {
    const prevRoute = prevRouteRef.current;
    prevRouteRef.current = route;

    // Skip if route hasn't changed (this effect also runs on initial mount)
    if (
      prevRoute.type === route.type &&
      (route.type === 'project-selector' ||
        ((route.type === 'project' || route.type === 'file') &&
          (prevRoute.type === 'project' || prevRoute.type === 'file') &&
          route.projectId === prevRoute.projectId))
    ) {
      return;
    }

    if (
      skipShareScrubDisconnectRef.current &&
      prevRoute.type === 'share' &&
      route.type === 'project-selector'
    ) {
      skipShareScrubDisconnectRef.current = false;
      return;
    }

    // Handle route change (browser back/forward)
    const handleRouteChange = async () => {
      const generation = operationGenerationRef.current;
      if (!operationIsCurrent(generation) || unsupportedLocalRoute) return;
      if (route.type === 'project-selector') {
        const selectorError = selectorErrorRef.current ?? undefined;
        selectorErrorRef.current = null;
        await disconnectForRoute(generation, selectorError);
      } else if (route.type === 'project' || route.type === 'file') {
        // Navigating to a project (possibly different from current)
        const currentProjectId = project?.id;
        if (route.projectId !== currentProjectId) {
          // Different project - need to load it
          const targetProject = await projectStorage.getProject(route.projectId);
          if (!operationIsCurrent(generation)) return;
          if (targetProject) {
            setConnectionError(null);
            try {
              await openProject(targetProject, generation, route.type === 'file' ? route.filePath : undefined);
            } catch (err) {
              if (!operationIsCurrent(generation)) return;
              showErrorOnSelector(err instanceof Error ? err.message : String(err), { keepRetry: true });
            }
          } else {
            // Project not found in IndexedDB
            showErrorOnSelector(`Project not found. It may have been deleted.`, { keepRetry: false });
          }
        }
        // If same project, file navigation will be handled by Editor (Phase 2)
      }
    };

    handleRouteChange();
  }, [route, project, operationIsCurrent, unsupportedLocalRoute, disconnectForRoute, openProject, operationGenerationRef, setConnectionError, showErrorOnSelector]);

  // Handle initial URL-based navigation
  const { linkProjectSet, mergeIntoProjectSet } = projectSetActions;
  useEffect(() => {
    if (!active || initialLoadRef.current || unsupportedLocalRoute) return;
    // Connect only once the local identity has loaded. `resolveAuthorId` and the screen name
    // are read from this render; before the async `getUserIdentity()` lands they are undefined,
    // and a connection opened without them stamps no author on its edits and registers no
    // identity, so a docx download names comment authors by raw actor-id prefix. (With auth on,
    // the author id comes from the server, but the screen name is still needed for the identity.)
    if (screenName === undefined || (!signedIn && localAuthorId === undefined)) return;
    initialLoadRef.current = true;

    const loadFromUrl = async () => {
      const generation = operationGenerationRef.current;
      // Handle link-project-set URLs
      if (route.type === 'link-project-set') {
        // SECURITY: Immediately clear the URL
        navigateToProjectSelector({ replace: true });

        const linkRoute = route as LinkProjectSetRoute;

        if (!linkRoute.syncServer) {
          setConnectionError('This project set link is incomplete.');
          return;
        }

        // Normalize the docId
        const normalizedDocId = linkRoute.projectSetDocId.startsWith('automerge:')
          ? linkRoute.projectSetDocId
          : `automerge:${linkRoute.projectSetDocId}`;

        // Check if we have legacy projects to merge
        const legacy = await projectStorage.listProjects();
        if (!operationIsCurrent(generation)) return;
        if (legacy.length > 0) {
          await mergeIntoProjectSet(normalizedDocId, linkRoute.syncServer);
        } else {
          await linkProjectSet(normalizedDocId, linkRoute.syncServer);
        }
        return;
      }

      // Handle shareable link URLs
      if (route.type === 'share') {
        // SECURITY: Immediately clear the URL to prevent indexDocId from appearing
        // in browser history, bookmarks, or being accidentally shared.
        skipShareScrubDisconnectRef.current = true;
        navigateToProjectSelector({ replace: true });

        const shareRoute = route as ShareRoute;

        // Non-ephemeral share links render the InviteLanding card
        // (bd-fxdcxbpq): connection happens on the CTA click, not here.
        // The route was captured into pendingShare at boot.
        if (!shareRoute.ephemeral) {
          return;
        }

        // Ephemeral preview boots keep the eager connect: the user asked
        // for a preview session, not an invite.
        if (!shareRoute.syncServer || !shareRoute.filePath || !shareRoute.name) {
          setConnectionError(
            'This share link is incomplete. Please ask the sender to share a new link.'
          );
          return;
        }

        await connectToSharedProject({
          indexDocId: shareRoute.indexDocId,
          syncServer: shareRoute.syncServer,
          name: shareRoute.name,
          filePath: shareRoute.filePath,
        });
        return;
      }

      if (route.type === 'project' || route.type === 'file') {
        // URL specifies a project - try to load it
        const targetProject = await projectStorage.getProject(route.projectId);
        if (!operationIsCurrent(generation)) return;
        if (targetProject) {
          setConnectionError(null);
          try {
            await openProject(targetProject, generation, route.type === 'file' ? route.filePath : undefined);
          } catch (err) {
            if (!operationIsCurrent(generation)) return;
            showErrorOnSelector(err instanceof Error ? err.message : String(err), { keepRetry: true });
          }
        } else if (isEphemeralStorage()) {
          // Ephemeral storage mode (bd-sw4xy1vw) keeps no project
          // records across page reloads. Rebuild the session from the
          // preview server's boot params (every editor-UI session
          // serves them at /api/preview/config, bd-7htq16rx) instead of
          // reporting a missing project. A non-preview server answers
          // without editorBoot and falls through to the error.
          const config = await fetchPreviewSessionConfig();
          if (!operationIsCurrent(generation)) return;
          if (config?.editorBoot) {
            await connectToSharedProject({
              indexDocId: config.editorBoot.indexDocId,
              syncServer: hubPath('/ws'),
              name: config.editorBoot.name,
              filePath: config.editorBoot.file,
            });
            return;
          }
          showErrorOnSelector(`Project not found. It may have been deleted.`, { keepRetry: false });
        } else {
          // Project not found - show error and stay on project selector
          showErrorOnSelector(`Project not found. It may have been deleted.`, { keepRetry: false });
        }
      }
      // If route is 'project-selector', do nothing - we're already there
    };

    loadFromUrl();
  }, [active, route, navigateToProjectSelector, navigateToProject, navigateToFile, connectToSharedProject, screenName, localAuthorId, signedIn, operationIsCurrent, unsupportedLocalRoute, openProject, operationGenerationRef, setConnectionError, linkProjectSet, mergeIntoProjectSet, showErrorOnSelector]);

  const handleSaveRequest = useCallback(async () => {
    if (!isLocalEditor()) {
      setShowSaveToast(true);
      return;
    }
    const requestGeneration = ++saveRequestGenerationRef.current;
    setShowSaveToast(false);
    setLocalSaving(true);
    try {
      const unchanged = await flushLocalSave();
      if (requestGeneration === saveRequestGenerationRef.current && unchanged) {
        setShowSaveToast(true);
      }
    } catch (error) {
      if (requestGeneration === saveRequestGenerationRef.current) {
        setConnectionError(error instanceof Error ? error.message : String(error));
      }
    } finally {
      if (requestGeneration === saveRequestGenerationRef.current) setLocalSaving(false);
    }
  }, [setConnectionError]);

  // Intercept Ctrl+S / Cmd+S to prevent browser save dialog
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key === 's') {
        e.preventDefault();
        void handleSaveRequest();
      }
    };

    // Listen for save events from preview iframe
    const handleMessage = (e: MessageEvent) => {
      if (e.data?.type === 'hub-client-save') {
        void handleSaveRequest();
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    window.addEventListener('message', handleMessage);
    return () => {
      window.removeEventListener('keydown', handleKeyDown);
      window.removeEventListener('message', handleMessage);
    };
  }, [handleSaveRequest]);

  const handleContentOperations = useCallback((path: string, changes: EditorContentChange[]) => {
    applyEditorOperations(path, changes);
  }, []);

  if (!active) return null;

  const signInStatus: SignInStatusValue | null = session.kind === 'authenticated'
    ? { email: session.auth.email, onSignOut: logout }
    : null;

  const storageError = identityError ?? branchError;
  if (storageError) {
    return (
      <main className="project-selector local-storage-error" role="alert">
        <h1>Could not open browser storage</h1>
        <p>{storageError}. Check browser storage permissions and available space, then reload.</p>
        <button className="qh-btn primary" onClick={() => window.location.reload()}>
          Reload
        </button>
      </main>
    );
  }

  // Gate on screen name being loaded (fast IndexedDB read).
  // Prevents connects from firing before the identity can be written.
  if (screenName === undefined || (localEditor && !branchesReady)) {
    return (
      <div className="project-selector" style={{ alignItems: 'center', justifyContent: 'center' }}>
        <LoadingIndicator />
      </div>
    );
  }

  // Dev harness: render components in isolation for visual testing.
  // Only reachable in development builds and VITE_E2E=1 test builds; in
  // production the DevRoute type is never parsed (see routing.ts).
  if (!localEditor && route.type === 'dev') {
    return <DevHarnessLazy page={route.page} />;
  }

  // Invite landings (bd-fxdcxbpq). Always shown for an invite route, ahead
  // of the setup/migration screens: the effect above establishes the
  // personal root (creating or silently migrating) so the invitee only
  // ever sees the invite card, never onboarding prompts. The CTA stays
  // disabled until the root is connected (was "Connecting…" previously).
  if (!localEditor && route.type === 'join-collection') {
    return (
      <InviteLanding
        kind="collection"
        inviter={route.inviter}
        title={route.collectionName}
        preview={route.preview}
        signedIn={true}
        joinState={inviteJoinState}
        ctaDisabled={projectSetState.status !== 'connected'}
        error={inviteError}
        onCta={() => void handleCollectionCta(route)}
      />
    );
  }

  // Document invite landing: shown until the CTA connects and opens the
  // editor (share routes no longer auto-connect on load).
  if (!localEditor && pendingShare && !project) {
    const incomplete =
      !pendingShare.syncServer || !pendingShare.filePath || !pendingShare.name;
    return (
      <InviteLanding
        kind="project"
        inviter={pendingShare.from ?? 'A collaborator'}
        title={pendingShare.name || 'Shared project'}
        preview={pendingShare.preview}
        signedIn={true}
        joinState={inviteJoinState}
        ctaDisabled={incomplete}
        error={
          inviteError ??
          (incomplete
            ? 'This share link is incomplete. Please ask the sender to share a new link.'
            : null)
        }
        onCta={() => void handleShareCta()}
      />
    );
  }

  // The root could not be established or reconnected: the home still
  // renders, with the failure in its error banner and Retry re-running
  // the collections initialization. A project-open failure
  // (`connectionError`) takes precedence, since it is the more recent,
  // user-triggered one, unless it has no Retry and the root failed too:
  // then the root failure and its Retry show. The classic selector has no
  // Retry, so it shows the project-open failure whenever there is one.
  // Ephemeral preview boots show nothing: the preview works without a
  // project set.
  const projectSetError =
    !ephemeralHub && projectSetState.status === 'error'
      ? (projectSetState.error ?? 'Could not load your project list.')
      : null;
  const showConnectionError =
    connectionError !== null && (lastOpenAttempt !== null || projectSetError === null);
  const homeError = showConnectionError ? connectionError : projectSetError;
  const homeRetry =
    showConnectionError
      ? lastOpenAttempt !== null
        ? () => void handleSelectProject(lastOpenAttempt.project, lastOpenAttempt.filePathOverride)
        : undefined
      : projectSetError !== null
        ? () => void projectSetActions.retry()
        : undefined;

  return (
    <SignInStatusProvider value={signInStatus}>
      <SkipLink />
      {localEditor && <LocalPersistenceStatus saving={localSaving} showStorageNotice={!project} />}
      {!project ? (
        uiVariant === 'collections' ? (
          <ProjectsHome
            onSelectProject={handleSelectProject}
            onProjectCreated={handleProjectCreated}
            error={homeError}
            onRetry={homeRetry}
            onSignOut={signedIn ? logout : undefined}
            authEmail={auth?.email}
            authPicture={auth?.picture}
            onScreenNameChange={setScreenName}
            onColorChange={setCursorColor}
            projectSetDocId={projectSetActions.getProjectSetDocId()}
            projectSetSyncServer={projectSetActions.getSyncServer()}
            projectSetStatus={projectSetState.status}
            projectSetEntries={projectSetState.status === 'connected' ? projectSetState.projects : undefined}
            onRemoveProjectFromSet={projectSetActions.removeProject}
            onTouchProject={projectSetActions.touchProject}
            onAddProjectToSet={projectSetActions.addProject}
            onImportProjects={projectSetActions.importProjects}
            onSubscribeCollection={projectSetActions.subscribeCollection}
            onRenameProject={projectSetActions.updateProjectDescription}
            onUpdateProjectSummary={projectSetActions.updateProjectSummary}
            collections={projectSetState.collections}
            promoteCollectionId={promotedCollectionId ?? undefined}
            onCreateCollection={projectSetActions.createCollection}
            onUnsubscribeCollection={projectSetActions.unsubscribeCollection}
            onRenameCollection={projectSetActions.renameCollection}
            onAddProjectToCollection={projectSetActions.addProjectToCollection}
            onRemoveProjectFromCollection={projectSetActions.removeProjectFromCollection}
            onMoveProjectBetweenCollections={projectSetActions.moveProjectBetweenCollections}
            onSwitchToClassicUi={() => switchUiVariant('classic')}
          />
        ) : (
          <>
            <ProjectSelector
              onSelectProject={handleSelectProject}
              onProjectCreated={handleProjectCreated}
              error={connectionError ?? projectSetError}
              onSignOut={signedIn ? logout : undefined}
              authEmail={auth?.email}
              authPicture={auth?.picture}
              onScreenNameChange={setScreenName}
              onColorChange={setCursorColor}
              authName={auth?.name}
              projectSetDocId={projectSetActions.getProjectSetDocId()}
              projectSetSyncServer={projectSetActions.getSyncServer()}
              projectSetStatus={projectSetState.status}
              projectSetEntries={projectSetState.status === 'connected' ? projectSetState.projects : undefined}
              onRemoveProjectFromSet={projectSetActions.removeProject}
              onTouchProject={projectSetActions.touchProject}
              onAddProjectToSet={projectSetActions.addProject}
            />
            <button
              className="ui-variant-toggle"
              onClick={() => switchUiVariant('collections')}
              title="Collections-based projects home"
            >
              Try the new projects home
            </button>
          </>
        )
      ) : (
        <ErrorBoundary>
          <ProjectProvider
            connection={editorConnection}
            filePath={route.type === 'file' ? route.filePath : null}
            anchor={route.type === 'file' ? route.anchor : undefined}
            onNavigateToFile={handleEditorNavigateToFile}
          >
            <div className="workspace-project-editor">
            <WorkspaceProjectEditor
              onDisconnect={handleDisconnect}
              onContentOperations={handleContentOperations}
              route={route}
              onNavigateToFile={handleEditorNavigateToFile}
              executorsOnline={liveExecutors.length > 0}
              onRequestExecution={requestExecution}
              sessionEphemeral={previewSession?.allowEdit === false}
              userName={screenName}
              banner={editorBanner}
            />
            </div>
          </ProjectProvider>
        </ErrorBoundary>
      )}
      <Toast
        message={notifications.autoSaved}
        visible={showSaveToast}
        onHide={() => setShowSaveToast(false)}
      />
    </SignInStatusProvider>
  );
}

export default Workspace;
