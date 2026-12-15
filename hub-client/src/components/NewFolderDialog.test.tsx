/**
 * Unit tests for NewFolderDialog initial focus.
 *
 * @vitest-environment jsdom
 */

import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, screen, cleanup, fireEvent, waitFor } from '@testing-library/react';
import NewFolderDialog from './NewFolderDialog';

afterEach(cleanup);

const defaultProps = {
  isOpen: true,
  parent: '',
  existingFolders: [],
  existingPaths: [],
  onClose: () => {},
  onCreateFolder: () => {},
};

describe('NewFolderDialog initial focus', () => {
  // The name input used to be focused on a 100ms timer, which could steal
  // focus back from wherever the user had already moved it (so Enter on
  // Cancel would submit — see NewFileDialog's equivalent tests).
  it('focuses the folder name input on open', () => {
    render(<NewFolderDialog {...defaultProps} />);

    expect(document.activeElement).toBe(screen.getByLabelText('Name:'));
  });

  it('does not pull focus back to the name input later', () => {
    vi.useFakeTimers();
    try {
      render(<NewFolderDialog {...defaultProps} />);
      const cancelButton = screen.getByRole('button', { name: 'Cancel' });
      cancelButton.focus();
      vi.advanceTimersByTime(500);

      expect(document.activeElement).toBe(cancelButton);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('NewFolderDialog async creation', () => {
  it('stays open and shows the exact rejection message', async () => {
    const onCreateFolder = vi.fn().mockRejectedValue(new Error('Create folder failed: access denied'));
    const onClose = vi.fn();
    render(
      <NewFolderDialog {...defaultProps} onCreateFolder={onCreateFolder} onClose={onClose} />,
    );
    fireEvent.change(screen.getByLabelText('Name:'), { target: { value: 'notes' } });

    fireEvent.click(screen.getByRole('button', { name: 'Create' }));

    expect(
      await screen.findByText('Create folder failed: access denied', { selector: '.qh-error.inline' }),
    ).toHaveProperty('role', 'alert');
    expect(screen.getByRole('dialog')).toBeDefined();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('prevents duplicate click and Enter submissions while pending, then closes on success', async () => {
    let resolve!: () => void;
    const action = new Promise<void>((res) => {
      resolve = res;
    });
    const onCreateFolder = vi.fn(() => action);
    const onClose = vi.fn();
    render(
      <NewFolderDialog {...defaultProps} onCreateFolder={onCreateFolder} onClose={onClose} />,
    );
    const input = screen.getByLabelText('Name:');
    fireEvent.change(input, { target: { value: 'notes' } });

    const create = screen.getByRole('button', { name: 'Create' });
    fireEvent.click(create);
    fireEvent.click(create);
    fireEvent.keyDown(input, { key: 'Enter' });
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    fireEvent.click(document.querySelector('.qh-dialog-backdrop')!);

    expect(onCreateFolder).toHaveBeenCalledTimes(1);
    expect(onClose).not.toHaveBeenCalled();
    expect((screen.getByRole('button', { name: 'Cancel' }) as HTMLButtonElement).disabled).toBe(true);

    resolve();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  });
});
