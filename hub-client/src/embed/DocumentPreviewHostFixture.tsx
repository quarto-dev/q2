import { useState } from 'react';
import { ThemeProvider } from '../components/ThemeProvider';
import { ProjectDocument, ProjectPreview } from './parts';
import { createDocumentPreviewConnection } from './documentPreviewConnection';
import type { ProjectConnection } from './useProjectConnection';
import VfsProjectProvider from './VfsProjectProvider';

export default function DocumentPreviewHostFixture({
  connection,
}: {
  connection?: ProjectConnection;
}) {
  const [fallbackConnection] = useState(createDocumentPreviewConnection);
  const resolvedConnection = connection ?? fallbackConnection;

  return (
    <ThemeProvider>
      <VfsProjectProvider connection={resolvedConnection}>
        <div data-testid="document-preview-host" style={{ display: 'flex', height: 400 }}>
          <div style={{ flex: 1, minWidth: 0 }}><ProjectDocument /></div>
          <div style={{ flex: 1, minWidth: 0 }}><ProjectPreview /></div>
        </div>
      </VfsProjectProvider>
    </ThemeProvider>
  );
}
