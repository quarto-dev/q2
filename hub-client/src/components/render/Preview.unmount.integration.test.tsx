/**
 * `Preview` must not touch React state after it unmounts.
 *
 * The 20ms render debounce and an in-flight render both outlive the component.
 * Once the host environment is gone (vitest tears jsdom down at the end of a
 * file), React's `setState` reads `window.event` and throws
 * `ReferenceError: window is not defined`, which vitest reports as an
 * unhandled error and fails the whole run even though every test passed.
 * That is how `Preview.capture.integration.test.tsx` went red on main
 * (2026-12-11, 2026-12-16). Real timing is too tight to reproduce reliably,
 * so this test holds a render open and removes `window` itself.
 *
 * @vitest-environment jsdom
 */

import { describe, it, expect, vi } from 'vitest';
import { render, waitFor } from '@testing-library/react';
import React from 'react';
import type MorphIframe from '@quarto/preview-renderer/iframe/MorphIframe';
import type { MorphIframeHandle } from '@quarto/preview-renderer/iframe/MorphIframe';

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

describe('Preview late render after unmount', () => {
  it('does not set state once unmounted, even if the render resolves late', async () => {
    // Hold the render open, as a slow WASM render or a loaded CI runner would.
    let finish!: () => void;
    renderToHtml.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = () =>
            resolve({ success: true, html: '<div></div>', diagnostics: [], warnings: [], pass1_failures: [] });
        }),
    );
    const errors: unknown[] = [];
    const onRejection = (e: unknown) => errors.push(e);
    process.on('unhandledRejection', onRejection);

    const { unmount } = render(<Preview {...baseProps(undefined)} />);
    await waitFor(() => expect(renderToHtml).toHaveBeenCalled());
    unmount();

    // Environment teardown removes `window` while the render is still pending.
    const realWindow = globalThis.window;
    // @ts-expect-error deliberately simulating teardown
    delete globalThis.window;
    try {
      finish();
      await new Promise((r) => setTimeout(r, 20));
    } finally {
      globalThis.window = realWindow;
      process.off('unhandledRejection', onRejection);
    }
    expect(errors.map(String)).toEqual([]);
  });
});
