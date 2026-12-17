/** @vitest-environment jsdom */

import { createRef, useEffect } from 'react';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import SplitFrame, { type SplitFrameHandle, type SplitFrameProps } from './SplitFrame';

function renderSplitFrame(props: Partial<SplitFrameProps> = {}) {
  return render(<SplitFrame left={<div>Document</div>} right={<div>Preview</div>} {...props} />);
}

function panes(container: HTMLElement) {
  return Array.from(container.querySelectorAll<HTMLElement>('.split-frame-pane'));
}

function firePointer(element: HTMLElement, type: string, pointerId: number, clientX = 0) {
  const event = new MouseEvent(type, { bubbles: true, clientX });
  Object.defineProperty(event, 'pointerId', { value: pointerId });
  fireEvent(element, event);
}

function stubPointerCapture(element: HTMLElement) {
  const captured = new Set<number>();
  const setPointerCapture = vi.fn((pointerId: number) => captured.add(pointerId));
  const hasPointerCapture = vi.fn((pointerId: number) => captured.has(pointerId));
  const releasePointerCapture = vi.fn((pointerId: number) => captured.delete(pointerId));
  element.setPointerCapture = setPointerCapture;
  element.hasPointerCapture = hasPointerCapture;
  element.releasePointerCapture = releasePointerCapture;
  return { setPointerCapture, hasPointerCapture, releasePointerCapture };
}

function MountProbe({ label, onUnmount }: { label: string; onUnmount: () => void }) {
  useEffect(() => onUnmount, [onUnmount]);
  return <button type="button">{label}</button>;
}

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('SplitFrame', () => {
  it('starts with equal panes by default', () => {
    const { container } = renderSplitFrame();

    expect(panes(container).map((pane) => pane.style.flexGrow)).toEqual(['0.5', '0.5']);
    expect(screen.getByRole('separator', { name: 'Resize panes' })).toBeTruthy();
  });

  it('adds pane and divider class hooks without replacing the base classes', () => {
    const { container } = renderSplitFrame({
      leftClassName: 'pane editor-pane',
      rightClassName: 'pane preview-pane',
      dividerClassName: 'pane-divider',
    });

    expect(container.querySelector('.split-frame-pane.pane.editor-pane')?.textContent).toBe('Document');
    expect(container.querySelector('.split-frame-pane.pane.preview-pane')?.textContent).toBe('Preview');
    expect(screen.getByRole('separator').classList.contains('split-frame-divider')).toBe(true);
    expect(screen.getByRole('separator').classList.contains('pane-divider')).toBe(true);
  });

  it.each([
    { initial: -0.5, expected: 0.15 },
    { initial: 1.5, expected: 0.85 },
  ])('clamps defaultFraction $initial to $expected', ({ initial, expected }) => {
    const { container } = renderSplitFrame({ defaultFraction: initial });

    expect(panes(container)[0].style.flexGrow).toBe(String(expected));
    expect(screen.getByRole('separator').getAttribute('aria-valuenow')).toBe(String(expected * 100));
  });

  it.each([
    { target: -0.5, expected: 0.15 },
    { target: 1.5, expected: 0.85 },
  ])('clamps imperative setFraction $target to $expected', ({ target, expected }) => {
    const ref = createRef<SplitFrameHandle>();
    const onFractionChange = vi.fn();
    const { container } = renderSplitFrame({ ref, onFractionChange });

    act(() => ref.current!.setFraction(target));

    expect(panes(container)[0].style.flexGrow).toBe(String(expected));
    expect(onFractionChange).toHaveBeenCalledExactlyOnceWith(expected);
  });

  it('uses a custom initial fraction for the left and right panes', () => {
    const { container } = renderSplitFrame({ defaultFraction: 0.25 });

    expect(panes(container).map((pane) => pane.style.flexGrow)).toEqual(['0.25', '0.75']);
  });

  it('animates an imperative preset, reports its fraction, and ends the animation after 350ms', () => {
    vi.useFakeTimers();
    const ref = createRef<SplitFrameHandle>();
    const onFractionChange = vi.fn();
    const { container } = renderSplitFrame({ ref, onFractionChange });
    const frame = container.querySelector<HTMLElement>('.split-frame')!;

    act(() => ref.current!.setFraction(0.15));

    expect(panes(container).map((pane) => pane.style.flexGrow)).toEqual(['0.15', '0.85']);
    expect(onFractionChange).toHaveBeenCalledExactlyOnceWith(0.15);
    expect(frame.classList.contains('split-frame--animating')).toBe(true);

    act(() => vi.advanceTimersByTime(349));
    expect(frame.classList.contains('split-frame--animating')).toBe(true);

    act(() => vi.advanceTimersByTime(1));
    expect(frame.classList.contains('split-frame--animating')).toBe(false);
  });

  it.each([
    { fraction: 0.15, percent: 15 },
    { fraction: 0.5, percent: 50 },
    { fraction: 0.85, percent: 85 },
  ])('reports an exact $percent percent preset and callback', ({ fraction, percent }) => {
    const ref = createRef<SplitFrameHandle>();
    const onFractionChange = vi.fn();
    renderSplitFrame({ ref, onFractionChange });

    act(() => ref.current!.setFraction(fraction));

    expect(screen.getByRole('separator').getAttribute('aria-valuenow')).toBe(String(percent));
    expect(onFractionChange).toHaveBeenCalledExactlyOnceWith(fraction);
  });

  it('exposes a focusable separator with values and a controlled left-pane id', () => {
    const { container } = renderSplitFrame();
    const divider = screen.getByRole('separator');

    expect(divider.tabIndex).toBe(0);
    expect(divider.getAttribute('aria-valuemin')).toBe('15');
    expect(divider.getAttribute('aria-valuenow')).toBe('50');
    expect(divider.getAttribute('aria-valuemax')).toBe('85');
    const leftPaneId = divider.getAttribute('aria-controls');
    expect(leftPaneId).toBeTruthy();
    expect(document.getElementById(leftPaneId!)).toBe(panes(container)[0]);
  });

  it('uses unique controlled left-pane ids across two frames', () => {
    const { container } = render(
      <>
        <SplitFrame left={<div>First document</div>} right={<div>First preview</div>} dividerLabel="First split" />
        <SplitFrame left={<div>Second document</div>} right={<div>Second preview</div>} dividerLabel="Second split" />
      </>,
    );
    const first = screen.getByRole('separator', { name: 'First split' });
    const second = screen.getByRole('separator', { name: 'Second split' });
    const firstId = first.getAttribute('aria-controls')!;
    const secondId = second.getAttribute('aria-controls')!;

    expect(firstId).not.toBe(secondId);
    expect(document.getElementById(firstId)?.textContent).toBe('First document');
    expect(document.getElementById(secondId)?.textContent).toBe('Second document');
    expect(container.querySelectorAll('[id]')).toHaveLength(2);
  });

  it('moves five percentage points with arrows and reports exact intermediate fractions', () => {
    const onFractionChange = vi.fn();
    const { container } = renderSplitFrame({ onFractionChange });
    const divider = screen.getByRole('separator');

    fireEvent.keyDown(divider, { key: 'ArrowRight' });
    expect(panes(container)[0].style.flexGrow).toBe('0.55');
    expect(divider.getAttribute('aria-valuenow')).toBe('55');

    fireEvent.keyDown(divider, { key: 'ArrowLeft' });
    expect(panes(container)[0].style.flexGrow).toBe('0.5');
    expect(divider.getAttribute('aria-valuenow')).toBe('50');
    expect(onFractionChange.mock.calls).toEqual([[0.55], [0.5]]);
  });

  it.each([
    { key: 'ArrowRight', expected: 0.85, percent: 85, steps: [0.55, 0.6, 0.65, 0.7, 0.75, 0.8, 0.85] },
    { key: 'ArrowLeft', expected: 0.15, percent: 15, steps: [0.45, 0.4, 0.35, 0.3, 0.25, 0.2, 0.15] },
  ])('reaches $expected from the middle in seven $key presses', ({ key, expected, percent, steps }) => {
    const onFractionChange = vi.fn();
    const { container } = renderSplitFrame({ onFractionChange });
    const divider = screen.getByRole('separator');

    for (let press = 0; press < 7; press += 1) fireEvent.keyDown(divider, { key });

    expect(panes(container)[0].style.flexGrow).toBe(String(expected));
    expect(divider.getAttribute('aria-valuenow')).toBe(String(percent));
    expect(onFractionChange.mock.calls).toEqual(steps.map((step) => [step]));
  });

  it('moves Home and End to exact limits and fires their callbacks', () => {
    const onFractionChange = vi.fn();
    const { container } = renderSplitFrame({ onFractionChange });
    const divider = screen.getByRole('separator');

    fireEvent.keyDown(divider, { key: 'Home' });
    expect(panes(container)[0].style.flexGrow).toBe('0.15');
    expect(divider.getAttribute('aria-valuenow')).toBe('15');

    fireEvent.keyDown(divider, { key: 'End' });
    expect(panes(container)[0].style.flexGrow).toBe('0.85');
    expect(divider.getAttribute('aria-valuenow')).toBe('85');
    expect(onFractionChange.mock.calls).toEqual([[0.15], [0.85]]);
  });

  it('snaps an arrow target to a whole percent after a fractional drag', () => {
    const onFractionChange = vi.fn();
    const { container } = renderSplitFrame({ onFractionChange });
    const frame = container.querySelector<HTMLElement>('.split-frame')!;
    const divider = screen.getByRole('separator');
    stubPointerCapture(divider);
    vi.spyOn(frame, 'getBoundingClientRect').mockReturnValue({ left: 100, width: 400 } as DOMRect);

    firePointer(divider, 'pointerdown', 7);
    firePointer(divider, 'pointermove', 7, 207);
    expect(onFractionChange).toHaveBeenLastCalledWith(0.2675);

    fireEvent.keyDown(divider, { key: 'ArrowRight' });

    expect(panes(container)[0].style.flexGrow).toBe('0.32');
    expect(divider.getAttribute('aria-valuenow')).toBe('32');
    expect(onFractionChange).toHaveBeenLastCalledWith(0.32);
  });

  it.each(['ArrowLeft', 'ArrowRight', 'Home', 'End'])('consumes %s without reaching window', (key) => {
    const onWindowKeyDown = vi.fn();
    renderSplitFrame();
    window.addEventListener('keydown', onWindowKeyDown);
    try {
      const divider = screen.getByRole('separator');
      const event = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true });

      const notPrevented = fireEvent(divider, event);

      expect(notPrevented).toBe(false);
      expect(event.defaultPrevented).toBe(true);
      expect(onWindowKeyDown).not.toHaveBeenCalled();
    } finally {
      window.removeEventListener('keydown', onWindowKeyDown);
    }
  });

  it('passes unhandled keys through without changing the fraction', () => {
    const onFractionChange = vi.fn();
    const onWindowKeyDown = vi.fn();
    window.addEventListener('keydown', onWindowKeyDown);
    try {
      renderSplitFrame({ onFractionChange });
      const divider = screen.getByRole('separator');
      const event = new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true });

      const notPrevented = fireEvent(divider, event);

      expect(notPrevented).toBe(true);
      expect(event.defaultPrevented).toBe(false);
      expect(onWindowKeyDown).toHaveBeenCalledOnce();
      expect(onFractionChange).not.toHaveBeenCalled();
    } finally {
      window.removeEventListener('keydown', onWindowKeyDown);
    }
  });

  it('cancels preset animation and applies a keyboard move immediately', () => {
    vi.useFakeTimers();
    const ref = createRef<SplitFrameHandle>();
    const { container } = renderSplitFrame({ ref });
    const frame = container.querySelector<HTMLElement>('.split-frame')!;

    act(() => ref.current!.setFraction(0.15));
    expect(frame.classList.contains('split-frame--animating')).toBe(true);

    fireEvent.keyDown(screen.getByRole('separator'), { key: 'End' });

    expect(panes(container)[0].style.flexGrow).toBe('0.85');
    expect(frame.classList.contains('split-frame--animating')).toBe(false);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('drags immediately, clamps to 15% and 85%, and releases capture on pointer up', () => {
    const onFractionChange = vi.fn();
    const { container } = renderSplitFrame({ onFractionChange });
    const frame = container.querySelector<HTMLElement>('.split-frame')!;
    const divider = screen.getByRole('separator');
    const capture = stubPointerCapture(divider);
    vi.spyOn(frame, 'getBoundingClientRect').mockReturnValue({ left: 100, width: 400 } as DOMRect);

    firePointer(divider, 'pointerdown', 7);
    expect(capture.setPointerCapture).toHaveBeenCalledExactlyOnceWith(7);
    expect(frame.classList.contains('split-frame--dragging')).toBe(true);

    firePointer(divider, 'pointermove', 7, 200);
    expect(panes(container).map((pane) => pane.style.flexGrow)).toEqual(['0.25', '0.75']);

    firePointer(divider, 'pointermove', 7, 0);
    expect(panes(container).map((pane) => pane.style.flexGrow)).toEqual(['0.15', '0.85']);

    firePointer(divider, 'pointermove', 7, 500);
    expect(panes(container).map((pane) => pane.style.flexGrow)).toEqual(['0.85', '0.15000000000000002']);
    expect(onFractionChange.mock.calls).toEqual([[0.25], [0.15], [0.85]]);

    firePointer(divider, 'pointerup', 7);
    expect(capture.releasePointerCapture).toHaveBeenCalledExactlyOnceWith(7);
    expect(frame.classList.contains('split-frame--dragging')).toBe(false);

    firePointer(divider, 'pointermove', 7, 300);
    expect(onFractionChange).toHaveBeenCalledTimes(3);
  });

  it('keeps both subtrees mounted and the numeric fraction unchanged across semantic modes', () => {
    const leftUnmount = vi.fn();
    const rightUnmount = vi.fn();
    const frame = (viewMode: 'markup' | 'split' | 'preview') => (
      <SplitFrame
        left={<MountProbe label="Mounted document" onUnmount={leftUnmount} />}
        right={<MountProbe label="Mounted preview" onUnmount={rightUnmount} />}
        defaultFraction={0.3}
        viewMode={viewMode}
      />
    );
    const view = render(frame('markup'));
    const root = view.container.querySelector<HTMLElement>('.split-frame')!;
    const left = screen.getByRole('button', { name: 'Mounted document' });
    const right = screen.getByRole('button', { name: 'Mounted preview' });

    expect(root.classList.contains('split-frame--markup')).toBe(true);
    expect(panes(view.container).map((pane) => pane.style.flexGrow)).toEqual(['0.3', '0.7']);
    expect(screen.getByRole('separator').getAttribute('aria-valuenow')).toBe('30');

    view.rerender(frame('preview'));
    expect(root.classList.contains('split-frame--markup')).toBe(false);
    expect(root.classList.contains('split-frame--preview')).toBe(true);
    expect(screen.getByRole('button', { name: 'Mounted document' })).toBe(left);
    expect(screen.getByRole('button', { name: 'Mounted preview' })).toBe(right);
    expect(panes(view.container).map((pane) => pane.style.flexGrow)).toEqual(['0.3', '0.7']);
    expect(screen.getByRole('separator').getAttribute('aria-valuenow')).toBe('30');

    view.rerender(frame('split'));
    expect(root.classList.contains('split-frame--markup')).toBe(false);
    expect(root.classList.contains('split-frame--preview')).toBe(false);
    expect(panes(view.container).map((pane) => pane.style.flexGrow)).toEqual(['0.3', '0.7']);
    expect(leftUnmount).not.toHaveBeenCalled();
    expect(rightUnmount).not.toHaveBeenCalled();
  });

  it('renders either slot alone without semantic mode classes, a divider, or split sizing', () => {
    const view = render(<SplitFrame left={<div>Document only</div>} right={null} viewMode="preview" />);

    expect(screen.queryByRole('separator')).toBeNull();
    expect(screen.getByText('Document only')).toBeTruthy();
    expect(panes(view.container)).toHaveLength(1);
    expect(panes(view.container)[0].style.flexGrow).toBe('');
    expect(view.container.querySelector('.split-frame--preview')).toBeNull();

    view.rerender(<SplitFrame left={null} right={<div>Preview only</div>} viewMode="markup" />);

    expect(screen.queryByRole('separator')).toBeNull();
    expect(screen.getByText('Preview only')).toBeTruthy();
    expect(panes(view.container)).toHaveLength(1);
    expect(panes(view.container)[0].style.flexGrow).toBe('');
    expect(view.container.querySelector('.split-frame--markup')).toBeNull();
  });

  it('applies the dragging class that shields slot iframes only during a drag', () => {
    const { container } = render(
      <SplitFrame left={<iframe title="Document frame" />} right={<iframe title="Preview frame" />} />,
    );
    const frame = container.querySelector<HTMLElement>('.split-frame')!;
    const divider = screen.getByRole('separator');
    stubPointerCapture(divider);

    expect(frame.querySelectorAll('iframe')).toHaveLength(2);
    expect(frame.classList.contains('split-frame--dragging')).toBe(false);

    firePointer(divider, 'pointerdown', 3);
    expect(frame.classList.contains('split-frame--dragging')).toBe(true);
    expect(container.querySelectorAll('.split-frame--dragging iframe')).toHaveLength(2);

    firePointer(divider, 'pointerup', 3);
    expect(container.querySelectorAll('.split-frame--dragging iframe')).toHaveLength(0);
  });

  it('clears dragging and iframe shielding on pointer cancellation and permits a new drag', () => {
    const onFractionChange = vi.fn();
    const { container } = render(
      <SplitFrame
        left={<iframe title="Document frame" />}
        right={<iframe title="Preview frame" />}
        onFractionChange={onFractionChange}
      />,
    );
    const frame = container.querySelector<HTMLElement>('.split-frame')!;
    const divider = screen.getByRole('separator');
    stubPointerCapture(divider);
    vi.spyOn(frame, 'getBoundingClientRect').mockReturnValue({ left: 0, width: 400 } as DOMRect);

    firePointer(divider, 'pointerdown', 3);
    firePointer(divider, 'pointercancel', 3);

    expect(frame.classList.contains('split-frame--dragging')).toBe(false);
    expect(container.querySelectorAll('.split-frame--dragging iframe')).toHaveLength(0);

    firePointer(divider, 'pointerdown', 4);
    firePointer(divider, 'pointermove', 4, 200);
    expect(onFractionChange).toHaveBeenLastCalledWith(0.5);
    expect(frame.classList.contains('split-frame--dragging')).toBe(true);
  });

  it('clears dragging and iframe shielding when pointer capture is lost', () => {
    const { container } = render(
      <SplitFrame left={<iframe title="Document frame" />} right={<iframe title="Preview frame" />} />,
    );
    const frame = container.querySelector<HTMLElement>('.split-frame')!;
    const divider = screen.getByRole('separator');
    const capture = stubPointerCapture(divider);

    firePointer(divider, 'pointerdown', 3);
    capture.releasePointerCapture(3);
    firePointer(divider, 'lostpointercapture', 3);

    expect(frame.classList.contains('split-frame--dragging')).toBe(false);
    expect(container.querySelectorAll('.split-frame--dragging iframe')).toHaveLength(0);
  });

  it('releases capture and removes dragging and iframe shielding on unmount during a drag', () => {
    const view = render(
      <SplitFrame left={<iframe title="Document frame" />} right={<iframe title="Preview frame" />} />,
    );
    const divider = screen.getByRole('separator');
    const capture = stubPointerCapture(divider);

    firePointer(divider, 'pointerdown', 3);
    expect(view.container.querySelectorAll('.split-frame--dragging iframe')).toHaveLength(2);

    view.unmount();

    expect(capture.releasePointerCapture).toHaveBeenCalledExactlyOnceWith(3);
    expect(view.container.querySelector('.split-frame--dragging')).toBeNull();
    expect(view.container.querySelectorAll('iframe')).toHaveLength(0);
  });

  it('clears a pending preset animation timer on unmount', () => {
    vi.useFakeTimers();
    const clearTimeout = vi.spyOn(window, 'clearTimeout');
    const ref = createRef<SplitFrameHandle>();
    const view = renderSplitFrame({ ref });

    act(() => ref.current!.setFraction(0.85));
    expect(vi.getTimerCount()).toBe(1);

    view.unmount();

    expect(clearTimeout).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  });
});
