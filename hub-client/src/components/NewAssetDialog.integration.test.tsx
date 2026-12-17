/**
 * Tests for NewAssetDialog component.
 */

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { useState } from 'react';
import { render, screen, fireEvent, waitFor, cleanup } from '@testing-library/react';
import NewAssetDialog from './NewAssetDialog';

function makeFile(name: string, size = 1024, type = 'application/octet-stream'): File {
  const blob = new Blob([new Uint8Array(Math.min(size, 16))], { type });
  const file = new File([blob], name, { type });
  Object.defineProperty(file, 'size', { value: size });
  return file;
}

function deferred() {
  let resolve!: () => void;
  const promise = new Promise<void>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

describe('NewAssetDialog', () => {
  const defaultProps = {
    isOpen: true,
    existingPaths: [] as string[],
    defaultDestination: '',
    onClose: vi.fn(),
    onUploadAsset: vi.fn(),
  };

  beforeEach(() => {
    vi.clearAllMocks();
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  describe('basic rendering', () => {
    it('renders when open', () => {
      render(<NewAssetDialog {...defaultProps} />);
      expect(screen.getByText('Add asset to project')).toBeInTheDocument();
    });

    it('does not render when closed', () => {
      render(<NewAssetDialog {...defaultProps} isOpen={false} />);
      expect(screen.queryByText('Add asset to project')).not.toBeInTheDocument();
    });

    it('shows the destination folder in the folder picker', () => {
      render(<NewAssetDialog {...defaultProps} defaultDestination="images" folders={['images']} />);
      expect(screen.getByRole('button', { name: 'Choose folder' })).toHaveTextContent('images');
    });

    it('shows empty destination as project root', () => {
      render(<NewAssetDialog {...defaultProps} defaultDestination="" />);
      expect(screen.getByRole('button', { name: 'Choose folder' })).toHaveTextContent('(project root)');
    });
  });

  describe('initial files', () => {
    it('pre-populates the preview list', () => {
      const files = [makeFile('foo.png'), makeFile('bar.wasm')];
      render(<NewAssetDialog {...defaultProps} initialFiles={files} />);
      expect(screen.getByDisplayValue('foo.png')).toBeInTheDocument();
      expect(screen.getByDisplayValue('bar.wasm')).toBeInTheDocument();
    });

    it('marks oversized initial files with an error', async () => {
      const oversize = 20 * 1024 * 1024;
      const files = [makeFile('big.bin', oversize)];
      render(<NewAssetDialog {...defaultProps} initialFiles={files} />);
      await waitFor(() => {
        expect(screen.getByText(/exceeds maximum/i)).toBeInTheDocument();
      });
    });

    it('accepts empty initial files (a blank new file is a normal upload)', async () => {
      const files = [makeFile('empty.qmd', 0)];
      render(<NewAssetDialog {...defaultProps} initialFiles={files} />);
      await waitFor(() => {
        expect(screen.getByDisplayValue('empty.qmd')).toBeInTheDocument();
      });
      expect(screen.queryByText(/empty/i)).not.toBeInTheDocument();
    });
  });

  describe('destination folder picker', () => {
    it('lists the project folders and picking one changes the destination', () => {
      render(
        <NewAssetDialog {...defaultProps} defaultDestination="" folders={['images', 'images/icons']} />
      );
      fireEvent.click(screen.getByRole('button', { name: 'Choose folder' }));
      const menu = screen.getByRole('menu', { name: 'Choose folder' });
      expect(menu).toHaveTextContent('(project root)');
      expect(menu).toHaveTextContent('images');
      expect(menu).toHaveTextContent('icons');

      fireEvent.click(screen.getAllByRole('menuitem').find((el) => el.textContent === 'icons')!);
      expect(screen.getByRole('button', { name: 'Choose folder' })).toHaveTextContent('images/icons');
    });
  });

  describe('state reset (remount-per-open contract, bd-cp9wzu6o)', () => {
    // Real parents mount the dialog only while it is open, so every open is
    // a fresh mount: previews from a previous session are gone and the
    // destination re-seeds from defaultDestination.
    function StatefulHarness({ initialFiles }: { initialFiles?: File[] }) {
      const [open, setOpen] = useState(false);
      return (
        <>
          <button onClick={() => setOpen(true)}>Open dialog</button>
          {open && (
            <NewAssetDialog
              {...defaultProps}
              isOpen
              folders={['images']}
              initialFiles={initialFiles}
              onClose={() => setOpen(false)}
            />
          )}
        </>
      );
    }

    it('reopens without the previous session\'s previews', () => {
      const { rerender } = render(<StatefulHarness initialFiles={[makeFile('foo.png')]} />);
      fireEvent.click(screen.getByRole('button', { name: 'Open dialog' }));
      expect(screen.getByDisplayValue('foo.png')).toBeInTheDocument();

      fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));

      rerender(<StatefulHarness />);
      fireEvent.click(screen.getByRole('button', { name: 'Open dialog' }));
      expect(screen.queryByDisplayValue('foo.png')).not.toBeInTheDocument();
    });

    it('re-seeds the destination from defaultDestination on each open', () => {
      render(<StatefulHarness />);
      fireEvent.click(screen.getByRole('button', { name: 'Open dialog' }));

      // Move the destination off the default.
      fireEvent.click(screen.getByRole('button', { name: 'Choose folder' }));
      fireEvent.click(screen.getAllByRole('menuitem').find((el) => el.textContent === 'images')!);
      expect(screen.getByRole('button', { name: 'Choose folder' })).toHaveTextContent('images');

      // Close and reopen: back to the default (project root).
      fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
      fireEvent.click(screen.getByRole('button', { name: 'Open dialog' }));
      expect(screen.getByRole('button', { name: 'Choose folder' })).toHaveTextContent('(project root)');
    });
  });

  describe('upload flow', () => {
    it('calls onUploadAsset with composed path for each valid file', async () => {
      const onUpload = vi.fn();
      const files = [makeFile('toml.wasm'), makeFile('highlights.scm')];
      render(
        <NewAssetDialog
          {...defaultProps}
          defaultDestination="_quarto/grammars/toml"
          initialFiles={files}
          onUploadAsset={onUpload}
        />
      );

      fireEvent.click(screen.getByRole('button', { name: /upload/i }));

      await waitFor(() => {
        expect(onUpload).toHaveBeenCalledTimes(2);
      });
      const calls = onUpload.mock.calls.map(([f, path]) => ({ name: f.name, path }));
      expect(calls).toContainEqual({
        name: 'toml.wasm',
        path: '_quarto/grammars/toml/toml.wasm',
      });
      expect(calls).toContainEqual({
        name: 'highlights.scm',
        path: '_quarto/grammars/toml/highlights.scm',
      });
    });

    it('composes path correctly for project root (no destination)', async () => {
      const onUpload = vi.fn();
      const files = [makeFile('foo.png')];
      render(
        <NewAssetDialog
          {...defaultProps}
          defaultDestination=""
          initialFiles={files}
          onUploadAsset={onUpload}
        />
      );

      fireEvent.click(screen.getByRole('button', { name: /upload/i }));

      await waitFor(() => {
        expect(onUpload).toHaveBeenCalledWith(expect.any(File), 'foo.png');
      });
    });

    it('blocks upload when destination is invalid', () => {
      const onUpload = vi.fn();
      const files = [makeFile('foo.png')];
      render(
        <NewAssetDialog
          {...defaultProps}
          defaultDestination="/bad"
          initialFiles={files}
          onUploadAsset={onUpload}
        />
      );

      const uploadBtn = screen.getByRole('button', { name: /upload/i }) as HTMLButtonElement;
      expect(uploadBtn.disabled).toBe(true);
    });

    it('rejects collision with an existing path', async () => {
      const onUpload = vi.fn();
      const files = [makeFile('foo.png')];
      render(
        <NewAssetDialog
          {...defaultProps}
          existingPaths={['images/foo.png']}
          defaultDestination="images"
          initialFiles={files}
          onUploadAsset={onUpload}
        />
      );

      await waitFor(() => {
        expect(screen.getByText(/already exists/i)).toBeInTheDocument();
      });
    });

    it('calls onClose after successful upload', async () => {
      const onUpload = vi.fn();
      const onClose = vi.fn();
      const files = [makeFile('foo.png')];
      render(
        <NewAssetDialog
          {...defaultProps}
          defaultDestination=""
          initialFiles={files}
          onUploadAsset={onUpload}
          onClose={onClose}
        />
      );

      fireEvent.click(screen.getByRole('button', { name: /upload/i }));

      await waitFor(() => {
        expect(onClose).toHaveBeenCalled();
      });
    });

    it('announces asynchronous upload failures inline', async () => {
      render(
        <NewAssetDialog
          {...defaultProps}
          initialFiles={[makeFile('foo.png')]}
          onUploadAsset={vi.fn().mockRejectedValue(new Error('Upload failed: quota exceeded'))}
        />,
      );

      fireEvent.click(screen.getByRole('button', { name: 'Upload' }));

      expect(
        await screen.findByText('Upload failed: quota exceeded', { selector: '.qh-error.inline' }),
      ).toHaveAttribute('role', 'alert');
    });

    it('prevents duplicate submission and every close path while uploading', async () => {
      const action = deferred();
      const onUploadAsset = vi.fn(() => action.promise);
      const onClose = vi.fn();
      render(
        <NewAssetDialog
          {...defaultProps}
          initialFiles={[makeFile('foo.png')]}
          onUploadAsset={onUploadAsset}
          onClose={onClose}
        />,
      );

      const upload = screen.getByRole('button', { name: 'Upload' });
      fireEvent.click(upload);
      fireEvent.click(upload);
      fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
      fireEvent.click(screen.getByRole('button', { name: 'Close' }));
      fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
      fireEvent.click(document.querySelector('.qh-dialog-backdrop')!);

      expect(onUploadAsset).toHaveBeenCalledTimes(1);
      expect(onClose).not.toHaveBeenCalled();
      expect(screen.getByRole('button', { name: 'Cancel' })).toBeDisabled();

      action.resolve();
      await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    });
  });

  describe('file removal', () => {
    it('removes a file from the preview list', () => {
      const files = [makeFile('foo.png'), makeFile('bar.png')];
      render(<NewAssetDialog {...defaultProps} initialFiles={files} />);

      expect(screen.getByDisplayValue('foo.png')).toBeInTheDocument();
      expect(screen.getByDisplayValue('bar.png')).toBeInTheDocument();

      const removeBtns = screen.getAllByLabelText(/remove/i);
      fireEvent.click(removeBtns[0]);

      expect(screen.queryByDisplayValue('foo.png')).not.toBeInTheDocument();
      expect(screen.getByDisplayValue('bar.png')).toBeInTheDocument();
    });
  });
});
