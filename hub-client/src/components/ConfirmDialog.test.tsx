/**
 * @vitest-environment jsdom
 */

import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { ConfirmDialog } from './ConfirmDialog';

afterEach(cleanup);

function deferred() {
  let resolve!: () => void;
  let reject!: (reason: Error) => void;
  const promise = new Promise<void>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe('ConfirmDialog', () => {
  it('renders its body and a danger Delete button by default', () => {
    render(
      <ConfirmDialog title="Delete file?" body={<p>This cannot be undone.</p>} onConfirm={vi.fn()} onClose={vi.fn()} />,
    );

    expect(screen.getByRole('dialog', { name: 'Delete file?' })).toBeDefined();
    expect(screen.getByText('This cannot be undone.')).toBeDefined();
    expect(screen.getByRole('button', { name: 'Delete' }).className).toBe('qh-btn danger');
  });

  it('uses a custom confirmation label', () => {
    render(
      <ConfirmDialog title="Remove file?" body="Remove it" confirmLabel="Remove" onConfirm={vi.fn()} onClose={vi.fn()} />,
    );

    expect(screen.getByRole('button', { name: 'Remove' })).toBeDefined();
  });

  it('closes only after confirmation succeeds', async () => {
    const onConfirm = vi.fn().mockResolvedValue(undefined);
    const onClose = vi.fn();
    render(<ConfirmDialog title="Delete file?" body="Delete it" onConfirm={onConfirm} onClose={onClose} />);

    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));

    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(onClose).not.toHaveBeenCalled();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  });

  it('prevents duplicate submission and every close path while pending', async () => {
    const action = deferred();
    const onConfirm = vi.fn(() => action.promise);
    const onClose = vi.fn();
    render(<ConfirmDialog title="Delete file?" body="Delete it" onConfirm={onConfirm} onClose={onClose} />);

    const confirm = screen.getByRole('button', { name: 'Delete' });
    fireEvent.click(confirm);
    fireEvent.click(confirm);
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    fireEvent.click(document.querySelector('.qh-dialog-backdrop')!);

    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(onClose).not.toHaveBeenCalled();
    expect((confirm as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('button', { name: 'Cancel' }) as HTMLButtonElement).disabled).toBe(true);

    action.resolve();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  });

  it('stays open and shows the exact rejection message', async () => {
    const onClose = vi.fn();
    render(
      <ConfirmDialog
        title="Delete file?"
        body="Delete it"
        onConfirm={vi.fn().mockRejectedValue(new Error('Could not delete: permission denied'))}
        onClose={onClose}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));

    expect(
      await screen.findByText('Could not delete: permission denied', { selector: '.qh-error.inline' }),
    ).toHaveProperty('role', 'alert');
    expect(screen.getByRole('dialog')).toBeDefined();
    expect((screen.getByRole('button', { name: 'Delete' }) as HTMLButtonElement).disabled).toBe(false);
    expect(onClose).not.toHaveBeenCalled();
  });

  it('closes on Escape while idle', () => {
    const onClose = vi.fn();
    render(<ConfirmDialog title="Delete file?" body="Delete it" onConfirm={vi.fn()} onClose={onClose} />);

    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });

    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
