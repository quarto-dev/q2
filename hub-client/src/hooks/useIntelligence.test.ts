/**
 * @vitest-environment jsdom
 */

import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  analyzeDocument,
  type DocumentAnalysis,
  type Symbol,
} from '../services/intelligenceService';
import { useIntelligence } from './useIntelligence';

vi.mock('../services/intelligenceService', () => ({
  analyzeDocument: vi.fn(),
}));

const mockAnalyzeDocument = vi.mocked(analyzeDocument);

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

function analysis(name: string): DocumentAnalysis {
  const position = { line: 0, character: 0 };
  const range = { start: position, end: position };
  const symbol: Symbol = {
    name,
    kind: 'module',
    range,
    selectionRange: range,
    children: [],
  };
  return { symbols: [symbol], diagnostics: [], foldingRanges: [] };
}

async function flushImmediate() {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(0);
  });
}

describe('useIntelligence', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    mockAnalyzeDocument.mockReset();
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it('ignores a prior file response that resolves before the next file analysis starts', async () => {
    const first = deferred<DocumentAnalysis>();
    const second = deferred<DocumentAnalysis>();
    mockAnalyzeDocument.mockImplementation((path) =>
      path === 'first.qmd' ? first.promise : second.promise
    );

    const { result, rerender } = renderHook(
      ({ path }) => useIntelligence({ path }),
      { initialProps: { path: 'first.qmd' } }
    );
    await flushImmediate();
    expect(mockAnalyzeDocument).toHaveBeenCalledWith('first.qmd');

    rerender({ path: 'second.qmd' });
    await act(async () => {
      first.resolve(analysis('first'));
      await Promise.resolve();
    });

    expect(result.current.symbols).toEqual([]);

    await flushImmediate();
    await act(async () => {
      second.resolve(analysis('second'));
      await Promise.resolve();
    });
    expect(result.current.symbols.map((symbol) => symbol.name)).toEqual(['second']);
  });

  it('clears loading when all features are disabled during an in-flight analysis', async () => {
    const pending = deferred<DocumentAnalysis>();
    mockAnalyzeDocument.mockReturnValue(pending.promise);
    const { result, rerender } = renderHook(
      ({ enabled }) => useIntelligence({
        path: 'document.qmd',
        enableSymbols: enabled,
        enableDiagnostics: enabled,
        enableFoldingRanges: enabled,
      }),
      { initialProps: { enabled: true } }
    );
    await flushImmediate();
    expect(result.current.loading).toBe(true);

    rerender({ enabled: false });
    await flushImmediate();

    expect(result.current.loading).toBe(false);
  });

  it('runs path-change analysis immediately when refresh is called adjacent to it', async () => {
    mockAnalyzeDocument.mockImplementation(async (path) => analysis(path));
    const { result, rerender } = renderHook(
      ({ path }: { path: string | null }) => useIntelligence({ path, debounceMs: 300 }),
      { initialProps: { path: null } }
    );
    await flushImmediate();
    mockAnalyzeDocument.mockClear();

    rerender({ path: 'next.qmd' });
    act(() => {
      result.current.refresh();
    });
    await flushImmediate();

    expect(mockAnalyzeDocument).toHaveBeenCalledTimes(1);
    expect(mockAnalyzeDocument).toHaveBeenCalledWith('next.qmd');

    await act(async () => {
      await vi.advanceTimersByTimeAsync(299);
    });
    expect(mockAnalyzeDocument).toHaveBeenCalledTimes(1);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(1);
    });
    expect(mockAnalyzeDocument).toHaveBeenCalledTimes(2);
  });
});
