// Progress of a native TeX PDF render, shared by both PDF panes (TeX output epic plan 8.7).
//
// While `POST /api/preview/pdf` is in flight, `GET /api/preview/status?path=...` (plan 8.3) says what
// the build is doing. The status type, the poller and the text each state maps to live here, so the
// editor embed (hub-client) and the viewer SPA (q2-preview-spa) cannot drift. v1 is polling (D35);
// moving to SSE changes the transport, not the status type.

/**
 * The crate's serialized `Event` (`tinytex::Event`, tagged by `event`). Open-ended: the crate marks the
 * enum non-exhaustive, so an event this client does not know is carried and shown as no text.
 */
export interface TexEvent {
  event: string;
  [field: string]: unknown;
}

/** The endpoint's answer. `idle` is a finished, never-rendered or superseded path. */
export type TexStatus =
  | { state: 'idle' }
  | { state: 'running'; progress?: TexEvent }
  | { state: 'queued'; reason: 'other-build' | 'previous-render' };

export const TEX_STATUS_ROUTE = '/api/preview/status';
/** Time between polls. A new poll starts only after the previous answer, so updates are never closer than this. */
export const TEX_STATUS_INTERVAL_MS = 500;

const str = (v: unknown): string => (typeof v === 'string' ? v : '');

/** The text for a status, or `undefined` when there is nothing more specific than the pane's own text. */
export function texStatusText(status: TexStatus): string | undefined {
  if (status.state === 'queued') {
    return status.reason === 'other-build' ? 'Waiting for another TeX build to finish…' : 'Waiting for the previous render of this document to finish…';
  }
  if (status.state !== 'running' || !status.progress) return undefined;
  const e = status.progress;
  switch (e.event) {
    case 'running_engine':
      return `Running the TeX engine (run ${String(e.run)})…`;
    case 'installing_package': {
      const of = Number(e.of);
      return of > 0 ? `Installing the TeX package ${str(e.name)} (${String(e.index)} of ${of})…` : `Installing the TeX package ${str(e.name)}…`;
    }
    case 'updating_tlmgr':
      return 'Updating the TeX package manager…';
    case 'updating_packages':
      return 'Updating TeX packages…';
    case 'rebuilding_formats':
      return 'Rebuilding TeX formats…';
    case 'searching':
      return 'Finding a TeX package…';
    case 'making_index':
      return `Making the index with ${str(e.command)}…`;
    case 'running_bib_engine':
      return `Running ${str(e.engine)}…`;
    case 'installing_hyphenation':
      return `Installing the hyphenation file ${str(e.file)}…`;
    case 'downloading':
      return 'Downloading a TeX package…';
    default:
      return undefined;
  }
}

export interface TexStatusPollOptions {
  /** A test seam; defaults to the global `fetch`. */
  fetchFn?: typeof fetch;
  /** The URL the route resolves against; defaults to the page (`document.baseURI`), which keeps a subpath deployment working. */
  baseUrl?: string;
  intervalMs?: number;
}

/**
 * Poll the status of `path` until the returned `stop` is called. `onStatus` receives each distinct
 * non-idle answer once (an `idle` answer, a failed request and a malformed body change nothing, since
 * the render's own response is what ends the wait). Requests never overlap, and a stopped poll drops an
 * answer still in flight.
 */
export function startTexStatusPoll(path: string, onStatus: (status: TexStatus) => void, options: TexStatusPollOptions = {}): () => void {
  const fetchFn = options.fetchFn ?? fetch;
  const interval = options.intervalMs ?? TEX_STATUS_INTERVAL_MS;
  const abort = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let last: string | undefined;

  const tick = async (): Promise<void> => {
    try {
      const base = options.baseUrl ?? document.baseURI;
      const url = new URL(TEX_STATUS_ROUTE.replace(/^\//, ''), base);
      url.search = `path=${encodeURIComponent(path)}`;
      const response = await fetchFn(url.toString(), { signal: abort.signal });
      if (response.ok) {
        const status = (await response.json()) as TexStatus;
        if (!abort.signal.aborted && status && status.state !== 'idle') {
          const key = JSON.stringify(status);
          if (key !== last) {
            last = key;
            onStatus(status);
          }
        }
      }
    } catch {
      // Progress is advisory: keep polling.
    }
    if (!abort.signal.aborted) timer = setTimeout(() => void tick(), interval);
  };

  timer = setTimeout(() => void tick(), interval);
  return () => {
    abort.abort();
    if (timer !== undefined) clearTimeout(timer);
  };
}
