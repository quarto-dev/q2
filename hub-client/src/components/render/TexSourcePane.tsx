/**
 * The read-only `.tex` source view (TeX output epic plan 8.9, D48): a document whose own format is `latex`
 * has no live preview, so the `q2 preview --ui editor` embed shows the TeX Pandoc writes for it.
 *
 * The text comes from the native download route (`POST /api/preview/render`, `format: latex`) with the editor's
 * current text, the way `PdfPreviewPane` sends it. It re-requests after the same quiet period as the PDF pane
 * (`PDF_PREVIEW_DEBOUNCE_MS`), aborts the previous request, and drops a response whose sequence number is stale:
 * the route never supersedes, so a slow earlier response could otherwise land after a later one. A failure keeps
 * the last source on screen under a banner. No TeX build runs for a `.tex` source, so the compile lock does not
 * apply. Like a `q2 render --to latex`, the route writes `<stem>.tex` beside the source.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import { renderNatively, type NativeDiagnostic } from '../../pandoc/nativeRender';
import { LATEX_SOURCE_KEY } from '../../pandoc/formatKeys';
import { DiagnosticList } from '../DownloadAsControl';
import type { Diagnostic } from '../../pandoc/downloadController';
import { texSource } from '../../strings';
import { CheckIcon, CopyIcon } from '../icons';
import { PDF_PREVIEW_DEBOUNCE_MS } from './PdfPreviewPane';
import '../DownloadAsControl.css';
import './TexSourcePane.css';

/** The text of a blob (`Blob.text()` is missing from older engines and from jsdom). */
function blobText(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error);
    reader.readAsText(blob);
  });
}

interface Failure {
  message?: string;
  diagnostics: NativeDiagnostic[];
}

export default function TexSourcePane({ path, content, projectKey, debounceMs }: { path: string | null; content: string; projectKey?: string; debounceMs?: number }) {
  const wait = debounceMs ?? PDF_PREVIEW_DEBOUNCE_MS;
  const [source, setSource] = useState<string | null>(null);
  const [failure, setFailure] = useState<Failure | null>(null);
  const [building, setBuilding] = useState(false);
  const [retry, setRetry] = useState(0);
  const [copied, setCopied] = useState(false);
  const seqRef = useRef(0);
  const abortRef = useRef<AbortController | null>(null);
  const firstRef = useRef(true);

  useEffect(() => {
    firstRef.current = true;
  }, [path, projectKey]);

  useEffect(() => {
    if (!path) return;
    // The first request after mount (or a retry) starts at once; later edits are debounced.
    const delay = firstRef.current ? 0 : wait;
    firstRef.current = false;
    const timer = setTimeout(() => {
      abortRef.current?.abort();
      const controller = new AbortController();
      abortRef.current = controller;
      const seq = ++seqRef.current;
      setBuilding(true);
      renderNatively({ path, format: LATEX_SOURCE_KEY, content }, { signal: controller.signal }).then(
        async (outcome) => {
          if (seq !== seqRef.current) return;
          if (outcome.kind === 'ok') {
            const text = await blobText(outcome.blob);
            if (seq !== seqRef.current) return;
            setSource(text);
            setFailure(null);
          } else if (outcome.kind === 'failed') {
            setFailure({ message: outcome.error, diagnostics: outcome.diagnostics });
          } else if (outcome.kind === 'error') {
            setFailure({ message: outcome.message, diagnostics: [] });
          } else if (outcome.kind === 'busy') {
            setFailure({ message: 'The preview server is busy; try again in a moment.', diagnostics: [] });
          } else {
            // `superseded`: a newer request replaced this one; its own response reports.
            return;
          }
          setBuilding(false);
        },
        (e: unknown) => {
          // An aborted request is a superseded one: the newer request owns the state.
          if (seq !== seqRef.current || controller.signal.aborted) return;
          setFailure({ message: e instanceof Error ? e.message : String(e), diagnostics: [] });
          setBuilding(false);
        },
      );
    }, delay);
    return () => clearTimeout(timer);
  }, [path, projectKey, content, retry, wait]);

  // Abort whatever is in flight when the pane goes away.
  useEffect(
    () => () => {
      seqRef.current++;
      abortRef.current?.abort();
    },
    [],
  );

  useEffect(() => {
    if (!copied) return;
    const t = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(t);
  }, [copied]);

  const copy = useCallback(() => {
    if (source === null) return;
    navigator.clipboard.writeText(source).then(
      () => setCopied(true),
      (err) => console.error('Clipboard write failed:', err),
    );
  }, [source]);

  return (
    <div className="tex-source-pane" data-testid="tex-source-pane" aria-label={texSource.title}>
      <pre className="tex-source-text" data-testid="tex-source-text" tabIndex={0}>
        {source ?? (failure ? '' : texSource.empty)}
      </pre>
      {source !== null && (
        <button type="button" className="qh-icon-btn tex-source-copy" aria-label={copied ? texSource.copied : texSource.copy} title={copied ? texSource.copied : texSource.copy} onClick={copy}>
          {copied ? <CheckIcon size={14} /> : <CopyIcon size={14} />}
        </button>
      )}
      {building && source !== null && (
        <div className="tex-source-status" role="status" data-testid="tex-source-status">
          {texSource.updating}
        </div>
      )}
      {failure && (
        <div className="tex-source-error" role="alert" data-testid="tex-source-error">
          <strong>{texSource.failedTitle}</strong> {source !== null && texSource.failedKeeping}
          {failure.message && <div>{failure.message}</div>}
          <DiagnosticList diagnostics={failure.diagnostics as Diagnostic[]} />
          <button type="button" className="qh-btn small outline" onClick={() => setRetry((n) => n + 1)}>
            {texSource.retry}
          </button>
        </div>
      )}
    </div>
  );
}
