import type { ResolvePandocFormatsResponse } from '@quarto/preview-runtime';
import { LATEX_PDF_KEY, LATEX_SOURCE_KEY, TYPST_PDF_KEY } from '../../pandoc/formatKeys';
import { resolveEditorRuntime } from '../../services/editorRuntime';

/**
 * What `PreviewRouter` mounts for a document (pandoc-host H5, design D8.4/D8.7). An enum so a
 * later "pdf-preview" mode fits.
 *
 * - `react`: `ReactPreview` renders `format` (the `q2-*` pseudo-formats, `revealjs`, `html`).
 * - `dom`: the full-DOM `Preview` (MorphIframe) renders the HTML pipeline's output.
 * - `download`: the document's own format cannot be previewed but pandoc.wasm (or the native
 *   render in the embed) can produce it: no preview, a "Download <type>" button.
 * - `pdf`: the document's own format is a PDF artifact (`typst-pdf`, compiled in the browser or by the native
 *   route; `latex-pdf`, native route only): the pdf.js viewer (the third kind of preview iframe) shows it.
 * - `source`: the document's own format is the TeX source (`latex`), and the host can show it read-only (the embed's
 *   native route): the `.tex` source view.
 * - `neither`: nothing can show or produce it: no preview, the control is disabled and
 *   the pane says why.
 */
export type PreviewMode =
  | { mode: 'react'; format: string }
  | { mode: 'dom' }
  | { mode: 'download'; formatKey: string }
  | { mode: 'pdf'; formatKey: string }
  | { mode: 'source'; formatKey: string }
  | { mode: 'unsupported'; formatKey: string }
  | { mode: 'neither'; formatKey: string };

export type FormatClassResolver = (path: string) => ResolvePandocFormatsResponse | null;

export interface ClassifyDeps {
  /** The Rust-owned project-aware resolver (`resolvePandocFormats`). */
  resolve: FormatClassResolver;
  /** True when "Download as" can produce this format key in this build. */
  canDownload: (formatKey: string) => boolean;
  /** True when this build can preview PDF (browser chain, or the embed's native route), so a `pdf` document gets the viewer. */
  canPreviewPdf?: () => boolean;
  /** True when this build can show the TeX source view (the embed's native route). */
  canViewSource?: () => boolean;
}

/**
 * Decide which preview `PreviewRouter` mounts for the document at `path`. TypeScript decides
 * nothing about the format: the Rust resolver (project-aware, chapter scope, reading the editor
 * buffer through `deps.resolve`) returns the document's own `key`, its `class` and the
 * `pseudoFormat` the live preview renders it with, and this maps them to a mode.
 *
 * - `pseudoFormat` set (`html` → `q2-preview`, `revealjs`, the `q2-*` formats): `react`.
 *   This is the JS half of the `q2 preview` default-format substitution
 *   (`preview_pseudo_format` in `quarto-core`); the render half is `ReactPreview` passing
 *   `preferPreviewFormat` to the WASM so the pipeline applies the same mapping.
 * - `q2-html-render` is the explicit opt-out into the full-DOM renderer (`dom`).
 * - Otherwise the class of the resolved `key` decides: `preview` (extension formats such as
 *   `acm-html`, unknown keys) keeps the full-DOM renderer, `download` becomes the click-only
 *   download mode (or the `pdf` viewer for a PDF artifact key) when this build can produce it,
 *   `neither` mounts neither preview.
 *
 * Never reads `formats[0]`: with a requested format that is not declared it would be wrong.
 */
/**
 * Preview pseudo-formats that render as a reveal deck. The resolver reports
 * `revealjs` for a `format: revealjs` document and passes an explicit
 * `format: q2-slides` through unchanged (`preview_pseudo_format` in
 * crates/quarto-core/src/pandoc_request/formats.rs); both drive
 * `RevealDeck`, so slide-only UI (thumbnails, printing) keys off this.
 */
export function isSlidesFormat(format: string | null): boolean {
  return format === 'revealjs' || format === 'q2-slides';
}

const LOCAL_PREVIEW_KEYS = new Set(['html', 'q2-preview', 'revealjs', 'q2-dashboard', 'q2-slides', 'emiljs', 'q2-emiljs']);
const LOCAL_REACT_FORMATS = new Set(['q2-preview', 'revealjs', 'q2-dashboard', 'q2-slides', 'q2-emiljs']);

export function classifyPreviewMode(path: string | undefined, deps: ClassifyDeps): PreviewMode {
  const localEditor = resolveEditorRuntime().kind === 'local-editor';
  const unsupported = (formatKey: string): PreviewMode => ({ mode: 'unsupported', formatKey });
  if (!path) return localEditor ? unsupported('unknown') : { mode: 'dom' };
  const resolved = deps.resolve(path);
  if (!resolved || !resolved.success) return localEditor ? unsupported('unknown') : { mode: 'dom' };
  if (resolved.key === 'q2-html-render') return localEditor ? unsupported(resolved.key) : { mode: 'dom' };
  if (resolved.pseudoFormat) {
    if (localEditor) {
      return LOCAL_PREVIEW_KEYS.has(resolved.key) && LOCAL_REACT_FORMATS.has(resolved.pseudoFormat)
        ? { mode: 'react', format: resolved.pseudoFormat }
        : unsupported(resolved.key);
    }
    return { mode: 'react', format: resolved.pseudoFormat };
  }
  switch (resolved.class) {
    case 'preview':
      return localEditor ? unsupported(resolved.key) : { mode: 'dom' };
    case 'download':
      // `latex-pdf` resolves as `download` only where the native route exists (the resolver's host capability), so the
      // resolver is the authority and the menu allow-list is not consulted; the typst row still must be downloadable.
      if (resolved.key === LATEX_PDF_KEY && deps.canPreviewPdf?.()) return { mode: 'pdf', formatKey: LATEX_PDF_KEY };
      // Likewise `latex` is a `download` only where the native route exists; the source view needs that route too.
      if (resolved.key === LATEX_SOURCE_KEY && deps.canViewSource?.()) return { mode: 'source', formatKey: LATEX_SOURCE_KEY };
      if (resolved.key === TYPST_PDF_KEY && deps.canDownload(TYPST_PDF_KEY) && deps.canPreviewPdf?.()) return { mode: 'pdf', formatKey: TYPST_PDF_KEY };
      if (deps.canDownload(resolved.key)) return { mode: 'download', formatKey: resolved.key };
      return localEditor ? unsupported(resolved.key) : { mode: 'dom' };
    case 'neither':
      return { mode: 'neither', formatKey: resolved.key };
  }
}
