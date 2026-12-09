import { ThemeProvider } from '../components/ThemeContext';
import { ProjectFileToolbar } from './parts';
import ProjectFileSidebar from './ProjectFileSidebar';
import { ProjectProvider } from './ProjectProvider';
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

export default function FileActionHostFixture({ sidebar = false }: { sidebar?: boolean }) {
  return (
    <ThemeProvider>
      <ProjectProvider connection={connection}>
        <FileActionsProvider>
          {sidebar ? <ProjectFileSidebar /> : <ProjectFileToolbar />}
        </FileActionsProvider>
      </ProjectProvider>
    </ThemeProvider>
  );
}
