/**
 * The read-only `.tex` source view (TeX output epic plan 8.9, D48): it asks the native download
 * route for `latex` with the editor's text, shows the text read-only, refreshes after a quiet
 * period, drops a stale response, and shows failures through `DiagnosticList`.
 *
 * @vitest-environment jsdom
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import type { NativeRenderOutcome, NativeRenderRequest } from '../../pandoc/nativeRender';

interface Call {
  request: NativeRenderRequest;
  signal?: AbortSignal;
  resolve: (outcome: NativeRenderOutcome) => void;
}
const calls: Call[] = [];

vi.mock('../../pandoc/nativeRender', () => ({
  renderNatively: (request: NativeRenderRequest, opts: { signal?: AbortSignal } = {}) =>
    new Promise<NativeRenderOutcome>((resolve) => calls.push({ request, signal: opts.signal, resolve })),
}));
vi.mock('./PdfPreviewPane', () => ({ PDF_PREVIEW_DEBOUNCE_MS: 500 }));

import TexSourcePane from './TexSourcePane';

const ok = (text: string): NativeRenderOutcome => ({ kind: 'ok', blob: new Blob([text]), fileName: 'doc.tex', warnings: [], unexecutedCells: 0 });
const flush = () => act(async () => void (await vi.advanceTimersByTimeAsync(20)));

beforeEach(() => {
  calls.length = 0;
  vi.useFakeTimers();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe('TexSourcePane', () => {
  it('asks the native route for latex with the editor text at once, and shows the source read-only', async () => {
    render(<TexSourcePane path="sub/doc.qmd" content="# typed" />);
    await flush();
    expect(calls).toHaveLength(1);
    expect(calls[0].request).toMatchObject({ path: 'sub/doc.qmd', format: 'latex', content: '# typed' });
    await act(async () => calls[0].resolve(ok('\\documentclass{article}\nHello')));
    await flush();
    const pre = screen.getByTestId('tex-source-text');
    expect(pre.tagName).toBe('PRE');
    expect(pre.textContent).toBe('\\documentclass{article}\nHello');
    // Read-only: nothing to type into.
    expect(document.querySelector('textarea, input, [contenteditable="true"]')).toBeNull();
  });

  it('re-requests after a quiet period when the editor text changes, not before', async () => {
    const { rerender } = render(<TexSourcePane path="doc.qmd" content="a" />);
    await flush();
    await act(async () => calls[0].resolve(ok('A')));
    rerender(<TexSourcePane path="doc.qmd" content="ab" />);
    await act(async () => void (await vi.advanceTimersByTimeAsync(499)));
    expect(calls).toHaveLength(1);
    await act(async () => void (await vi.advanceTimersByTimeAsync(1)));
    expect(calls).toHaveLength(2);
    expect(calls[1].request.content).toBe('ab');
  });

  it('aborts the previous request and drops a response whose sequence number is stale', async () => {
    const { rerender } = render(<TexSourcePane path="doc.qmd" content="a" />);
    await flush();
    rerender(<TexSourcePane path="doc.qmd" content="ab" />);
    await act(async () => void (await vi.advanceTimersByTimeAsync(500)));
    expect(calls).toHaveLength(2);
    expect(calls[0].signal?.aborted).toBe(true);
    // The newer response lands first; the older one arrives late and must not replace it.
    await act(async () => calls[1].resolve(ok('NEW')));
    await act(async () => calls[0].resolve(ok('OLD')));
    await flush();
    expect(screen.getByTestId('tex-source-text').textContent).toBe('NEW');
  });

  it('shows a failure through the diagnostic list, keeping the last source', async () => {
    const { rerender } = render(<TexSourcePane path="doc.qmd" content="a" />);
    await flush();
    await act(async () => calls[0].resolve(ok('LAST')));
    rerender(<TexSourcePane path="doc.qmd" content="b" />);
    await act(async () => void (await vi.advanceTimersByTimeAsync(500)));
    await act(async () =>
      calls[1].resolve({ kind: 'failed', diagnostics: [{ origin: 'rust', kind: 'error', code: 'Q-1-1', title: 'Broken front matter', problem: 'unclosed' }] as never }),
    );
    await flush();
    const alert = screen.getByTestId('tex-source-error');
    expect(alert.textContent).toContain('Broken front matter');
    expect(alert.querySelector('.download-diagnostics')).toBeTruthy();
    expect(screen.getByTestId('tex-source-text').textContent).toBe('LAST');
  });

  it('shows a message for a server error', async () => {
    render(<TexSourcePane path="doc.qmd" content="a" />);
    await flush();
    await act(async () => calls[0].resolve({ kind: 'error', message: 'Could not reach the preview server' }));
    await flush();
    expect(screen.getByTestId('tex-source-error').textContent).toContain('Could not reach the preview server');
  });

  it('copies the source to the clipboard', async () => {
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    render(<TexSourcePane path="doc.qmd" content="a" />);
    await flush();
    await act(async () => calls[0].resolve(ok('SRC')));
    await flush();
    fireEvent.click(screen.getByRole('button', { name: /copy/i }));
    expect(writeText).toHaveBeenCalledWith('SRC');
  });
});
