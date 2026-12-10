import type { ProjectConnection } from './useProjectConnection';

const openProject = {
  id: 'document-preview-host',
  indexDocId: 'document-preview-host-index',
  syncServer: '/ws',
  description: 'Document preview host',
  createdAt: '2026-12-09T00:00:00.000Z',
  lastAccessed: '2026-12-09T00:00:00.000Z',
};

export function createDocumentPreviewConnection({
  connecting = false,
  error = null,
  files = [{ path: 'index.qmd', docId: 'doc-index' }],
}: {
  connecting?: boolean;
  error?: string | null;
  files?: Array<{ path: string; docId: string }>;
} = {}): ProjectConnection {
  return {
    project: connecting || error !== null ? null : openProject,
    files,
    folders: [],
    fileContents: new Map(files.map((file) => [file.path, '# Host\n\n[Missing page](missing.qmd)'])),
    binaryFileVersions: new Map(),
    identities: {},
    captures: {},
    isOnline: !connecting,
    error,
  };
}
