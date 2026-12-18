import { useRef } from 'react';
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
  SidebarDrawer,
  ThemeProvider,
  useSidebarDrawer,
} from './embed';

/* eslint-disable react-hooks/refs -- The sidebar controller contains refs but is not itself a ref. */
export function DrawerHost() {
  const containerRef = useRef<HTMLDivElement>(null);
  const drawer = useSidebarDrawer(containerRef);
  return (
    <div
      ref={containerRef}
      className="qh-scope"
      data-testid="drawer-host"
      style={{
        width: 600,
        height: 400,
        display: 'flex',
        flexDirection: 'column',
        container: 'project-editor / inline-size',
      }}
    >
      <button
        ref={drawer.toggleRef}
        type="button"
        aria-controls={drawer.drawerId}
        aria-expanded={drawer.sidebarVisible}
        onClick={drawer.toggle}
        style={{ alignSelf: 'flex-start' }}
      >
        Toggle sidebar
      </button>
      <div
        data-testid="drawer-host-columns"
        style={{ position: 'relative', display: 'flex', flex: 1, minHeight: 0, overflow: 'hidden' }}
      >
        <SidebarDrawer drawer={drawer}>
          <aside
            data-testid="drawer-sidebar"
            style={{ width: 220, height: '100%', flexShrink: 0, background: 'var(--sidebar-bg)' }}
          >
            <button type="button">Drawer action</button>
          </aside>
        </SidebarDrawer>
        <main style={{ flex: 1, minWidth: 0, padding: 16 }}>Standalone document</main>
      </div>
    </div>
  );
}
/* eslint-enable react-hooks/refs */

const params = new URLSearchParams(window.location.search);
const indexDocId = params.get('indexDocId');
const mode = params.get('mode') ?? 'full';

if (indexDocId || mode === 'drawer') {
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
  mode === 'drawer' ? (
    <DrawerHost />
  ) : indexDocId ? (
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
