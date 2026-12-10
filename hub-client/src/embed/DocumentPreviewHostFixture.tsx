import { ThemeProvider } from '../components/ThemeProvider';
import { ProjectDocument, ProjectPreview } from './parts';
import { ProjectProvider } from './ProjectProvider';
import { createDocumentPreviewConnection } from './documentPreviewConnection';
import type { ProjectConnection } from './useProjectConnection';

export default function DocumentPreviewHostFixture({
  connection = createDocumentPreviewConnection(),
}: {
  connection?: ProjectConnection;
}) {
  return (
    <ThemeProvider>
      <ProjectProvider connection={connection}>
        <div data-testid="document-preview-host" style={{ display: 'flex', height: 400 }}>
          <div style={{ flex: 1, minWidth: 0 }}><ProjectDocument /></div>
          <div style={{ flex: 1, minWidth: 0 }}><ProjectPreview /></div>
        </div>
      </ProjectProvider>
    </ThemeProvider>
  );
}
