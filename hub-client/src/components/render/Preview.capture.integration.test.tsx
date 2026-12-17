/**
 * Capture-consumption test for the default `format: html` Preview (bd-uy4uygha).
 *
 * The sibling `ReactPreview.capture.integration.test.tsx` covers the q2-preview
 * (AST) renderer. hub-client's *default* renderer for a plain document (and
 * every website page) is `Preview`, which renders `format: html` via
 * `renderToHtml`. This test pins that `Preview` fetches the active document's
 * capture (`getBinaryDocById`) and threads its bytes into the render call as
 * `captureGzJson`, so a document executed by a connected `q2 provide-hub` shows
 * its output. The actual splicing is covered by `captureSpliceHtml.wasm.test.ts`.
 *
 * @vitest-environment jsdom
 */

import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, waitFor } from '@testing-library/react';
import React from 'react';
import type MorphIframe from '@quarto/preview-renderer/iframe/MorphIframe';
import type { MorphIframeHandle } from '@quarto/preview-renderer/iframe/MorphIframe';

const CAPTURE_BYTES = new Uint8Array([9, 8, 7, 6]);

const { renderToHtml, getBinaryDocById } = vi.hoisted(() => ({
  renderToHtml: vi.fn(async () => ({
    success: true,
    html: '<div></div>',
    diagnostics: [],
    warnings: [],
    pass1_failures: [],
  })),
  getBinaryDocById: vi.fn(async () => ({
    content: new Uint8Array([9, 8, 7, 6]),
    mimeType: 'application/x-engine-capture+gzip',
  })),
}));

vi.mock('@quarto/preview-runtime', () => ({
  renderToHtml,
  getBinaryDocById,
  isWasmReady: () => true,
  setScrollSyncEnabled: vi.fn(),
  getFileContent: vi.fn(() => null),
  getBinaryFileContent: vi.fn(() => null),
}));

vi.mock('../../hooks/usePreference', () => ({ usePreference: () => [false, vi.fn()] }));
vi.mock('../../hooks/useScrollSync', () => ({
  useScrollSync: () => ({ handlePreviewScroll: vi.fn(), handlePreviewClick: vi.fn() }),
}));
vi.mock('../../hooks/useSelectionSync', () => ({
  useSelectionSync: () => ({ handlePreviewSelection: vi.fn() }),
}));
const capturedMorphProps = vi.hoisted(
  () => [] as React.ComponentPropsWithoutRef<typeof MorphIframe>[],
);
vi.mock('@quarto/preview-renderer/iframe/MorphIframe', () => ({
  default: React.forwardRef<
    MorphIframeHandle,
    React.ComponentPropsWithoutRef<typeof MorphIframe>
  >((props, _ref) => {
    capturedMorphProps.push(props);
    return <div data-testid="morph-iframe" />;
  }),
}));
vi.mock('@quarto/preview-renderer/overlays/PreviewErrorOverlay', () => ({
  PreviewErrorOverlay: () => null,
}));
vi.mock('@quarto/preview-renderer/overlays/PreviewStaticInfoViews', () => ({
  ErrorView: () => null,
}));

import Preview from './Preview';
import type { CaptureRef } from '@quarto/preview-runtime';

function baseProps(captures?: Record<string, CaptureRef>) {
  return {
    content: '---\nformat: html\nengine: knitr\n---\n\n```{r}\n1 + 1\n```\n',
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
    captures,
  };
}

describe('Preview capture consumption (bd-uy4uygha)', () => {
  beforeEach(() => {
    renderToHtml.mockClear();
    getBinaryDocById.mockClear();
    capturedMorphProps.length = 0;
  });

  it('fetches the active doc capture and threads its bytes into the html render call', async () => {
    const captures: Record<string, CaptureRef> = {
      'doc.qmd': { captureDocId: 'cap-1', state: 'idle' },
    };

    render(<Preview {...baseProps(captures)} />);

    await waitFor(() => expect(getBinaryDocById).toHaveBeenCalledWith('cap-1'));

    await waitFor(() => {
      const withCapture = renderToHtml.mock.calls.find(
        (c) => c[0]?.captureGzJson !== undefined,
      );
      expect(withCapture, 'a render call must carry the capture bytes').toBeTruthy();
      expect(withCapture![0].captureGzJson).toEqual(CAPTURE_BYTES);
    });
  });

  it('threads a record-typed payload (EXR-14) into the html render call the same way', async () => {
    // The wire shape is decided in Rust from the decompressed JSON, so the TS layer must
    // pass an engine record's bytes through untouched, whatever the stored MIME type says.
    const RECORD_BYTES = new Uint8Array([1, 2, 3, 4, 5]);
    getBinaryDocById.mockResolvedValueOnce({
      content: RECORD_BYTES,
      mimeType: 'application/x-engine-record+gzip',
    });
    const captures: Record<string, CaptureRef> = {
      'doc.qmd': { captureDocId: 'rec-1', state: 'idle' },
    };

    render(<Preview {...baseProps(captures)} />);

    await waitFor(() => expect(getBinaryDocById).toHaveBeenCalledWith('rec-1'));
    await waitFor(() => {
      const withPayload = renderToHtml.mock.calls.find((c) => c[0]?.captureGzJson !== undefined);
      expect(withPayload, 'a render call must carry the record bytes').toBeTruthy();
      expect(withPayload![0].captureGzJson).toEqual(RECORD_BYTES);
    });
  });

  it('passes no capture bytes when the active doc has no capture entry', async () => {
    render(<Preview {...baseProps(undefined)} />);

    await waitFor(() => expect(renderToHtml).toHaveBeenCalled());
    expect(getBinaryDocById).not.toHaveBeenCalled();
    for (const call of renderToHtml.mock.calls) {
      expect(call[0].captureGzJson).toBeUndefined();
    }
  });

  it('tells the iframe whether unresolved links can open the create dialog', async () => {
    const { onOpenNewFileDialog: _onOpenNewFileDialog, ...withoutCreate } = baseProps(undefined);
    const { unmount } = render(<Preview {...withoutCreate} />);
    await waitFor(() => expect(capturedMorphProps.length).toBeGreaterThan(0));
    expect(capturedMorphProps.at(-1)?.allowCreateDocument).toBe(false);
    expect(() => capturedMorphProps.at(-1)!.onNavigateToDocument('missing.qmd', null)).not.toThrow();
    unmount();

    const onOpenNewFileDialog = vi.fn();
    render(<Preview {...baseProps(undefined)} onOpenNewFileDialog={onOpenNewFileDialog} />);
    await waitFor(() => expect(capturedMorphProps.at(-1)?.allowCreateDocument).toBe(true));
    capturedMorphProps.at(-1)!.onNavigateToDocument('missing.qmd', null);
    expect(onOpenNewFileDialog).toHaveBeenCalledWith('missing.qmd');
  });
});
