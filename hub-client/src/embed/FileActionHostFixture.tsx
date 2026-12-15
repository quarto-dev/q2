import { ThemeProvider } from '../components/ThemeProvider';
import { ProjectFileToolbar, ProjectFileTree } from './parts';
import ProjectFileSidebar from './ProjectFileSidebar';
import ProjectEditor from './ProjectEditor';
import { ProjectSettings } from './ProjectSettings';
import { ProjectSidebar, ProjectSidebarSection } from './ProjectSidebar';
import { ProjectProvider } from './ProjectProvider';
import VfsProjectProvider from './VfsProjectProvider';
import type { ProjectConnection } from './useProjectConnection';
import { FileActionsProvider } from './useFileActions';

const connection: ProjectConnection = {
  project: {
    id: 'file-action-host',
    indexDocId: 'file-action-host-index',
    syncServer: '/ws',
    description: 'File action host',
    createdAt: '2026-12-09T00:00:00.000Z',
    lastAccessed: '2026-12-09T00:00:00.000Z',
  },
  files: [{ path: 'index.qmd', docId: 'doc-index' }],
  folders: [],
  fileContents: new Map([['index.qmd', '# Host']]),
  binaryFileVersions: new Map(),
  identities: {},
  captures: {},
  isOnline: true,
  error: null,
};

export type FileActionHostVariant = 'toolbar' | 'sidebar' | 'custom' | 'editor';

export default function FileActionHostFixture({ variant = 'toolbar' }: { variant?: FileActionHostVariant }) {
  const content = variant === 'editor' ? (
    <ProjectEditor
      adapters={{
        onDisconnect: () => undefined,
        buildShareUrl: (path) => `https://hub.example.com/#/share/file-action-host?file=${path}`,
        syncStatusEnabled: true,
      }}
    />
  ) : (
    <FileActionsProvider>
      {variant === 'sidebar' && <ProjectFileSidebar />}
      {variant === 'toolbar' && <ProjectFileToolbar />}
      {variant === 'custom' && (
        <ProjectSidebar>
          <ProjectSidebarSection id="settings" title="Settings" defaultExpanded>
            <ProjectSettings />
          </ProjectSidebarSection>
          <ProjectSidebarSection id="files" title="Files" defaultExpanded>
            <ProjectFileTree />
          </ProjectSidebarSection>
        </ProjectSidebar>
      )}
    </FileActionsProvider>
  );
  const Provider = variant === 'editor' ? VfsProjectProvider : ProjectProvider;
  return (
    <ThemeProvider>
      <Provider connection={connection}>{content}</Provider>
    </ThemeProvider>
  );
}
