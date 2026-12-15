import { useState } from 'react';
import AuthenticatedHubGate from './components/auth/AuthenticatedHubGate';
import LocalWorkspaceGate from './components/LocalWorkspaceGate';
import Workspace from './Workspace';
import type { WorkspaceSession } from './Workspace';
import { resolveEditorRuntime } from './services/editorRuntime';
import { parseHashRoute } from './utils/routing';
import type { ShareRoute } from './utils/routing';

const UNAUTHENTICATED_WORKSPACE_SESSION: WorkspaceSession = {
  kind: 'unauthenticated',
  auth: null,
};

function capturePendingShare(): ShareRoute | null {
  const route = parseHashRoute(window.location.hash);
  return route.type === 'share' && !route.ephemeral ? route : null;
}

function App() {
  const runtime = resolveEditorRuntime();
  const [pendingShare, setPendingShare] = useState<ShareRoute | null>(() =>
    runtime.kind === 'local-editor' ? null : capturePendingShare(),
  );

  if (runtime.kind === 'hub-authenticated') {
    return (
      <AuthenticatedHubGate
        pendingShare={pendingShare}
        onPendingShareChange={setPendingShare}
      />
    );
  }

  const workspace = (
    <Workspace
      session={UNAUTHENTICATED_WORKSPACE_SESSION}
      pendingShare={pendingShare}
      onPendingShareChange={setPendingShare}
    />
  );
  return runtime.kind === 'local-editor' ? (
    <LocalWorkspaceGate>{workspace}</LocalWorkspaceGate>
  ) : (
    workspace
  );
}

export default App;
