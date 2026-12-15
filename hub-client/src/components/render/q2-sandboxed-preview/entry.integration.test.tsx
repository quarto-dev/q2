import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { waitFor } from '@testing-library/react';
import { act } from '../../../../quarto-hub-sandboxed-preview/node_modules/react';

const capturedPreviewRootProps = vi.hoisted(() => [] as Array<Record<string, unknown>>);

vi.mock('@quarto/preview-renderer/q2-preview/PreviewRoot', () => ({
  PreviewRoot: (props: Record<string, unknown>) => {
    capturedPreviewRootProps.push(props);
    return null;
  },
}));
vi.mock('../../../../quarto-hub-sandboxed-preview/src/registerServiceWorker', () => ({
  init: vi.fn(() => Promise.resolve()),
}));
vi.mock('../../../../quarto-hub-sandboxed-preview/src/parentMessageChannel', () => ({
  parentMessageChannel: { accepts: () => true, post: vi.fn() },
}));
vi.mock('../../../../quarto-hub-sandboxed-preview/src/scrollClickBridge', () => ({
  installScrollClickBridge: vi.fn(),
  scrollDocumentToLine: vi.fn(),
}));
vi.mock('../../../../../resources/js/bootstrap/bootstrap.bundle.min.js?raw', () => ({ default: '' }));
vi.mock('../../../../../resources/js/headroom/headroom.min.js?raw', () => ({ default: '' }));
vi.mock('../../../../../resources/js/quarto-nav/quarto-nav.js?raw', () => ({ default: '' }));
vi.mock('../../../../../resources/js/quarto-toc/quarto-toc.js?raw', () => ({ default: '' }));
vi.mock('katex/dist/katex.min.css', () => ({}));

async function postUpdateAst(allowCreateDocument: boolean) {
  await act(async () => {
    window.dispatchEvent(new MessageEvent('message', {
      source: window.parent,
      origin: 'https://host.example',
      data: {
        type: 'UPDATE_AST',
        payload: {
          astJson: '{"blocks":[]}',
          currentFilePath: 'index.qmd',
          projectFilePaths: ['index.qmd'],
          allowCreateDocument,
        },
      },
    }));
    await Promise.resolve();
  });
}

describe('sandboxed preview project link policy protocol', () => {
  beforeAll(async () => {
    document.body.innerHTML = '<div id="root"></div>';
    await import('../../../../quarto-hub-sandboxed-preview/src/entry');
  });

  beforeEach(() => {
    capturedPreviewRootProps.length = 0;
  });

  it.each([false, true])('delivers allowCreateDocument=%s from UPDATE_AST to PreviewRoot', async (allowCreateDocument) => {
    await postUpdateAst(allowCreateDocument);

    await waitFor(() => expect(capturedPreviewRootProps).toHaveLength(1));
    expect(capturedPreviewRootProps[0].allowCreateDocument).toBe(allowCreateDocument);
    expect(capturedPreviewRootProps[0].projectFilePaths).toEqual(['index.qmd']);
    expect(capturedPreviewRootProps[0].currentFilePath).toBe('index.qmd');
  });
});
