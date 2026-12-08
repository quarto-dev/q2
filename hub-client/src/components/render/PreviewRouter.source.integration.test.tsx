/**
 * Routing of a `format: latex` document through `PreviewRouter` (TeX output epic plan 8.9, D48).
 *
 * In the `q2 preview --ui editor` embed the router passes the host capability (`nativeRender`), the
 * resolver answers `download` for key `latex`, and the read-only source pane mounts. In the
 * browser-only host the capability is never set, the resolver answers `neither`, and the router
 * shows the "neither" pane.
 *
 * @vitest-environment jsdom
 */

import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import React from 'react';

let embed = false;
type ResolveOptions = { nativeRender?: boolean } | undefined;
const resolveOptions: ResolveOptions[] = [];
const paneProps: { path: string | null }[] = [];

vi.mock('@quarto/preview-runtime', () => ({
  resolvePandocFormats: vi.fn((_path: string, options: ResolveOptions) => {
    resolveOptions.push(options);
    const cls = options?.nativeRender ? 'download' : 'neither';
    return { success: true, source: 'document', key: 'latex', class: cls, pseudoFormat: null, scope: 'chapter', formats: [{ key: 'latex', class: cls }] };
  }),
  isWasmReady: () => true,
  initWasm: vi.fn(async () => {}),
}));
vi.mock('../../pandoc/featureFlag', () => ({ isPreviewEmbed: () => embed, pandocWasmEnabled: () => !embed, pandocWarmEnabled: () => false }));
vi.mock('../../pandoc/downloadService', () => ({
  // The menu has no latex row here: the router must not depend on it.
  menuFormats: () => [],
  formatByKey: () => undefined,
  withOutputExt: (f: unknown) => f,
  pdfPreviewAvailable: () => true,
  texSourceViewAvailable: () => embed,
}));
vi.mock('./TexSourcePane', () => ({
  default: (props: { path: string | null }) => {
    paneProps.push(props);
    return <div data-testid="tex-source-pane" />;
  },
}));
vi.mock('./PdfPreviewPane', () => ({ default: () => <div data-testid="pdf-pane" /> }));
vi.mock('./ReactPreview', () => ({ default: () => <div data-testid="react-preview" /> }));
vi.mock('./Preview', () => ({ default: () => <div data-testid="full-dom-preview" /> }));

import PreviewRouter from './PreviewRouter';

type RouterProps = React.ComponentProps<typeof PreviewRouter>;

const props = (): RouterProps => ({
  content: '---\nformat: latex\n---\n\nHello.\n',
  currentFile: { path: 'doc.qmd', name: 'doc.qmd' } as unknown as RouterProps['currentFile'],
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

describe('PreviewRouter, a format: latex document', () => {
  beforeEach(() => {
    resolveOptions.length = 0;
    paneProps.length = 0;
  });

  it('in the embed asks with the native capability and mounts the source pane for latex', async () => {
    embed = true;
    render(<PreviewRouter {...props()} />);
    await waitFor(() => expect(screen.getByTestId('tex-source-pane')).toBeTruthy());
    expect(resolveOptions.at(-1)).toMatchObject({ nativeRender: true });
    expect(paneProps.at(-1)).toMatchObject({ path: 'doc.qmd' });
    expect(screen.queryByTestId('pdf-pane')).toBeNull();
  });

  it('in the browser-only host never sets the capability and mounts the neither pane', async () => {
    embed = false;
    render(<PreviewRouter {...props()} />);
    await waitFor(() => expect(screen.getByTestId('neither-pane')).toBeTruthy());
    expect(resolveOptions.every((o) => !o?.nativeRender)).toBe(true);
    expect(screen.queryByTestId('tex-source-pane')).toBeNull();
  });
});
