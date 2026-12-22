/**
 * The third preview kind (pandoc-host H9): a document whose own format is `pdf` is compiled in the
 * browser (pandoc.wasm, then the typst worker) and shown in the pdf.js viewer, in the slot the react and
 * full-DOM previews use. It recompiles on edit (debounced) through its own `DownloadController`, so
 * the top bar's "Download as" status is untouched, and a recompile reopens in place, keeping the
 * reader's page and zoom (`pdfViewer.ts`).
 *
 * The first compile fetches about 33 MB, so until a PDF exists the pane shows a spinner with the
 * fetch progress. A failed compile keeps the last PDF that compiled on screen under an error banner.
 *
 * In the `q2 preview --ui editor` embed there is no pandoc.wasm or typst worker: the same pane asks the
 * server's `POST /api/preview/pdf` (native pandoc and typst) with the editor's current text, and the
 * server drops a superseded request, so there is no warm pool to acquire.
 */
import { useEffect, useRef, useState } from 'react';
import { createNativePdfPreviewController, createPdfPreviewController, formatByKey, withOutputExt } from '../../pandoc/downloadService';
import { isWasmReady, resolvePandocFormats } from '@quarto/preview-runtime';
import { isPreviewEmbed, pandocWarmEnabled } from '../../pandoc/featureFlag';
import type { DownloadController, DownloadStatus } from '../../pandoc/downloadController';
import { workingText } from '../../pandoc/downloadText';
import { texStatusText } from '@quarto/preview-runtime/texProgress';
import { mountPdfViewer } from '../../pandoc/pdfViewer';
import { DiagnosticList } from '../DownloadAsControl';
import { pdfPreview } from '../../strings';
import LoadingIndicator from '../Loading';
import '../DownloadAsControl.css';
import './PdfPreviewPane.css';
import { TYPST_PDF_KEY } from '../../pandoc/formatKeys';
import { bookScopeMetadata } from '../../pandoc/bookScope';

/** Edits closer together than this share one compile (the pandoc step alone is 0.2-0.3 s). */
export const PDF_PREVIEW_DEBOUNCE_MS = 500;

/**
 * The warm path's debounce. H10a Task 0(f) derived the warm whole refresh (request, fonts, pandoc, compile,
 * viewer) at 344 ms in Chromium and 424 ms in WebKit, above the 200 ms bar that would have allowed 250 ms, so
 * it stays at 500 ms: a shorter debounce would mostly start renders that overlap their predecessors.
 */
export const PDF_PREVIEW_WARM_DEBOUNCE_MS = 500;

export default function PdfPreviewPane({
  path,
  content,
  projectKey,
  captureDocId,
  debounceMs,
  warm: warmOverride,
  formatKey = TYPST_PDF_KEY,
}: {
  path: string | null;
  content: string;
  /** The project the path belongs to: the pane stays mounted when the project changes, and two projects can share a path. */
  projectKey?: string;
  /** The page's recorded capture (the sidecar's doc id): spliced into the render, and a fresh one re-renders. Keyed on the id, not the bytes. */
  captureDocId?: string;
  debounceMs?: number;
  /** A test seam: overrides the build-time flag (the harness compares both paths in one bundle). */
  warm?: boolean;
  /** The PDF artifact this pane previews: `typst-pdf` (default) or `latex-pdf`; it names the row the controller starts. */
  formatKey?: string;
}) {
  // The flag is a build-time constant: one reading per mount, so the pane never changes path while it lives.
  const [warm] = useState(() => warmOverride ?? pandocWarmEnabled());
  const wait = debounceMs ?? (warm ? PDF_PREVIEW_WARM_DEBOUNCE_MS : PDF_PREVIEW_DEBOUNCE_MS);
  const [status, setStatus] = useState<DownloadStatus>({ phase: 'idle' });
  /** A PDF is on screen: the viewer has drawn one. */
  const [hasPdf, setHasPdf] = useState(false);
  /** The viewer could not open the last compiled PDF (it keeps the previous one); cleared by the next compile. */
  const [viewerError, setViewerError] = useState<string | null>(null);
  const hostRef = useRef<HTMLDivElement>(null);
  const controllerRef = useRef<DownloadController | null>(null);
  const [retry, setRetry] = useState(0);
  /** The `done` status whose warnings the reader dismissed; the next build's status is a new object, so its warnings show. */
  const [dismissed, setDismissed] = useState<DownloadStatus | null>(null);

  useEffect(() => {
    if (!hostRef.current) return;
    const viewer = mountPdfViewer(hostRef.current);
    const onPdf = (pdf: Uint8Array, info: { path: string; fileName: string }) => {
      viewer.show(pdf, { key: info.path, fileName: info.fileName }).then(
        (result) => {
          // A superseded load was never on screen: the newer PDF's own show() reports for the pane.
          if (result === 'superseded') return;
          setHasPdf(true);
          setViewerError(null);
        },
        (e: unknown) => setViewerError(e instanceof Error ? e.message : String(e)),
      );
    };
    const embed = isPreviewEmbed();
    const controller = embed ? createNativePdfPreviewController(onPdf) : createPdfPreviewController(onPdf, { warm });
    controllerRef.current = controller;
    // The pool refcount covers StrictMode's mount, cleanup, mount: the workers outlive the gap.
    // (The embed's controller has no pool, so these are no-ops there.)
    controller.acquire();
    const unsubscribe = controller.subscribe(() => {
      const snapshot = controller.getSnapshot();
      setStatus(snapshot);
      if (snapshot.phase === 'working') setViewerError(null);
    });
    return () => {
      unsubscribe();
      controller.cancel();
      controller.release();
      controllerRef.current = null;
      viewer.dispose();
      setHasPdf(false);
      setViewerError(null);
    };
  }, [warm]);

  const firstRef = useRef(true);
  useEffect(() => {
    firstRef.current = true;
  }, [path, projectKey]);

  useEffect(() => {
    const controller = controllerRef.current;
    const row = formatByKey(formatKey);
    if (!controller || !row || !path) return;
    // The document's declared extension format rides along, so its template and partials apply.
    const format = withOutputExt(row, isWasmReady() ? resolvePandocFormats(path) : null);
    // The first compile after mount (or a retry) starts at once; later edits are debounced.
    const delay = firstRef.current ? 0 : wait;
    firstRef.current = false;
    const timer = setTimeout(() => void controller.start({
        path,
        format,
        projectKey,
        captureDocId,
        // Only the native executor reads the text and the metadata (the browser chain is chapter-alone already and
        // reads the document from the hub); omitting `content` there gives a blank PDF. The pane shows one page.
        ...(isPreviewEmbed() ? { content, metadata: bookScopeMetadata('chapter') } : {}),
      }), delay);
    return () => clearTimeout(timer);
  }, [path, projectKey, captureDocId, content, retry, wait, formatKey]);

  // A failed compile, or a compiled PDF the viewer could not open: the same banner, over whatever was shown last.
  const failure =
    status.phase === 'failed'
      ? { message: status.message, diagnostics: status.diagnostics }
      : viewerError !== null
        ? { message: viewerError, diagnostics: [] }
        : null;

  // The warnings of a successful build (typst's and TeX's alike), under the PDF.
  const warnings = status.phase === 'done' && status !== dismissed ? status.warnings : [];

  return (
    <div className="qh-scope pdf-preview-pane" data-testid="pdf-preview-pane">
      <div ref={hostRef} className="pdf-preview-host" />
      {status.phase === 'working' && !hasPdf && (
        <div className="pdf-preview-loading" data-testid="pdf-preview-loading">
          <LoadingIndicator label={workingText(status)} />
        </div>
      )}
      {status.phase === 'working' && hasPdf && (
        <div className="pdf-preview-status" role="status" data-testid="pdf-preview-status">
          {(status.stage === 'native' && status.progress && texStatusText(status.progress)) || pdfPreview.updating}
        </div>
      )}
      {failure && (
        <div className="pdf-preview-error" role="alert" data-testid="pdf-preview-error">
          <strong>{pdfPreview.failedTitle}</strong> {hasPdf && pdfPreview.failedKeeping}
          {failure.message && <div>{failure.message}</div>}
          <DiagnosticList diagnostics={failure.diagnostics} />
          <button type="button" className="qh-btn small outline" onClick={() => setRetry((n) => n + 1)}>
            {pdfPreview.retry}
          </button>
        </div>
      )}
      {warnings.length > 0 && (
        <div className="pdf-preview-warnings" role="region" aria-label={pdfPreview.warningsTitle(warnings.length)} data-testid="pdf-preview-warnings">
          <div className="pdf-preview-warnings-head">
            <strong>{pdfPreview.warningsTitle(warnings.length)}</strong>
            <button type="button" className="qh-btn small outline" aria-label={pdfPreview.dismissWarnings} onClick={() => setDismissed(status)}>
              {pdfPreview.dismiss}
            </button>
          </div>
          <DiagnosticList diagnostics={warnings} />
        </div>
      )}
    </div>
  );
}
