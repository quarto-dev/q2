import { createContext, useContext } from 'react';
import type { FileEntry } from '@quarto/preview-runtime';
import type { FileSidebarProps } from '../components/FileSidebar';
import type { ImportControlProps } from '../components/ImportControl';

export type FileActions = Required<Pick<
  FileSidebarProps,
  | 'onSelectFile'
  | 'onNewFile'
  | 'onNewFileIn'
  | 'onNewFolder'
  | 'onDeleteFolder'
  | 'onMoveFile'
  | 'onMoveFolder'
  | 'onUploadFiles'
  | 'onDropFiles'
  | 'onDeleteFile'
  | 'onRenameFile'
  | 'onOpenSearch'
>> & {
  onImportFile: (file: File) => void;
  onOpenNewFileDialog: (initialFilename?: string) => void;
  onEditorDragOver: (event: DragEvent) => void;
  onEditorDragLeave: (event: DragEvent) => void;
  onEditorDrop: (event: DragEvent) => void;
};

export interface FileActionCapabilities {
  importDocument?: ImportControlProps;
  onOpenInNewTab?: (file: FileEntry) => void;
  onCopyLink?: (file: FileEntry) => void;
}

export const FileActionsContext = createContext<FileActions | null>(null);
export const FileActionCapabilitiesContext = createContext<FileActionCapabilities | null>(null);

export function useFileActions(): FileActions {
  const context = useContext(FileActionsContext);
  if (!context) throw new Error('useFileActions requires a FileActionsProvider.');
  return context;
}

export function useOptionalFileActions(): FileActions | null {
  return useContext(FileActionsContext);
}

export function useFileActionCapabilities(): FileActionCapabilities {
  const context = useContext(FileActionCapabilitiesContext);
  if (!context) throw new Error('File-action parts require a FileActionsProvider.');
  return context;
}
