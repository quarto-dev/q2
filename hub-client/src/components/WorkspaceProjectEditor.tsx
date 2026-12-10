import { useCallback, useMemo } from 'react';
import type { ReactNode } from 'react';
import type { ProjectEntry, FileEntry } from '@quarto/preview-renderer/types/project';
import { clearCapture, deleteFile, exportProjectAsZip } from '@quarto/preview-runtime';
import type { EditorContentChange } from '@quarto/preview-runtime';
import { initialsFor } from '../utils/facepile';
import { buildFullUrl, buildShareableUrl } from '../utils/routing';
import type { Route } from '../utils/routing';
import { importAvailable } from '../pandoc/importService';
import type { ImportOutcome } from '../pandoc/importService';
import { useImportFormats } from '../pandoc/useImportFormats';
import { commitImport, defaultImportStorageDeps } from '../services/importStorage';
import { isLocalEditor } from '../services/localDurability';
import { reclaimOpenLocalFile } from '../services/localReclamationRuntime';
import { openPrintableDocument } from '../services/printableDocument';
import ProjectEditor from '../embed/ProjectEditor';
import type { ProjectEditorAdapters } from '../embed/ProjectEditor';
import { useProjectFiles } from '../embed/ProjectProvider';
import type { FileActionAdapters } from '../embed/useFileActions';

export interface WorkspaceProjectEditorProps {
  onDisconnect: () => void;
  onContentOperations: (path: string, changes: EditorContentChange[]) => void;
  route: Route;
  onNavigateToFile: (filePath: string, options?: { anchor?: string; replace?: boolean }) => void;
  executorsOnline?: boolean;
  onRequestExecution?: (path: string) => string | null;
  sessionEphemeral?: boolean;
  banner?: ReactNode;
  userName?: string;
}

interface ConnectedWorkspaceProjectEditorProps extends WorkspaceProjectEditorProps {
  project: ProjectEntry;
  files: FileEntry[];
  identities?: Record<string, import('@quarto/preview-runtime').ActorIdentity>;
}

async function commitDocumentImport(
  outcome: Extract<ImportOutcome, { ok: true }>,
  qmdPath: string,
) {
  return commitImport(outcome, qmdPath, defaultImportStorageDeps());
}

export default function WorkspaceProjectEditor(props: WorkspaceProjectEditorProps) {
  const { project, files, identities } = useProjectFiles();
  if (project === null) return null;
  return <ConnectedWorkspaceProjectEditor {...props} project={project} files={files} identities={identities} />;
}

function ConnectedWorkspaceProjectEditor(props: ConnectedWorkspaceProjectEditorProps) {
  const { project, files, identities } = props;
  const localEditor = isLocalEditor();
  const importEnabled = importAvailable();
  const importFormats = useImportFormats(importEnabled);

  const handleOpenInNewTab = useCallback((file: FileEntry) => {
    const url = buildFullUrl({ type: 'file', projectId: project.id, filePath: file.path });
    window.open(url, '_blank');
  }, [project.id]);

  const buildFileShareUrl = useCallback(
    (filePath: string) => buildShareableUrl(
      project.indexDocId,
      project.syncServer,
      project.description,
      filePath,
      {
        from: props.userName,
        preview: {
          kind: 'project',
          fileName: filePath,
          topFiles: files.filter((file) => file.path !== filePath).slice(0, 2).map((file) => file.path),
          fileCount: files.length,
          contributorInitials: [
            ...new Set(
              [props.userName, ...Object.values(identities ?? {}).map((identity) => identity.name)].filter(
                (name): name is string => !!name,
              ),
            ),
          ].map((name) => initialsFor(name)).slice(0, 4),
        },
      },
    ),
    [project.indexDocId, project.syncServer, project.description, files, identities, props.userName],
  );

  const handleCopyLink = useCallback(async (file: FileEntry) => {
    await navigator.clipboard.writeText(buildFileShareUrl(file.path));
  }, [buildFileShareUrl]);

  const deleteProjectFile = useCallback(async (file: FileEntry) => {
    if (localEditor) await reclaimOpenLocalFile(file.path);
    else deleteFile(file.path);
  }, [localEditor]);

  const fileActions = useMemo<FileActionAdapters>(() => ({
    importFormats: importEnabled ? importFormats : undefined,
    commitImport: importEnabled ? commitDocumentImport : undefined,
    windowDrops: importEnabled,
    deleteFile: deleteProjectFile,
    onOpenInNewTab: localEditor ? undefined : handleOpenInNewTab,
    onCopyLink: localEditor ? undefined : handleCopyLink,
  }), [deleteProjectFile, handleCopyLink, handleOpenInNewTab, importEnabled, importFormats, localEditor]);

  const adapters = useMemo<ProjectEditorAdapters>(() => ({
    onDisconnect: props.onDisconnect,
    onContentOperations: props.onContentOperations,
    route: props.route,
    onNavigateToFile: props.onNavigateToFile,
    buildShareUrl: localEditor ? undefined : buildFileShareUrl,
    fileActions,
    presenceEnabled: !localEditor,
    syncStatusEnabled: !localEditor,
    collaborationEnabled: !localEditor,
    execution: localEditor ? undefined : {
      executorsOnline: !!props.executorsOnline,
      onRun: props.onRequestExecution
        ? (path) => { props.onRequestExecution?.(path); }
        : undefined,
      onClear: clearCapture,
    },
    onOpenPrintable: localEditor ? undefined : openPrintableDocument,
    onExportProject: exportProjectAsZip,
  }), [
    buildFileShareUrl,
    fileActions,
    localEditor,
    props.executorsOnline,
    props.onContentOperations,
    props.onDisconnect,
    props.onNavigateToFile,
    props.onRequestExecution,
    props.route,
  ]);

  return (
    <ProjectEditor
      adapters={adapters}
      mainContentId="main-content"
      sessionEphemeral={!localEditor && props.sessionEphemeral}
      banner={localEditor ? undefined : props.banner}
    />
  );
}
