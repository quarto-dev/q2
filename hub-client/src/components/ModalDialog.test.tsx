/**
 * Tests for the shared ModalDialog container.
 *
 * Verifies the WCAG 2.2 requirements the container owns:
 * - 4.1.2 Name/Role/Value: role="dialog", aria-modal, aria-labelledby
 * - 2.4.3 Focus Order: Tab containment and focus restore on close
 * - 2.1.1 Keyboard: Escape closes; other keys pass through
 *
 * @vitest-environment jsdom
 */

import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup, waitFor } from '@testing-library/react';
import type { KeyboardEvent } from 'react';
import ModalDialog from './ModalDialog';

afterEach(cleanup);

function renderDialog(
  onClose = vi.fn(),
  onKeyDown?: (e: KeyboardEvent<HTMLDivElement>) => void,
) {
  return render(
    <ModalDialog
      title="Test dialog"
      className="test-dialog"
      onClose={onClose}
      onKeyDown={onKeyDown}
    >
      <div className="dialog-content">
        <button className="first-action">First</button>
        <button className="second-action">Second</button>
      </div>
    </ModalDialog>,
  );
}

describe('ModalDialog semantics', () => {
  it('exposes role="dialog" with aria-modal and aria-labelledby pointing at the title', () => {
    renderDialog();
    const dialog = screen.getByRole('dialog');
    expect(dialog.getAttribute('aria-modal')).toBe('true');
    const labelId = dialog.getAttribute('aria-labelledby');
    expect(labelId).toBeTruthy();
    expect(document.getElementById(labelId!)?.textContent).toBe('Test dialog');
  });

  it('gives the close button an accessible name', () => {
    renderDialog();
    expect(screen.getByRole('button', { name: 'Close' })).toBeDefined();
  });

  it('applies the extra class to the dialog element', () => {
    renderDialog();
    expect(screen.getByRole('dialog').className).toContain('test-dialog');
  });

  it('carries the embed scope on the dialog root', () => {
    renderDialog();
    expect(screen.getByRole('dialog').className.split(' ')).toContain('qh-scope');
  });

  it('portals to the nearest embed scope', () => {
    render(
      <div className="qh-scope" data-testid="host-scope">
        <ModalDialog title="Scoped dialog" onClose={() => undefined} />
      </div>,
    );
    expect(screen.getByRole('dialog').closest('[data-testid="host-scope"]')).not.toBeNull();
  });
});

describe('ModalDialog keyboard behavior', () => {
  it('focuses the first focusable element when no child takes focus', () => {
    renderDialog();

    expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Close' }));
  });

  it('preserves focus taken by an autoFocus child', () => {
    render(
      <ModalDialog title="Autofocus dialog" onClose={vi.fn()}>
        <input aria-label="Preferred field" autoFocus />
      </ModalDialog>,
    );

    expect(document.activeElement).toBe(screen.getByLabelText('Preferred field'));
  });

  it('does not steal focus back after the user moves it', () => {
    vi.useFakeTimers();
    try {
      renderDialog();
      const second = screen.getByText('Second');
      second.focus();
      vi.advanceTimersByTime(500);

      expect(document.activeElement).toBe(second);
    } finally {
      vi.useRealTimers();
    }
  });

  it('closes on Escape', () => {
    const onClose = vi.fn();
    renderDialog(onClose);
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('prevents and contains handled Escape events', () => {
    const onClose = vi.fn();
    const onParentKeyDown = vi.fn();
    render(
      <div onKeyDown={onParentKeyDown}>
        <ModalDialog title="Nested dialog" onClose={onClose} />
      </div>,
    );

    expect(fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' })).toBe(false);
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(onParentKeyDown).not.toHaveBeenCalled();
  });

  it('forwards other keys to the dialog-specific handler', () => {
    const onKeyDown = vi.fn();
    renderDialog(vi.fn(), onKeyDown);
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Enter' });
    expect(onKeyDown).toHaveBeenCalled();
  });

  it('keeps Tab cycling inside the dialog', () => {
    renderDialog();
    const closeBtn = screen.getByRole('button', { name: 'Close' });
    const last = screen.getByText('Second');

    last.focus();
    expect(document.activeElement).toBe(last);

    // Tab past the last focusable element wraps to the first.
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Tab' });
    expect(document.activeElement).toBe(closeBtn);

    // Shift+Tab before the first wraps to the last.
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Tab', shiftKey: true });
    expect(document.activeElement).toBe(last);
  });

  it('restores focus to the previously focused element on unmount', async () => {
    const trigger = document.createElement('button');
    trigger.textContent = 'Open dialog';
    document.body.appendChild(trigger);
    trigger.focus();

    const { unmount } = renderDialog();
    unmount();

    await waitFor(() => expect(document.activeElement).toBe(trigger));
    trigger.remove();
  });

  it('restores focus to the invoker of a nested dialog', async () => {
    const nested = (open: boolean) => (
      <ModalDialog title="Outer dialog" onClose={vi.fn()}>
        <button>Open nested dialog</button>
        {open && (
          <ModalDialog title="Nested dialog" onClose={vi.fn()}>
            <button>Nested action</button>
          </ModalDialog>
        )}
      </ModalDialog>
    );
    const view = render(nested(false));
    const invoker = screen.getByRole('button', { name: 'Open nested dialog' });
    invoker.focus();

    view.rerender(nested(true));
    expect(screen.getByRole('dialog', { name: 'Nested dialog' })).not.toBeNull();
    view.rerender(nested(false));

    await waitFor(() => expect(document.activeElement).toBe(invoker));
  });

  it('restores the original invoker after replacing a nested dialog', async () => {
    const nested = (version: number | null) => (
      <ModalDialog title="Outer dialog" onClose={vi.fn()}>
        <button>Open nested dialog</button>
        {version !== null && (
          <ModalDialog key={version} title={`Nested dialog ${version}`} onClose={vi.fn()}>
            <button>Nested action {version}</button>
          </ModalDialog>
        )}
      </ModalDialog>
    );
    const view = render(nested(null));
    const invoker = screen.getByRole('button', { name: 'Open nested dialog' });
    invoker.focus();
    view.rerender(nested(1));
    expect(screen.getByRole('dialog', { name: 'Nested dialog 1' })).not.toBeNull();

    view.rerender(nested(2));
    const replacement = screen.getByRole('dialog', { name: 'Nested dialog 2' });
    await waitFor(() => expect(replacement.contains(document.activeElement)).toBe(true));
    view.rerender(nested(null));

    await waitFor(() => expect(document.activeElement).toBe(invoker));
  });
});

describe('ModalDialog backdrop', () => {
  it('closes on backdrop click but not on dialog click', () => {
    const onClose = vi.fn();
    const { container } = renderDialog(onClose);

    // The dialog portals to <body>, so query the document, not the container.
    void container;
    fireEvent.click(document.querySelector('.qh-dialog-backdrop')!);
    expect(onClose).toHaveBeenCalledTimes(1);

    onClose.mockClear();
    fireEvent.click(screen.getByRole('dialog'));
    expect(onClose).not.toHaveBeenCalled();
  });
});
