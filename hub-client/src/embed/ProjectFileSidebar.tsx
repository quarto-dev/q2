import type { FileSidebarProps } from '../components/FileSidebar';
import { ProjectFileToolbar, ProjectFileTree } from './parts';

export type ProjectFileSidebarProps = Partial<FileSidebarProps>;

export default function ProjectFileSidebar({
  onNewFile,
  onOpenSearch,
  importDocument,
  ...tree
}: ProjectFileSidebarProps) {
  return (
    <div className="qh-scope file-sidebar-shell">
      <ProjectFileToolbar
        {...(onNewFile !== undefined ? { onNewFile } : {})}
        {...(tree.onNewFolder !== undefined ? { onNewFolder: tree.onNewFolder } : {})}
        {...(tree.onUploadFiles !== undefined ? { onUploadFiles: tree.onUploadFiles } : {})}
        {...(onOpenSearch !== undefined ? { onOpenSearch } : {})}
        {...(importDocument !== undefined ? { importDocument } : {})}
      />
      <ProjectFileTree {...tree} />
    </div>
  );
}
