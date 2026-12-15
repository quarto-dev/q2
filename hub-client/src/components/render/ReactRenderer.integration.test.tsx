/**
 * Integration tests for `ReactRenderer`.
 *
 * Two concerns share this file because both depend on the same set of
 * module mocks (Q2DebugIframe / Q2PreviewIframe + tsxTranspiler + slide
 * renderers):
 *
 *  1. Render-components lookup (the chain that broke during the
 *     bugfix-react-components-not-loading investigation): AST meta
 *     extraction → resolveComponentPath → fileContents lookup →
 *     transpileTSX → customComponentsCode prop captured on the iframe
 *     wrapper. Plan 2A item 13 extended this gate to cover q2-preview
 *     alongside q2-debug.
 *
 *  2. Format routing (Plan 2A item 12): the format dispatch is split.
 *     `q2-debug` routes through `Q2DebugIframe`; `q2-preview` routes
 *     through `Q2PreviewIframe`; `q2-slides` routes through neither.
 *     These tests guard against a regression that would silently route
 *     q2-preview through `SlideAst` (which expects slide-shaped AST
 *     and would crash) or through `Q2DebugIframe` (which lacks the
 *     theme-CSS effect).
 *
 * Both iframe wrappers are mocked so we can capture the prop without
 * spinning up real iframes; the routing tests check which mock was
 * invoked to decide which branch was taken.
 *
 * `transpileTSX` is mocked because it would otherwise pull the full
 * TypeScript transpiler graph at module-init time.
 *
 * The slide renderers are mocked so the q2-slides arm is exercised
 * without pulling in `AspectRatioScaler`'s `ResizeObserver` dependency,
 * and so the negative assertion ("not Q2DebugIframe") has a positive
 * sentinel to prove the path was actually taken.
 */

import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render } from '@testing-library/react';
import { useLayoutEffect } from 'react';
import type { ComponentProps, ReactNode } from 'react';
import { ProjectLinkPolicyProvider } from '@quarto/preview-renderer/q2-preview';
import type { Q2PreviewIframe } from '@quarto/preview-renderer/iframe/Q2PreviewIframe';
import type { Q2DebugIframe } from './q2-debug/Q2DebugIframe';
import type { Q2SandboxedPreviewIframe } from './q2-sandboxed-preview/Q2SandboxedPreviewIframe';

const capturedAstIframeProps: ComponentProps<typeof Q2DebugIframe>[] = [];
const capturedPreviewIframeProps: ComponentProps<typeof Q2PreviewIframe>[] = [];
const capturedSandboxedIframeProps: ComponentProps<typeof Q2SandboxedPreviewIframe>[] = [];
const runtime = vi.hoisted(() => ({ kind: 'hub-unauthenticated' }));

vi.mock('../../services/editorRuntime', () => ({
  resolveEditorRuntime: () => ({ kind: runtime.kind }),
}));

vi.mock('./q2-debug/Q2DebugIframe', () => ({
  Q2DebugIframe: (props: ComponentProps<typeof Q2DebugIframe>) => {
    capturedAstIframeProps.push(props);
    return null;
  },
}));

vi.mock('./q2-sandboxed-preview/Q2SandboxedPreviewIframe', () => ({
  Q2SandboxedPreviewIframe: (props: ComponentProps<typeof Q2SandboxedPreviewIframe>) => {
    capturedSandboxedIframeProps.push(props);
    return null;
  },
}));

// Q2PreviewIframe moved to @quarto/preview-renderer/iframe/ in
// bd-hfjj Phase 4. Mock the new location.
vi.mock('@quarto/preview-renderer/iframe/Q2PreviewIframe', () => ({
  Q2PreviewIframe: (props: ComponentProps<typeof Q2PreviewIframe>) => {
    capturedPreviewIframeProps.push(props);
    return null;
  },
}));

// tsxTranspiler moved to @quarto/preview-renderer/utils/ in GH #402
// Phase 1 (shared with the q2-preview SPA). Mock the new location.
vi.mock('@quarto/preview-renderer/utils/tsxTranspiler', () => ({
  transpileTSX: (code: string) => `JS:${code}`,
}));

vi.mock('./ReactAstSlideRenderer', () => ({
  SlideAst: () => <div data-testid="slide-sentinel" />,
}));

// Imported after vi.mock so the mocks are in place.
import ReactRenderer from './ReactRenderer';

beforeEach(() => {
  runtime.kind = 'hub-unauthenticated';
});

function astWithRenderComponents(paths: string[]): string {
  return JSON.stringify({
    'pandoc-api-version': [1, 23, 0],
    meta: {
      'render-components': {
        t: 'MetaList',
        c: paths.map((p) => ({
          t: 'MetaInlines',
          c: [{ t: 'Str', c: p }],
        })),
      },
    },
    blocks: [],
  });
}

function lastCapturedCode(): Record<string, string> | undefined {
  return capturedAstIframeProps.at(-1)?.customComponentsCode;
}

function lastCapturedPreviewCode(): Record<string, string> | undefined {
  return capturedPreviewIframeProps.at(-1)?.customComponentsCode;
}

function SendPreviewMessageOnCommit({ send, children }: { send: boolean; children: ReactNode }) {
  useLayoutEffect(() => {
    if (!send) return;
    const props = capturedPreviewIframeProps.at(-1);
    props?.setAst({ source: 'iframe' });
    props?.onNavigateToDocument('next.qmd', 'target');
  });
  return children;
}

const EMPTY_AST = JSON.stringify({
  'pandoc-api-version': [1, 23, 1],
  meta: {},
  blocks: [],
});

function mountForRouting(format: string) {
  return render(
    <ReactRenderer
      astJson={EMPTY_AST}
      currentFilePath="/project/index.qmd"
      files={[]}
      fileContents={new Map()}
      onNavigateToDocument={() => {}}
      setAst={() => {}}
      format={format}
    />,
  );
}

describe('ReactRenderer (q2-debug render-components lookup)', () => {
  beforeEach(() => {
    capturedAstIframeProps.length = 0;
  });

  it('passes a transpiled component for an absolute project-root path', () => {
    const fileContents = new Map([
      ['elliot/simple.tsx', 'export const Para = () => null;'],
    ]);

    render(
      <ReactRenderer
        astJson={astWithRenderComponents(['/elliot/simple.tsx'])}
        currentFilePath="elliot/index.qmd"
        files={[]}
        fileContents={fileContents}
        onNavigateToDocument={() => {}}
        setAst={() => {}}
        format="q2-debug"
      />,
    );

    expect(lastCapturedCode()).toEqual({
      '/elliot/simple.tsx': 'JS:export const Para = () => null;',
    });
  });

  it('resolves a bare filename against the current document directory', () => {
    // Regression for Bug 4: render-components: html.tsx in a nested document
    // should map to gordon/tldraw-shortcode/html.tsx.
    const fileContents = new Map([
      ['gordon/tldraw-shortcode/html.tsx', 'export const Header = () => null;'],
    ]);

    render(
      <ReactRenderer
        astJson={astWithRenderComponents(['html.tsx'])}
        currentFilePath="gordon/tldraw-shortcode/example.qmd"
        files={[]}
        fileContents={fileContents}
        onNavigateToDocument={() => {}}
        setAst={() => {}}
        format="q2-debug"
      />,
    );

    expect(lastCapturedCode()).toEqual({
      'html.tsx': 'JS:export const Header = () => null;',
    });
  });

  it('omits unresolvable paths and warns', () => {
    const warnSpy = vi.spyOn(console, 'warn').mockImplementation(() => {});

    render(
      <ReactRenderer
        astJson={astWithRenderComponents(['/elliot/missing.tsx'])}
        currentFilePath="elliot/index.qmd"
        files={[]}
        fileContents={new Map()}
        onNavigateToDocument={() => {}}
        setAst={() => {}}
        format="q2-debug"
      />,
    );

    expect(lastCapturedCode()).toEqual({});
    expect(warnSpy).toHaveBeenCalledWith(
      expect.stringContaining('Component file not found: /elliot/missing.tsx'),
    );
    warnSpy.mockRestore();
  });
});

describe('ReactRenderer (q2-sandboxed-preview render-components lookup)', () => {
  beforeEach(() => {
    capturedSandboxedIframeProps.length = 0;
  });

  it('passes transpiled components to the sandboxed iframe (Phase 4 of the sandboxed-preview port)', () => {
    const fileContents = new Map([
      ['elliot/simple.tsx', 'export const Para = () => null;'],
    ]);

    render(
      <ReactRenderer
        astJson={astWithRenderComponents(['/elliot/simple.tsx'])}
        currentFilePath="elliot/index.qmd"
        files={[]}
        fileContents={fileContents}
        onNavigateToDocument={() => {}}
        setAst={() => {}}
        format="q2-sandboxed-preview"
      />,
    );

    expect(capturedSandboxedIframeProps.at(-1)?.customComponentsCode).toEqual({
      '/elliot/simple.tsx': 'JS:export const Para = () => null;',
    });
  });
});

describe('ReactRenderer format routing', () => {
  beforeEach(() => {
    capturedAstIframeProps.length = 0;
    capturedPreviewIframeProps.length = 0;
    capturedSandboxedIframeProps.length = 0;
  });

  it('routes q2-sandboxed-preview through Q2SandboxedPreviewIframe only', () => {
    mountForRouting('q2-sandboxed-preview');
    expect(capturedSandboxedIframeProps.length).toBeGreaterThan(0);
    expect(capturedSandboxedIframeProps.at(-1)?.allowCreateDocument).toBe(true);
    expect(capturedPreviewIframeProps.length).toBe(0);
    expect(capturedAstIframeProps.length).toBe(0);
  });

  it('forwards both project link creation policies to the sandboxed iframe', () => {
    const renderer = (allowCreateDocument: boolean) => (
      <ProjectLinkPolicyProvider
        value={{
          currentFilePath: '/project/index.qmd',
          projectFilePaths: ['index.qmd', 'about.qmd'],
          allowCreateDocument,
        }}
      >
        <ReactRenderer
          astJson={EMPTY_AST}
          currentFilePath="/project/index.qmd"
          files={[]}
          fileContents={new Map()}
          onNavigateToDocument={() => {}}
          setAst={() => {}}
          format="q2-sandboxed-preview"
        />
      </ProjectLinkPolicyProvider>
    );
    const { rerender } = render(renderer(false));
    expect(capturedSandboxedIframeProps.at(-1)?.allowCreateDocument).toBe(false);
    expect(capturedSandboxedIframeProps.at(-1)?.projectFilePaths).toEqual(['index.qmd', 'about.qmd']);

    rerender(renderer(true));
    expect(capturedSandboxedIframeProps.at(-1)?.allowCreateDocument).toBe(true);
  });

  it('routes q2-preview through Q2PreviewIframe (Plan 2A item 12)', () => {
    mountForRouting('q2-preview');
    expect(capturedPreviewIframeProps.length).toBeGreaterThan(0);
    // q2-preview must NOT also hit the q2-debug iframe.
    expect(capturedAstIframeProps.length).toBe(0);
  });

  it('routes q2-debug through Q2DebugIframe (regression baseline)', () => {
    mountForRouting('q2-debug');
    expect(capturedAstIframeProps.length).toBeGreaterThan(0);
    expect(capturedPreviewIframeProps.length).toBe(0);
  });

  it('routes revealjs through Q2PreviewIframe, not the hand-rolled deck (bd-vwp4y5ku)', () => {
    // Convergence: `format: revealjs` must render through the shared
    // q2-preview iframe (which applies the document's compiled reveal
    // theme via the `<style data-q2-theme>` transport, exactly as
    // `q2 preview` does) instead of the legacy hand-rolled
    // `RevealjsSlideAst` deck (which hardcodes reveal's stock
    // `white.css` — uppercase headings, centered content).
    const { queryByTestId } = mountForRouting('revealjs');
    expect(capturedPreviewIframeProps.length).toBeGreaterThan(0);
    // Not through the generic slide path (the retired hand-rolled reveal
    // deck is gone; revealjs no longer falls back to SlideAst either)...
    expect(queryByTestId('slide-sentinel')).toBeNull();
    // ...and never through the q2-debug iframe.
    expect(capturedAstIframeProps.length).toBe(0);
  });

  it('forwards cursor→slide sync props to Q2PreviewIframe for revealjs (bd-mwbsdmel)', () => {
    // The iframe path must receive the editor's controlled slide index
    // and slide-change callback so cursor→slide navigation survives the
    // move off the hand-rolled deck.
    const onSlideChange = () => {};
    render(
      <ReactRenderer
        astJson={EMPTY_AST}
        currentFilePath="/project/index.qmd"
        files={[]}
        fileContents={new Map()}
        onNavigateToDocument={() => {}}
        setAst={() => {}}
        format="revealjs"
        currentSlideIndex={3}
        onSlideChange={onSlideChange}
      />,
    );
    const props = capturedPreviewIframeProps.at(-1);
    expect(props?.currentSlideIndex).toBe(3);
    expect(props?.onSlideChange).toBe(onSlideChange);
  });

  it('forwards the richText flag to Q2PreviewIframe (bd-j1nto6eq)', () => {
    // hub-client's rich-text preference must reach the iframe so editable
    // paragraphs/headings render the tiptap editor instead of the textarea.
    render(
      <ReactRenderer
        astJson={EMPTY_AST}
        currentFilePath="/project/index.qmd"
        files={[]}
        fileContents={new Map()}
        onNavigateToDocument={() => {}}
        setAst={() => {}}
        format="q2-preview"
        richText={true}
      />,
    );
    expect(capturedPreviewIframeProps.at(-1)?.richText).toBe(true);
  });

  it('forwards editingDisabled to Q2PreviewIframe (bd-ew0vak6b)', () => {
    // The bottom-bar Edit pill (via the previewEditing preference) reaches
    // the iframe as `editingDisabled`; the renderer already honours it
    // (bd-ov4gqk3m). Both values must pass through, and a rerender with the
    // other value must reach the iframe too (the live toggle case).
    const common = {
      astJson: EMPTY_AST,
      currentFilePath: '/project/index.qmd',
      files: [],
      fileContents: new Map<string, string>(),
      onNavigateToDocument: () => {},
      setAst: () => {},
      format: 'q2-preview',
    };
    const { rerender } = render(<ReactRenderer {...common} editingDisabled={true} />);
    expect(capturedPreviewIframeProps.at(-1)?.editingDisabled).toBe(true);

    rerender(<ReactRenderer {...common} editingDisabled={false} />);
    expect(capturedPreviewIframeProps.at(-1)?.editingDisabled).toBe(false);
  });

  it('does not route q2-slides through any AST iframe', () => {
    const { queryByTestId } = mountForRouting('q2-slides');
    expect(capturedAstIframeProps.length).toBe(0);
    expect(capturedPreviewIframeProps.length).toBe(0);
    // Positive sentinel: the slide path was actually taken.
    expect(queryByTestId('slide-sentinel')).not.toBeNull();
  });
});

describe('ReactRenderer iframe message callbacks', () => {
  beforeEach(() => {
    capturedPreviewIframeProps.length = 0;
  });

  it('uses the latest callbacks for messages after commit and before passive effects', () => {
    const firstSetAst = vi.fn<(ast: unknown) => void>();
    const latestSetAst = vi.fn<(ast: unknown) => void>();
    const firstNavigate = vi.fn<(targetPath: string, anchor: string | null) => void>();
    const latestNavigate = vi.fn<(targetPath: string, anchor: string | null) => void>();
    const renderer = (
      setAst: (ast: unknown) => void,
      onNavigateToDocument: (targetPath: string, anchor: string | null) => void,
    ) => (
      <ReactRenderer
        astJson={EMPTY_AST}
        currentFilePath="/project/index.qmd"
        files={[]}
        fileContents={new Map()}
        onNavigateToDocument={onNavigateToDocument}
        setAst={setAst}
        format="q2-preview"
      />
    );
    const { rerender } = render(
      <SendPreviewMessageOnCommit send={false}>
        {renderer(firstSetAst, firstNavigate)}
      </SendPreviewMessageOnCommit>,
    );

    rerender(
      <SendPreviewMessageOnCommit send={true}>
        {renderer(latestSetAst, latestNavigate)}
      </SendPreviewMessageOnCommit>,
    );
    expect(latestSetAst).toHaveBeenCalledWith({ source: 'iframe' });
    expect(latestNavigate).toHaveBeenCalledWith('next.qmd', 'target');
    expect(firstSetAst).not.toHaveBeenCalled();
    expect(firstNavigate).not.toHaveBeenCalled();
  });
});

describe('ReactRenderer hosted-local format routing', () => {
  beforeEach(() => {
    runtime.kind = 'local-editor';
    capturedAstIframeProps.length = 0;
    capturedPreviewIframeProps.length = 0;
    capturedSandboxedIframeProps.length = 0;
  });

  it.each(['q2-preview', 'revealjs', 'q2-dashboard', 'q2-slides'])(
    'routes %s through Q2SandboxedPreviewIframe only',
    (format) => {
      const { queryByTestId } = mountForRouting(format);
      expect(capturedSandboxedIframeProps.length).toBeGreaterThan(0);
      expect(capturedPreviewIframeProps).toHaveLength(0);
      expect(capturedAstIframeProps).toHaveLength(0);
      expect(queryByTestId('slide-sentinel')).toBeNull();
    },
  );

  it.each(['q2-debug', 'q2-html-render', 'acm-html'])(
    'shows the unsupported-format pane for %s without an active iframe',
    (format) => {
      const { queryByTestId } = mountForRouting(format);
      expect(queryByTestId('unsupported-format-pane')).not.toBeNull();
      expect(capturedSandboxedIframeProps).toHaveLength(0);
      expect(capturedPreviewIframeProps).toHaveLength(0);
      expect(capturedAstIframeProps).toHaveLength(0);
      expect(queryByTestId('slide-sentinel')).toBeNull();
    },
  );
});

describe('ReactRenderer render-components gate (Plan 2A item 13)', () => {
  beforeEach(() => {
    capturedAstIframeProps.length = 0;
    capturedPreviewIframeProps.length = 0;
  });

  it('extracts customComponentsCode for q2-preview format', () => {
    const fileContents = new Map([
      ['elliot/simple.tsx', 'export const Para = () => null;'],
    ]);

    render(
      <ReactRenderer
        astJson={astWithRenderComponents(['/elliot/simple.tsx'])}
        currentFilePath="elliot/index.qmd"
        files={[]}
        fileContents={fileContents}
        onNavigateToDocument={() => {}}
        setAst={() => {}}
        format="q2-preview"
      />,
    );

    // Same transpilation behavior as q2-debug — gate covers both.
    expect(lastCapturedPreviewCode()).toEqual({
      '/elliot/simple.tsx': 'JS:export const Para = () => null;',
    });
  });

  it('preserves component identity across unrelated edits and reloads relevant source changes', () => {
    const astJson = astWithRenderComponents(['/elliot/simple.tsx']);
    const initialContents = new Map([
      ['elliot/simple.tsx', 'export const Para = () => null;'],
      ['elliot/index.qmd', '# Initial'],
    ]);
    const renderer = (contents: Map<string, string>) => (
      <ReactRenderer
        astJson={astJson}
        currentFilePath="elliot/index.qmd"
        files={[]}
        fileContents={contents}
        onNavigateToDocument={() => {}}
        setAst={() => {}}
        format="q2-preview"
      />
    );
    const { rerender } = render(renderer(initialContents));
    const initialCode = lastCapturedPreviewCode();

    const unrelatedEdit = new Map(initialContents);
    unrelatedEdit.set('elliot/index.qmd', '# Edited');
    rerender(renderer(unrelatedEdit));
    expect(lastCapturedPreviewCode()).toBe(initialCode);

    const componentEdit = new Map(unrelatedEdit);
    componentEdit.set('elliot/simple.tsx', 'export const Para = () => <p>Updated</p>;');
    rerender(renderer(componentEdit));
    expect(lastCapturedPreviewCode()).not.toBe(initialCode);
    expect(lastCapturedPreviewCode()).toEqual({
      '/elliot/simple.tsx': 'JS:export const Para = () => <p>Updated</p>;',
    });
  });

  it('extracts customComponentsCode for revealjs format', () => {
    // revealjs renders through the same Q2PreviewIframe/dispatcher tree as
    // q2-preview (see ReactRenderer format routing describe block above),
    // so render-components: must apply there too. The gate at the top of
    // customComponentsCode's useMemo previously only allowed
    // 'q2-debug' | 'q2-preview', silently skipping revealjs documents even
    // though revealjs converged onto this same tree (bd-vwp4y5ku) — that
    // convergence just never extended to this particular gate.
    const fileContents = new Map([
      ['elliot/simple.tsx', 'export const Para = () => null;'],
    ]);

    render(
      <ReactRenderer
        astJson={astWithRenderComponents(['/elliot/simple.tsx'])}
        currentFilePath="elliot/index.qmd"
        files={[]}
        fileContents={fileContents}
        onNavigateToDocument={() => {}}
        setAst={() => {}}
        format="revealjs"
      />,
    );

    expect(lastCapturedPreviewCode()).toEqual({
      '/elliot/simple.tsx': 'JS:export const Para = () => null;',
    });
  });

  it('q2-debug behavior unchanged (regression baseline)', () => {
    const fileContents = new Map([
      ['elliot/simple.tsx', 'export const Para = () => null;'],
    ]);

    render(
      <ReactRenderer
        astJson={astWithRenderComponents(['/elliot/simple.tsx'])}
        currentFilePath="elliot/index.qmd"
        files={[]}
        fileContents={fileContents}
        onNavigateToDocument={() => {}}
        setAst={() => {}}
        format="q2-debug"
      />,
    );

    expect(lastCapturedCode()).toEqual({
      '/elliot/simple.tsx': 'JS:export const Para = () => null;',
    });
  });

  it('skips empty `render-components` list entries without crashing', () => {
    // Reproduces the bug observed while typing in the YAML frontmatter:
    //
    //     render-components:
    //       -
    //
    // The parser produces a MetaList with a single empty / null entry
    // (no MetaInlines, no Str). Before the fix, the path extraction
    // emitted `[undefined]`, which then crashed `resolveComponentPath`
    // mid-type with `Cannot read properties of undefined (reading
    // 'startsWith')`. No upstream ErrorBoundary, so the iframe-host
    // page went blank and the user couldn't finish typing.
    //
    // The renderer should tolerate empty entries by skipping them,
    // leaving the customComponentsCode map empty.
    const malformedAst = JSON.stringify({
      'pandoc-api-version': [1, 23, 0],
      meta: {
        'render-components': {
          t: 'MetaList',
          // single empty bullet: the parser commonly produces `null`,
          // sometimes `{t: 'MetaString', c: ''}`, occasionally an
          // empty MetaInlines. All three shapes must not crash.
          c: [null],
        },
      },
      blocks: [],
    });

    expect(() => {
      render(
        <ReactRenderer
          astJson={malformedAst}
          currentFilePath="elliot/index.qmd"
          files={[]}
          fileContents={new Map()}
          onNavigateToDocument={() => {}}
          setAst={() => {}}
          format="q2-preview"
        />,
      );
    }).not.toThrow();
    expect(lastCapturedPreviewCode()).toEqual({});
  });

  it('skips `render-components` entries that resolve to empty strings', () => {
    // Same defensive coverage for the case where the YAML entry parsed
    // as a MetaInlines with no children (or a Str of empty text). The
    // path extraction yields '' which would also crash downstream
    // (well, technically empty string would skip resolveComponentPath
    // but still attempt a `fileContents.get('')` lookup and a noisy
    // console.warn). Treating empty paths as absent keeps the warn
    // surface clean while the user is mid-typing.
    const partiallyTypedAst = JSON.stringify({
      'pandoc-api-version': [1, 23, 0],
      meta: {
        'render-components': {
          t: 'MetaList',
          c: [{ t: 'MetaInlines', c: [] }],
        },
      },
      blocks: [],
    });

    const warnSpy = vi.spyOn(console, 'warn').mockImplementation(() => {});
    expect(() => {
      render(
        <ReactRenderer
          astJson={partiallyTypedAst}
          currentFilePath="elliot/index.qmd"
          files={[]}
          fileContents={new Map()}
          onNavigateToDocument={() => {}}
          setAst={() => {}}
          format="q2-preview"
        />,
      );
    }).not.toThrow();
    expect(lastCapturedPreviewCode()).toEqual({});
    // Empty-string paths should be skipped without warning — they
    // arise from mid-typing the YAML and aren't a user error worth
    // surfacing.
    expect(warnSpy).not.toHaveBeenCalled();
    warnSpy.mockRestore();
  });
});
