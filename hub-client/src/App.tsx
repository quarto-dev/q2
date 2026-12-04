import { useState } from 'react';
import AuthenticatedHubGate from './components/auth/AuthenticatedHubGate';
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
  const [pendingShare, setPendingShare] = useState<ShareRoute | null>(capturePendingShare);

  if (runtime.kind === 'local-editor') {
    throw new Error('The hosted local editor runtime is not available in this build');
  }
  if (runtime.kind === 'hub-authenticated') {
    return (
      <AuthenticatedHubGate
        pendingShare={pendingShare}
        onPendingShareChange={setPendingShare}
      />
    );
  }
  return (
    <Workspace
      session={UNAUTHENTICATED_WORKSPACE_SESSION}
      pendingShare={pendingShare}
      onPendingShareChange={setPendingShare}
    />
  );
}

export default App;
