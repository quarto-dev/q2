import { describe, it, expect, vi, beforeEach } from 'vitest';

let ready = true;
let response: unknown;
const resolve = vi.fn((..._args: unknown[]) => response);
vi.mock('@quarto/preview-runtime', () => ({
  isWasmReady: () => ready,
  resolvePandocFormats: (...args: unknown[]) => resolve(...args),
}));

import { isPdfPage } from './pdfPage';
import { wasmRenderOptions } from './previewConfig';

const ok = (key: string, cls: string, formats = [{ key, class: cls }]) => ({ success: true, key, class: cls, pseudoFormat: null, scope: 'chapter', formats });

describe('isPdfPage follows the resolver’s resolved key', () => {
  beforeEach(() => {
    ready = true;
  });

  it('is true for a typst-pdf download (a typst document, or a project-level `format: typst`)', () => {
    response = ok('typst-pdf', 'download');
    expect(isPdfPage('a.qmd')).toBe(true);
  });

  it('reads the resolved key, not formats[0]', () => {
    response = ok('typst-pdf', 'download', [{ key: 'html', class: 'preview' }, { key: 'typst-pdf', class: 'download' }]);
    expect(isPdfPage('a.qmd')).toBe(true);
    response = ok('html', 'preview', [{ key: 'typst-pdf', class: 'download' }, { key: 'html', class: 'preview' }]);
    expect(isPdfPage('a.qmd')).toBe(false);
  });

  it('is false for other formats, the typst source key, a failed resolution, or before wasm is ready', () => {
    response = ok('typst', 'download');
    expect(isPdfPage('a.qmd')).toBe(false);
    response = { success: false, error: 'no' };
    expect(isPdfPage('a.qmd')).toBe(false);
    response = ok('typst-pdf', 'download');
    ready = false;
    expect(isPdfPage('a.qmd')).toBe(false);
  });
});

describe('isPdfPage takes the session’s render flags (F8)', () => {
  beforeEach(() => {
    ready = true;
    resolve.mockClear();
  });

  it('with no flags the resolver is asked as before', () => {
    response = ok('html', 'preview');
    expect(isPdfPage('a.qmd')).toBe(false);
    expect(resolve).toHaveBeenCalledWith('a.qmd', { nativeRender: true });
  });

  it('passes to and metadata to the resolver, which decides', () => {
    response = ok('typst-pdf', 'download');
    expect(isPdfPage('a.qmd', { to: 'typst', metadata: { toc: true } })).toBe(true);
    expect(resolve).toHaveBeenCalledWith('a.qmd', { to: 'typst', metadata: { toc: true }, nativeRender: true });
  });
});

describe('isPdfPage covers both PDF artifact keys (plan 8.5b)', () => {
  beforeEach(() => {
    ready = true;
  });

  it('is true for a latex-pdf download (a format: pdf page) and for typst-pdf', () => {
    response = ok('latex-pdf', 'download');
    expect(isPdfPage('a.qmd')).toBe(true);
    response = ok('typst-pdf', 'download');
    expect(isPdfPage('a.qmd')).toBe(true);
  });

  it('is false for the latex source key or a latex-pdf the host cannot make (class neither)', () => {
    response = ok('latex', 'download');
    expect(isPdfPage('a.qmd')).toBe(false);
    response = ok('latex-pdf', 'neither');
    expect(isPdfPage('a.qmd')).toBe(false);
  });

  it('a --to pdf session previews as a PDF', () => {
    response = ok('latex-pdf', 'download');
    expect(isPdfPage('a.qmd', { to: 'pdf' })).toBe(true);
    expect(resolve).toHaveBeenLastCalledWith('a.qmd', { to: 'pdf', nativeRender: true });
  });
});

describe('wasmRenderOptions always carries the native capability (the viewer is served by a native server)', () => {
  it('with no render block', () => {
    expect(wasmRenderOptions(undefined)).toEqual({ nativeRender: true });
  });
  it('with a render block', () => {
    expect(wasmRenderOptions({ to: 'typst', metadata: { toc: true } })).toEqual({ to: 'typst', metadata: { toc: true }, nativeRender: true });
    expect(wasmRenderOptions({})).toEqual({ nativeRender: true });
  });
});
