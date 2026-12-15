/**
 * Routing of a PDF-artifact document through `PreviewRouter` (TeX output epic plan 8.5b).
 *
 * `format: pdf` resolves to `latex-pdf`. In the `q2 preview --ui editor` embed the router passes the
 * host capability (`nativeRender`) to the resolver, the resolver answers `download`, and the PDF pane
 * mounts with that key. In the browser-only host the capability is never set, the resolver answers
 * `neither`, and the router shows the "neither" pane with the LaTeX wording.
 *
 * The resolver mock models the Rust rule: `latex-pdf` is `download` only with `nativeRender`.
 *
 * @vitest-environment jsdom
 */

import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import React from 'react';
import type { ResolvePandocFormatsOptions } from '@quarto/preview-runtime';
import type PdfPreviewPane from './PdfPreviewPane';

let embed = false;
const resolveOptions: (ResolvePandocFormatsOptions | undefined)[] = [];
const paneProps: React.ComponentProps<typeof PdfPreviewPane>[] = [];

vi.mock('@quarto/preview-runtime', () => ({
  resolvePandocFormats: vi.fn((_path: string, options?: ResolvePandocFormatsOptions) => {
    resolveOptions.push(options);
    const cls = options?.nativeRender ? 'download' : 'neither';
    return { success: true, source: 'document', key: 'latex-pdf', class: cls, pseudoFormat: null, scope: 'chapter', formats: [{ key: 'latex-pdf', class: cls }] };
  }),
  isWasmReady: () => true,
  initWasm: vi.fn(async () => {}),
}));
vi.mock('../../pandoc/featureFlag', () => ({ isPreviewEmbed: () => embed, pandocWasmEnabled: () => !embed, pandocWarmEnabled: () => false }));
vi.mock('../../pandoc/downloadService', () => ({
  // The menu has no latex-pdf row: the router must not depend on it.
  menuFormats: () => [],
  formatByKey: () => undefined,
  withOutputExt: (f: unknown) => f,
  pdfPreviewAvailable: () => true,
  texSourceViewAvailable: () => embed,
}));
vi.mock('./PdfPreviewPane', () => ({
  default: (props: React.ComponentProps<typeof PdfPreviewPane>) => {
    paneProps.push(props);
    return <div data-testid="pdf-pane" />;
  },
}));
vi.mock('./ReactPreview', () => ({ default: () => <div data-testid="react-preview" /> }));
vi.mock('./Preview', () => ({ default: () => <div data-testid="full-dom-preview" /> }));

import PreviewRouter from './PreviewRouter';

const props = () => ({
  content: '---\nformat: pdf\n---\n\nHello.\n',
  currentFile: { path: 'doc.qmd', docId: 'doc-1' },
  files: [],
  fileContents: new Map([['doc.qmd', 'x']]),
  scrollSyncEnabled: false,
  editorRef: { current: null },
  editorReady: true,
  editorHasFocusRef: { current: false },
  onFileChange: () => {},
  onOpenNewFileDialog: () => {},
  onDiagnosticsChange: () => {},
  onContentRewrite: () => {},
  onFormatChange: () => {},
  attributionOn: false,
});

describe('PreviewRouter, a format: pdf document', () => {
  beforeEach(() => {
    resolveOptions.length = 0;
    paneProps.length = 0;
  });

  it('in the embed asks with the native capability and mounts PdfPreviewPane for latex-pdf', async () => {
    embed = true;
    render(<PreviewRouter {...props()} />);
    await waitFor(() => expect(screen.getByTestId('pdf-pane')).toBeTruthy());
    expect(resolveOptions.at(-1)).toMatchObject({ nativeRender: true });
    expect(paneProps.at(-1)?.formatKey).toBe('latex-pdf');
  });

  it('in the browser-only host never sets the capability and mounts the neither pane with the LaTeX message', async () => {
    embed = false;
    render(<PreviewRouter {...props()} />);
    await waitFor(() => expect(screen.getByTestId('neither-pane')).toBeTruthy());
    expect(resolveOptions.every((o) => !o?.nativeRender)).toBe(true);
    expect(screen.queryByTestId('pdf-pane')).toBeNull();
    expect(screen.getByTestId('neither-pane').textContent).toContain('LaTeX');
  });
});
