/** @vitest-environment jsdom */

import { createRef } from 'react';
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

  it('renders either slot alone without a divider or split sizing', () => {
    const view = render(<SplitFrame left={<div>Document only</div>} right={null} />);

    expect(screen.queryByRole('separator')).toBeNull();
    expect(screen.getByText('Document only')).toBeTruthy();
    expect(panes(view.container)).toHaveLength(1);
    expect(panes(view.container)[0].style.flexGrow).toBe('');

    view.rerender(<SplitFrame left={null} right={<div>Preview only</div>} />);

    expect(screen.queryByRole('separator')).toBeNull();
    expect(screen.getByText('Preview only')).toBeTruthy();
    expect(panes(view.container)).toHaveLength(1);
    expect(panes(view.container)[0].style.flexGrow).toBe('');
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
