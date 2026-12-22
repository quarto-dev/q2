/** @vitest-environment jsdom */

import { act, renderHook } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { useViewMode } from './useViewMode';

describe('useViewMode', () => {
  it('starts in Split with a stable frame ref and setter', () => {
    const { result, rerender } = renderHook(() => useViewMode());
    const initialRef = result.current.splitFrameRef;
    const initialSetter = result.current.setViewMode;

    expect(result.current.viewMode).toBe('split');
    rerender();

    expect(result.current.splitFrameRef).toBe(initialRef);
    expect(result.current.setViewMode).toBe(initialSetter);
  });

  it.each(['markup', 'preview'] as const)('selects %s without moving the divider', (mode) => {
    const { result } = renderHook(() => useViewMode());
    const setFraction = vi.fn();
    result.current.splitFrameRef.current = { setFraction };

    act(() => result.current.setViewMode(mode));

    expect(result.current.viewMode).toBe(mode);
    expect(setFraction).not.toHaveBeenCalled();
  });

  it('recenters on every Split selection, including repeated selections', () => {
    const { result } = renderHook(() => useViewMode());
    const setFraction = vi.fn();
    result.current.splitFrameRef.current = { setFraction };

    act(() => result.current.setViewMode('markup'));
    act(() => result.current.setViewMode('split'));
    act(() => result.current.setViewMode('split'));

    expect(result.current.viewMode).toBe('split');
    expect(setFraction).toHaveBeenCalledTimes(2);
    expect(setFraction).toHaveBeenNthCalledWith(1, 0.5);
    expect(setFraction).toHaveBeenNthCalledWith(2, 0.5);
  });
});
