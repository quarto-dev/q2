import {
  createContext,
  useContext,
  useMemo,
  type Context,
  type ReactNode,
  type RefObject,
} from 'react';
import type * as Monaco from 'monaco-editor';
import type { FileEntry } from '@quarto/preview-runtime';
import type { Diagnostic, RenderComment } from '@quarto/preview-renderer/types/diagnostic';
import type { ReplayControls, ReplayState } from '../hooks/useReplayMode';
import type { PresenceState } from '../services/presenceService';
import type { DocumentEditorHandle } from '../components/DocumentEditor';
import type { PreviewMode } from '../components/render/getQ2Format';
import type { ProjectConnection, ProjectConnectionOptions } from './useProjectConnection';

export interface ProjectOpenFileOptions {
  anchor?: string;
  replace?: boolean;
  navigate?: boolean;
}

export type ProjectFiles = Omit<ProjectConnection, 'fileContents'>;

export interface ProjectSelection {
  currentFile: FileEntry | null;
  openFile: (target: string | FileEntry | null, options?: ProjectOpenFileOptions) => void;
  editor: Monaco.editor.IStandaloneCodeEditor | null;
  editorReady: boolean;
}

export interface ProjectContent {
  content: string;
  fileContents: Map<string, string>;
}

export interface ProjectPresence {
  remoteUsers: PresenceState[];
}

export type CommentsMode = 'expand' | 'show' | 'hide';

export interface ProjectReplay {
  state: ReplayState;
  controls: ReplayControls;
  attributionOn: boolean;
  commentsMode: CommentsMode;
}

export interface ProjectPreviewStatus {
  format: string | null;
  previewMode: PreviewMode;
  wasmStatus: 'loading' | 'ready' | 'error';
  wasmError: string | null;
  outstandingCommentCount: number;
  attributionGenerating: boolean;
}

export interface ProjectPreviewData {
  diagnostics: Diagnostic[];
  comments: RenderComment[];
  astJson: string | null;
  contentVersion: number;
}

export interface ProjectSlide {
  currentSlideIndex: number;
}

export interface ProjectPreviewOutput extends ProjectPreviewData, ProjectSlide {}

export type ProjectContextValue = ProjectConnection &
  ProjectSelection &
  ProjectContent &
  ProjectPresence &
  ProjectPreviewStatus &
  ProjectPreviewOutput & { replay: ProjectReplay };

export interface ProjectEditorIdentity {
  filePath: string;
  branchId: string | null;
}

export interface ProjectEditorRegistration {
  setContent: (content: string) => void;
  setRemoteUsers: (users: PresenceState[]) => void;
  registerEditor: (
    editor: Monaco.editor.IStandaloneCodeEditor,
    handle: DocumentEditorHandle,
    identity: ProjectEditorIdentity,
  ) => void;
  unregisterEditor: (editor: Monaco.editor.IStandaloneCodeEditor) => void;
  cancelEditorViewStateRestore: () => void;
  setDiagnostics: (diagnostics: Diagnostic[]) => void;
  setComments: (comments: RenderComment[]) => void;
  setAstJson: (astJson: string | null) => void;
  setCurrentSlideIndex: (index: number) => void;
  setFormat: (format: string | null) => void;
  setPreviewMode: (mode: PreviewMode) => void;
  setWasmStatus: (status: 'loading' | 'ready' | 'error', error: string | null) => void;
  setAttributionGenerating: (generating: boolean) => void;
  setAttributionOn: (enabled: boolean) => void;
  setCommentsMode: (mode: CommentsMode) => void;
  editorRef: RefObject<Monaco.editor.IStandaloneCodeEditor | null>;
  editorHandleRef: RefObject<DocumentEditorHandle | null>;
  editorHasFocusRef: RefObject<boolean>;
  replayActiveRef: RefObject<boolean>;
  previewReplayScrollRef: RefObject<((line: number) => void) | null>;
  previewRestoreScrollRef: RefObject<((line: number) => void) | null>;
  previewSetScrollRatioRef: RefObject<((ratio: number) => void) | null>;
  previewFocusRef: RefObject<(() => boolean) | null>;
}

interface ProjectSessionProps {
  initialFile?: string;
  children: ReactNode;
}

export interface ControlledProjectProviderProps extends ProjectSessionProps {
  connection: ProjectConnection;
  filePath?: string | null;
  anchor?: string;
  onNavigateToFile?: (path: string, options?: ProjectOpenFileOptions) => void;
}

export interface SelfConnectingProjectProviderProps extends ProjectConnectionOptions, ProjectSessionProps {
  connection?: never;
  filePath?: never;
  anchor?: never;
  onNavigateToFile?: never;
}

export type ProjectProviderProps = ControlledProjectProviderProps | SelfConnectingProjectProviderProps;

export const ProjectFilesContext = createContext<ProjectFiles | null>(null);
export const ProjectSelectionContext = createContext<ProjectSelection | null>(null);
export const ProjectContentContext = createContext<ProjectContent | null>(null);
export const ProjectPresenceContext = createContext<ProjectPresence | null>(null);
export const ProjectReplayContext = createContext<ProjectReplay | null>(null);
export const ProjectPreviewStatusContext = createContext<ProjectPreviewStatus | null>(null);
export const ProjectPreviewOutputContext = createContext<ProjectPreviewData | null>(null);
export const ProjectSlideContext = createContext<ProjectSlide | null>(null);
export const ProjectEditorRegistrationContext = createContext<ProjectEditorRegistration | null>(null);

export function selectDefaultFile(files: FileEntry[]): FileEntry | null {
  return (
    files.find((file) => file.path === 'index.qmd') ??
    files.find((file) => file.path.endsWith('.qmd')) ??
    files.find((file) => file.path === 'index.md') ??
    files.find((file) => file.path.endsWith('.md')) ??
    files[0] ??
    null
  );
}

function useRequiredContext<T>(context: Context<T | null>, name: string): T {
  const value = useContext(context);
  if (value === null) throw new Error(`${name} must be used within a ProjectProvider`);
  return value;
}

export function useProjectFiles(): ProjectFiles {
  return useRequiredContext(ProjectFilesContext, 'useProjectFiles');
}

export function useProjectSelection(): ProjectSelection {
  return useRequiredContext(ProjectSelectionContext, 'useProjectSelection');
}

export function useProjectContent(): ProjectContent {
  return useRequiredContext(ProjectContentContext, 'useProjectContent');
}

export function useProjectPresence(): ProjectPresence {
  return useRequiredContext(ProjectPresenceContext, 'useProjectPresence');
}

export function useProjectReplay(): ProjectReplay {
  return useRequiredContext(ProjectReplayContext, 'useProjectReplay');
}

export function useProjectPreviewStatus(): ProjectPreviewStatus {
  return useRequiredContext(ProjectPreviewStatusContext, 'useProjectPreviewStatus');
}

export function useProjectPreviewData(): ProjectPreviewData {
  return useRequiredContext(ProjectPreviewOutputContext, 'useProjectPreviewData');
}

export function useProjectPreviewOutput(): ProjectPreviewOutput {
  const output = useProjectPreviewData();
  const slide = useProjectSlide();
  return useMemo(() => ({ ...output, ...slide }), [output, slide]);
}

export function useProjectSlide(): ProjectSlide {
  return useRequiredContext(ProjectSlideContext, 'useProjectSlide');
}

export function useProjectEditorRegistration(): ProjectEditorRegistration {
  return useRequiredContext(ProjectEditorRegistrationContext, 'useProjectEditorRegistration');
}

export function useProject(): ProjectContextValue {
  const files = useProjectFiles();
  const selection = useProjectSelection();
  const content = useProjectContent();
  const presence = useProjectPresence();
  const replay = useProjectReplay();
  const previewStatus = useProjectPreviewStatus();
  const previewOutput = useProjectPreviewOutput();
  return useMemo(() => ({
    ...files,
    ...selection,
    ...content,
    ...presence,
    ...previewStatus,
    ...previewOutput,
    replay,
  }), [files, selection, content, presence, replay, previewStatus, previewOutput]);
}
