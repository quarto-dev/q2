/** @vitest-environment jsdom */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen } from '@testing-library/react';

const formatKeysAsked: string[] = [];
const starts: { path: string; projectKey?: string; content?: string; metadata?: Record<string, unknown> }[] = [];
let onPdf: (pdf: Uint8Array, info: { path: string; fileName: string; seq: number }) => void = () => {};
const shown: { key: string }[] = [];
/** When set, the viewer rejects the next show with this message (it keeps the previous document). */
let showError: string | null = null;
/** What the viewer's show resolves with: `superseded` means a newer PDF replaced it before it was on screen. */
let showResult: 'shown' | 'superseded' = 'shown';
let warmFlag = true;
let embedFlag = false;
let nativeCreated = 0;
const controllerOptions: { warm?: boolean }[] = [];
const lifecycle = { cancel: vi.fn(), acquire: vi.fn(), release: vi.fn() };
let snapshot: unknown = { phase: 'idle' };
const listeners = new Set<() => void>();
const FORMAT = { key: 'typst-pdf', label: 'PDF', extension: 'pdf', mime: 'application/pdf' };

vi.mock('../../pandoc/downloadService', () => ({
  withOutputExt: <T,>(format: T) => format,
  formatByKey: (key: string) => (formatKeysAsked.push(key), { ...FORMAT, key }),
  createNativePdfPreviewController: (cb: typeof onPdf) => {
    nativeCreated++;
    return fakeController(cb);
  },
  createPdfPreviewController: (cb: typeof onPdf, options: { warm?: boolean } = {}) => {
    controllerOptions.push(options);
    return fakeController(cb);
  },
}));
function fakeController(cb: typeof onPdf) {
  onPdf = cb;
  {
    return {
      start: async (o: { path: string; projectKey?: string; content?: string; metadata?: Record<string, unknown> }) =>
        void starts.push({ path: o.path, projectKey: o.projectKey, content: o.content, metadata: o.metadata }),
      cancel: lifecycle.cancel,
      acquire: lifecycle.acquire,
      release: lifecycle.release,
      getSnapshot: () => snapshot,
      subscribe: (l: () => void) => (listeners.add(l), () => listeners.delete(l)),
    };
  }
}
vi.mock('../../pandoc/featureFlag', () => ({ pandocWarmEnabled: () => warmFlag, isPreviewEmbed: () => embedFlag }));
vi.mock('../../pandoc/pdfViewer', () => ({
  mountPdfViewer: () => ({
    show: async (_b: Uint8Array, o: { key: string }) => {
      if (showError) throw new Error(showError);
      shown.push(o);
      return showResult;
    },
    dispose: vi.fn(),
  }),
}));

import PdfPreviewPane, { PDF_PREVIEW_DEBOUNCE_MS, PDF_PREVIEW_WARM_DEBOUNCE_MS } from './PdfPreviewPane';

const setStatus = (s: unknown) => {
  snapshot = s;
  act(() => listeners.forEach((l) => l()));
};

beforeEach(() => {
  starts.length = 0;
  formatKeysAsked.length = 0;
  shown.length = 0;
  showError = null;
  showResult = 'shown';
  warmFlag = true;
  embedFlag = false;
  nativeCreated = 0;
  controllerOptions.length = 0;
  lifecycle.cancel.mockClear();
  lifecycle.acquire.mockClear();
  lifecycle.release.mockClear();
  snapshot = { phase: 'idle' };
  vi.useFakeTimers();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllEnvs();
});

describe('PdfPreviewPane in the preview embed', () => {
  it('uses the native controller and passes the editor text and the chapter book-scope metadata', async () => {
    embedFlag = true;
    render(<PdfPreviewPane path="/p/doc.qmd" content="# typed" />);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(nativeCreated).toBe(1);
    expect(controllerOptions).toEqual([]);
    expect(starts).toEqual([{ path: '/p/doc.qmd', projectKey: undefined, content: '# typed', metadata: { 'book-scope': 'chapter' } }]);
  });
});

describe('PdfPreviewPane in the hosted local editor', () => {
  it('uses the browser controller for startup and conversion failure, never the native controller', async () => {
    vi.stubEnv('VITE_LOCAL_EDITOR', '1');
    vi.stubEnv('VITE_PREVIEW_EMBED', '0');
    embedFlag = false;
    render(<PdfPreviewPane path="/p/doc.qmd" content="# typed" />);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(0);
    });

    expect(nativeCreated).toBe(0);
    expect(controllerOptions).toEqual([{ warm: true }]);
    expect(starts).toEqual([{ path: '/p/doc.qmd', projectKey: undefined }]);

    setStatus({ phase: 'failed', clickId: 1, format: FORMAT, state: 'typst-error', diagnostics: [], notices: [], message: 'browser conversion failed' });
    expect(screen.getByTestId('pdf-preview-error').textContent).toContain('browser conversion failed');
    expect(nativeCreated).toBe(0);
    expect(controllerOptions).toEqual([{ warm: true }]);
  });
});

describe('PdfPreviewPane format key', () => {
  it('asks for the row of the key it is given: typst-pdf by default, latex-pdf when the router says so', async () => {
    const { unmount } = render(<PdfPreviewPane path="/p/doc.qmd" content="a" />);
    await act(async () => void vi.advanceTimersByTime(0));
    expect(formatKeysAsked.at(-1)).toBe('typst-pdf');
    unmount();
    formatKeysAsked.length = 0;
    render(<PdfPreviewPane path="/p/doc.qmd" content="a" formatKey="latex-pdf" />);
    await act(async () => void vi.advanceTimersByTime(0));
    expect(formatKeysAsked.at(-1)).toBe('latex-pdf');
  });
});

describe('PdfPreviewPane', () => {
  it('compiles at once on mount, with no start button', async () => {
    render(<PdfPreviewPane path="/p/doc.qmd" content="a" />);
    expect(screen.queryByRole('button')).toBeNull();
    await act(async () => void vi.advanceTimersByTime(0));
    expect(starts).toEqual([{ path: '/p/doc.qmd' }]);
  });

  it('shows a spinner with the progress text until the first PDF arrives, then the small updating badge', async () => {
    render(<PdfPreviewPane path="/p/doc.qmd" content="a" />);
    await act(async () => void vi.advanceTimersByTime(0));
    setStatus({ phase: 'working', clickId: 1, format: FORMAT, stage: 'loading', load: { phase: 'download', loaded: 5 * 1048576, total: 16 * 1048576 } });
    const loading = screen.getByTestId('pdf-preview-loading');
    expect(loading.querySelector('.qh-spinner')).toBeTruthy();
    expect(loading.textContent).toContain('5.0 MB');
    expect(screen.queryByTestId('pdf-preview-status')).toBeNull();
    // The spinner goes once the viewer has drawn the PDF (show resolved), not at hand-off.
    await act(async () => onPdf(new Uint8Array([1]), { path: '/p/doc.qmd', fileName: 'doc.pdf', seq: 1 }));
    expect(screen.queryByTestId('pdf-preview-loading')).toBeNull();
    expect(screen.getByTestId('pdf-preview-status')).toBeTruthy();
  });

  it('shows the TeX build progress in the spinner and in the updating badge (plan 8.7)', async () => {
    render(<PdfPreviewPane path="/p/doc.qmd" content="a" />);
    await act(async () => void vi.advanceTimersByTime(0));
    const native = { stage: 'native' as const };
    setStatus({ phase: 'working', clickId: 1, format: FORMAT, ...native, progress: { state: 'queued', reason: 'other-build' } });
    expect(screen.getByTestId('pdf-preview-loading').textContent).toContain('Waiting for another TeX build to finish');
    await act(async () => onPdf(new Uint8Array([1]), { path: '/p/doc.qmd', fileName: 'doc.pdf', seq: 1 }));
    setStatus({ phase: 'working', clickId: 2, format: FORMAT, ...native, progress: { state: 'running', progress: { event: 'running_engine', run: 2 } } });
    expect(screen.getByTestId('pdf-preview-status').textContent).toContain('Running the TeX engine (run 2)');
    setStatus({ phase: 'working', clickId: 3, format: FORMAT, ...native });
    expect(screen.getByTestId('pdf-preview-status').textContent).toBe('Updating the PDF…');
  });

  it('debounces edits into one recompile', async () => {
    const view = render(<PdfPreviewPane path="/p/doc.qmd" content="a" />);
    await act(async () => void vi.advanceTimersByTime(0));
    expect(starts).toHaveLength(1);
    for (const c of ['ab', 'abc', 'abcd']) {
      view.rerender(<PdfPreviewPane path="/p/doc.qmd" content={c} />);
      await act(async () => void vi.advanceTimersByTime(100));
    }
    expect(starts).toHaveLength(1);
    await act(async () => void vi.advanceTimersByTime(500));
    expect(starts).toHaveLength(2);
  });

  it('feeds each compiled PDF to the viewer keyed by the document, and keeps it under an error banner', async () => {
    render(<PdfPreviewPane path="/p/doc.qmd" content="a" />);
    await act(async () => void vi.advanceTimersByTime(0));
    await act(async () => onPdf(new Uint8Array([1]), { path: '/p/doc.qmd', fileName: 'doc.pdf', seq: 1 }));
    expect(shown).toEqual([{ key: '/p/doc.qmd', fileName: 'doc.pdf' }]);
    setStatus({ phase: 'failed', clickId: 2, format: FORMAT, state: 'typst-error', diagnostics: [], notices: [], message: 'boom' });
    const banner = screen.getByTestId('pdf-preview-error');
    expect(banner.textContent).toContain('boom');
    expect(banner.textContent).toContain('last PDF that compiled');
  });

  it('keeps the previous PDF under the banner when the viewer cannot open a compiled one, until the next compile', async () => {
    render(<PdfPreviewPane path="/p/doc.qmd" content="a" />);
    await act(async () => void vi.advanceTimersByTime(0));
    await act(async () => onPdf(new Uint8Array([1]), { path: '/p/doc.qmd', fileName: 'doc.pdf', seq: 1 }));
    expect(screen.queryByTestId('pdf-preview-error')).toBeNull();
    showError = 'The PDF viewer drew nothing within 30 s';
    setStatus({ phase: 'done', clickId: 2, format: FORMAT, fileName: 'doc.pdf', warnings: [], notices: [], unexecutedCells: [] });
    await act(async () => onPdf(new Uint8Array([2]), { path: '/p/doc.qmd', fileName: 'doc.pdf', seq: 2 }));
    const banner = screen.getByTestId('pdf-preview-error');
    expect(banner.textContent).toContain('drew nothing within 30 s');
    expect(banner.textContent).toContain('last PDF that compiled');
    // The next compile clears it; the compile's own outcome decides what shows next.
    setStatus({ phase: 'working', clickId: 3, format: FORMAT, stage: 'preparing' });
    expect(screen.queryByTestId('pdf-preview-error')).toBeNull();
    expect(screen.getByTestId('pdf-preview-status')).toBeTruthy();
  });

  it('a superseded show is neither a PDF on screen nor an error; the newer PDF reports for the pane', async () => {
    render(<PdfPreviewPane path="/p/doc.qmd" content="a" />);
    await act(async () => void vi.advanceTimersByTime(0));
    // The first PDF's load is replaced by the second before it painted (a fast edit during a slow first compile).
    showResult = 'superseded';
    await act(async () => onPdf(new Uint8Array([1]), { path: '/p/doc.qmd', fileName: 'doc.pdf', seq: 1 }));
    expect(screen.queryByTestId('pdf-preview-error')).toBeNull();
    setStatus({ phase: 'working', clickId: 2, format: FORMAT, stage: 'preparing' });
    // Still no PDF on screen: the pane shows the loading state, not the "Updating" status.
    expect(screen.getByTestId('pdf-preview-loading')).toBeTruthy();
    expect(screen.queryByTestId('pdf-preview-status')).toBeNull();
    showResult = 'shown';
    await act(async () => onPdf(new Uint8Array([2]), { path: '/p/doc.qmd', fileName: 'doc.pdf', seq: 2 }));
    expect(screen.queryByTestId('pdf-preview-loading')).toBeNull();
    expect(screen.getByTestId('pdf-preview-status')).toBeTruthy();
    expect(screen.queryByTestId('pdf-preview-error')).toBeNull();
  });

  it('passes the project key to start, and a project change with the same path starts at once with the new key', async () => {
    const view = render(<PdfPreviewPane path="index.qmd" content="a" projectKey="p1" />);
    await act(async () => void vi.advanceTimersByTime(0));
    expect(starts).toEqual([{ path: 'index.qmd', projectKey: 'p1' }]);
    // The pane stays mounted when the project changes: the first compile for the new project is not debounced.
    view.rerender(<PdfPreviewPane path="index.qmd" content="b" projectKey="p2" />);
    await act(async () => void vi.advanceTimersByTime(0));
    expect(starts).toEqual([
      { path: 'index.qmd', projectKey: 'p1' },
      { path: 'index.qmd', projectKey: 'p2' },
    ]);
  });

  it('takes the pool at mount, and at unmount cancels the live runs and gives the pool back', async () => {
    const view = render(<PdfPreviewPane path="/p/doc.qmd" content="a" />);
    await act(async () => void vi.advanceTimersByTime(0));
    expect(lifecycle.acquire).toHaveBeenCalledTimes(1);
    expect(lifecycle.cancel).not.toHaveBeenCalled();
    view.unmount();
    expect(lifecycle.cancel).toHaveBeenCalledTimes(1);
    expect(lifecycle.release).toHaveBeenCalledTimes(1);
  });

  it('builds the warm controller when the flag is on and the fresh one when it is off', async () => {
    render(<PdfPreviewPane path="/p/doc.qmd" content="a" />);
    expect(controllerOptions).toEqual([{ warm: true }]);
    cleanup();
    warmFlag = false;
    controllerOptions.length = 0;
    render(<PdfPreviewPane path="/p/doc.qmd" content="a" />);
    expect(controllerOptions).toEqual([{ warm: false }]);
  });

  it('debounces edits by PDF_PREVIEW_WARM_DEBOUNCE_MS (warm) or PDF_PREVIEW_DEBOUNCE_MS (fresh), and by the prop when given', async () => {
    expect(PDF_PREVIEW_WARM_DEBOUNCE_MS).toBe(500);
    expect(PDF_PREVIEW_DEBOUNCE_MS).toBe(500);
    for (const [warm, prop, expected] of [
      [true, undefined, 500],
      [false, undefined, 500],
      [true, 120, 120],
      [false, 120, 120],
    ] as const) {
      cleanup();
      starts.length = 0;
      warmFlag = warm;
      const view = render(<PdfPreviewPane path="/p/doc.qmd" content="a" debounceMs={prop} />);
      await act(async () => void vi.advanceTimersByTime(0));
      view.rerender(<PdfPreviewPane path="/p/doc.qmd" content="b" debounceMs={prop} />);
      await act(async () => void vi.advanceTimersByTime(expected - 1));
      expect(starts, `warm=${warm} prop=${prop}`).toHaveLength(1);
      await act(async () => void vi.advanceTimersByTime(1));
      expect(starts, `warm=${warm} prop=${prop}`).toHaveLength(2);
    }
  });
});

// The payload of `q2 render bad.qmd --to pdf --json-errors` (raw `x_1` in a `{=latex}` block), captured from the
// real binary (plan 6.8a's `diagnostic_to_json`), plus a second diagnostic with a detail block, as `Diagnostic`
// carries them (`details: [{ kind, content }]`).
const TEX_FAILURE = {
  origin: 'rust',
  kind: 'error',
  title: 'LaTeX compilation failed',
  code: 'Q-28-6',
  problem: 'Missing $ inserted.\n<inserted text> \n$\nl.173 x_\n      1 outside math \\undefinedcmd',
  hints: ['You may need to put $ $ around an expression in this file.', 'See `bad.log` for more information.'],
  details: [],
};
const TEX_WITH_DETAIL = {
  origin: 'rust',
  kind: 'error',
  title: 'Undefined control sequence',
  code: 'Q-28-6',
  hints: [],
  details: [{ kind: 'info', content: 'l.12 \\undefinedcmd\n             {x}' }],
};
const TEX_WARNING = {
  origin: 'rust',
  kind: 'warning',
  title: 'LaTeX warning',
  problem: 'Package microtype Warning: Unable to apply patch `footnote` on input line 170.',
  hints: ['Set `latex-clean: false` to keep the log and auxiliary files.'],
  details: [],
};

describe('PdfPreviewPane diagnostics (plan 8.6)', () => {
  it('shows every diagnostic of a tex failure with its hints and its multi-line blocks preformatted', async () => {
    render(<PdfPreviewPane path="/p/doc.qmd" content="a" formatKey="latex-pdf" />);
    await act(async () => void vi.advanceTimersByTime(0));
    setStatus({ phase: 'failed', clickId: 1, format: FORMAT, state: 'native-failed', notices: [], diagnostics: [TEX_FAILURE, TEX_WITH_DETAIL] });
    const banner = screen.getByTestId('pdf-preview-error');
    const items = banner.querySelectorAll('li.download-diagnostic');
    expect(items).toHaveLength(2);
    expect(items[0].textContent).toContain('[Q-28-6]');
    expect(items[0].textContent).toContain('LaTeX compilation failed');
    // The `!` block keeps its line breaks in a preformatted element.
    const pre = items[0].querySelector('pre.download-diagnostic-block');
    expect(pre?.textContent).toContain('Missing $ inserted.\n<inserted text> \n$\nl.173 x_');
    expect([...items[0].querySelectorAll('.download-diagnostic-hint')].map((h) => h.textContent)).toEqual([
      'You may need to put $ $ around an expression in this file.',
      'See `bad.log` for more information.',
    ]);
    // A detail block is preformatted too, in order after the title.
    expect(items[1].querySelector('pre.download-diagnostic-block')?.textContent).toBe('l.12 \\undefinedcmd\n             {x}');
  });

  it('shows the warnings of a successful build beside the PDF, with hints, and keeps the PDF visible', async () => {
    render(<PdfPreviewPane path="/p/doc.qmd" content="a" formatKey="latex-pdf" />);
    await act(async () => void vi.advanceTimersByTime(0));
    await act(async () => onPdf(new Uint8Array([1]), { path: '/p/doc.qmd', fileName: 'doc.pdf', seq: 1 }));
    setStatus({ phase: 'done', clickId: 1, format: FORMAT, fileName: 'doc.pdf', warnings: [TEX_WARNING], notices: [], unexecutedCells: 0 });
    const strip = screen.getByTestId('pdf-preview-warnings');
    expect(strip.textContent).toContain('Package microtype Warning');
    expect(strip.textContent).toContain('Set `latex-clean: false` to keep the log and auxiliary files.');
    expect(screen.queryByTestId('pdf-preview-error')).toBeNull();
    expect(shown).toEqual([{ key: '/p/doc.qmd', fileName: 'doc.pdf' }]);
  });

  it('shows no strip when the build had no warnings', async () => {
    render(<PdfPreviewPane path="/p/doc.qmd" content="a" />);
    await act(async () => void vi.advanceTimersByTime(0));
    setStatus({ phase: 'done', clickId: 1, format: FORMAT, fileName: 'doc.pdf', warnings: [], notices: [], unexecutedCells: 0 });
    expect(screen.queryByTestId('pdf-preview-warnings')).toBeNull();
  });

  it('lets the reader dismiss the strip, and a new build brings it back', async () => {
    render(<PdfPreviewPane path="/p/doc.qmd" content="a" />);
    await act(async () => void vi.advanceTimersByTime(0));
    const done = { phase: 'done', clickId: 1, format: FORMAT, fileName: 'doc.pdf', warnings: [TEX_WARNING], notices: [], unexecutedCells: 0 };
    setStatus(done);
    const dismiss = screen.getByRole('button', { name: 'Dismiss warnings' });
    act(() => dismiss.click());
    expect(screen.queryByTestId('pdf-preview-warnings')).toBeNull();
    setStatus({ phase: 'working', clickId: 2, format: FORMAT, stage: 'preparing' });
    setStatus({ ...done, clickId: 2 });
    expect(screen.getByTestId('pdf-preview-warnings')).toBeTruthy();
  });
});
