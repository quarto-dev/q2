import { useMemo, useRef, useCallback, useContext, useLayoutEffect, Component } from 'react';
import type { ReactNode, Ref } from 'react';
import type { FileEntry } from '@quarto/preview-renderer/types/project';
import { Q2DebugIframe } from './q2-debug/Q2DebugIframe';
import { Q2PreviewIframe, type Q2PreviewIframeHandle } from '@quarto/preview-renderer/iframe/Q2PreviewIframe';
import { ProjectLinkPolicyContext } from '@quarto/preview-renderer/q2-preview';
import { Q2SandboxedPreviewIframe } from './q2-sandboxed-preview/Q2SandboxedPreviewIframe';
import { SlideAst } from './ReactAstSlideRenderer';
import { transpileTSX } from '@quarto/preview-renderer/utils/tsxTranspiler';
import { resolveComponentPath } from '@quarto/preview-renderer/utils/componentPath';
import { extractRenderComponentPaths } from '@quarto/preview-renderer/utils/renderComponents';
import { resolveEditorRuntime } from '../../services/editorRuntime';
import { UnsupportedFormatView } from './DownloadOnlyViews';

const LOCAL_SANDBOXED_PREVIEW_FORMATS = new Set([
  'html',
  'q2-preview',
  'q2-sandboxed-preview',
  'revealjs',
  'q2-dashboard',
  'q2-slides',
  'q2-emiljs',
]);

// Simple error boundary to catch errors in custom components
class ErrorBoundary extends Component<
  { children: ReactNode },
  { hasError: boolean; error: Error | null }
> {
  constructor(props: { children: ReactNode }) {
    super(props);
    this.state = { hasError: false, error: null };
  }

  static getDerivedStateFromError(error: Error) {
    return { hasError: true, error };
  }

  componentDidCatch(error: Error, errorInfo: React.ErrorInfo) {
    console.error('[ErrorBoundary] Caught error:', error, errorInfo);
  }

  render() {
    if (this.state.hasError) {
      return (
        <div style={{
          padding: '20px',
          backgroundColor: '#fee',
          border: '1px solid #fcc',
          borderRadius: '4px',
          fontFamily: 'monospace',
          fontSize: '14px'
        }}>
          <h3 style={{ margin: '0 0 10px 0', color: '#c00' }}>Error in Component</h3>
          <p style={{ margin: '0 0 10px 0' }}>
            <strong>Message:</strong> {this.state.error?.message}
          </p>
          <details>
            <summary style={{ cursor: 'pointer' }}>Stack trace</summary>
            <pre style={{ fontSize: '12px', overflow: 'auto' }}>
              {this.state.error?.stack}
            </pre>
          </details>
        </div>
      );
    }

    return this.props.children;
  }
}

interface ReactRendererProps {
  // Pandoc AST as JSON string
  astJson: string;
  // Current file path for resolving relative links
  currentFilePath: string;
  // All files in the project (for loading custom components)
  files: FileEntry[];
  // File contents map
  fileContents: Map<string, string>;
  // Callback when user navigates to a different document (with optional anchor)
  onNavigateToDocument: (targetPath: string, anchor: string | null) => void;
  // Callback when AST is modified
  setAst: (newAst: unknown) => void;
  // Optional controlled current slide index
  currentSlideIndex?: number;
  // Callback when slide changes (for manual navigation via arrows/buttons)
  onSlideChange?: (slideIndex: number) => void;
  // Format type: 'q2-slides', 'q2-debug', or 'q2-preview'
  format: string;
  /**
   * Compiled theme CSS fingerprint, three-way (Plan 2A item 11):
   *   - `string`: render produced a theme; iframe should display it.
   *   - `null`: render succeeded with no theme intended.
   *   - `undefined`: render failed or pre-first-render; iframe keeps
   *     last-good styling.
   * Forwarded to `Q2PreviewIframe` only; q2-debug ignores it.
   */
  themeFingerprint?: string | null;
  /**
   * The QMD source text that was used to produce the current render
   * generation. The byte offsets in `astJson` belong to this content
   * snapshot, not to the live editor text (which may have diverged).
   * Forwarded to `Q2PreviewIframe` as `renderedContent` so the iframe
   * can slice source bytes without skew.
   */
  renderedContent?: string;
  /** emil.js deck: bumped when an edit made in the deck is refused, so the deck reverts. */
  emilRevertEpoch?: number;
  /**
   * Pre-pipeline (untransformed) AST JSON shipped in lockstep with
   * `astJson` + `renderedContent` (same compound-state generation).
   * Forwarded to `Q2PreviewIframe` for the structural editability
   * gate (Plan 2a).
   */
  untransformedAstJson?: string | null;
  /**
   * Reactji-authorship demo (2026-05-25 plan): current viewer's
   * attribution key (automerge author id; a bare actor id only for
   * pre-transition history), forwarded only to `Q2PreviewIframe` so user
   * TSX can do `actor === me` checks. `null` is a valid "unknown"
   * value. Sourced from `getAuthorId()` in `ReactPreview`.
   */
  currentActor?: string | null;
  /**
   * Comment-bubble display mode (expand / show / hide), forwarded to
   * `Q2PreviewIframe` only.
   */
  commentsMode?: 'expand' | 'show' | 'hide';
  /**
   * Host render components: name → TSX source of a module whose exports
   * replace preview registry entries (same contract as a document's
   * `render-components:` files, which layer on top). Keep the object's
   * identity stable; a new one reloads the components.
   */
  renderComponents?: Record<string, string>;
  /**
   * P3.2: nesting-cursor mode for nested blocks. Forwarded to
   * `Q2PreviewIframe` only (q2-debug/slides don't support it).
   */
  unlockNestingCursor?: boolean;
  /**
   * bd-j1nto6eq: rich-text (tiptap) block editor. Forwarded to
   * `Q2PreviewIframe` only (q2-debug/slides don't support it), exactly like
   * `unlockNestingCursor`.
   */
  richText?: boolean;
  /**
   * bd-ew0vak6b: read-only mode (the bottom-bar Edit pill off). Forwarded
   * to `Q2PreviewIframe` only, which ships it in `UPDATE_AST`; the renderer
   * already honours it (bd-ov4gqk3m). Absent/false ⇒ editable.
   */
  editingDisabled?: boolean;
  /**
   * P3.2: per-siKey clean QMD buffers for nested blocks, produced by
   * `regenerateNestedBuffers` in `ReactPreview` (gated on
   * `unlockNestingCursor`). Forwarded to `Q2PreviewIframe` only.
   */
  nestedEditBuffers?: Record<string, string>;
  /**
   * Scroll-sync wiring, forwarded to `Q2PreviewIframe` only (the
   * q2-preview format). The other formats (q2-debug, q2-slides,
   * revealjs) don't participate in editor↔preview scroll sync.
   */
  scrollHandleRef?: Ref<Q2PreviewIframeHandle>;
  onPreviewScroll?: () => void;
  /**
   * Preview→editor click sync (click-to-editor-scroll): called with the
   * resolved source line when a click in the preview resolves one via
   * `lineForClickTarget`. Forwarded to `Q2PreviewIframe` as `onClickAtLine`.
   * The second argument, `hostY`, is the clicked block's top edge in
   * host-page coordinates, used to align (not just reveal) the line.
   */
  onPreviewClickAtLine?: (line: number, hostY?: number) => void;
  onAstRendered?: () => void;
}

/**
 * React-based renderer that displays Pandoc AST as React components.
 *
 * Unlike the HTML/iframe-based preview, this renders the AST directly
 * as React elements, providing better integration with React's state
 * management and event handling.
 */
function ReactRenderer({
  astJson,
  currentFilePath,
  fileContents,
  onNavigateToDocument,
  setAst,
  currentSlideIndex,
  onSlideChange,
  format,
  themeFingerprint,
  renderedContent,
  emilRevertEpoch,
  untransformedAstJson,
  currentActor,
  commentsMode,
  renderComponents,
  unlockNestingCursor,
  richText,
  editingDisabled,
  nestedEditBuffers,
  scrollHandleRef,
  onPreviewScroll,
  onPreviewClickAtLine,
  onAstRendered,
}: ReactRendererProps) {
  // Stable wrappers for Q2PreviewIframe props that are useEffect dependencies.
  //
  // Q2PreviewIframe's message listener re-registers when either setAst or
  // onNavigateToDocument changes identity.  setAst changes on every content
  // update (handleSetAst closes over `content`); onNavigateToDocument changes
  // when the files list syncs from Automerge.  A listener swap that races with
  // the iframe's SET_AST postMessage silently drops the message.
  //
  // Using refs keeps the listener registered exactly once from mount to unmount,
  // while still dispatching to the latest callback on each invocation.
  const setAstRef = useRef(setAst);
  const onNavigateRef = useRef(onNavigateToDocument);
  // Layout synchronization closes the post-commit window before passive effects run.
  useLayoutEffect(() => {
    setAstRef.current = setAst;
    onNavigateRef.current = onNavigateToDocument;
  }, [setAst, onNavigateToDocument]);
  const stableSetAst = useCallback((ast: unknown) => setAstRef.current(ast), []);

  const stableNavigate = useCallback(
    (targetPath: string, anchor: string | null) => onNavigateRef.current(targetPath, anchor),
    [],
  );

  // Extract component paths - only recompute when the list of paths
  // changes. The gate covers every format that loads user TSX overrides
  // via the iframe's `LOAD_CUSTOM_COMPONENTS` postMessage handler:
  // q2-debug, q2-preview (Plan 2A item 13), revealjs (converged onto the
  // same Q2PreviewIframe tree in bd-vwp4y5ku; gate caught up in
  // ee47e8ec), and q2-sandboxed-preview (sandboxed-preview port Phase 4
  // — its entry exposes the same renderer surface and blob-import
  // loader).
  const componentPathsKey = useMemo(() => {
    if (
      format !== 'q2-debug' &&
      format !== 'q2-preview' &&
      format !== 'revealjs' &&
      format !== 'q2-sandboxed-preview' &&
      format !== 'q2-dashboard'
    ) {
      return '';
    }

    // Shared MetaList → MetaInlines → Str(c) walk (GH #402 Phase 1).
    // Drops mid-typing entries (null bullet, empty MetaInlines) so
    // `resolveComponentPath(undefined …)` can never throw inside this
    // useMemo and blank the iframe-host page.
    const componentPaths = extractRenderComponentPaths(JSON.parse(astJson));

    return JSON.stringify(componentPaths);
  }, [format, astJson]);

  const componentSourcesKey = useMemo(() => {
    if (!componentPathsKey) {
      return '';
    }
    const componentPaths = JSON.parse(componentPathsKey) as string[];
    return JSON.stringify(componentPaths.map((path) => [
      path,
      fileContents.get(resolveComponentPath(path, currentFilePath)) ?? null,
    ]));
  }, [componentPathsKey, currentFilePath, fileContents]);

  // Transpile host and referenced components when their paths or source change.
  const customComponentsCode = useMemo(() => {
    const componentsCode: Record<string, string> = {};
    for (const [name, tsxCode] of Object.entries(renderComponents ?? {})) {
      componentsCode[name] = transpileTSX(tsxCode);
    }
    if (!componentSourcesKey) {
      return componentsCode;
    }

    const componentSources = JSON.parse(componentSourcesKey) as [string, string | null][];

    for (const [path, tsxCode] of componentSources) {
      if (!tsxCode) {
        console.warn(`[ReactRenderer] Component file not found: ${path}`);
        continue;
      }

      try {
        const jsCode = transpileTSX(tsxCode);
        componentsCode[path] = jsCode;
      } catch (err) {
        console.error(`[ReactRenderer] Failed to transpile component ${path}:`, err);
      }
    }

    return componentsCode;
  }, [componentSourcesKey, renderComponents]);

  const projectLinkPolicy = useContext(ProjectLinkPolicyContext);
  const localEditor = resolveEditorRuntime().kind === 'local-editor';
  const sandboxedPreview = format === 'q2-sandboxed-preview' ||
    (localEditor && LOCAL_SANDBOXED_PREVIEW_FORMATS.has(format));
  if (localEditor && !sandboxedPreview) {
    return <UnsupportedFormatView formatKey={format} />;
  }

  // Plan 2A item 12: format-dispatch split. q2-debug (raw AST view)
  // and q2-preview (post-pipeline AST for the live preview) now run
  // through distinct iframe wrappers. q2-preview adds a parent-side
  // theme-CSS effect that q2-debug doesn't need, so the two surfaces
  // diverge at the wrapper level. They still share the shared
  // `framework/` plumbing (registry, dispatchers, Ast).
  if (sandboxedPreview) {
    return (
      <ErrorBoundary>
        <div style={{
          width: '100%',
          height: '100%',
          position: 'absolute',
          top: 0,
          left: 0,
          right: 0,
          bottom: 0,
        }}>
          <Q2SandboxedPreviewIframe
            astJson={astJson}
            currentFilePath={currentFilePath}
            onNavigateToDocument={stableNavigate}
            setAst={stableSetAst}
            customComponentsCode={customComponentsCode}
            themeFingerprint={themeFingerprint}
            projectFilePaths={projectLinkPolicy.projectFilePaths}
            allowCreateDocument={projectLinkPolicy.allowCreateDocument}
            renderedContent={renderedContent}
            untransformedAstJson={untransformedAstJson}
            currentActor={currentActor}
            commentsMode={commentsMode}
            unlockNestingCursor={unlockNestingCursor}
            richText={richText}
            nestedEditBuffers={nestedEditBuffers}
            currentSlideIndex={currentSlideIndex}
            onSlideChange={onSlideChange}
            scrollHandleRef={scrollHandleRef}
            onScroll={onPreviewScroll}
            onClickAtLine={onPreviewClickAtLine}
            onAstRendered={onAstRendered}
          />
        </div>
      </ErrorBoundary>
    );
  }
  if (format === 'q2-debug') {
    return (
      <ErrorBoundary>
        <div style={{
          width: '100%',
          height: '100%',
          position: 'absolute',
          top: 0,
          left: 0,
          right: 0,
          bottom: 0,
        }}>
          <Q2DebugIframe
            astJson={astJson}
            currentFilePath={currentFilePath}
            onNavigateToDocument={stableNavigate}
            setAst={stableSetAst}
            customComponentsCode={customComponentsCode}
          />
        </div>
      </ErrorBoundary>
    );
  }
  // Convergence (bd-vwp4y5ku): `format: revealjs` renders through the
  // SAME shared q2-preview iframe as `q2 preview`. The iframe's
  // `PreviewRoot` auto-detects slides (`isSlides` for revealjs/q2-slides)
  // and mounts `RevealDeck`, which applies the document's compiled reveal
  // theme via the `<style data-q2-theme>` transport — instead of the
  // legacy hand-rolled `RevealjsSlideAst` deck that hardcoded reveal's
  // stock `white.css`. `ReactPreview.doRender` feeds this branch the
  // themed preview AST (from `renderPageForPreview`) + `themeFingerprint`.
  // `q2-dashboard` (format: dashboard) renders in the same tree; PreviewRoot
  // swaps in the dashboard shell. `q2-emiljs` (format: emiljs) does too;
  // PreviewRoot mounts emil.js's own renderer on the deck in the metadata.
  if (
    format === 'q2-preview' ||
    format === 'revealjs' ||
    format === 'q2-dashboard' ||
    format === 'q2-emiljs'
  ) {
    return (
      <ErrorBoundary>
        <div style={{
          width: '100%',
          height: '100%',
          position: 'absolute',
          top: 0,
          left: 0,
          right: 0,
          bottom: 0,
        }}>
          <Q2PreviewIframe
            astJson={astJson}
            currentFilePath={currentFilePath}
            onNavigateToDocument={stableNavigate}
            setAst={stableSetAst}
            customComponentsCode={customComponentsCode}
            themeFingerprint={themeFingerprint}
            renderedContent={renderedContent}
            untransformedAstJson={untransformedAstJson}
            emilRevertEpoch={emilRevertEpoch}
            currentActor={currentActor}
            commentsMode={commentsMode}
            unlockNestingCursor={unlockNestingCursor}
            richText={richText}
            editingDisabled={editingDisabled}
            nestedEditBuffers={nestedEditBuffers}
            currentSlideIndex={currentSlideIndex}
            onSlideChange={onSlideChange}
            scrollHandleRef={scrollHandleRef}
            onScroll={onPreviewScroll}
            onClickAtLine={onPreviewClickAtLine}
            onAstRendered={onAstRendered}
          />
        </div>
      </ErrorBoundary>
    );
  }

  // q2-slides: the generic (non-reveal) slide preview. `format: revealjs`
  // is handled above through the shared q2-preview iframe (bd-vwp4y5ku);
  // the hand-rolled `RevealjsSlideAst` deck was retired with that
  // convergence, so there is no longer a reveal-specific branch here.
  return (
    <ErrorBoundary>
      <SlideAst
        astJson={astJson}
        currentFilePath={currentFilePath}
        onNavigateToDocument={onNavigateToDocument}
        currentSlide={currentSlideIndex}
        onSlideChange={onSlideChange}
      />
    </ErrorBoundary>
  );
}

export default ReactRenderer;
