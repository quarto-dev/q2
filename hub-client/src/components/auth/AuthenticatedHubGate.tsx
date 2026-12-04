/* eslint-disable react-hooks/refs -- Retain the previous session during render until teardown finishes. */
import { useCallback, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useAuthProvider } from '../../auth/AuthProvider';
import { readAuthErrorReason } from '../../auth/authError';
import { useAuth } from '../../hooks/useAuth';
import type { AuthState } from '../../services/authService';
import { signInStatus as signInStatusStrings } from '../../strings';
import { buildHashRoute, hubPath, parseHashRoute, savePreAuthHash } from '../../utils/routing';
import type { ShareRoute } from '../../utils/routing';
import Workspace from '../../Workspace';
import type { WorkspaceSession } from '../../Workspace';
import InviteLanding from '../InviteLanding';
import LoadingIndicator from '../Loading';
import { LoginScreen } from './LoginScreen';

interface AuthenticatedHubGateProps {
  pendingShare: ShareRoute | null;
  onPendingShareChange: (share: ShareRoute | null) => void;
}

function AuthLoading() {
  return (
    <div className="project-selector" style={{ alignItems: 'center', justifyContent: 'center' }}>
      <LoadingIndicator />
    </div>
  );
}

export default function AuthenticatedHubGate({
  pendingShare,
  onPendingShareChange,
}: AuthenticatedHubGateProps) {
  const {
    auth,
    loading: authLoading,
    logout,
    sessionExpired,
    expireSession,
    applyAuth,
  } = useAuth();
  const authProvider = useAuthProvider();
  const workspaceAuthRef = useRef<AuthState | null>(null);
  const latestAuthRef = useRef<AuthState | null>(auth);
  const teardownRef = useRef<(() => Promise<void>) | null>(null);
  const teardownPromiseRef = useRef<Promise<void> | null>(null);
  const [teardownPending, setTeardownPending] = useState(false);
  const [teardownComplete, setTeardownComplete] = useState(false);

  const registerTeardown = useCallback((teardown: () => Promise<void>) => {
    teardownRef.current = teardown;
  }, []);

  useLayoutEffect(() => {
    latestAuthRef.current = auth;
    if (auth && !authLoading) workspaceAuthRef.current = auth;
  }, [auth, authLoading]);

  useLayoutEffect(() => {
    if (auth) {
      if (teardownComplete && !teardownPromiseRef.current) setTeardownComplete(false);
      return;
    }
    if (
      authLoading ||
      !workspaceAuthRef.current ||
      teardownComplete ||
      teardownPromiseRef.current
    ) {
      return;
    }
    const teardown = teardownRef.current;
    if (!teardown) return;
    setTeardownPending(true);
    const operation = teardown().catch((error: unknown) => {
      console.error('[auth] workspace teardown failed:', error);
    });
    teardownPromiseRef.current = operation;
    void operation.finally(() => {
      teardownPromiseRef.current = null;
      setTeardownPending(false);
      setTeardownComplete(true);
      if (!latestAuthRef.current) workspaceAuthRef.current = null;
    });
  }, [auth, authLoading, teardownComplete]);

  useLayoutEffect(() => {
    if (!auth && !authLoading && pendingShare) {
      savePreAuthHash(buildHashRoute(pendingShare));
      if (parseHashRoute(window.location.hash).type === 'share') {
        window.history.replaceState(
          null,
          '',
          `${window.location.pathname}${window.location.search}#/`,
        );
      }
    }
  }, [auth, authLoading, pendingShare]);

  const [authErrorReason] = useState(() => {
    const reason = readAuthErrorReason(window.location.search);
    if (reason !== undefined) {
      window.history.replaceState(null, '', window.location.pathname + window.location.hash);
    }
    return reason;
  });

  const workspaceAuth = authLoading
    ? null
    : auth ?? (teardownComplete ? null : workspaceAuthRef.current);
  const session = useMemo<WorkspaceSession | null>(
    () =>
      workspaceAuth
        ? {
            kind: 'authenticated',
            auth: workspaceAuth,
            logout,
            expireSession,
            applyAuth,
          }
        : null,
    [workspaceAuth, logout, expireSession, applyAuth],
  );

  const sessionLost = !authLoading && !auth && workspaceAuth !== null;
  let content = null;
  if (authLoading || sessionLost || teardownPending) {
    content = <AuthLoading />;
  } else if (!auth) {
    const signInCta = (
      <authProvider.SignInButton
        loginUri={window.location.origin + hubPath('/auth/callback')}
        text="continue_with"
      />
    );
    if (pendingShare) {
      const incomplete = !pendingShare.syncServer || !pendingShare.filePath || !pendingShare.name;
      content = (
        <InviteLanding
          kind="project"
          inviter={pendingShare.from ?? 'A collaborator'}
          title={pendingShare.name || 'Shared project'}
          preview={pendingShare.preview}
          signedIn={false}
          signInCta={signInCta}
          joinState="idle"
          error={
            incomplete
              ? 'This share link is incomplete. Please ask the sender to share a new link.'
              : null
          }
          onCta={() => {}}
        />
      );
    } else {
      const route = parseHashRoute(window.location.hash);
      content = route.type === 'join-collection' ? (
        <InviteLanding
          kind="collection"
          inviter={route.inviter}
          title={route.collectionName}
          preview={route.preview}
          signedIn={false}
          signInCta={signInCta}
          joinState="idle"
          onCta={() => {}}
        />
      ) : (
        <LoginScreen
          errorReason={authErrorReason}
          message={sessionExpired ? signInStatusStrings.sessionExpired : undefined}
        />
      );
    }
  }

  return (
    <>
      {session ? (
        <Workspace
          session={session}
          active={!!auth && !authLoading && !sessionLost && !teardownPending}
          pendingShare={pendingShare}
          onPendingShareChange={onPendingShareChange}
          onTeardown={registerTeardown}
        />
      ) : null}
      {content}
    </>
  );
}
