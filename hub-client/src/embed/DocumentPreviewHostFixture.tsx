import { ThemeProvider } from '../components/ThemeContext';
import { ProjectDocument, ProjectPreview } from './parts';
import { ProjectProvider } from './ProjectProvider';
import type { ProjectConnection } from './useProjectConnection';

const openProject = {
  id: 'document-preview-host',
  indexDocId: 'document-preview-host-index',
  syncServer: '/ws',
  description: 'Document preview host',
  createdAt: '2026-12-09T00:00:00.000Z',
  lastAccessed: '2026-12-09T00:00:00.000Z',
};

function createDocumentPreviewConnection({
  connecting = false,
  error = null,
  files = [{ path: 'index.qmd', docId: 'doc-index' }],
}: {
  connecting?: boolean;
  error?: string | null;
  files?: Array<{ path: string; docId: string }>;
} = {}): ProjectConnection {
  return {
    project: connecting ? null : openProject,
    files,
    folders: [],
    fileContents: new Map(files.map((file) => [file.path, '# Host'])),
    binaryFileVersions: new Map(),
    identities: {},
    captures: {},
    isOnline: !connecting,
    error,
  };
}

export default function DocumentPreviewHostFixture({
  connection = createDocumentPreviewConnection(),
}: {
  connection?: ProjectConnection;
}) {
  return (
    <ThemeProvider>
      <ProjectProvider connection={connection}>
        <ProjectDocument />
        <ProjectPreview />
      </ProjectProvider>
    </ThemeProvider>
  );
}
