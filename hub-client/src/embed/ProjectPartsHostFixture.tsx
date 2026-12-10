import { ThemeProvider } from '../components/ThemeContext';
import { ProjectContent, ProjectDocumentPane, ProjectPreviewPane } from './ProjectContent';
import ProjectEditor, { ProjectDocumentHeader, ProjectHeader } from './ProjectEditor';
import { ProjectProvider } from './ProjectProvider';
import { ProjectSettings } from './ProjectSettings';
import {
  ProjectConnectionStatus,
  ProjectDocument,
  ProjectFileToolbar,
  ProjectFileTree,
  ProjectHistory,
  ProjectOutline,
  ProjectPreview,
  ProjectSyncStatus,
} from './parts';
import ProjectFileSidebar from './ProjectFileSidebar';
import { createDocumentPreviewConnection } from './DocumentPreviewHostFixture';
import { FileActionsProvider } from './useFileActions';

export default function ProjectPartsHostFixture() {
  return (
    <ThemeProvider>
      <ProjectProvider connection={createDocumentPreviewConnection({ connecting: true, files: [] })}>
        <FileActionsProvider>
          <div data-testid="project-parts-host">
            <div data-testid="host-part-document"><ProjectDocument /></div>
            <div data-testid="host-part-preview"><ProjectPreview /></div>
            <div data-testid="host-part-file-toolbar"><ProjectFileToolbar /></div>
            <div data-testid="host-part-file-tree"><ProjectFileTree /></div>
            <div data-testid="host-part-file-sidebar"><ProjectFileSidebar /></div>
            <div data-testid="host-part-outline"><ProjectOutline /></div>
            <div data-testid="host-part-history"><ProjectHistory /></div>
            <div data-testid="host-part-sync-status"><ProjectSyncStatus /></div>
            <div data-testid="host-part-connection-status"><ProjectConnectionStatus /></div>
            <div data-testid="host-part-project-header"><ProjectHeader onChooseNewProject={() => undefined} /></div>
            <div data-testid="host-part-document-header"><ProjectDocumentHeader /></div>
            <div data-testid="host-part-content"><ProjectContent /></div>
            <div data-testid="host-part-document-pane"><ProjectDocumentPane /></div>
            <div data-testid="host-part-preview-pane"><ProjectPreviewPane /></div>
            <div data-testid="host-part-editor"><ProjectEditor adapters={{ onDisconnect: () => undefined }} /></div>
            <div data-testid="host-part-settings"><ProjectSettings /></div>
          </div>
        </FileActionsProvider>
      </ProjectProvider>
    </ThemeProvider>
  );
}
