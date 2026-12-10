/**
 * @vitest-environment jsdom
 */

import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import FileTree from './FileTree';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('FileTree delete action', () => {
  it('closes the menu and delegates deletion without native confirmation', async () => {
    const file = { path: 'index.qmd', docId: 'doc-index' };
    const onDeleteFile = vi.fn();
    vi.spyOn(window, 'confirm').mockImplementation(() => {
      throw new Error('window.confirm must not be called');
    });
    render(
      <FileTree
        files={[file]}
        currentFile={file}
        onSelectFile={vi.fn()}
        onUploadFiles={vi.fn()}
        onDeleteFile={onDeleteFile}
      />,
    );

    fireEvent.contextMenu(screen.getByRole('treeitem', { name: /index.qmd/ }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete' }));

    expect(window.confirm).not.toHaveBeenCalled();
    expect(onDeleteFile).toHaveBeenCalledExactlyOnceWith(file);
    expect(screen.queryByRole('menu')).toBeNull();
  });
});
