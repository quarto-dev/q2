/**
 * @vitest-environment jsdom
 */

import { act, cleanup, render } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import Toast from './Toast';

describe('Toast', () => {
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it('does not restart its visible duration when the callback identity changes', () => {
    vi.useFakeTimers();
    const firstHide = vi.fn();
    const secondHide = vi.fn();
    const view = render(<Toast message="Auto-saved" visible onHide={firstHide} />);

    act(() => vi.advanceTimersByTime(1500));
    view.rerender(<Toast message="Auto-saved" visible onHide={secondHide} />);
    act(() => vi.advanceTimersByTime(500));

    expect(firstHide).not.toHaveBeenCalled();
    expect(secondHide).toHaveBeenCalledOnce();
  });
});
