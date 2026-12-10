/**
 * @vitest-environment jsdom
 */

import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import PlaceFileDialog from './PlaceFileDialog';
import type { PlaceFileRequest } from './PlaceFileDialog';

afterEach(cleanup);

const request: PlaceFileRequest = {
  kind: 'move',
  file: { path: 'docs/old.qmd', docId: 'doc-1' },
};

function deferred() {
  let resolve!: () => void;
  const promise = new Promise<void>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

function renderDialog(onConfirm: ReturnType<typeof vi.fn>, onClose: ReturnType<typeof vi.fn>) {
  render(
    <PlaceFileDialog
      request={request}
      folders={['docs']}
      existingPaths={['docs/old.qmd']}
      onConfirm={onConfirm}
      onClose={onClose}
    />,
  );
  fireEvent.change(screen.getByLabelText('Name:'), { target: { value: 'new.qmd' } });
}

describe('PlaceFileDialog async confirmation', () => {
  it('stays open and shows the exact rejection message', async () => {
    const onConfirm = vi.fn().mockRejectedValue(new Error('Move failed: destination is read-only'));
    const onClose = vi.fn();
    renderDialog(onConfirm, onClose);

    fireEvent.click(screen.getByRole('button', { name: 'Move' }));

    expect(
      await screen.findByText('Move failed: destination is read-only', { selector: '.qh-error.inline' }),
    ).toHaveProperty('role', 'alert');
    expect(screen.getByRole('dialog')).toBeDefined();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('prevents duplicate click and Enter submissions while pending, then closes on success', async () => {
    const action = deferred();
    const onConfirm = vi.fn(() => action.promise);
    const onClose = vi.fn();
    renderDialog(onConfirm, onClose);

    const input = screen.getByLabelText('Name:');
    const confirm = screen.getByRole('button', { name: 'Move' });
    fireEvent.click(confirm);
    fireEvent.click(confirm);
    fireEvent.keyDown(input, { key: 'Enter' });
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    fireEvent.click(document.querySelector('.qh-dialog-backdrop')!);

    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(onConfirm).toHaveBeenCalledWith(request, 'docs/new.qmd');
    expect(onClose).not.toHaveBeenCalled();
    expect((screen.getByRole('button', { name: 'Cancel' }) as HTMLButtonElement).disabled).toBe(true);

    action.resolve();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  });
});
