import { useState, useCallback, useRef, useEffect, useMemo } from 'react';
import type * as Monaco from 'monaco-editor';
import type { FileEntry } from '@quarto/preview-renderer/types/project';
import type { Diagnostic } from '@quarto/preview-renderer/types/diagnostic';
import { renderToHtml, isWasmReady, setScrollSyncEnabled, type Pass1Failure, type CaptureRef } from '@quarto/preview-runtime';
import { getFileContent, getBinaryFileContent } from '@quarto/preview-runtime';
import { useActiveCaptureBytes } from '../../hooks/useActiveCaptureBytes';
import { useScrollSync } from '../../hooks/useScrollSync';
import { useSelectionSync } from '../../hooks/useSelectionSync';
import { PreviewErrorOverlay } from '@quarto/preview-renderer/overlays/PreviewErrorOverlay';
import { usePreference } from '../../hooks/usePreference';
import { perfNow, perfSegment } from '../../utils/perfCounters';
import MorphIframe, { type MorphIframeHandle } from '@quarto/preview-renderer/iframe/MorphIframe';
import { ErrorView } from '@quarto/preview-renderer/overlays/PreviewStaticInfoViews';

// Preview pane state machine:
// START: Initial blank page
// ERROR_AT_START: Error page shown before any successful render
// GOOD: Successfully rendered HTML preview
// ERROR_FROM_GOOD: Error occurred after previous successful render (keep last good HTML, show overlay)
type PreviewState = 'START' | 'ERROR_AT_START' | 'GOOD' | 'ERROR_FROM_GOOD';

// Error info for the overlay
interface CurrentError {
  message: string;
  diagnostics?: Diagnostic[];
  /**
   * Sibling-page Pass-1 failures (bd-rqba). Surfaced even on
   * *successful* active-page renders so the user can see that a
   * sidebar-referenced page failed to parse, with line/column,
   * instead of just the misleading
   * "missing document information for 'about.qmd'" warning that
   * the navigation transform emits when its profile lookup fails.
   */
  pass1Failures?: Pass1Failure[];
}

interface PreviewProps {
  content: string;
  currentFile: FileEntry | null;
  files: FileEntry[];
  /**
   * Phase 9 (Decision 6): a fresh `Map` identity is produced on
   * every Automerge edit (`App.tsx::setFileContents`). Passing it
   * as a `useEffect` dep is what makes the project-aware preview
   * re-render when *any* sibling file changes — a sibling's title
   * edit can shift the active page's sidebar HTML, and the user
   * expects to see that live.
   */
  fileContents: Map<string, string>;
  scrollSyncEnabled: boolean;
  editorRef: React.RefObject<Monaco.editor.IStandaloneCodeEditor | null>;
  editorReady: boolean;
  editorHasFocusRef: React.RefObject<boolean>;
  onExplicitEditorNavigation?: () => void;
  onFileChange: (file: FileEntry, anchor?: string) => void;
  onOpenNewFileDialog?: (initialFilename: string) => void;
  onDiagnosticsChange: (diagnostics: Diagnostic[]) => void;
  /**
   * Path → recorded engine capture sidecar entry (bd-uy4uygha). The active
   * file's capture (if any) is fetched and spliced into the html render so a
   * document executed by a connected `q2 provide-hub` shows its output in the
   * full-DOM `format: q2-html-render` preview as well as in q2-preview.
   */
  captures?: Record<string, CaptureRef>;
  /** Callback to register scrollToLine function for external use */
  onRegisterScrollToLine?: (fn: (line: number) => void) => void;
  /** Callback to register setScrollRatio function for external use */
  onRegisterSetScrollRatio?: (fn: (ratio: number) => void) => void;
}

// Result of rendering QMD content
type RenderResult = {
  success: true;
  html: string;
  diagnostics: Diagnostic[];
  pass1Failures: Pass1Failure[];
} | {
  success: false;
  error: string;
  diagnostics: Diagnostic[];
  pass1Failures: Pass1Failure[];
}

/**
 * Build a one-line summary for the pass-1-failure-only banner
 * shown alongside a successful active-page render (bd-rqba).
 * Single failure: "Sibling page 'about.qmd' failed to parse".
 * Multiple: "N sibling pages failed to parse".
 */
function pass1FailuresBannerMessage(failures: Pass1Failure[]): string {
  if (failures.length === 1) {
    return `Sibling page '${failures[0].source_file}' failed to parse`;
  }
  return `${failures.length} sibling pages failed to parse`;
}

// Render a VFS document to HTML using WASM
// The document content must already be in the VFS via Automerge sync.
// Scroll sync (source-location) is controlled via runtime metadata, not per-render.
async function doRender(
  documentPath: string,
  projectFilePaths: readonly string[],
  captureGzJson: Uint8Array | undefined,
): Promise<RenderResult> {
  // Caller should check isWasmReady() before calling this
  if (!isWasmReady()) {
    return {
      success: false,
      error: 'WASM not ready',
      diagnostics: [],
      pass1Failures: [],
    };
  }

  try {
    const result = await renderToHtml({
      documentPath: documentPath,
      userGrammars: {
        files: projectFilePaths,
        getBinaryContent: async (path) =>
          getBinaryFileContent(path)?.content ?? null,
        getTextContent: async (path) => getFileContent(path),
      },
      // bd-uy4uygha: splice the active document's recorded engine output into
      // the html (undefined ⇒ code cells render as source).
      captureGzJson,
    });

    // Collect all diagnostics from both success and error paths
    const allDiagnostics: Diagnostic[] = [
      ...(result.diagnostics ?? []),
      ...(result.warnings ?? []),
    ];
    const pass1Failures = result.pass1_failures ?? [];

    if (result.success) {
      return {
        success: true,
        html: result.html,
        diagnostics: allDiagnostics,
        pass1Failures,
      };
    } else {
      const errorMsg =
        typeof result.error === 'string'
          ? result.error
          : JSON.stringify(result.error, null, 2) || 'Unknown error';

      return {
        success: false,
        diagnostics: allDiagnostics,
        error: errorMsg,
        pass1Failures,
      };
    }
  } catch (err) {
    // bd-r8iqmg2f: a render a newer edit superseded while it was still
    // queued never runs; it settles with a RenderSupersededError
    // rejection. Rethrow so the caller can drop it silently — folding it
    // into an error result here would flash the error overlay on every
    // superseded keystroke. Name-matched (not instanceof) so partial
    // vi.mock('@quarto/preview-runtime') doubles cannot break the check.
    if (err instanceof Error && err.name === 'RenderSupersededError') {
      throw err;
    }
    const errorMsg =
      err instanceof Error ? err.message : JSON.stringify(err, null, 2);

    return {
      success: false,
      diagnostics: [],
      error: errorMsg,
      pass1Failures: [],
    };
  }
}

export default function Preview({
  content,
  currentFile,
  files,
  fileContents,
  scrollSyncEnabled,
  editorRef,
  editorReady,
  editorHasFocusRef,
  onExplicitEditorNavigation,
  onFileChange,
  onOpenNewFileDialog,
  onDiagnosticsChange,
  captures,
  onRegisterScrollToLine,
  onRegisterSetScrollRatio,
}: PreviewProps) {
  // bd-uy4uygha: the active document's recorded capture bytes (if any), fetched
  // from the capture sidecar. Threaded into `doRender` so the html render
  // splices the executed output. A freshly-arrived capture updates this and, via
  // the render-callback deps below, re-renders the preview.
  const captureBytes = useActiveCaptureBytes(captures, currentFile?.path);
  // Preview state machine for error handling
  const [previewState, setPreviewState] = useState<PreviewState>('START');
  const [currentError, setCurrentError] = useState<CurrentError | null>(null);
  // Persist the error-overlay collapsed state in localStorage. The
  // overlay itself is package-internal in @quarto/preview-renderer and
  // takes the value via props (controlled component).
  const [errorOverlayCollapsed, setErrorOverlayCollapsed] = usePreference('errorOverlayCollapsed');
  // Track previewState in a ref for use in callbacks
  const previewStateRef = useRef<PreviewState>('START');
  useEffect(() => {
    previewStateRef.current = previewState;
  }, [previewState]);

  // Ref to MorphIframe to access its imperative methods
  const doubleBufferedIframeRef = useRef<MorphIframeHandle>(null);

  // Register scroll functions with parent for external control
  useEffect(() => {
    onRegisterScrollToLine?.((line: number) => {
      doubleBufferedIframeRef.current?.scrollToLine(line);
    });
    onRegisterSetScrollRatio?.((ratio: number) => {
      doubleBufferedIframeRef.current?.setScrollRatio(ratio);
    });
  }, [onRegisterScrollToLine, onRegisterSetScrollRatio]);

  // Rendered HTML to display in iframe
  const [renderedHtml, setRenderedHtml] = useState<string>('');

  // Project file paths in a stable, memoized form. Used by the
  // iframe post-processor to reverse-map artifact-rooted .html
  // links back to source .qmd files for cross-doc click
  // navigation (bd-lnd3).
  const projectFilePaths = useMemo(
    () => files.map((f) => f.path),
    [files],
  );

  // Debounce rendering
  const renderTimeoutRef = useRef<number | null>(null);
  const lastContentRef = useRef<string>('');

  // A render outlives the component that started it: the debounce timer, or a
  // render already in flight, can fire after unmount. Left alone it calls
  // setState on a dead component, and once the host environment is gone (test
  // teardown) React's `window.event` read throws a ReferenceError.
  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (renderTimeoutRef.current) {
        clearTimeout(renderTimeoutRef.current);
        renderTimeoutRef.current = null;
      }
    };
  }, []);

  // Handler for cross-document navigation from DoubleBufferedIframe
  const handleNavigateToDocument = useCallback(
    (targetPath: string, anchor: string | null) => {
      const file = files.find(
        (f) => f.path === targetPath || '/' + f.path === targetPath
      );

      if (file) {
        // Existing file - switch to it
        // DoubleBufferedIframe will handle the anchor scrolling after swap
        onFileChange(file, anchor ?? undefined);
      } else {
        // Non-existent file - open create dialog with pre-filled name
        // Strip leading slash for the dialog
        const filename = targetPath.startsWith('/') ? targetPath.slice(1) : targetPath;
        onOpenNewFileDialog?.(filename);
      }
    },
    [files, onFileChange, onOpenNewFileDialog]
  );

  // Scroll synchronization between editor and preview
  const { handlePreviewScroll, handlePreviewClick, revealEditorLine } = useScrollSync({
    editorRef,
    scrollPreviewToLine: (line: number) => {
      doubleBufferedIframeRef.current?.scrollToLine(line);
    },
    getPreviewScrollRatio: () => {
      return doubleBufferedIframeRef.current?.getScrollRatio() ?? null;
    },
    enabled: scrollSyncEnabled && editorReady,
    editorHasFocusRef,
    onExplicitEditorNavigation,
  });

  // Selection synchronization between preview and editor. Threads
  // `revealEditorLine` from the `useScrollSync` call above (2026-08-22
  // click-align-editor-y plan, Phase 2, decision A7) rather than
  // re-implementing the alignment arithmetic here — that keeps the reveal
  // bracketed by `useScrollSync`'s own `isSyncingRef`, the flag its
  // ratio-sync overwrite-race guard actually reads.
  const { handlePreviewSelection } = useSelectionSync({
    editorRef,
    previewRef: doubleBufferedIframeRef,
    enabled: scrollSyncEnabled && editorReady,
    revealEditorLine,
  });

  // Set scroll sync via runtime metadata when the prop changes
  useEffect(() => {
    if (isWasmReady()) {
      setScrollSyncEnabled(scrollSyncEnabled);
    }
  }, [scrollSyncEnabled]);

  // Render function that uses WASM when available
  // Implements state machine transitions for error handling:
  // - On success: always transition to GOOD, swap to new content
  // - On error from START/ERROR_AT_START: show full error page
  // - On error from GOOD/ERROR_FROM_GOOD: keep last good HTML, show overlay
  const doRenderWithStateManagement = useCallback(async (qmdContent: string, documentPath: string) => {
    lastContentRef.current = qmdContent;

    // Don't render if WASM isn't ready - component will show fallback
    if (!isWasmReady()) {
      return;
    }

    // Pass the current project file list so the render can auto-discover
    // any user-defined tree-sitter grammars under `_quarto/grammars/*`.
    // The discovery step is pure + cache-backed so this is ~free when
    // grammars haven't changed since the last render.
    let result: RenderResult;
    try {
      result = await doRender(documentPath, projectFilePaths, captureBytes);
    } catch (err) {
      // A render superseded while queued (bd-r8iqmg2f) reports via a
      // tagged rejection; the superseding render owns the state machine,
      // so drop silently.
      if (err instanceof Error && err.name === 'RenderSupersededError') {
        return;
      }
      throw err;
    }
    if (!mountedRef.current || qmdContent !== lastContentRef.current) return;

    // Update diagnostics
    onDiagnosticsChange(result.diagnostics);

    if (result.success) {
      // Normal success: transition to GOOD state from any state
      setPreviewState('GOOD');
      // Sibling-page Pass-1 failures (bd-rqba) ride alongside a
      // successful active-page render — surface them as a banner
      // so the user can see the actual parse error in the failing
      // sibling instead of just the misleading
      // "missing document information for 'about.qmd'" warning.
      if (result.pass1Failures.length > 0) {
        setCurrentError({
          message: pass1FailuresBannerMessage(result.pass1Failures),
          pass1Failures: result.pass1Failures,
        });
      } else {
        setCurrentError(null);
      }
      // Update rendered HTML
      setRenderedHtml(result.html);
    } else {
      // Set current error for overlay
      setCurrentError({
        message: result.error,
        diagnostics: result.diagnostics,
        pass1Failures: result.pass1Failures.length > 0 ? result.pass1Failures : undefined,
      });

      const currentState = previewStateRef.current;
      if (currentState === 'START' || currentState === 'ERROR_AT_START') {
        // No good render yet - show full error page
        setPreviewState('ERROR_AT_START');
      } else {
        // Was GOOD or ERROR_FROM_GOOD - keep last good HTML, show overlay
        // DON'T update HTML content
        setPreviewState('ERROR_FROM_GOOD');
      }
    }
  }, [onDiagnosticsChange, projectFilePaths, captureBytes]);

  // Debounced render update
  const updatePreview = useCallback((newContent: string, documentPath: string) => {
    if (renderTimeoutRef.current) {
      clearTimeout(renderTimeoutRef.current);
    }
    renderTimeoutRef.current = window.setTimeout(() => {
      doRenderWithStateManagement(newContent, documentPath);
    }, 20);
  }, [doRenderWithStateManagement]);

  // Re-render when the active page's content changes OR when any
  // sibling file's content changes (Phase 9 Decision 6). For
  // single-file projects this is identical to "active content
  // changed" — the map only contains the active file. For website
  // projects, a sibling title edit shifts the rendered sidebar
  // HTML, so the active page must re-render.
  //
  // The `fileContents` Map gets a fresh identity on every Automerge
  // edit (App.tsx:370-377), so depending on it lets React fire this
  // effect without us doing any change detection ourselves. The
  // 20ms debounce inside `updatePreview` absorbs burst edits.
  useEffect(() => {
    const fxT0 = perfNow();
    const filePath = currentFile?.path;

    // PreviewRouter filters non-QMD files, so filePath should always be valid here
    if (!filePath) {
      return;
    }

    // Pass document path as-is from Automerge (e.g., "index.qmd" or "docs/index.qmd").
    // The WASM layer will use VFS path normalization to resolve relative paths correctly.
    updatePreview(content, filePath);
    perfSegment('effect.preview-rerender', fxT0);
  }, [content, fileContents, updatePreview, currentFile?.path]);

  // Reset preview state when file changes
  const [previousPath, setPreviousPath] = useState(currentFile?.path);
  if (previousPath !== currentFile?.path) {
    setPreviousPath(currentFile?.path);
    setPreviewState('START');
    setCurrentError(null);
  }

  return (
    <div style={{ width: '100%', height: '100%', position: 'relative' }}>
      {previewState === 'ERROR_AT_START' && currentError ? (
        // Error page (no good render yet)
        <ErrorView content={content} error={currentError.message} diagnostics={currentError.diagnostics} />
      ) : (
        // Normal iframe with morphing
        <>
          <MorphIframe
            ref={doubleBufferedIframeRef}
            qmdContent={content}
            html={renderedHtml}
            currentFilePath={currentFile?.path ?? ''}
            projectFilePaths={projectFilePaths}
            allowCreateDocument={onOpenNewFileDialog !== undefined}
            onNavigateToDocument={handleNavigateToDocument}
            onScroll={handlePreviewScroll}
            onClick={handlePreviewClick}
            onSelectionChange={handlePreviewSelection}
          />
          {/* Overlay: shown when an error occurs after a successful
              render OR when sibling pages failed Pass-1 even though
              the active page rendered fine (bd-rqba). */}
          <PreviewErrorOverlay
            error={currentError}
            visible={
              previewState === 'ERROR_FROM_GOOD' ||
              (previewState === 'GOOD' && currentError !== null)
            }
            collapsed={errorOverlayCollapsed}
            onToggleCollapsed={setErrorOverlayCollapsed}
          />
          {/* Hard-failure overlay isn't reachable in this branch —
              ERROR_AT_START gets the full ErrorView above — but if
              we ever decide to show a non-blocking pass-1 banner on
              the error page too, this is where it'd hook in. */}
        </>
      )}
    </div>
  );
}
