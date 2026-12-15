/**
 * Re-render-trigger test for `ReactPreview` (bd-4jjckvwt).
 *
 * The AST/slides preview path must re-render the ACTIVE document when a
 * *sibling* file changes — most importantly `_brand.yml`, whose edits
 * (arriving via Automerge sync) must recompile the deck's theme CSS
 * without a page reload. The non-React `Preview.tsx` (HTML path) already
 * does this by depending on the `fileContents` Map, whose identity
 * changes on every Automerge edit (App.tsx). This test locks the same
 * contract for `ReactPreview`.
 *
 * Mechanism: a sibling edit produces a fresh `fileContents` Map with the
 * SAME active-document `content`. If the re-render effect depends on
 * `fileContents`, changing only the Map identity must re-invoke the WASM
 * render (`renderPageInProjectWithAttribution` with the preview-format
 * substitution requested — the entry every preview-pipeline format uses,
 * revealjs included, since bd-kltzdhle). Before the fix the effect omitted
 * `fileContents`, so the second render never fired — the regression this
 * test guards.
 *
 * @vitest-environment jsdom
 */

import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, waitFor } from '@testing-library/react';
import React from 'react';
import { ProjectLinkPolicyContext } from '@quarto/preview-renderer/q2-preview';
import type { ProjectLinkPolicy } from '@quarto/preview-renderer/q2-preview';
import type ReactRenderer from './ReactRenderer';

type CapturedRendererProps = React.ComponentProps<typeof ReactRenderer> & {
  projectLinkPolicy: ProjectLinkPolicy;
};

// --- WASM renderer: spies. `vi.hoisted` so the (hoisted) `vi.mock`
//     factory below can reference them. `renderPageForPreview` is the
//     q2-preview SPA's entry point and must NOT be called from hub-client
//     (it hard-codes the native-preview render host). ---
const { renderPageInProjectWithAttribution, renderPageForPreview } = vi.hoisted(() => ({
  renderPageForPreview: vi.fn(),
  renderPageInProjectWithAttribution: vi.fn(async () => ({
    success: true,
    ast_json: '{"pandoc-api-version":[1,23,1],"meta":{},"blocks":[]}',
    untransformed_ast_json: '{"pandoc-api-version":[1,23,1],"meta":{},"blocks":[]}',
    theme_fingerprint: 'fp-1',
    diagnostics: [],
    warnings: [],
  })),
}));

vi.mock('@quarto/preview-runtime', () => ({
  renderPageForPreview,
  renderPageInProjectWithAttribution,
  parseQmdToAstWithAttribution: vi.fn(async () => ({ success: true, ast: '{}', diagnostics: [] })),
  isWasmReady: () => true,
  incrementalWriteQmd: vi.fn(),
  applyNodeEdit: vi.fn(),
  parseQmdContentSync: vi.fn(() => ({ success: true, ast: '{}' })),
  getAuthorId: () => 'author-1',
  regenerateNestedBuffers: vi.fn(() => ({})),
  // revealjs takes doRender's isSlidesPreview branch regardless, but the
  // dispatch still calls this helper, so return the real-ish mapping.
  pipelineKindForFormat: (f: string) => (f === 'q2-preview' ? 'preview' : undefined),
}));

// Hooks: keep them inert so the test isolates the render-trigger effect.
// `attribution.current` is what the hook returns; the replay test below sets it.
const attribution = vi.hoisted(() => ({
  current: { payload: null as string | null, generating: false, pending: false },
}));
vi.mock('../../hooks/useAttribution', () => ({
  useAttribution: () => attribution.current,
}));
vi.mock('../../hooks/usePreference', () => ({
  usePreference: () => [false, vi.fn()],
}));

// Don't mount the real iframe renderer — this test is about the render
// trigger, not the downstream display.
const capturedRendererProps = vi.hoisted(() => [] as CapturedRendererProps[]);
vi.mock('./ReactRenderer', () => ({
  default: function MockReactRenderer(props: React.ComponentProps<typeof ReactRenderer>) {
    const projectLinkPolicy = React.useContext(ProjectLinkPolicyContext);
    capturedRendererProps.push({ ...props, projectLinkPolicy });
    return <div data-testid="react-renderer" />;
  },
}));

import ReactPreview from './ReactPreview';

function baseProps(fileContents: Map<string, string>) {
  return {
    content: '---\nformat: revealjs\n---\n\n## A slide\n',
    currentFile: { path: 'slides.qmd', docId: 'doc-1' },
    files: [],
    fileContents,
    scrollSyncEnabled: false,
    editorRef: { current: null },
    editorReady: true,
    editorHasFocusRef: { current: false },
    onFileChange: () => {},
    onOpenNewFileDialog: () => {},
    onDiagnosticsChange: () => {},
    onContentRewrite: () => {},
    format: 'revealjs',
    attributionOn: false,
  };
}

describe('ReactPreview re-render on sibling change (bd-4jjckvwt)', () => {
  beforeEach(() => {
    renderPageInProjectWithAttribution.mockClear();
    renderPageForPreview.mockClear();
    capturedRendererProps.length = 0;
    attribution.current = { payload: null, generating: false, pending: false };
  });

  it('re-renders the active deck when a sibling file (e.g. _brand.yml) changes', async () => {
    // Initial fileContents: active doc + a sibling _brand.yml.
    const props = baseProps(
      new Map([
        ['slides.qmd', '---\nformat: revealjs\n---\n\n## A slide\n'],
        ['_brand.yml', 'color:\n  primary: "#ff0000"\n'],
      ]),
    );

    const { rerender } = render(<ReactPreview {...props} />);

    // Mount render fires once — through the hub-client entry point with
    // the preview-format substitution requested (5th arg), never through
    // the SPA-only `renderPageForPreview` (bd-kltzdhle, D3).
    await waitFor(() => expect(renderPageInProjectWithAttribution).toHaveBeenCalledTimes(1));
    expect(renderPageInProjectWithAttribution.mock.calls[0][4]).toBe(true);
    expect(renderPageForPreview).not.toHaveBeenCalled();

    // A sibling edit: `_brand.yml` changed → App.tsx mints a NEW Map
    // identity. The active document's `content` is unchanged; only the
    // Map identity differs.
    const afterBrandEdit = new Map([
      ['slides.qmd', props.content],
      ['_brand.yml', 'color:\n  primary: "#00ff00"\n'],
    ]);

    rerender(<ReactPreview {...props} fileContents={afterBrandEdit} />);

    // The deck must re-render (→ recompile theme CSS with the new brand).
    // Pre-fix the effect omitted `fileContents`, so this never fired.
    await waitFor(() => expect(renderPageInProjectWithAttribution).toHaveBeenCalledTimes(2));
  });

  // Replay with the authors overlay on (bd-bay844no): a step must not be
  // drawn before its own attribution is ready, or it shows the runs of the
  // step before it.
  it('holds the render of a replay step until its attribution is ready', async () => {
    const fileContents = new Map<string, string>();
    const props = baseProps(fileContents);
    attribution.current = { payload: '{"step":1}', generating: false, pending: false };
    const { rerender } = render(<ReactPreview {...props} attributionOn />);
    await waitFor(() => expect(renderPageInProjectWithAttribution).toHaveBeenCalledTimes(1));

    // Next step: new text, attribution still being built.
    const nextContent = props.content + '\nmore\n';
    attribution.current = { payload: null, generating: true, pending: true };
    rerender(<ReactPreview {...props} attributionOn content={nextContent} />);
    await new Promise(resolve => setTimeout(resolve, 20));
    expect(renderPageInProjectWithAttribution).toHaveBeenCalledTimes(1);

    // Attribution arrives: one render, with this step's payload.
    attribution.current = { payload: '{"step":2}', generating: false, pending: false };
    rerender(<ReactPreview {...props} attributionOn content={nextContent} />);
    await waitFor(() => expect(renderPageInProjectWithAttribution).toHaveBeenCalledTimes(2));
    expect(renderPageInProjectWithAttribution.mock.calls[1]).toContain('{"step":2}');
  });

  it('opens the create dialog for unresolved links only when the capability exists', async () => {
    const onOpenNewFileDialog = vi.fn();
    const props = {
      ...baseProps(new Map([['slides.qmd', 'x']])),
      files: [{ path: 'slides.qmd', docId: 'doc-1' }],
    };
    const { unmount } = render(<ReactPreview {...props} onOpenNewFileDialog={onOpenNewFileDialog} />);
    await waitFor(() => expect(capturedRendererProps.length).toBeGreaterThan(0));
    expect(capturedRendererProps.at(-1)?.projectLinkPolicy).toEqual({
      currentFilePath: 'slides.qmd',
      projectFilePaths: ['slides.qmd'],
      allowCreateDocument: true,
    });
    capturedRendererProps.at(-1)!.onNavigateToDocument('missing.qmd', null);
    expect(onOpenNewFileDialog).toHaveBeenCalledWith('missing.qmd');
    unmount();

    const { onOpenNewFileDialog: _onOpenNewFileDialog, ...withoutCreate } = props;
    render(<ReactPreview {...withoutCreate} />);
    await waitFor(() => expect(capturedRendererProps.length).toBeGreaterThan(0));
    expect(capturedRendererProps.at(-1)?.projectLinkPolicy.allowCreateDocument).toBe(false);
    expect(() => capturedRendererProps.at(-1)!.onNavigateToDocument('other.qmd', null)).not.toThrow();
  });
});
