/**
 * The public surface for hosts composing a project editor from individual
 * parts or the complete ProjectEditor. Use a controlled ProjectProvider when
 * the host owns the connection, or useProjectConnection for a self-connecting
 * standalone host.
 *
 * Outside .qh-scope, importing this entry applies only the root design tokens
 * and theme class, plus the reduced-motion and forced-colors accessibility
 * rules. Page element styles belong to the application shell.
 */

import '../theme.css';
import '../ui.css';

// The project, and the parts bound to it.
export { ProjectProvider } from './ProjectProvider';
export {
  useProject,
  useProjectContent,
  useProjectEditorRegistration,
  useProjectFiles,
  useProjectPresence,
  useProjectPreviewOutput,
  useProjectPreviewStatus,
  useProjectReplay,
  useProjectSelection,
  useProjectSlide,
  type ProjectContent as ProjectContentSlice,
  type ProjectContextValue,
  type ProjectEditorIdentity,
  type ProjectEditorRegistration,
  type ProjectFiles,
  type ProjectOpenFileOptions,
  type ProjectPresence,
  type ProjectPreviewOutput,
  type ProjectPreviewStatus,
  type ProjectProviderProps,
  type ProjectReplay,
  type ProjectSelection,
  type ProjectSlide,
} from './projectContext';
export {
  ProjectConnectionStatus,
  ProjectDocument,
  ProjectFileToolbar,
  ProjectFileTree,
  ProjectHistory,
  ProjectOutline,
  ProjectPreview,
  ProjectSyncStatus,
  type CommentsMode,
  type ProjectDocumentProps,
  type ProjectPreviewProps,
} from './parts';
export { ProjectSettings } from './ProjectSettings';
export {
  default as ProjectEditor,
  ProjectDocumentHeader,
  ProjectHeader,
  type ProjectDocumentHeaderProps,
  type ProjectEditorAdapters,
  type ProjectEditorProps,
  type ProjectHeaderProps,
} from './ProjectEditor';
export {
  ProjectContent,
  ProjectDocumentPane,
  ProjectPreviewPane,
  type ProjectContentProps,
  type ProjectDocumentPaneProps,
  type ProjectExecutionAdapter,
  type ProjectPreviewPaneProps,
} from './ProjectContent';
export {
  ProjectSidebar,
  ProjectSidebarSection,
  type ProjectSidebarProps,
  type ProjectSidebarSectionProps,
} from './ProjectSidebar';
export type { ReplayControls, ReplayState } from '../hooks/useReplayMode';
export type { RenderComment } from '@quarto/preview-renderer/types/diagnostic';
export {
  FileActionsProvider,
  type FileActionAdapters,
  type FileActionsProviderProps,
} from './useFileActions';
export { useFileActions, type FileActions } from './fileActionsContext';
export { default as ProjectFileSidebar, type ProjectFileSidebarProps } from './ProjectFileSidebar';
// Opens a standalone, paginated render of a file in a new tab, for the browser's Print.
export { openPrintableDocument } from '../services/printableDocument';
export {
  useProjectConnection,
  type HostIdentity,
  type ProjectConnection,
  type ProjectConnectionOptions,
} from './useProjectConnection';

// The components under the parts, for a host that wires them itself.
export { default as DocumentEditor } from '../components/DocumentEditor';
export { default as FileTree } from '../components/FileTree';
export { default as OutlinePanel } from '../components/OutlinePanel';
export { default as PreviewRouter } from '../components/render/PreviewRouter';
export { default as SyncStatusBadge } from '../components/SyncStatusBadge';

// Layout pieces with no tie to the project.
export { default as SplitFrame, type SplitFrameHandle, type SplitFrameProps } from '../components/SplitFrame';
/**
 * The measured element must also be the `.qh-scope` and
 * `container: project-editor / inline-size` element, with no horizontal
 * padding or border. Give the drawer and scrim a positioned ancestor;
 * the host owns the sidebar and document column layout.
 *
 * @example
 * ```tsx
 * const host = useRef<HTMLDivElement>(null);
 * const drawer = useSidebarDrawer(host);
 * return (
 *   <div ref={host} className="qh-scope" style={{ container: 'project-editor / inline-size' }}>
 *     <button ref={drawer.toggleRef} onClick={drawer.toggle} aria-controls={drawer.drawerId} aria-expanded={drawer.sidebarVisible}>
 *       Toggle sidebar
 *     </button>
 *     <div style={{ position: 'relative', display: 'flex' }}>
 *       <SidebarDrawer drawer={drawer}><aside style={{ width: 220 }}>Files</aside></SidebarDrawer>
 *       <main style={{ flex: 1, minWidth: 0 }}>Document</main>
 *     </div>
 *   </div>
 * );
 * ```
 */
export { default as SidebarDrawer } from '../components/SidebarDrawer';
export { useSidebarDrawer } from '../hooks/useSidebarDrawer';
export type { SidebarDrawerController } from '../hooks/useSidebarDrawer';
export { default as ViewToggleControl } from '../components/ViewToggleControl';
/**
 * Preferred editor layout API. Pass `viewMode` and `onViewModeChange` through
 * the header and `viewMode` with `splitFrameRef` to `SplitFrame`. Semantic
 * props take precedence over the deprecated numeric preset props.
 */
export { useViewMode } from '../hooks/useViewMode';
export type { ViewMode, ViewModeController } from '../hooks/useViewMode';

// Chrome a host can reuse for its own dialogs and theming.
export { usePreference } from '../hooks/usePreference';
export { default as ModalDialog } from '../components/ModalDialog';
export { default as ConfirmDialog } from '../components/ConfirmDialog';
export { ThemeProvider } from '../components/ThemeProvider';
