import { useState, useEffect, useMemo, useRef } from 'react';
import type * as Monaco from 'monaco-editor';
import type { FileEntry } from '@quarto/preview-renderer/types/project';
import { isSourceFile } from '@quarto/preview-renderer/types/project';
import type { Diagnostic, RenderComment } from '@quarto/preview-renderer/types/diagnostic';
import type { ActorIdentity, CaptureRef } from '@quarto/preview-runtime';
import { isWasmReady, initWasm, resolvePandocFormats } from '@quarto/preview-runtime';
import Preview from './Preview';
import ReactPreview from './ReactPreview';
import { FallbackView, NonQmdPlaceholderView } from '@quarto/preview-renderer/overlays/PreviewStaticInfoViews';
import { classifyPreviewMode, type PreviewMode } from './getQ2Format';
import { DownloadOnlyView, NeitherView, UnsupportedFormatView } from './DownloadOnlyViews';
import PdfPreviewPane from './PdfPreviewPane';
import TexSourcePane from './TexSourcePane';
import { formatByKey, menuFormats, pdfPreviewAvailable, texSourceViewAvailable, withOutputExt } from '../../pandoc/downloadService';
import { isPreviewEmbed } from '../../pandoc/featureFlag';
import { useDownloadAs } from '../../pandoc/useDownloadAs';
import { perfNow, perfSegment } from '../../utils/perfCounters';
import { resolveEditorRuntime } from '../../services/editorRuntime';

function focusPreviewFrame(frame: HTMLIFrameElement): boolean {
  try {
    // Focusing the skip link here would reveal an affordance meant for intentional keyboard navigation.
    const main = frame.contentDocument?.querySelector<HTMLElement>(
      '#quarto-document-content, #quarto-content[role="main"]',
    );
    if (main) main.focus();
    else frame.contentWindow?.focus();
  } catch {
    frame.contentWindow?.focus();
  }
  return document.activeElement === frame;
}

interface PreviewRouterProps {
  content: string;
  /** The project's id: the PDF preview keys its in-flight renders by it (two projects can share a path). */
  projectKey?: string;
  currentFile: FileEntry | null;
  files: FileEntry[];
  fileContents: Map<string, string>;
  scrollSyncEnabled: boolean;
  editorRef: React.RefObject<Monaco.editor.IStandaloneCodeEditor | null>;
  editorReady: boolean;
  editorHasFocusRef: React.RefObject<boolean>;
  onExplicitEditorNavigation?: () => void;
  onFileChange: (file: FileEntry, anchor?: string) => void;
  onOpenNewFileDialog?: (initialFilename: string) => void;
  onDiagnosticsChange: (diagnostics: Diagnostic[]) => void;
  onWasmStatusChange?: (status: 'loading' | 'ready' | 'error', error: string | null) => void;
  onRegisterScrollToLine?: (fn: (line: number) => void) => void;
  onRegisterSetScrollRatio?: (fn: (ratio: number) => void) => void;
  /** q2-preview only: register a deferred scroll-to-line for replay scrubbing. */
  onRegisterReplayScroll?: (fn: (line: number) => void) => void;
  /** q2-preview only: scroll after the next AST commit, for view-state restoration. */
  onRegisterRestoreScroll?: (fn: (line: number) => void) => void;
  onRegisterFocus?: (fn: () => boolean) => void;
  onAstChange?: (astJson: string | null) => void;
  currentSlideIndex?: number;
  onSlideChange?: (slideIndex: number) => void;
  onFormatChange?: (format: string | null) => void;
  /** The router's mode (react / dom / download / pdf / source / neither); drives the "Download as" control. */
  onPreviewModeChange?: (mode: PreviewMode) => void;
  onContentRewrite: (content: string) => void;
  /**
   * Automerge actor → display identity (name + colour). Threaded
   * through to ReactPreview's `useAttribution` so the Attribution
   * overlay uses profile-metadata names where available, instead
   * of the `actor.slice(0, 8)` fallback hash.
   */
  identities?: Record<string, ActorIdentity>;
  /**
   * Path → recorded engine capture sidecar entry (bd-sfet3264).
   * Threaded into ReactPreview so the active document's capture can be
   * fetched and spliced into the rendered AST.
   */
  captures?: Record<string, CaptureRef>;
  /**
   * Attribution overlay on/off. Session-only — owned by `Editor.tsx`
   * as `useState`, threaded down here and into `ReactPreview` to
   * drive `useAttribution`.
   */
  attributionOn: boolean;
  /**
   * Replay: change hashes of the history step that `content` shows, so
   * attribution is built for that step. Null outside replay.
   */
  attributionHeads?: string[] | null;
  /** The active local branch when `content` is its text; attribution then reads the branch's doc. */
  attributionBranchId?: string | null;
  /**
   * Comment-bubble display mode (expand / show / hide). Session-only —
   * owned by `Editor.tsx`, threaded into `ReactPreview` (the non-React
   * `Preview` branch has no comment chrome).
   */
  commentsMode?: 'expand' | 'show' | 'hide';
  /** Host render components; see `ReactRendererProps.renderComponents`. ReactPreview only. */
  renderComponents?: Record<string, string>;
  /**
   * Reports the active page's outstanding editorial comments up to
   * `Editor.tsx` for the comments-toggle badge (bd-0rsk07il, GH
   * #445). Only fires from the ReactPreview branch — the non-React
   * `Preview` branch has no comment chrome.
   */
  onCommentsChange?: (comments: RenderComment[]) => void;
  /**
   * Reports `useAttribution`'s in-flight state up to `Editor.tsx` so
   * the Attribution pill can animate its border while attribution
   * data is being generated. Only fires from the ReactPreview branch;
   * the non-React `Preview` branch never computes attribution.
   */
  onAttributionGeneratingChange?: (generating: boolean) => void;
}

/**
 * Router component that selects between ReactPreview and Preview based on
 * the document's resolved format (see `classifyPreviewMode` for the rule).
 *
 * - The default — no `format:` key, `format: html`, or a `format: html: {…}`
 *   map — and every `q2-*` pseudo-format except `q2-html-render`, plus
 *   `revealjs`, mount `ReactPreview` (the React AST renderer; `html`
 *   renders as `q2-preview`, matching `q2 preview`).
 * - `format: q2-html-render` (the explicit full-DOM opt-out) and non-html
 *   formats (`pdf`, `docx`, extension formats, …) mount `Preview`, the
 *   MorphIframe renderer that morphs a complete HTML render into an iframe.
 *
 * The resolved format is echoed up via `onFormatChange`; `Editor.tsx` gates
 * the Edit / Authors pills and the printable-document affordance on it.
 */
export default function PreviewRouter(props: PreviewRouterProps) {
  const localEditor = resolveEditorRuntime().kind === 'local-editor';
  const {
    content,
    currentFile,
    onFormatChange,
    onPreviewModeChange,
    onRegisterFocus,
    onWasmStatusChange,
  } = props;
  const currentPath = currentFile?.path;
  const previewContainerRef = useRef<HTMLDivElement>(null);
  const [previewMode, setPreviewMode] = useState<PreviewMode>({ mode: 'dom' });
  const reactFormat = previewMode.mode === 'react' ? previewMode.format : null;
  const [checkedPath, setCheckedPath] = useState<string | undefined>(undefined);
  const initialChecking = checkedPath !== currentPath;

  // WASM initialization state - shared by both Preview and ReactPreview
  const [wasmStatus, setWasmStatus] = useState<'loading' | 'ready' | 'error'>('loading');
  const [wasmError, setWasmError] = useState<string | null>(null);

  // Initialize WASM on mount
  useEffect(() => {
    async function init() {
      try {
        setWasmStatus('loading');
        await initWasm();
        setWasmStatus('ready');
      } catch (err) {
        setWasmStatus('error');
        setWasmError(err instanceof Error ? err.message : String(err));
      }
    }

    init();
  }, []);

  // Notify parent when WASM status changes
  useEffect(() => {
    onWasmStatusChange?.(wasmStatus, wasmError);
  }, [wasmStatus, wasmError, onWasmStatusChange]);

  useEffect(() => {
    onRegisterFocus?.(() => {
      const frame = previewContainerRef.current?.querySelector('iframe');
      if (!frame) return false;
      return focusPreviewFrame(frame);
    });
  }, [onRegisterFocus]);

  // Classify the format whenever content changes: the mode is the
  // resolver's answer, re-read on every content change (sub-millisecond;
  // Phase 2 of the main-thread render-path plan, bd-luoo7qgu).
  const resolvedMode = useMemo((): PreviewMode | null => {
    const fxT0 = perfNow();
    try {
      // Skip format check if WASM isn't ready yet (will retry when it is)
      if (wasmStatus === 'error' || !isWasmReady()) {
        return null;
      }

      const deps = {
        // The editor buffer, not the VFS copy: it can lag a keystroke behind.
        // The embed has the native render route: say so, so `latex-pdf` resolves as `download` (plan 8.5a).
        resolve: (path: string) => resolvePandocFormats(path, { contentOverride: content, ...(isPreviewEmbed() ? { nativeRender: true } : {}) }),
        canDownload: (key: string) => menuFormats().some((f) => f.key === key),
        canPreviewPdf: pdfPreviewAvailable,
        canViewSource: texSourceViewAvailable,
      };
      const classifyT0 = perfNow();
      const mode = classifyPreviewMode(currentPath, deps);
      perfSegment('router.format-check.classify', classifyT0);
      return mode;
    } catch (err) {
      console.error('[PreviewRouter] Error checking format:', err);
      return null;
    } finally {
      perfSegment('router.format-check', fxT0);
    }
  }, [content, currentPath, wasmStatus]);

  if (resolvedMode && JSON.stringify(previewMode) !== JSON.stringify(resolvedMode)) {
    setPreviewMode(resolvedMode);
  }
  if (checkedPath !== currentPath) {
    setCheckedPath(currentPath);
  }

  useEffect(() => {
    if (!resolvedMode) return;
    onFormatChange?.(resolvedMode.mode === 'react' ? resolvedMode.format : null);
    onPreviewModeChange?.(resolvedMode);
  }, [resolvedMode, onFormatChange, onPreviewModeChange]);

  // Show loading state only during the very first format check.
  // Subsequent re-checks keep the current Preview mounted to avoid
  // a destructive unmount/remount cycle on every keystroke.
  if (initialChecking) {
    // Quiet placeholder: light gray, no text — the same gray as the
    // renderer page that follows, so the hand-off is seamless.
    return <div style={{ height: '100%', background: '#f4f4f4' }} aria-busy="true" />;
  }

  // No file: Editor shows its own empty state instead of mounting the router.
  if (!props.currentFile) {
    return null;
  }

  // Non-source files (not .qmd/.md): show placeholder
  if (!isSourceFile(props.currentFile.path)) {
    return <NonQmdPlaceholderView filename={props.currentFile.path} />;
  }

  // Render the appropriate preview component with shared WASM error banner.
  // `identities` and `attributionOn` are for ReactPreview only — Preview
  // doesn't know about either.
  const { onRegisterScrollToLine, onRegisterSetScrollRatio, onRegisterReplayScroll, onRegisterRestoreScroll, onRegisterFocus: _onRegisterFocus, onFormatChange: _onFormatChange, onPreviewModeChange: _onPreviewModeChange, onContentRewrite, fileContents, identities, captures, attributionOn, attributionHeads, attributionBranchId, commentsMode, renderComponents, onCommentsChange, onAttributionGeneratingChange, ...commonProps } = props;

  return (
    <div ref={previewContainerRef} style={{ height: '100%', display: 'flex', flexDirection: 'column' }}>
      {wasmError && (
        // WASM loading fallback
        <FallbackView content={props.content} message="Loading WASM renderer..." />
      )}
      <div style={{ flex: 1, overflow: 'hidden' }}>
        {previewMode.mode === 'download' ? (
          <DownloadModePane formatKey={previewMode.formatKey} path={props.currentFile?.path ?? null} content={props.content} wasmReady={wasmStatus === 'ready'} />
        ) : previewMode.mode === 'pdf' ? (
          <PdfPreviewPane formatKey={previewMode.formatKey} path={props.currentFile?.path ?? null} content={props.content} projectKey={props.projectKey} captureDocId={captures?.[props.currentFile?.path ?? '']?.captureDocId} />
        ) : isPreviewEmbed() && previewMode.mode === 'source' ? (
          // The source view needs the native render route, so only the embed produces this mode; the
          // build-time flag lets the static local editor drop the pane (its artifact check forbids the route).
          <TexSourcePane path={props.currentFile?.path ?? null} content={props.content} projectKey={props.projectKey} />
        ) : previewMode.mode === 'neither' ? (
          <NeitherView formatKey={previewMode.formatKey} />
        ) : previewMode.mode === 'unsupported' ? (
          <UnsupportedFormatView formatKey={previewMode.formatKey} />
        ) : reactFormat ? (
          <ReactPreview {...commonProps} onContentRewrite={onContentRewrite} fileContents={fileContents} format={reactFormat} identities={identities} captures={captures} attributionOn={attributionOn} attributionHeads={attributionHeads} attributionBranchId={attributionBranchId} commentsMode={commentsMode} renderComponents={renderComponents} onCommentsChange={onCommentsChange} onAttributionGeneratingChange={onAttributionGeneratingChange} onRegisterReplayScroll={onRegisterReplayScroll} onRegisterRestoreScroll={onRegisterRestoreScroll} />
        ) : localEditor ? (
          <UnsupportedFormatView formatKey="unknown" />
        ) : (
          // Phase 9 Decision 6: pass `fileContents` so any sibling
          // edit (including `_quarto.yml`) triggers a re-render via
          // the Map identity changing on every Automerge update.
          // bd-uy4uygha: `captures` threads the capture sidecar so the full-DOM
          // `q2-html-render` preview can splice executed output too (previously
          // only ReactPreview / q2-preview consumed captures).
          <Preview {...commonProps} fileContents={fileContents} captures={captures} onRegisterScrollToLine={onRegisterScrollToLine} onRegisterSetScrollRatio={onRegisterSetScrollRatio} />
        )}
      </div>
    </div>
  );
}

/** The "download" mode pane: its own hook instance of the shared controller. */
function DownloadModePane({ formatKey, path, content, wasmReady }: { formatKey: string; path: string | null; content: string; wasmReady: boolean }) {
  const dl = useDownloadAs(path, content, wasmReady);
  const row = wasmReady ? formatByKey(formatKey) : undefined;
  if (!row) return <NeitherView formatKey={formatKey} />;
  // The button names the file with the document's own `output-ext` (the controller re-applies it at the click).
  const format = withOutputExt(row, path && isWasmReady() ? resolvePandocFormats(path) : null);
  return <DownloadOnlyView format={format} busy={dl.status.phase === 'working'} onDownload={() => dl.start(format)} />;
}
