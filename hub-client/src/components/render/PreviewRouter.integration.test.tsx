/**
 * Routing test for `PreviewRouter` (bd-kltzdhle).
 *
 * The router asks the Rust resolver for the document's format
 * (`resolvePandocFormats`, passing the editor buffer, then
 * `classifyPreviewMode`) and mounts either `ReactPreview` (React AST renderer,
 * Q2PreviewIframe) or `Preview` (full-DOM MorphIframe). It also echoes
 * the resolved format up through `onFormatChange`, which `Editor.tsx`
 * uses to enable the Edit / Authors pills and the printable-document
 * affordance. Both halves are pinned here for the three cases the plan
 * cares about:
 *
 *   - a document with no `format:` key (the WASM reports `html`) →
 *     `ReactPreview` with `format='q2-preview'`, `onFormatChange('q2-preview')`;
 *   - `format: q2-html-render` → `Preview`, `onFormatChange(null)`;
 *   - `format: q2-debug` → `ReactPreview` with `format='q2-debug'` (the
 *     pass-through arm, unchanged).
 *
 * Both preview components are mocked to sentinels that capture their
 * props; the resolver (`resolvePandocFormats`) is mocked to return
 * whatever resolved key the normalised detection would have produced.
 *
 * @vitest-environment jsdom
 */

import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import React from 'react';
import type { ResolvePandocFormatsOptions } from '@quarto/preview-runtime';
import type ReactPreview from './ReactPreview';
import type Preview from './Preview';

const capturedReactPreviewProps: React.ComponentProps<typeof ReactPreview>[] = [];
const capturedPreviewProps: React.ComponentProps<typeof Preview>[] = [];
const runtime = vi.hoisted(() => ({ kind: 'hub-unauthenticated' }));

vi.mock('../../services/editorRuntime', () => ({
  resolveEditorRuntime: () => ({ kind: runtime.kind }),
}));

// The resolver result is set per test: the resolved key (`html` for a document and project
// that name none) and the preview pseudo-format Rust maps it to.
let probeFormat = 'html';
let resolverThrows = false;
const PSEUDO: Record<string, string | null> = { html: 'q2-preview', 'q2-debug': 'q2-debug', 'q2-html-render': null };
const resolveCalls: { path: string; options: ResolvePandocFormatsOptions | undefined }[] = [];

vi.mock('@quarto/preview-runtime', () => ({
  resolvePandocFormats: vi.fn((path: string, options?: ResolvePandocFormatsOptions) => {
    resolveCalls.push({ path, options });
    if (resolverThrows) throw new Error('resolver failed');
    return {
      success: true,
      source: 'document',
      key: probeFormat,
      class: 'preview',
      pseudoFormat: PSEUDO[probeFormat] ?? null,
      scope: 'chapter',
      formats: [{ key: probeFormat, class: 'preview' }],
    };
  }),
  isWasmReady: () => true,
  initWasm: vi.fn(async () => {}),
}));

vi.mock('./ReactPreview', () => ({
  default: (props: React.ComponentProps<typeof ReactPreview>) => {
    capturedReactPreviewProps.push(props);
    return <div data-testid="react-preview" />;
  },
}));

vi.mock('./Preview', () => ({
  default: (props: React.ComponentProps<typeof Preview>) => {
    capturedPreviewProps.push(props);
    return <iframe data-testid="full-dom-preview" />;
  },
}));

import PreviewRouter from './PreviewRouter';

function baseProps(content: string, onFormatChange: (f: string | null) => void) {
  return {
    content,
    currentFile: { path: 'doc.qmd', docId: 'doc-1' },
    files: [],
    fileContents: new Map([['doc.qmd', content]]),
    scrollSyncEnabled: false,
    editorRef: { current: null },
    editorReady: true,
    editorHasFocusRef: { current: false },
    onFileChange: () => {},
    onOpenNewFileDialog: () => {},
    onDiagnosticsChange: () => {},
    onContentRewrite: () => {},
    onFormatChange,
    attributionOn: false,
  };
}

describe('PreviewRouter renderer dispatch (bd-kltzdhle)', () => {
  beforeEach(() => {
    runtime.kind = 'hub-unauthenticated';
    capturedReactPreviewProps.length = 0;
    capturedPreviewProps.length = 0;
    resolveCalls.length = 0;
    resolverThrows = false;
  });

  it('mounts ReactPreview as q2-preview for a document with no format: key', async () => {
    probeFormat = 'html';
    const onFormatChange = vi.fn();
    render(<PreviewRouter {...baseProps('# Hello\n\nPlain document.\n', onFormatChange)} />);

    await waitFor(() => expect(screen.getByTestId('react-preview')).toBeTruthy());
    expect(capturedPreviewProps).toHaveLength(0);
    expect(capturedReactPreviewProps.at(-1)?.format).toBe('q2-preview');
    expect(onFormatChange).toHaveBeenLastCalledWith('q2-preview');
    // The resolver reads the editor buffer, not the VFS copy.
    expect(resolveCalls.at(-1)).toEqual({ path: 'doc.qmd', options: { contentOverride: '# Hello\n\nPlain document.\n' } });
  });

  it('mounts the full-DOM Preview for format: q2-html-render', async () => {
    probeFormat = 'q2-html-render';
    const onFormatChange = vi.fn();
    render(
      <PreviewRouter
        {...baseProps('---\nformat: q2-html-render\n---\n\nOpt-out.\n', onFormatChange)}
      />,
    );

    await waitFor(() => expect(screen.getByTestId('full-dom-preview')).toBeTruthy());
    expect(capturedReactPreviewProps).toHaveLength(0);
    expect(onFormatChange).toHaveBeenLastCalledWith(null);
  });

  it('focuses the main landmark instead of the skip link on fullscreen entry', async () => {
    probeFormat = 'q2-html-render';
    let focusPreview: (() => boolean) | undefined;
    render(
      <PreviewRouter
        {...baseProps('---\nformat: q2-html-render\n---\n\nOpt-out.\n', vi.fn())}
        onRegisterFocus={(focus) => { focusPreview = focus; }}
      />,
    );

    const frame = await screen.findByTestId('full-dom-preview') as HTMLIFrameElement;
    const frameDocument = frame.contentDocument!;
    frameDocument.body.innerHTML = [
      '<a id="quarto-skip-link" href="#quarto-document-content">Skip to main content</a>',
      '<main id="quarto-document-content" tabindex="-1">Content</main>',
    ].join('');
    const skipLink = frameDocument.querySelector<HTMLElement>('#quarto-skip-link')!;
    const main = frameDocument.querySelector<HTMLElement>('#quarto-document-content')!;
    // jsdom has no layout boxes; the old focus path ignored elements without one.
    vi.spyOn(skipLink, 'getClientRects').mockReturnValue({ length: 1 } as DOMRectList);

    focusPreview!();

    expect(frameDocument.activeElement).toBe(main);
    expect(frameDocument.activeElement).not.toBe(skipLink);
  });

  it('passes q2-debug through to ReactPreview unchanged', async () => {
    probeFormat = 'q2-debug';
    const onFormatChange = vi.fn();
    render(
      <PreviewRouter {...baseProps('---\nformat: q2-debug\n---\n\nDebug.\n', onFormatChange)} />,
    );

    await waitFor(() => expect(screen.getByTestId('react-preview')).toBeTruthy());
    expect(capturedReactPreviewProps.at(-1)?.format).toBe('q2-debug');
    expect(onFormatChange).toHaveBeenLastCalledWith('q2-debug');
  });

  it('allows the create-file capability to be absent in both renderer branches', async () => {
    for (const format of ['html', 'q2-html-render']) {
      probeFormat = format;
      render(
        <PreviewRouter
          {...baseProps('links\n', vi.fn())}
          onOpenNewFileDialog={undefined}
        />,
      );

      const captured = format === 'html' ? capturedReactPreviewProps : capturedPreviewProps;
      await waitFor(() => expect(captured.length).toBeGreaterThan(0));
      expect(captured.at(-1)?.onOpenNewFileDialog).toBeUndefined();
    }
  });
});

describe('PreviewRouter hosted-local renderer dispatch', () => {
  beforeEach(() => {
    runtime.kind = 'local-editor';
    capturedReactPreviewProps.length = 0;
    capturedPreviewProps.length = 0;
    resolveCalls.length = 0;
    resolverThrows = false;
  });

  it('keeps the default HTML document on the React sandbox path', async () => {
    probeFormat = 'html';
    render(<PreviewRouter {...baseProps('# Hello\n', vi.fn())} />);

    await waitFor(() => expect(screen.getByTestId('react-preview')).toBeTruthy());
    expect(capturedReactPreviewProps.at(-1)?.format).toBe('q2-preview');
    expect(capturedPreviewProps).toHaveLength(0);
  });

  it('shows the unsupported-format pane instead of MorphIframe for q2-html-render', async () => {
    probeFormat = 'q2-html-render';
    render(<PreviewRouter {...baseProps('---\nformat: q2-html-render\n---\n', vi.fn())} />);

    await waitFor(() => expect(screen.getByTestId('unsupported-format-pane')).toBeTruthy());
    expect(capturedReactPreviewProps).toHaveLength(0);
    expect(capturedPreviewProps).toHaveLength(0);
  });

  it('never falls back to MorphIframe when local format resolution throws', async () => {
    probeFormat = 'html';
    resolverThrows = true;
    const error = vi.spyOn(console, 'error').mockImplementation(() => {});
    render(<PreviewRouter {...baseProps('# Hello\n', vi.fn())} />);

    await waitFor(() => expect(screen.getByTestId('unsupported-format-pane')).toBeTruthy());
    expect(capturedReactPreviewProps).toHaveLength(0);
    expect(capturedPreviewProps).toHaveLength(0);
    error.mockRestore();
  });
});
