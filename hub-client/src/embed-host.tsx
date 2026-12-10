import { createRoot } from 'react-dom/client';
import {
  FileActionsProvider,
  ProjectConnectionStatus,
  ProjectDocument,
  ProjectEditor,
  ProjectFileTree,
  ProjectPreview,
  ProjectProvider,
  ProjectSettings,
  ProjectSidebar,
  ProjectSidebarSection,
  ThemeProvider,
} from './embed';

const params = new URLSearchParams(window.location.search);
const indexDocId = params.get('indexDocId');
const mode = params.get('mode') ?? 'full';

if (indexDocId) {
  document.getElementById('host-style-probes')?.remove();
}

const content = mode === 'document' ? (
  <div data-testid="embed-document-host" style={{ display: 'flex', height: '100dvh' }}>
    <div style={{ flex: 1, minWidth: 0 }}><ProjectDocument /></div>
    <div style={{ flex: 1, minWidth: 0 }}><ProjectPreview /></div>
  </div>
) : mode === 'custom' ? (
  <FileActionsProvider>
    <ProjectSidebar>
      <ProjectSidebarSection id="settings" title="Settings" defaultExpanded>
        <ProjectSettings />
      </ProjectSidebarSection>
      <ProjectSidebarSection id="files" title="Files" defaultExpanded>
        <ProjectFileTree />
      </ProjectSidebarSection>
    </ProjectSidebar>
  </FileActionsProvider>
) : (
  <div style={{ display: 'flex', flexDirection: 'column', height: '100dvh' }}>
    <details data-testid="embed-host-connection">
      <summary>Connection status</summary>
      <ProjectConnectionStatus />
    </details>
    <div data-testid="embed-host-editor" style={{ flex: 1, minHeight: 0 }}>
      <ProjectEditor adapters={{ onDisconnect: () => window.location.assign('embed-host.html') }} />
    </div>
  </div>
);

createRoot(document.getElementById('root')!).render(
  indexDocId ? (
    <ThemeProvider>
      <ProjectProvider
        syncServer={params.get('syncServer') ?? '/ws'}
        indexDocId={indexDocId}
        name={params.get('name') ?? 'Embed host'}
      >
        {content}
      </ProjectProvider>
    </ThemeProvider>
  ) : null,
);
