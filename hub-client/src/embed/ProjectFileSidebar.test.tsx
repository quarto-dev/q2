/**
 * @vitest-environment jsdom
 */

import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { FileSidebarProps } from '../components/FileSidebar';
import ProjectFileSidebar from './ProjectFileSidebar';

const h = vi.hoisted(() => ({
  toolbar: null as Partial<FileSidebarProps> | null,
  tree: null as Partial<FileSidebarProps> | null,
}));

vi.mock('./parts', () => ({
  ProjectFileToolbar: (props: Partial<FileSidebarProps>) => {
    h.toolbar = props;
    return <div data-testid="project-file-toolbar" />;
  },
  ProjectFileTree: (props: Partial<FileSidebarProps>) => {
    h.tree = props;
    return <div data-testid="project-file-tree" />;
  },
}));

beforeEach(() => {
  h.toolbar = null;
  h.tree = null;
});

afterEach(cleanup);

describe('ProjectFileSidebar', () => {
  it('places the toolbar before the tree in the file sidebar shell', () => {
    const { container } = render(<ProjectFileSidebar />);

    const shell = container.querySelector('.file-sidebar-shell');
    expect(shell).not.toBeNull();
    expect(Array.from(shell!.children).map((child) => child.getAttribute('data-testid'))).toEqual([
      'project-file-toolbar',
      'project-file-tree',
    ]);
    expect(screen.getByTestId('project-file-toolbar')).toBe(shell!.firstElementChild);
    expect(screen.getByTestId('project-file-tree')).toBe(shell!.lastElementChild);
  });

  it('forwards flattened toolbar actions and tree actions and capabilities', () => {
    const onNewFile = vi.fn();
    const onOpenSearch = vi.fn();
    const onNewFolder = vi.fn();
    const onUploadFiles = vi.fn();
    const onDeleteFile = vi.fn();
    const onRenameFile = vi.fn();
    const onOpenInNewTab = vi.fn();
    const onCopyLink = vi.fn();
    const onSelectFile = vi.fn();
    const importDocument = { formats: null, disabled: true, onPick: vi.fn() };
    const files = [{ path: 'index.qmd', docId: 'doc-index' }];
    const currentFile = files[0];

    render(
      <ProjectFileSidebar
        files={files}
        currentFile={currentFile}
        onSelectFile={onSelectFile}
        onNewFile={onNewFile}
        onOpenSearch={onOpenSearch}
        importDocument={importDocument}
        onNewFolder={onNewFolder}
        onUploadFiles={onUploadFiles}
        onDeleteFile={onDeleteFile}
        onRenameFile={onRenameFile}
        onOpenInNewTab={onOpenInNewTab}
        onCopyLink={onCopyLink}
      />,
    );

    expect(h.toolbar).toEqual({
      onNewFile,
      onOpenSearch,
      importDocument,
      onNewFolder,
      onUploadFiles,
    });
    expect(h.tree).toEqual({
      files,
      currentFile,
      onSelectFile,
      onNewFolder,
      onUploadFiles,
      onDeleteFile,
      onRenameFile,
      onOpenInNewTab,
      onCopyLink,
    });
  });
});
