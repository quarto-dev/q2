import { useState, useCallback, useRef, useEffect, useMemo } from 'react';
import type { CSSProperties } from 'react';
import type * as Monaco from 'monaco-editor';
import type { FileEntry } from '@quarto/preview-renderer/types/project';
import type { Diagnostic, PreviewNodeEditPayload, RenderComment } from '@quarto/preview-renderer/types/diagnostic';
import type { ActorIdentity, CaptureRef } from '@quarto/preview-runtime';
import {
  parseQmdToAstWithAttribution,
  renderPageInProjectWithAttribution,
  isWasmReady,
  incrementalWriteQmd,
  applyNodeEdit,
  emiljsReverse,
  resolveEmilDeckEdit,
  parseQmdContentSync,
  getAuthorId,
  regenerateNestedBuffers,
} from '@quarto/preview-runtime';
import { pipelineKindForFormat } from '@quarto/preview-runtime';
import { useAttribution } from '../../hooks/useAttribution';
import { useActiveCaptureBytes } from '../../hooks/useActiveCaptureBytes';
import { stripAnsi } from '@quarto/preview-renderer/utils/stripAnsi';
import { PreviewErrorOverlay } from '@quarto/preview-renderer/overlays/PreviewErrorOverlay';
import { usePreference } from '../../hooks/usePreference';
import { useScrollSync } from '../../hooks/useScrollSync';
import { perfNow, perfSegment, perfMark } from '../../utils/perfCounters';
import type { Q2PreviewIframeHandle } from '@quarto/preview-renderer/iframe/Q2PreviewIframe';
import { ProjectLinkPolicyProvider } from '@quarto/preview-renderer/q2-preview';
import ReactRenderer from './ReactRenderer';
import { classifyCommitOutcome, computeNestedEditBuffers } from './reactPreviewUtils';

// Preview pane state machine:
// START: Initial blank page
// ERROR_AT_START: Error page shown before any successful render
// GOOD: Successfully rendered HTML preview
// ERROR_FROM_GOOD: Error occurred after previous successful render (keep last good HTML, show overlay)
type PreviewState = 'START' | 'ERROR_AT_START' | 'GOOD' | 'ERROR_FROM_GOOD';

// Error info for the overlay
interface CurrentError {
  message: string;
  diagnostics?: Diagnostic[]; // Using intelligence Diagnostic type with range/position
}

interface PreviewProps {
  content: string;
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
  /**
   * Reports the active page's outstanding editorial comments
   * (bd-0rsk07il, GH #445) after each successful preview-pipeline
   * render, from `RenderResponse.comments` (absent on the wire means
   * zero — an empty array is reported). Not called for parse-only
   * formats (q2-debug), which never compute the summary, nor on
   * render failures (last-good count is preserved, matching the AST).
   */
  onCommentsChange?: (comments: RenderComment[]) => void;
  onAstChange?: (astJson: string | null) => void;
  currentSlideIndex?: number;
  onSlideChange?: (slideIndex: number) => void;
  onContentRewrite: (content: string) => void;
  /**
   * Register a deferred scroll-to-line with the parent (Editor.tsx) for
   * replay. Scrubbing history scrolls the preview to the changed line through
   * the same render-deferred mechanism as normal q2-preview editing, so it
   * lands once against the fresh DOM instead of racing the async render.
   */
  onRegisterReplayScroll?: (fn: (line: number) => void) => void;
  onRegisterRestoreScroll?: (fn: (line: number) => void) => void;
  format: string; // 'q2-slides', 'q2-debug', or 'q2-preview'
  /**
   * Automerge actor → display identity (name + colour). Consumed
   * by `useAttribution` to fill the `identities` half of the
   * attribution payload. Falls back to `actor.slice(0, 8)` +
   * `fnv1aHex8`-derived colour for any actor without a profile
   * entry, so the Phase 6 producer invariant always holds.
   */
  identities?: Record<string, ActorIdentity>;
  /**
   * Path → recorded engine capture sidecar entry (bd-sfet3264). The
   * active document's entry (if any) points at a capture binary doc;
   * ReactPreview fetches its gzipped `EngineCapture[]` bytes and threads
   * them into the render so executed engine output is spliced into the
   * AST. Absent/empty ⇒ source-only rendering (today's behaviour).
   */
  captures?: Record<string, CaptureRef>;
  /**
   * Attribution overlay on/off. Session-only, owned by `Editor.tsx`
   * and driven by the toggle in the replay bar. When false,
   * `useAttribution` short-circuits and the WASM call falls through
   * to the byte-identical no-attribution path.
   */
  attributionOn: boolean;
  /**
   * Replay: change hashes of the history step that `content` shows.
   * `useAttribution` then builds for that step instead of the live heads,
   * whose run offsets belong to a different text. Null outside replay.
   */
  attributionHeads?: string[] | null;
  /**
   * The active local branch when `content` is that branch's text.
   * `useAttribution` then reads the branch's doc instead of the synced one.
   */
  attributionBranchId?: string | null;
  /**
   * Comment-bubble display mode (three-way toggle in the replay bar:
   * expand / show / hide). Forwarded into the q2-preview iframe.
   * Absent ⇒ 'show'.
   */
  commentsMode?: 'expand' | 'show' | 'hide';
  /** Host render components; see `ReactRendererProps.renderComponents`. */
  renderComponents?: Record<string, string>;
  /**
   * Reports whether `useAttribution` is mid-build. The Attribution
   * pill animates its border while true so a long run-list build on
   * a large document gives visible feedback that work is happening.
   * Called once on mount with the current value and once on unmount
   * with `false` so the parent state never gets stuck.
   */
  onAttributionGeneratingChange?: (generating: boolean) => void;
}

// Result of rendering QMD content to AST
type RenderResult = {
  success: true;
  astJson: string;
  /** Pre-pipeline (untransformed) AST JSON for apply_node_edit (Phase 1). */
  untransformedAstJson?: string;
  diagnostics: Diagnostic[];
  /**
   * Three-way theme fingerprint (Plan 2A item 11).
   *  - `string`: render succeeded with a theme; the parent posts
   *    `UPDATE_THEME` with this fingerprint.
   *  - `null`: render succeeded with no theme (e.g. user removed
   *    `theme:` YAML key); the parent posts an explicit clear.
   *  - field-omitted (`undefined` after destructuring): the upstream
   *    pipeline did not surface a theme — same effect as `null`.
   *
   * The render-failure case omits this field entirely; the
   * ReactPreview state then preserves last-good fingerprint across
   * transient errors (see `setThemeFingerprint` call site).
   */
  themeFingerprint?: string | null;
  /**
   * Outstanding editorial comments on the active page from the
   * document's Pass-1 profile (bd-0rsk07il). Present exactly when the
   * render went through the preview pipeline (RenderResponse carries
   * the summary; wire-absent means zero, mapped to `[]` here). Omitted
   * for parse-only formats, where the count is unknown.
   */
  comments?: RenderComment[];
} | {
  success: false;
  error: string;
  diagnostics: Diagnostic[];
}

/**
 * True when a format renders AND edits through the q2-preview
 * pipeline. `format: revealjs` converged onto the shared q2-preview
 * iframe (bd-vwp4y5ku) but is not in `pipelineKindForFormat`'s
 * Rust-mirrored table — it reaches the preview pipeline via the
 * `revealjs → q2-slides` pseudo-format substitution instead. Both the
 * render dispatch (doRender) and the edit-back dispatch (handleSetAst)
 * must use THIS predicate: gating only the render side left deck
 * commits falling into the whole-AST `incrementalWriteQmd` branch,
 * which rejects PreviewNodeEditPayloads ("Missing required field:
 * meta").
 */
function usesPreviewPipeline(format: string): boolean {
  return format === 'revealjs' || pipelineKindForFormat(format) === 'preview';
}

// Render QMD content to AST JSON for the iframe-based preview.
//
// Dispatches on `pipelineKindForFormat(format)`:
// - `'preview'` (q2-preview): calls
//   `renderPageInProjectWithAttribution(documentPath, undefined, attributionJson)`,
//   which runs the full q2-preview pipeline in WASM (shortcodes, Lua
//   filters, sectionize, crossref, sidebar/navbar metadata, etc.) and
//   returns the post-pipeline AST as JSON via `RenderResponse.ast_json`.
//   Requires a `documentPath` because the pipeline reads the file from
//   VFS and discovers project context from it.
// - any other format (q2-debug, q2-slides): calls
//   `parseQmdToAstWithAttribution(content, attributionJson)`, which is
//   path-less and skips the transform pipeline entirely.
//
// In both branches, when `attributionJson` is non-null the Rust pipeline
// installs `PreBuiltAttributionProvider` on the active-page ctx, runs
// `AttributionGenerateTransform` + `AttributionRenderTransform`, and
// the resulting AST carries `astContext.attribution` plus
// `astContext.attributionActors`. When `null`, the call is
// byte-identical to the unflagged path (Phase 0 test #10 for q2-debug;
// the no-provider baseline in
// `render_qmd_to_preview_ast_surfaces_attribution_when_provider_installed`
// for q2-preview).
//
// Returns diagnostics and an AST JSON string, or an error message.
async function doRender(
  qmdContent: string,
  options: {
    scrollSyncEnabled: boolean;
    documentPath?: string;
    format: string;
    attributionJson: string | null;
    // bd-sfet3264: gzipped-JSON `EngineCapture[]` for the active document
    // (fetched from the capture binary doc). When present, the q2-preview
    // pipeline splices the recorded engine output into the AST. `undefined`
    // renders code cells as source.
    captureGzJson?: Uint8Array;
    captureUntransformedAst: boolean;
  }
): Promise<RenderResult> {
  if (!isWasmReady()) {
    return {
      success: false,
      error: 'WASM renderer not ready',
      diagnostics: [],
    };
  }

  if (usesPreviewPipeline(options.format)) {
    if (!options.documentPath) {
      return {
        success: false,
        error: 'preview render requires a document path (reads the file from VFS)',
        diagnostics: [],
      };
    }

    // One entry point for every preview-pipeline format (bd-kltzdhle, D3):
    // `renderPageInProjectWithAttribution` with `preferPreviewFormat = true`.
    //
    // The WASM re-resolves the format (document, project) itself, so
    // the flag is what makes the router's decision stick: a plain document
    // (no `format:` key, which the WASM reports as `html`) reaches us as
    // `q2-preview` from `classifyPreviewMode`, and the flag applies the same
    // `html → q2-preview` substitution inside the pipeline so the response
    // carries `ast_json` rather than `html`. The same flag maps
    // `revealjs → q2-slides` (convergence, bd-vwp4y5ku): the full transform
    // pipeline runs (incl. `CompileThemeCssStage`) and the returned AST
    // carries the compiled reveal theme + `theme_fingerprint`. Previously
    // the revealjs branch went through the SPA-only `renderPageForPreview`,
    // which hard-codes the native-preview render host (suppressing Q-5-12)
    // and takes no attribution; decks now get both.
    //
    // `attributionJson` is produced by `useAttribution`; `null` is
    // byte-identical to the no-attribution path.
    const result = await renderPageInProjectWithAttribution(
      options.documentPath,
      undefined,
      options.attributionJson,
      options.captureGzJson,
      true,
      { captureUntransformedAst: options.captureUntransformedAst },
    );
    const allDiagnostics: Diagnostic[] = [
      ...(result.diagnostics ?? []),
      ...(result.warnings ?? []),
    ];

    if (result.success) {
      const astJson = result.ast_json;
      if (astJson === undefined) {
        return {
          success: false,
          error: 'preview render succeeded but produced no ast_json — backend bug',
          diagnostics: allDiagnostics,
        };
      }
      // Three-way themeFingerprint mapping:
      //   - present string ⇒ theme present, pass through
      //   - field absent on RenderResponse ⇒ render succeeded with no
      //     theme intended ⇒ explicit clear (`null`)
      // The render-failure branch below omits the field entirely so
      // last-good fingerprint state is preserved.
      const themeFingerprint = result.theme_fingerprint ?? null;
      return {
        success: true,
        astJson,
        untransformedAstJson: result.untransformed_ast_json,
        diagnostics: allDiagnostics,
        themeFingerprint,
        comments: result.comments ?? [],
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
      };
    }
  }

  // q2-debug / q2-slides path: parse-only, no transform pipeline.
  // Attribution provider is installed when attributionJson is non-null.
  const result = await parseQmdToAstWithAttribution(
    qmdContent,
    options.attributionJson,
  );

  // Collect all diagnostics from both success and error paths
  const allDiagnostics: Diagnostic[] = [
    ...(result.diagnostics ?? []),
    ...(result.warnings ?? []),
  ];

  if (result.success) {
    return {
      success: true,
      astJson: result.ast,
      diagnostics: allDiagnostics,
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
    };
  }
}

/**
 * G22: commit-status indicator — a translucent "glass" status dot in the
 * preview's bottom-right corner that glows out of the page and fades to nothing.
 *
 *   pending  → amber  (commit going out)
 *   change   → green  (real diff written)
 *   spurious → blue   (no-op round-trip — the false-dirty bug class)
 *   error    → (not lit here; the error pill takes over the corner)
 *
 * Modern / non-skeuomorphic: no bezel, no fixture, no persistence. The dot is
 * defined by LIGHT not by a housing — a colored radial bloom, a thin colored
 * glass rim, and a `backdrop-filter` refraction — so it reads on a white page
 * now and on a dark background later. Idle → opacity 0 (gone). Lit states bloom
 * in (scale + fade) and dim back out; only the attention state (blue) pulses.
 */
const COMMIT_BULB_CSS = `
@keyframes q2-bulb-pulse {
  0%, 100% { opacity: 0.84; }
  50% { opacity: 1; }
}
.q2-commit-bulb {
  position: absolute;
  /* Sits in the bottom-right corner where the error pill appears, so on error
     the pill visually replaces the bulb. */
  bottom: 20px;
  right: 20px;
  width: 13px;
  height: 13px;
  border-radius: 50%;
  background: radial-gradient(circle at 50% 45%, var(--c-bright) 0%, var(--c-soft) 58%, transparent 100%);
  border: 1px solid var(--c-rim);
  backdrop-filter: blur(3px) saturate(1.4);
  -webkit-backdrop-filter: blur(3px) saturate(1.4);
  box-shadow: 0 0 var(--c-glow-blur) var(--c-glow-spread) var(--c-glow);
  opacity: var(--bulb-opacity);
  transform: scale(var(--bulb-scale));
  transition:
    opacity 300ms ease,
    box-shadow 220ms ease,
    background 220ms ease,
    border-color 220ms ease,
    transform 300ms cubic-bezier(0.2, 0.7, 0.3, 1.3);
  pointer-events: none;
  z-index: 50;
  will-change: opacity, transform;
}
/* Gentle, slow breath — only the attention state (blue) pulses. */
.q2-commit-bulb[data-pulse="1"] { animation: q2-bulb-pulse 1.5s ease-in-out infinite; }
`;

export function CommitStatusBulb({
  status,
}: {
  status: 'idle' | 'pending' | 'change' | 'spurious' | 'error';
}) {
  // RGB triples + per-state "loudness" — green (a normal change) is quiet; blue
  // (spurious) glows harder, pulses, and lingers so it pulls the eye. Derived
  // from one hue so it carries to light and dark backgrounds.
  //
  // 'error' is intentionally NOT lit here: on error the bulb hands off to the
  // error pill (PreviewErrorOverlay), which appears in the same corner — see the
  // render below where the bulb is suppressed while a commit error is showing.
  const PALETTE: Record<
    'pending' | 'change' | 'spurious',
    { rgb: string; glowA: number; blur: string; spread: string; pulse: boolean; title: string }
  > = {
    pending: { rgb: '255,160,30', glowA: 0.42, blur: '9px', spread: '0px', pulse: false, title: 'Committing…' },
    change: { rgb: '40,200,100', glowA: 0.36, blur: '8px', spread: '0px', pulse: false, title: 'Change committed' },
    spurious: { rgb: '60,140,255', glowA: 0.6, blur: '13px', spread: '1px', pulse: true, title: 'No change (spurious edit)' },
  };
  const on = status === 'pending' || status === 'change' || status === 'spurious';
  const p = on ? PALETTE[status] : null;
  const rgb = p?.rgb ?? '128,128,128';
  return (
    <>
      <style>{COMMIT_BULB_CSS}</style>
      <div
        className="q2-commit-bulb"
        data-pulse={p?.pulse ? '1' : undefined}
        title={p?.title}
        style={
          {
            '--c-bright': `rgba(${rgb},0.92)`,
            '--c-soft': `rgba(${rgb},0.30)`,
            '--c-rim': `rgba(${rgb},0.55)`,
            '--c-glow': `rgba(${rgb},${p?.glowA ?? 0})`,
            '--c-glow-blur': p?.blur ?? '0px',
            '--c-glow-spread': p?.spread ?? '0px',
            // No persistence: idle fades to nothing and shrinks slightly so lit
            // states bloom back in.
            '--bulb-opacity': on ? 1 : 0,
            '--bulb-scale': on ? 1 : 0.55,
          } as CSSProperties
        }
      />
    </>
  );
}

// One object for "no identities": a fresh `{}` per render would re-run the
// attribution effects, which set state, on every render.
const NO_IDENTITIES: Record<string, ActorIdentity> = {};

export default function ReactPreview({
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
  onCommentsChange,
  onAstChange,
  currentSlideIndex,
  onSlideChange,
  onContentRewrite,
  onRegisterReplayScroll,
  onRegisterRestoreScroll,
  format,
  identities,
  captures,
  attributionOn,
  attributionHeads,
  attributionBranchId,
  commentsMode,
  renderComponents,
  onAttributionGeneratingChange,
}: PreviewProps) {
  // Preview state machine for error handling
  const [previewState, setPreviewState] = useState<PreviewState>('START');
  const [currentError, setCurrentError] = useState<CurrentError | null>(null);
  // Persist the error-overlay collapsed state in localStorage. The
  // overlay itself is package-internal in @quarto/preview-renderer and
  // takes the value via props (controlled component).
  const [errorOverlayCollapsed, setErrorOverlayCollapsed] = usePreference('errorOverlayCollapsed');
  // P3.2: nesting-cursor mode preference (default-ON). With editing enabled,
  // the nestedEditBuffers memo below calls regenerateNestedBuffers to produce
  // a per-siKey clean QMD buffer table; read mode or nesting-off skips that
  // WASM pass completely.
  const [unlockNestingCursor] = usePreference('unlockNestingCursor');
  // bd-j1nto6eq: rich-text editor preference (default-ON), forwarded to the
  // q2-preview iframe so editable paragraphs/headings open the tiptap editor
  // instead of the monospaced textarea.
  const [richText] = usePreference('richText');
  // bd-ew0vak6b: the bottom-bar Edit pill. Off ⇒ no content edit surface in
  // the iframe (`editingDisabled`), and `handleSetAst` below drops any content
  // edit that still arrives (defense in depth, mirroring the q2-preview SPA).
  // Comments keep working (GH #973).
  const [previewEditing] = usePreference('previewEditing');
  // Track previewState in a ref for use in callbacks
  const previewStateRef = useRef<PreviewState>('START');
  useEffect(() => {
    previewStateRef.current = previewState;
  }, [previewState]);

  // Compound render-result state: AST JSON, pre-pipeline AST, and the
  // QMD content that was used to produce this render generation.
  // Keeping them in one object guarantees they are always in sync —
  // the byte offsets in astJson / untransformedAstJson belong to
  // renderedContent and nowhere else.
  const [rendered, setRendered] = useState<{
    astJson: string | null;
    untransformedAstJson: string | null;
    renderedContent: string;
  }>({ astJson: null, untransformedAstJson: null, renderedContent: '' });

  // P3.2: gated nested buffer table. Delegates to computeNestedEditBuffers
  // (the exported pure helper) so the gating logic has a single testable
  // source of truth. Returns EMPTY_NESTED_BUFFERS (a module-level constant)
  // in read mode, when unlockNestingCursor is off, or when either render input
  // is missing, keeping the iframe effect dep referentially stable across renders.
  const nestedEditBuffers = useMemo(
    () =>
      computeNestedEditBuffers(
        previewEditing && (unlockNestingCursor ?? true),
        rendered.renderedContent,
        rendered.untransformedAstJson,
        regenerateNestedBuffers,
      ),
    [previewEditing, unlockNestingCursor, rendered.renderedContent, rendered.untransformedAstJson],
  );

  // Scroll sync (editor ↔ preview). Mirrors `Preview.tsx`: the q2-preview
  // iframe exposes `scrollToLine` / `getScrollRatio` via this handle, and
  // forwards its own scroll event through `handlePreviewScroll`. Preview→
  // editor clicks use `revealEditorLine` instead of `handlePreviewClick`'s
  // scroll-ratio path (click-to-editor-scroll, D1/D3): q2-preview's click
  // opens an inline editor in the preview itself, so this is a plain
  // scroll-into-view keyed off `data-loc`, not a focus-gated ratio match.
  // `handlePreviewClick` stays in `useScrollSync` for the HTML preview
  // (`Preview.tsx`), which keeps wiring it unchanged. Only the q2-preview
  // format wires this hook at all; other React formats (q2-debug, slides)
  // leave the handle unattached.
  const previewScrollRef = useRef<Q2PreviewIframeHandle>(null);

  const { handlePreviewScroll, revealEditorLine, handleAstRendered, scrollToLineDeferred, scrollToLineAfterRender } = useScrollSync({
    editorRef,
    scrollPreviewToLine: (line: number) => {
      previewScrollRef.current?.scrollToLine(line);
    },
    getPreviewScrollRatio: () => {
      return previewScrollRef.current?.getScrollRatio() ?? null;
    },
    enabled: scrollSyncEnabled && editorReady,
    restoreEnabled: scrollSyncEnabled,
    editorHasFocusRef,
    deferToRender: true,
    onExplicitEditorNavigation,
  });

  // Register the deferred scroll-to-line with the parent (Editor.tsx) so
  // replay scrubbing scrolls the preview to the changed line through the same
  // render-deferred mechanism as normal q2-preview editing.
  useEffect(() => {
    onRegisterReplayScroll?.((line: number) => {
      scrollToLineDeferred(line);
    });
  }, [onRegisterReplayScroll, scrollToLineDeferred]);

  useEffect(() => {
    onRegisterRestoreScroll?.(scrollToLineAfterRender);
  }, [onRegisterRestoreScroll, scrollToLineAfterRender]);

  // Three-way theme fingerprint (Plan 2A item 11):
  //   `undefined` → pre-first-render or render failed; iframe keeps
  //                 last-good styling.
  //   `null`      → render succeeded with no theme intended; iframe
  //                 clears its `<link data-q2-theme>`.
  //   string      → render succeeded with a theme of this fingerprint.
  // Render failures intentionally do not call `setThemeFingerprint`,
  // preserving the last-good value across transient errors so that
  // editing in the YAML doesn't strip Bootstrap mid-edit.
  const [themeFingerprint, setThemeFingerprint] = useState<
    string | null | undefined
  >(undefined);

  // Phase 5 — q2-debug attribution producer wiring.
  //
  // `useAttribution` returns the JSON payload (`{ runs, identities }`)
  // for `parseQmdToAstWithAttribution`. The hook short-circuits when
  // `enabled` is false (Attribution toggle off), in which case the
  // payload stays `null` and the WASM call falls through to the
  // byte-identical no-attribution path.
  //
  // `enabled` is driven by the session-only `attributionOn` prop owned
  // by `Editor.tsx`, surfaced as the Attribution toggle in the replay
  // bar. `identities` is the Automerge actor → display-name/colour
  // table threaded down from `Editor.tsx`; missing entries fall back
  // to the hook's `(actor.slice(0, 8), actorColor(fnv1aHex8(actor)))`
  // so the Phase 6 producer invariant always holds.
  const {
    payload: attributionPayload,
    generating: attributionGenerating,
    pending: attributionPending,
  } = useAttribution({
    enabled: attributionOn,
    filePath: currentFile?.path ?? null,
    sourceText: content,
    identities: identities ?? NO_IDENTITIES,
    atHeads: attributionHeads,
    branchId: attributionBranchId,
  });

  // Surface the hook's generating flag to the Attribution pill in the
  // replay bar. Cleanup emits `false` on unmount so switching to a
  // non-q2 file (where ReactPreview tears down) clears the indicator.
  useEffect(() => {
    onAttributionGeneratingChange?.(attributionGenerating);
    return () => onAttributionGeneratingChange?.(false);
  }, [attributionGenerating, onAttributionGeneratingChange]);

  // bd-sfet3264 (Phase 1D): recorded engine capture for the active document.
  //
  // The `captures` sidecar (threaded down from App.tsx) maps each path to a
  // CaptureRef pointing at a capture binary doc. `useActiveCaptureBytes` fetches
  // the active file's capture bytes so `doRender` can splice the recorded engine
  // output into the AST; a freshly-arrived capture updates `captureBytes`, a
  // render input below, so the preview re-renders to show executed output. The
  // same hook feeds the default `format: html` renderer (`Preview`).
  const captureBytes = useActiveCaptureBytes(captures, currentFile?.path);

  // Debounce rendering
  const renderTimeoutRef = useRef<number | null>(null);
  const lastContentRef = useRef<string>('');

  // G22: commit-status indicator. Every commit channel (text / subtree /
  // nesting) funnels through handleSetAst, so we classify the outcome there and
  // drive ONE bulb overlay from a single status state — no per-site plumbing.
  const [commitStatus, setCommitStatus] = useState<
    'idle' | 'pending' | 'change' | 'spurious' | 'error'
  >('idle');
  const commitStatusTimerRef = useRef<number | null>(null);
  const commitPendingSinceRef = useRef<number>(0);
  // G22: the message for a rejected commit, surfaced in the existing
  // PreviewErrorOverlay. Persists until the next SUCCESSFUL commit.
  const [commitError, setCommitError] = useState<string | null>(null);
  // emil.js deck editing: bumped to make the deck drop a refused edit, and
  // the document text this editor last wrote from a deck edit.
  const [emilRevertEpoch, setEmilRevertEpoch] = useState(0);
  const lastEmilWriteRef = useRef<string | null>(null);

  // Light the bulb amber when a commit goes out.
  const beginCommitStatus = useCallback(() => {
    if (commitStatusTimerRef.current !== null) clearTimeout(commitStatusTimerRef.current);
    commitPendingSinceRef.current = Date.now();
    setCommitStatus('pending');
  }, []);

  // applyNodeEdit is synchronous, so hold 'pending' a minimum so it is visible,
  // then flip to the result colour, then auto-clear to idle.
  const settleCommitStatus = useCallback(
    (result: 'change' | 'spurious' | 'error') => {
      const MIN_PENDING_MS = 200;
      // Loudness via dwell time: a normal change blinks briefly; a spurious /
      // rejected commit lingers longer so it draws the eye.
      const HOLD_MS = { change: 450, spurious: 1100, error: 1700 }[result];
      const elapsed = Date.now() - commitPendingSinceRef.current;
      const delay = Math.max(0, MIN_PENDING_MS - elapsed);
      if (commitStatusTimerRef.current !== null) clearTimeout(commitStatusTimerRef.current);
      commitStatusTimerRef.current = window.setTimeout(() => {
        setCommitStatus(result);
        commitStatusTimerRef.current = window.setTimeout(() => {
          setCommitStatus('idle');
          commitStatusTimerRef.current = null;
        }, HOLD_MS);
      }, delay);
    },
    [],
  );

  useEffect(() => () => {
    if (commitStatusTimerRef.current !== null) clearTimeout(commitStatusTimerRef.current);
  }, []);

  const projectLinkPolicy = useMemo(() => ({
    currentFilePath: currentFile?.path ?? '',
    projectFilePaths: files.map((file) => file.path),
    allowCreateDocument: onOpenNewFileDialog !== undefined,
  }), [currentFile?.path, files, onOpenNewFileDialog]);

  // Handler for cross-document navigation
  const handleNavigateToDocument = useCallback(
    (targetPath: string, anchor: string | null) => {
      const file = files.find(
        (f) => f.path === targetPath || '/' + f.path === targetPath
      );

      if (file) {
        // Existing file - switch to it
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

  // Render function that uses WASM when available
  // Implements state machine transitions for error handling:
  // - On success: always transition to GOOD, swap to new content
  // - On error from START/ERROR_AT_START: show full error page
  // - On error from GOOD/ERROR_FROM_GOOD: keep last good AST, show overlay
  const doRenderWithStateManagement = useCallback(async (qmdContent: string, documentPath?: string) => {
    lastContentRef.current = qmdContent;

    let result: RenderResult;
    try {
      result = await doRender(qmdContent, {
        scrollSyncEnabled,
        documentPath,
        format,
        attributionJson: attributionPayload,
        captureGzJson: captureBytes,
        captureUntransformedAst: previewEditing || (commentsMode ?? 'show') !== 'hide',
      });
    } catch (err) {
      // bd-r8iqmg2f: a render a newer edit superseded while it was still
      // queued never runs; it settles with a RenderSupersededError
      // rejection, and the superseding render owns the state machine —
      // drop silently. Name-matched (not instanceof) so partial
      // vi.mock('@quarto/preview-runtime') doubles, which omit the
      // class, cannot break the check.
      if (err instanceof Error && err.name === 'RenderSupersededError') {
        return;
      }
      throw err;
    }
    if (qmdContent !== lastContentRef.current) {
      // A newer edit superseded this render while it was in flight; drop
      // the stale result (finding 2's second line of defense). Since
      // bd-r8iqmg2f's latest-wins queue, superseded QUEUED renders never
      // execute and arrive as the rejection handled above, so this guard
      // now fires only for the render that was IN FLIGHT when the edit
      // landed (the wasted work already happened, which
      // `render.started/completed` counts).
      perfMark('render.discarded-stale');
      return;
    }

    // Update diagnostics
    onDiagnosticsChange(result.diagnostics);
    setCurrentError(result.success ? null : {
      message: result.error!,
      diagnostics: result.diagnostics,
    });

    if (result.success) {
      // Success: transition to GOOD state from any state
      setPreviewState('GOOD');
      // Update compound render-result state: AST, pre-pipeline AST, and
      // the QMD content snapshot whose byte offsets match these ASTs.
      setRendered({
        astJson: result.astJson,
        untransformedAstJson: result.untransformedAstJson ?? null,
        renderedContent: qmdContent,
      });
      // Apply theme fingerprint if the render produced one. Only the
      // success branch calls this — render failures preserve the
      // last-good fingerprint across transient errors (Plan 2A item
      // 11 three-way semantics).
      if (result.themeFingerprint !== undefined) {
        setThemeFingerprint(result.themeFingerprint);
      }
      // Outstanding-comment count for the toolbar badge. Only
      // preview-pipeline renders carry the field; failures and
      // parse-only formats leave the last-good count in place.
      if (result.comments !== undefined) {
        onCommentsChange?.(result.comments);
      }
      // Notify parent of AST change
      onAstChange?.(result.astJson);
    } else {
      // Set current error for overlay
      const currentState = previewStateRef.current;
      if (currentState === 'START' || currentState === 'ERROR_AT_START') {
        // No good render yet - show full error page
        setPreviewState('ERROR_AT_START');
        // setAst(''); // Clear AST on error
        onAstChange?.(null);
      } else {
        // Was GOOD or ERROR_FROM_GOOD - keep last good AST, show overlay
        // DON'T update AST content
        setPreviewState('ERROR_FROM_GOOD');
      }
    }
  }, [scrollSyncEnabled, onDiagnosticsChange, onCommentsChange, onAstChange, format, attributionPayload, captureBytes, previewEditing, commentsMode]);

  // Immediate render update (no debounce)
  const updatePreview = useCallback(async (newContent: string, documentPath?: string) => {
    if (renderTimeoutRef.current) {
      clearTimeout(renderTimeoutRef.current);
    }
    await doRenderWithStateManagement(newContent, documentPath);
  }, [doRenderWithStateManagement]);

  // Re-render when the active page's content changes, a sibling file's
  // content changes, scroll sync is toggled, or a new attribution payload
  // arrives.
  //
  // `fileContents` (bd-4jjckvwt) gets a fresh Map identity on every
  // Automerge edit (App.tsx), so depending on it makes a sibling edit —
  // most importantly `_brand.yml` / `_quarto.yml` / `_metadata.yml`
  // arriving via sync — re-render the active document. Without it, a
  // brand/theme change underneath the deck never recompiled the theme CSS
  // until a manual reload. This matches the HTML path's effect in
  // `Preview.tsx` (Phase 9 Decision 6). `updatePreview` here is
  // debounce-free, but renders pass through preview-runtime's serial
  // queue, which coalesces queued renders latest-wins (bd-r8iqmg2f), and
  // `doRenderWithStateManagement`'s `lastContentRef` guard discards the
  // stale result of the one render that was in flight — so a burst
  // settles on the latest content.
  useEffect(() => {
    async function renderPreview() {
      // Authors overlay on, replay seek: wait for the step's attribution, so
      // it is drawn once and never with the runs of another text. The effect
      // runs again when `attributionPending` clears.
      if (attributionPending) return;
      const fxT0 = perfNow();
      // Pass document path as-is from Automerge (e.g., "index.qmd" or "docs/index.qmd").
      const rendering = updatePreview(content, currentFile?.path);
      perfSegment('effect.react-preview-rerender', fxT0);
      await rendering;
    }
    void renderPreview();
  }, [
    content,
    fileContents,
    updatePreview,
    scrollSyncEnabled,
    currentFile?.path,
    onDiagnosticsChange,
    attributionPayload,
    attributionPending,
    captureBytes,
  ]);

  // Reset preview state when file changes
  const [previousPath, setPreviousPath] = useState(currentFile?.path);
  if (previousPath !== currentFile?.path) {
    setPreviousPath(currentFile?.path);
    setPreviewState('START');
    setCurrentError(null);
  }

  // Handler for AST modifications - converts AST back to QMD and updates content.
  //
  // For q2-preview: expects a PreviewNodeEditPayload carrying the
  // destination SourceInfo value and modified subtree; routes through
  // apply_node_edit using the retained untransformedAst (Phase 4).
  //
  // For other formats (q2-debug, q2-slides): expects a full PandocAST
  // and calls incrementalWriteQmd as before.
  const handleSetAst = useCallback(
    (newAst: unknown) => {
      if (usesPreviewPipeline(format)) {
        const edit = newAst as PreviewNodeEditPayload;
        if (!edit.__isPreviewNodeEdit) {
          console.warn(
            'q2-preview setAst: expected PreviewNodeEditPayload; got',
            newAst,
          );
          return;
        }
        // bd-ew0vak6b: read-only mode never writes. The iframe renders no
        // edit surface while editing is off, but a payload can still be in
        // flight from a session that was open when the pill was flipped.
        // Comments are exempt: the pill governs content editing, and adding
        // or resolving a comment stays available in read mode (GH #973).
        const isCommentEdit = edit.channel === 'subtree' && edit.scope === 'comment';
        if (!previewEditing && !isCommentEdit) return;
        if (edit.channel === 'emiljs') {
          // An edit made in an emil.js deck (`format: emiljs`). The deck's
          // Markdown before and after, with the source map of the render
          // that wrote it, go to the reverse pass, which answers with the
          // document's new text or with why the edit has no place in it.
          beginCommitStatus();
          const refuse = (message: string) => {
            settleCommitStatus('error');
            setCommitError(message);
            // The deck shows an edit the document does not have: put it back.
            setEmilRevertEpoch((epoch) => epoch + 1);
          };
          const outcome = resolveEmilDeckEdit({
            edit,
            liveContent: content,
            renderedContent: rendered.renderedContent,
            lastWrite: lastEmilWriteRef.current,
            reverse: emiljsReverse,
          });
          if (outcome.kind === 'refuse') {
            refuse(outcome.message);
            return;
          }
          lastEmilWriteRef.current = outcome.qmd;
          settleCommitStatus(classifyCommitOutcome(outcome.qmd, rendered.renderedContent));
          setCommitError(null);
          onContentRewrite(outcome.qmd);
          return;
        }
        if (!rendered.untransformedAstJson) {
          console.warn(
            'q2-preview setAst: no untransformedAstJson retained; render first',
          );
          return;
        }
        // G22: a commit is going out — light the bulb amber.
        beginCommitStatus();
        try {
          let modifiedSubtreeJson: string;
          if (edit.channel === 'text') {
            // Text channel: parse raw QMD → Pandoc JSON → apply_node_edit.
            const parseResult = parseQmdContentSync(edit.newText);
            if (!parseResult.success || !parseResult.ast) {
              console.error('parse_qmd_content failed:', parseResult.error);
              settleCommitStatus('error'); // G22: parse rejected
              setCommitError(`Edit could not be parsed: ${parseResult.error ?? 'unknown error'}`);
              return;
            }
            modifiedSubtreeJson = parseResult.ast;
          } else {
            // Subtree channel: render-component already produced Pandoc JSON.
            modifiedSubtreeJson = edit.modifiedSubtreeJson;
          }
          // Use rendered.renderedContent so byte offsets match the AST's
          // generation, not the live editor content (which may have changed).
          const newQmd = applyNodeEdit(
            rendered.renderedContent,
            rendered.untransformedAstJson,
            edit.destinationSourceInfoJson,
            modifiedSubtreeJson,
          );
          // G22: a commit that round-trips to identical QMD is a SPURIOUS edit
          // (the false-dirty bug class) — surface it instead of silently writing.
          settleCommitStatus(classifyCommitOutcome(newQmd, rendered.renderedContent));
          setCommitError(null); // G22: a successful commit clears the prior error
          onContentRewrite(newQmd);
        } catch (err) {
          console.error('apply_node_edit failed:', err);
          settleCommitStatus('error'); // G22: apply rejected
          setCommitError(`Edit could not be applied: ${err instanceof Error ? err.message : String(err)}`);
        }
        return;
      }
      try {
        const newQmd = incrementalWriteQmd(content, newAst as Parameters<typeof incrementalWriteQmd>[1]);
        onContentRewrite(newQmd);
      } catch (err) {
        console.error('Failed to write AST back to QMD:', err);
      }
    },
    [content, onContentRewrite, format, rendered.untransformedAstJson, rendered.renderedContent, beginCommitStatus, settleCommitStatus, previewEditing],
  );

  return (
    <div style={{ height: '100%', display: 'flex', flexDirection: 'column', position: 'relative' }}>
      {/* Bulb lives in the same bottom-right corner as the error pill; while a
          commit error is showing, the pill replaces the bulb (bulb → idle). */}
      <CommitStatusBulb status={commitError ? 'idle' : commitStatus} />
      <div style={{ flex: 1, position: 'relative', overflow: 'hidden', background: '#f4f4f4' }}>
        {rendered.astJson && (previewState === 'GOOD' || previewState === 'ERROR_FROM_GOOD') ? (
          <ProjectLinkPolicyProvider value={projectLinkPolicy}>
            <ReactRenderer
              astJson={rendered.astJson}
              currentFilePath={currentFile?.path ?? ''}
              files={files}
              fileContents={fileContents}
              onNavigateToDocument={handleNavigateToDocument}
              setAst={handleSetAst}
              currentSlideIndex={currentSlideIndex}
              onSlideChange={onSlideChange}
              format={format}
              themeFingerprint={themeFingerprint}
              renderedContent={rendered.renderedContent}
              untransformedAstJson={rendered.untransformedAstJson}
              emilRevertEpoch={emilRevertEpoch}
              currentActor={getAuthorId()}
              commentsMode={commentsMode}
              renderComponents={renderComponents}
              unlockNestingCursor={unlockNestingCursor}
              richText={richText}
              editingDisabled={!previewEditing}
              nestedEditBuffers={nestedEditBuffers}
              scrollHandleRef={previewScrollRef}
              onPreviewScroll={handlePreviewScroll}
              onPreviewClickAtLine={revealEditorLine}
              onAstRendered={handleAstRendered}
            />
          </ProjectLinkPolicyProvider>
        ) : previewState === 'ERROR_AT_START' && currentError ? (
          <div style={{ padding: '20px', color: 'red' }}>
            <strong>Render Error</strong>
            <pre style={{ marginTop: '10px', whiteSpace: 'pre-wrap' }}>
              {stripAnsi(currentError.message)}
            </pre>
          </div>
        ) : undefined}
      </div>
      {/* Error overlay shown when error occurs after successful render */}
      <PreviewErrorOverlay
        error={currentError ?? (commitError ? { message: commitError } : null)}
        visible={previewState === 'ERROR_FROM_GOOD' || commitError != null}
        collapsed={errorOverlayCollapsed}
        onToggleCollapsed={setErrorOverlayCollapsed}
      />
    </div>
  );
}
