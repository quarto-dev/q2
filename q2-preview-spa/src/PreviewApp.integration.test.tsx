/**
 * Integration test for the SPA's boot path.
 *
 * Mocks `@quarto/preview-runtime` (the WASM/automerge side), the
 * Q2PreviewIframe (the rendering side), and `fetch` (for `/health`) so
 * we can assert the wiring end-to-end: PreviewApp fetches
 * `index_document_id` from `/health`, calls initWasm + connect, picks
 * the first .qmd, calls renderPageInProject, and hands the returned
 * astJson + currentFilePath to <Q2PreviewIframe>.
 *
 * No real WASM, no real samod, no real HTTP — those layers are covered
 * by their own tests in @quarto/preview-runtime and quarto-preview's
 * Rust-side smoke. This test pins the *seam* the SPA owns: which
 * methods get called, in which order, with which arguments, and that
 * the iframe ends up with the right props.
 */

import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor, fireEvent, act } from '@testing-library/react';
import type { FileEntry } from '@quarto/quarto-automerge-schema';

// ─── Mocks ───────────────────────────────────────────────────────────────────

// Capture props on every <Q2PreviewIframe> render so we can assert on them
// after async boot completes.
const capturedIframeProps: Array<Record<string, unknown>> = [];
vi.mock('@quarto/preview-renderer/iframe/Q2PreviewIframe', () => ({
  Q2PreviewIframe: (props: Record<string, unknown>) => {
    capturedIframeProps.push(props);
    return <div data-testid="q2-preview-iframe-mock" />;
  },
}));

// P11: capture the props <PdfPane> gets, and stand in for it (the real one mounts pdf.js and POSTs).
const capturedPdfProps: Array<{ path: string; contentTick: number; onBack: (() => void) | null; render?: unknown }> = [];
vi.mock('./components/PdfPane', () => ({
  PdfPane: (props: { path: string; contentTick: number; onBack: (() => void) | null }) => {
    capturedPdfProps.push(props);
    return <div data-testid="pdf-pane-mock" data-path={props.path} />;
  },
}));

// Mock the runtime so the test doesn't need WASM or a sync server.
// Each test fills in fixtures via the `runtimeMockState` below.
type RuntimeMockState = {
  files: FileEntry[];
  /** What `renderPageInProject(path)` returns. */
  renderResult: Record<string, unknown>;
  /** Whether `connect()` should throw. */
  connectError?: string;
  /** `'typst-pdf'` makes every page resolve as a live-PDF page (P11). */
  formatKey?: string;
  /** Paths that resolve as typst-pdf; overrides `formatKey` when set. */
  pdfPaths?: string[];
};
let runtimeMockState: RuntimeMockState;

vi.mock('@quarto/preview-runtime', () => ({
  initWasm: vi.fn().mockResolvedValue(undefined),
  isWasmReady: vi.fn(() => true),
  // P11: the format the active page resolves to; tests flip `formatKey` to make a page typst-pdf.
  resolvePandocFormats: vi.fn((path: string) => (runtimeMockState.pdfPaths?.includes(path) ?? runtimeMockState.formatKey === 'typst-pdf')
    ? { success: true, source: 'document', key: 'typst-pdf', class: 'download', formats: [{ key: 'typst-pdf', class: 'download' }] }
    : { success: true, source: 'default', key: 'html', class: 'preview', formats: [{ key: 'html', class: 'preview' }] }),
  connect: vi.fn(async (..._args: unknown[]) => {
    if (runtimeMockState.connectError) {
      throw new Error(runtimeMockState.connectError);
    }
    return runtimeMockState.files;
  }),
  disconnect: vi.fn(async () => undefined),
  setSyncHandlers: vi.fn(),
  renderPageForPreview: vi.fn(
    async (_path: string, _grammars?: unknown, _capture?: Uint8Array) =>
      runtimeMockState.renderResult,
  ),
  getBinaryDocById: vi.fn(async (_docId: string) => null),
  getFilePaths: vi.fn(() => runtimeMockState.files.map((f) => f.path)),
  // VFS functions used in the render path (Plan 2b — vfsReadFile snapshots
  // content before render; vfsAddFile writes back after an edit).
  vfsReadFile: vi.fn(() => ({ success: true, content: 'test qmd content\n' })),
  vfsAddFile: vi.fn(() => ({ success: true })),
  // Channel-routing functions (Plan 2b two-channel edit API).
  parseQmdContentSync: vi.fn(() => ({ success: true, ast: '{"blocks":[]}' })),
  applyNodeEdit: vi.fn(() => 'updated qmd content\n'),
  // P3.2: PreviewApp's gated nested-buffer memo passes this import as an
  // argument on every render (even when nesting-cursor is off), so the strict
  // full-object mock must define it or each render throws "No export defined".
  regenerateNestedBuffers: vi.fn(() => ({})),
}));

// Imported after vi.mock so the mocks are in place.
import PreviewApp from './PreviewApp';

beforeEach(() => {
  window.history.replaceState({}, '', '/');
  vi.clearAllMocks();
  capturedIframeProps.length = 0;
  capturedPdfProps.length = 0;
  runtimeMockState = {
    files: [{ path: 'index.qmd', docId: 'automerge:doc-index' }],
    renderResult: { success: true, ast_json: '{"blocks":[]}' },
  };
  // `GET /health` returns the project's index document id — see plan
  // §A.5 + Q-A3. PreviewApp uses this on boot instead of a URL
  // fragment because the CLI binds + serves before any docId is known
  // browser-side.
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL) => {
      const url = typeof input === 'string' ? input : input.toString();
      if (url.endsWith('/health')) {
        return new Response(
          JSON.stringify({
            status: 'ok',
            index_document_id: 'automerge:test-index-doc',
          }),
          { status: 200, headers: { 'content-type': 'application/json' } },
        );
      }
      return new Response('not found', { status: 404 });
    }),
  );
});

describe('PreviewApp boot path', () => {
  it('renders <Q2PreviewIframe> with the first .qmd after connect+render', async () => {
    render(<PreviewApp />);

    // Wait for the async boot chain (initWasm → connect → renderPageInProject
    // → Q2PreviewIframe mount). Failure here means one of those steps
    // didn't return the value our mock provided.
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });

    // The latest captured props should match our mocks.
    const props = capturedIframeProps[capturedIframeProps.length - 1];
    expect(props.currentFilePath).toBe('index.qmd');
    expect(props.astJson).toBe('{"blocks":[]}');
    // setAst is required by Q2PreviewIframe; Phase A's no-op is fine but
    // it must at least be a function so the iframe doesn't crash on
    // first DOM-stable edit.
    expect(typeof props.setAst).toBe('function');
  });

  it('shows "Initializing" before connect resolves', async () => {
    // Make connect resolve only when we tell it to, so the initial
    // (loading) view is observable.
    let resolveConnect!: (files: FileEntry[]) => void;
    const runtime = await import('@quarto/preview-runtime');
    (runtime.connect as ReturnType<typeof vi.fn>).mockImplementationOnce(
      () => new Promise<FileEntry[]>((res) => { resolveConnect = res; }),
    );

    render(<PreviewApp />);
    // Loading copy. We don't pin the exact wording, just that *some*
    // initializing affordance is visible before the iframe appears.
    await waitFor(() => {
      expect(screen.queryByText(/initializing/i)).not.toBeNull();
    });
    expect(screen.queryByTestId('q2-preview-iframe-mock')).toBeNull();

    // Resolve and confirm the iframe takes over.
    resolveConnect(runtimeMockState.files);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });
  });

  // ── bd-jit6pdwq Phase 2: health-arbitrated boot ────────────────────
  //
  // A connect() failure is no longer terminal while the server is
  // provably alive over HTTP. Firefox serializes WebSocket opening
  // handshakes per IP address browser-wide, so a stalled/failed WS is
  // routinely transient; only /health decides "server gone". See
  // claude-notes/research/2026-06-11-firefox-ws-handshake-serialization.md

  it('passes preview connection options (infinite peer wait, memory storage) to connect', async () => {
    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });
    const runtime = await import('@quarto/preview-runtime');
    const calls = (runtime.connect as ReturnType<typeof vi.fn>).mock.calls;
    expect(calls.length).toBeGreaterThan(0);
    const optionsArg = calls[calls.length - 1][5];
    expect(optionsArg).toEqual(
      expect.objectContaining({
        peerTimeoutMs: Infinity,
        storage: 'memory',
      }),
    );
  });

  it('retries a failed connect while /health is OK instead of showing a terminal error', async () => {
    // First attempt fails (cold-start unavailable race / WS contention),
    // second succeeds. The default /health stub stays healthy.
    const runtime = await import('@quarto/preview-runtime');
    (runtime.connect as ReturnType<typeof vi.fn>)
      .mockRejectedValueOnce(new Error('Document automerge:test is unavailable'))
      .mockResolvedValueOnce(runtimeMockState.files);

    render(<PreviewApp />);

    // Eventually the retry succeeds and the iframe appears. (Backoff
    // base is 1 s — give waitFor room.)
    await waitFor(
      () => {
        expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
      },
      { timeout: 5000 },
    );
    // The failure never produced the terminal overlay.
    expect(screen.queryByText(/render error/i)).toBeNull();
    expect((runtime.connect as ReturnType<typeof vi.fn>).mock.calls.length).toBe(2);
  }, 10000);

  it('shows a terminal "server gone" error when /health stops answering', async () => {
    // /health answers once (the boot's docId fetch), then the server
    // dies: subsequent /health probes fail, and connect always throws.
    let healthCalls = 0;
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = typeof input === 'string' ? input : input.toString();
        if (url.endsWith('/health')) {
          healthCalls++;
          if (healthCalls === 1) {
            return new Response(
              JSON.stringify({ status: 'ok', index_document_id: 'automerge:test-index-doc' }),
              { status: 200, headers: { 'content-type': 'application/json' } },
            );
          }
          return new Response('gone', { status: 500 });
        }
        return new Response('not found', { status: 404 });
      }),
    );
    runtimeMockState.connectError = 'WebSocket is not connected';

    render(<PreviewApp />);

    await waitFor(
      () => {
        expect(screen.queryByText(/render error/i)).not.toBeNull();
      },
      { timeout: 8000 },
    );
    expect(screen.queryByText(/preview server is not responding/i)).not.toBeNull();
    expect(screen.queryByTestId('q2-preview-iframe-mock')).toBeNull();
  }, 15000);

  it('uses guest wording for a terminal boot failure without restart advice', async () => {
    window.history.replaceState({}, '', '/?role=guest');
    let healthCalls = 0;
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = typeof input === 'string' ? input : input.toString();
        if (url.endsWith('/health')) {
          healthCalls++;
          if (healthCalls === 1) {
            return new Response(
              JSON.stringify({ status: 'ok', index_document_id: 'automerge:test-index-doc' }),
              { status: 200, headers: { 'content-type': 'application/json' } },
            );
          }
          return new Response('gone', { status: 500 });
        }
        return new Response('not found', { status: 404 });
      }),
    );
    runtimeMockState.connectError = 'WebSocket is not connected';

    render(<PreviewApp />);

    await waitFor(
      () => {
        expect(screen.queryByText(/host preview session is not reachable/i)).not.toBeNull();
      },
      { timeout: 8000 },
    );
    expect(screen.queryByText(/restart/i)).toBeNull();
    expect(screen.queryByTestId('q2-preview-iframe-mock')).toBeNull();
  }, 15000);

  it('unmounting during a pending boot neither crashes nor updates state afterwards', async () => {
    // connect() hangs (the indefinite peer wait), the component
    // unmounts (tab navigation / StrictMode remount), then the
    // attempt finally settles. The cancelled guard must swallow the
    // late result — React logs an error for setState-after-unmount,
    // so a clean console is the assertion.
    let rejectConnect!: (err: Error) => void;
    const runtime = await import('@quarto/preview-runtime');
    (runtime.connect as ReturnType<typeof vi.fn>).mockImplementationOnce(
      () => new Promise<FileEntry[]>((_res, rej) => { rejectConnect = rej; }),
    );
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});

    const { unmount } = render(<PreviewApp />);
    // Let boot reach the pending connect.
    await waitFor(() => {
      expect((runtime.connect as ReturnType<typeof vi.fn>).mock.calls.length).toBe(1);
    });
    unmount();
    rejectConnect(new Error('late failure after unmount'));
    // Give any (buggy) post-unmount state updates a chance to fire.
    await new Promise((r) => setTimeout(r, 50));

    const reactWarnings = consoleError.mock.calls.filter((args) =>
      String(args[0]).match(/unmounted|not wrapped in act/i),
    );
    expect(reactWarnings).toEqual([]);
    consoleError.mockRestore();
  });

  // ── bd-jit6pdwq Phase 3: steady-state reconnect hygiene ────────────

  /** Boot to ready and return the handlers PreviewApp registered. */
  async function bootToReady() {
    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });
    const runtime = await import('@quarto/preview-runtime');
    const handlerCalls = (runtime.setSyncHandlers as ReturnType<typeof vi.fn>).mock.calls;
    expect(handlerCalls.length).toBeGreaterThan(0);
    return {
      runtime,
      handlers: handlerCalls[handlerCalls.length - 1][0] as {
        onConnectionChange?: (connected: boolean) => void;
      },
    };
  }

  it('tears down the adapter and reconnects when the connection drops', async () => {
    const { runtime, handlers } = await bootToReady();
    const connectMock = runtime.connect as ReturnType<typeof vi.fn>;
    const disconnectMock = runtime.disconnect as ReturnType<typeof vi.fn>;
    const bootConnects = connectMock.mock.calls.length;

    act(() => handlers.onConnectionChange?.(false));

    // The adapter is torn down (stops automerge-repo's forever-retry,
    // closes the socket → frees Firefox's per-IP handshake queue)…
    await waitFor(() => expect(disconnectMock).toHaveBeenCalled());
    // …and a fresh connect follows while /health is OK.
    await waitFor(() => {
      expect(connectMock.mock.calls.length).toBe(bootConnects + 1);
    });
    // Recovery is silent: no reconnect banner left, iframe intact.
    await waitFor(() => {
      expect(screen.queryByText(/reconnecting/i)).toBeNull();
    });
    expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
  });

  it('shows a reconnecting banner while the reconnect is in flight', async () => {
    const { runtime, handlers } = await bootToReady();
    // Post-drop connect hangs (e.g. the WS handshake queue again).
    (runtime.connect as ReturnType<typeof vi.fn>).mockImplementationOnce(
      () => new Promise<FileEntry[]>(() => {}),
    );

    act(() => handlers.onConnectionChange?.(false));

    await waitFor(() => {
      expect(screen.queryByText(/reconnecting/i)).not.toBeNull();
    });
    // The rendered content stays up behind the banner.
    expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
  });

  it('shows a server-stopped banner when /health dies after a drop, and recovers when it returns', async () => {
    // Stateful health: alive during boot, dead after the drop, alive
    // again later.
    let healthAlive = true;
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = typeof input === 'string' ? input : input.toString();
        if (url.endsWith('/health')) {
          return healthAlive
            ? new Response(
                JSON.stringify({ status: 'ok', index_document_id: 'automerge:test-index-doc' }),
                { status: 200, headers: { 'content-type': 'application/json' } },
              )
            : new Response('gone', { status: 500 });
        }
        return new Response('not found', { status: 404 });
      }),
    );
    const { runtime, handlers } = await bootToReady();
    const connectMock = runtime.connect as ReturnType<typeof vi.fn>;

    // Server dies: post-drop connects fail, health probes fail.
    healthAlive = false;
    runtimeMockState.connectError = 'WebSocket is not connected';
    act(() => handlers.onConnectionChange?.(false));

    await waitFor(
      () => {
        expect(screen.queryByText(/server stopped|not responding/i)).not.toBeNull();
      },
      { timeout: 8000 },
    );
    // The page does NOT go to the terminal error overlay — content stays.
    expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();

    // Server comes back (same port): the tab recovers on its own.
    healthAlive = true;
    runtimeMockState.connectError = undefined;
    const connectsBeforeRecovery = connectMock.mock.calls.length;
    await waitFor(
      () => {
        expect(connectMock.mock.calls.length).toBeGreaterThan(connectsBeforeRecovery);
        expect(screen.queryByText(/server stopped|not responding|reconnecting/i)).toBeNull();
      },
      { timeout: 8000 },
    );
  }, 20000);

  it('uses guest wording for the steady-state server-gone banner', async () => {
    window.history.replaceState({}, '', '/?role=guest');
    let healthAlive = true;
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = typeof input === 'string' ? input : input.toString();
        if (url.endsWith('/health')) {
          return healthAlive
            ? new Response(
                JSON.stringify({ status: 'ok', index_document_id: 'automerge:test-index-doc' }),
                { status: 200, headers: { 'content-type': 'application/json' } },
              )
            : new Response('gone', { status: 500 });
        }
        return new Response('not found', { status: 404 });
      }),
    );
    const { handlers } = await bootToReady();
    healthAlive = false;
    runtimeMockState.connectError = 'WebSocket is not connected';

    act(() => handlers.onConnectionChange?.(false));

    await waitFor(
      () => {
        expect(screen.queryByText(/host preview session is not reachable/i)).not.toBeNull();
      },
      { timeout: 8000 },
    );
    expect(screen.queryByText(/restart/i)).toBeNull();
    expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
  }, 15000);

  it('re-fetches the index docId on reconnect (server restarts serve a NEW doc id)', async () => {
    // q2 preview keeps samod state in a per-process temp dir, so a
    // same-port restart serves a different index document. Reconnecting
    // with the boot-time id would retry "unavailable" forever — found
    // by the Phase 5 kill/restart end-to-end check.
    let servedDocId = 'first-doc-id';
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = typeof input === 'string' ? input : input.toString();
        if (url.endsWith('/health')) {
          return new Response(
            JSON.stringify({ status: 'ok', index_document_id: servedDocId }),
            { status: 200, headers: { 'content-type': 'application/json' } },
          );
        }
        return new Response('not found', { status: 404 });
      }),
    );
    const { runtime, handlers } = await bootToReady();
    const connectMock = runtime.connect as ReturnType<typeof vi.fn>;
    expect(connectMock.mock.calls[connectMock.mock.calls.length - 1][1]).toBe(
      'automerge:first-doc-id',
    );

    // The server "restarts" with a new doc id, then the connection drops.
    servedDocId = 'second-doc-id';
    act(() => handlers.onConnectionChange?.(false));

    await waitFor(() => {
      const calls = connectMock.mock.calls;
      expect(calls[calls.length - 1][1]).toBe('automerge:second-doc-id');
    });
    // Recovered: banner cleared.
    await waitFor(() => {
      expect(screen.queryByText(/reconnecting/i)).toBeNull();
    });
  });

  it('disconnects on pagehide so a closing tab frees its socket', async () => {
    const { runtime } = await bootToReady();
    const disconnectMock = runtime.disconnect as ReturnType<typeof vi.fn>;
    expect(disconnectMock).not.toHaveBeenCalled();

    act(() => {
      window.dispatchEvent(new Event('pagehide'));
    });

    await waitFor(() => expect(disconnectMock).toHaveBeenCalled());
  });

  it('still fails fast when the initial /health (docId fetch) is dead', async () => {
    // Pre-existing behavior preserved: with no docId there is nothing
    // to retry toward; the boot error surfaces immediately.
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => new Response('gone', { status: 503 })),
    );
    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByText(/render error/i)).not.toBeNull();
    });
    expect(screen.queryByText(/health/i)).not.toBeNull();
  });

  it('forwards theme_fingerprint into Q2PreviewIframe so the iframe styles itself', async () => {
    // The hub render returns `theme_fingerprint` when a compiled
    // theme exists. PreviewApp must thread it into Q2PreviewIframe's
    // `themeFingerprint` prop — otherwise the iframe never knows to
    // mint a blob URL for /.quarto/project-artifacts/styles.css and
    // post UPDATE_THEME, leaving the output unstyled. Two cases:
    // (a) string passed through; (b) field absent → `null` (explicit
    // "no theme intended" rather than "preserve last").
    runtimeMockState.renderResult = {
      success: true,
      ast_json: '{"blocks":[]}',
      theme_fingerprint: 'abc123',
    };
    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });
    const propsWithTheme = capturedIframeProps[capturedIframeProps.length - 1];
    expect(propsWithTheme.themeFingerprint).toBe('abc123');
  });

  it('passes themeFingerprint=null when render succeeds without a theme', async () => {
    runtimeMockState.renderResult = {
      success: true,
      ast_json: '{"blocks":[]}',
      // theme_fingerprint deliberately absent
    };
    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });
    const props = capturedIframeProps[capturedIframeProps.length - 1];
    expect(props.themeFingerprint).toBeNull();
  });

  it('normalizes a bare /health docId by prefixing automerge:', async () => {
    // /health returns the bare id (samod's storage form); connect()
    // expects automerge:<id> (automerge-repo's DocumentId form). The
    // SPA must bridge the two. This test pins that contract: connect
    // should be called with the prefixed form even though /health
    // returns the bare form.
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => new Response(
        JSON.stringify({ status: 'ok', index_document_id: '4ByAxLmGYwAEYN5xZEX7Jq1GxTmU' }),
        { status: 200, headers: { 'content-type': 'application/json' } },
      )),
    );
    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });
    const runtime = await import('@quarto/preview-runtime');
    const calls = (runtime.connect as ReturnType<typeof vi.fn>).mock.calls;
    expect(calls.length).toBeGreaterThan(0);
    const [, docIdArg] = calls[calls.length - 1];
    expect(docIdArg).toBe('automerge:4ByAxLmGYwAEYN5xZEX7Jq1GxTmU');
  });

  it('re-runs the render when the force-refresh button is clicked', async () => {
    // bd-b5hf / Phase A.6 — the epic's resolution #4 ("force-refresh
    // invariant") promises an always-visible UI affordance that
    // re-runs the render pipeline against current automerge state.
    // The dep-graph won't always know that a cross-doc edit affects
    // the active page; the button is the user's escape hatch.
    //
    // What we pin here: clicking the button calls
    // `renderPageForPreview` at least once more after the initial
    // boot render. We deliberately don't pin the *trigger mechanism*
    // (state-bump vs prop change vs direct call) — only the observable
    // outcome at the runtime seam.
    const runtime = await import('@quarto/preview-runtime');
    const renderMock = runtime.renderPageForPreview as ReturnType<typeof vi.fn>;
    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });
    const initialCallCount = renderMock.mock.calls.length;
    expect(initialCallCount).toBeGreaterThan(0);

    // The button lives in PreviewApp's chrome (outside the sandboxed
    // renderer iframe) so it's always reachable even when the inner
    // render is misbehaving. Match by accessible name rather than
    // by test-id so the UX label is part of the contract.
    const refreshButton = screen.getByRole('button', {
      name: /refresh|re-render|reload/i,
    });
    fireEvent.click(refreshButton);

    await waitFor(() => {
      expect(renderMock.mock.calls.length).toBeGreaterThan(initialCallCount);
    });
  });

  it('threads a capture payload through to renderPageForPreview when the sidecar has one (Phase C.4)', async () => {
    // Phase C.4 (bd-kw93.3): when the IndexDocument's V2 capture
    // sidecar carries a captureDocId for the active page, PreviewApp
    // resolves the binary doc and forwards its gzipped JSON bytes to
    // the WASM renderer. We pin the seam shape: getBinaryDocById is
    // called with the captureDocId from onCapturesChange, and the
    // returned bytes are passed as the third argument to
    // renderPageForPreview.
    const runtime = await import('@quarto/preview-runtime');
    const setSyncHandlersMock = runtime.setSyncHandlers as ReturnType<typeof vi.fn>;
    const getBinaryDocByIdMock = runtime.getBinaryDocById as ReturnType<typeof vi.fn>;
    const renderMock = runtime.renderPageForPreview as ReturnType<typeof vi.fn>;

    const sentinelBytes = new Uint8Array([1, 2, 3, 4]);
    getBinaryDocByIdMock.mockImplementation(async (docId: string) => {
      // Only resolve the exact id we pre-fed into onCapturesChange;
      // anything else returns null so we don't accidentally pass
      // bytes for a different doc.
      if (docId === 'capture-doc-1') {
        return { content: sentinelBytes, mimeType: 'application/x-engine-capture+gzip' };
      }
      return null;
    });

    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });

    // Invoke the onCapturesChange handler PreviewApp registered with
    // setSyncHandlers — simulating a sync-client capture event.
    const handlersArg = setSyncHandlersMock.mock.calls.at(-1)?.[0] as
      | { onCapturesChange?: (captures: Record<string, unknown>) => void }
      | undefined;
    expect(handlersArg?.onCapturesChange).toBeTypeOf('function');

    handlersArg!.onCapturesChange!({
      'index.qmd': { captureDocId: 'capture-doc-1' },
    });

    // The render effect re-fires off the new captures state; once it
    // has had a turn, getBinaryDocById should have been asked for our
    // capture and the bytes should land in renderPageForPreview's
    // third arg.
    await waitFor(() => {
      expect(getBinaryDocByIdMock).toHaveBeenCalledWith('capture-doc-1');
    });
    await waitFor(() => {
      const lastCall = renderMock.mock.calls.at(-1);
      expect(lastCall).toBeDefined();
      // arg 0: path, arg 1: grammars, arg 2: capture bytes
      expect(lastCall![2]).toBe(sentinelBytes);
    });
  });

  it('renders without a capture when the sidecar is empty (Phase C.4 fall-through)', async () => {
    // Default state: no onCapturesChange ever fires, so the active
    // page renders with `captureGzJson === undefined`. Confirms the
    // no-replay path is unchanged from pre-C.4 behaviour.
    const runtime = await import('@quarto/preview-runtime');
    const getBinaryDocByIdMock = runtime.getBinaryDocById as ReturnType<typeof vi.fn>;
    const renderMock = runtime.renderPageForPreview as ReturnType<typeof vi.fn>;

    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });

    expect(getBinaryDocByIdMock).not.toHaveBeenCalled();
    const firstCall = renderMock.mock.calls[0];
    expect(firstCall).toBeDefined();
    // arg 2 is the capture; should be undefined.
    expect(firstCall![2]).toBeUndefined();
  });

  it('PC7 (bd-h4rhohhy): a capture arriving AFTER the initial render re-fires renderPageForPreview with the binary-doc bytes', async () => {
    // PC7 (jsdom tier). Binds the browser half of the capture→pane delivery
    // chain: after the SPA's initial (capture-less) render, a sync-client
    // `onCapturesChange` event carrying a CaptureRef must drive the render
    // effect to fire AGAIN, resolve the binary doc, and forward its bytes to
    // `renderPageForPreview`. This is the seam the e2e PC5 exercises through
    // the real binary; here it is isolated at the jsdom tier.
    //
    // Fail-on-revert (recorded in .superpowers/sdd/task-p2-report.md): removing
    // the `captures` field written by the onCapturesChange handler
    // (PreviewApp.tsx ~:731-733) makes this RED — the re-fired render then sees
    // no CaptureRef and passes `undefined` bytes. NOTE: the sibling
    // `contentTick` bump (~:737) is REDUNDANT with the render effect's
    // `state.captures` dependency (PreviewApp.tsx :1128) — reverting the bump
    // alone leaves this GREEN, because a new `captures` reference already
    // re-fires the effect. See the report for the revert transcripts.
    const runtime = await import('@quarto/preview-runtime');
    const setSyncHandlersMock = runtime.setSyncHandlers as ReturnType<typeof vi.fn>;
    const getBinaryDocByIdMock = runtime.getBinaryDocById as ReturnType<typeof vi.fn>;
    const renderMock = runtime.renderPageForPreview as ReturnType<typeof vi.fn>;

    const captureBytes = new Uint8Array([9, 8, 7, 6]);
    getBinaryDocByIdMock.mockImplementation(async (docId: string) =>
      docId === 'pc7-capture-doc'
        ? { content: captureBytes, mimeType: 'application/x-engine-capture+gzip' }
        : null,
    );

    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });
    // The initial render fired WITHOUT a capture.
    await waitFor(() => expect(renderMock.mock.calls.length).toBeGreaterThan(0));
    const initialCount = renderMock.mock.calls.length;
    expect(getBinaryDocByIdMock).not.toHaveBeenCalled();

    // A capture arrives AFTER the initial render (a sync-client event).
    const handlers = setSyncHandlersMock.mock.calls.at(-1)?.[0] as
      | { onCapturesChange?: (c: Record<string, unknown>) => void }
      | undefined;
    expect(handlers?.onCapturesChange).toBeTypeOf('function');
    act(() => {
      handlers!.onCapturesChange!({
        'index.qmd': { captureDocId: 'pc7-capture-doc' },
      });
    });

    // The render effect must re-fire (a SECOND render) and forward the bytes.
    await waitFor(() => {
      expect(renderMock.mock.calls.length).toBeGreaterThan(initialCount);
    });
    await waitFor(() => {
      expect(getBinaryDocByIdMock).toHaveBeenCalledWith('pc7-capture-doc');
    });
    const lastCall = renderMock.mock.calls.at(-1);
    expect(lastCall).toBeDefined();
    // arg 0: path, arg 1: grammars, arg 2: capture bytes.
    expect(lastCall![2]).toBe(captureBytes);
  });

  it('surfaces a /health failure with an actionable message', async () => {
    // Replace the default mock with one that 500s on /health. This is
    // the failure mode if the hub crashes before the SPA boots —
    // surfacing it visibly beats a blank "Initializing…" screen.
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => new Response('boom', { status: 500, statusText: 'Internal Server Error' })),
    );
    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByText(/render error/i)).not.toBeNull();
    });
    expect(screen.queryByText(/\/health/i)).not.toBeNull();
    expect(screen.queryByTestId('q2-preview-iframe-mock')).toBeNull();
  });

  // ──────────────────────────────────────────────────────────────
  // Phase D.2 (bd-kw93.13): boot URL `?page=<rel>` query support
  // ──────────────────────────────────────────────────────────────

  it('seeds activeFile from ?page= when the CLI carries a requested page', async () => {
    // CLI emits `http://127.0.0.1:N/?page=about.qmd` when the user
    // asked for a specific page (or when the project has an
    // `index.qmd` at the root). The SPA's pickInitialPage must
    // honor it rather than falling through to firstQmd.
    runtimeMockState.files = [
      { path: 'intro.qmd', docId: 'automerge:intro' },
      { path: 'about.qmd', docId: 'automerge:about' },
    ];

    const originalLocation = window.location;
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: { ...originalLocation, search: '?page=about.qmd' },
    });

    try {
      render(<PreviewApp />);
      await waitFor(() => {
        expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
      });
      const props = capturedIframeProps[capturedIframeProps.length - 1];
      expect(props.currentFilePath).toBe('about.qmd');
    } finally {
      Object.defineProperty(window, 'location', {
        configurable: true,
        value: originalLocation,
      });
    }
  });

  it('falls back to firstQmd when ?page= names a file not in the index', async () => {
    // Hand-crafted URL with a stale/unknown path must not strand
    // the SPA on an empty page — silently fall back to firstQmd.
    runtimeMockState.files = [
      { path: 'intro.qmd', docId: 'automerge:intro' },
      { path: 'about.qmd', docId: 'automerge:about' },
    ];

    const originalLocation = window.location;
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: { ...originalLocation, search: '?page=does-not-exist.qmd' },
    });

    try {
      render(<PreviewApp />);
      await waitFor(() => {
        expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
      });
      const props = capturedIframeProps[capturedIframeProps.length - 1];
      expect(props.currentFilePath).toBe('intro.qmd');
    } finally {
      Object.defineProperty(window, 'location', {
        configurable: true,
        value: originalLocation,
      });
    }
  });

  // ──────────────────────────────────────────────────────────────
  // Phase D.4 (bd-kw93.10): non-terminal render errors overlay on
  //                        top of the last-good render
  // ──────────────────────────────────────────────────────────────

  it('keeps the previous render visible when a subsequent render fails', async () => {
    // Boot succeeds with a real render, then trigger another
    // render where the WASM call throws. The iframe (last-good
    // astJson) must stay mounted; PreviewErrorOverlay shows on top.
    runtimeMockState.files = [{ path: 'index.qmd', docId: 'automerge:i' }];

    const runtime = await import('@quarto/preview-runtime');
    let renderCallCount = 0;
    (runtime.renderPageForPreview as ReturnType<typeof vi.fn>).mockImplementation(
      async () => {
        renderCallCount += 1;
        if (renderCallCount === 1) {
          return { success: true, ast_json: '{"blocks":[]}' };
        }
        // Second call fails as if a malformed qmd hit the parser.
        throw new Error('synthetic parse error');
      },
    );

    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });
    expect(capturedIframeProps.length).toBeGreaterThanOrEqual(1);

    // Trigger a re-render. setSyncHandlers' `onFileContent` callback
    // is what would bump contentTick in production; we trigger the
    // same effect via the captured handler.
    const setHandlersCalls = (
      runtime.setSyncHandlers as ReturnType<typeof vi.fn>
    ).mock.calls;
    const lastHandlers = setHandlersCalls[setHandlersCalls.length - 1][0] as {
      onFileContent: (path: string, content: string) => void;
    };

    lastHandlers.onFileContent('index.qmd', 'updated content');

    await waitFor(() => {
      // The overlay must surface (look for the collapsed-mode
      // affordance — "Error" button text).
      expect(screen.queryByText(/error/i)).not.toBeNull();
    });

    // The iframe stays mounted with the LAST GOOD ast_json — i.e. the
    // render failure does NOT take the user back to "Initializing…".
    expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
  });

  it('clears the render-error overlay when the next render succeeds', async () => {
    runtimeMockState.files = [{ path: 'index.qmd', docId: 'automerge:i' }];

    const runtime = await import('@quarto/preview-runtime');
    let renderCallCount = 0;
    (runtime.renderPageForPreview as ReturnType<typeof vi.fn>).mockImplementation(
      async () => {
        renderCallCount += 1;
        if (renderCallCount === 1) {
          return { success: true, ast_json: '{"blocks":[]}' };
        }
        if (renderCallCount === 2) {
          // Second render fails …
          throw new Error('synthetic parse error');
        }
        // … third render succeeds again (user fixed the qmd).
        return { success: true, ast_json: '{"blocks":[{"recovered":true}]}' };
      },
    );

    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });

    const setHandlersCalls = (
      runtime.setSyncHandlers as ReturnType<typeof vi.fn>
    ).mock.calls;
    const lastHandlers = setHandlersCalls[setHandlersCalls.length - 1][0] as {
      onFileContent: (path: string, content: string) => void;
    };

    // Trigger failure render.
    lastHandlers.onFileContent('index.qmd', 'busted');
    await waitFor(() => {
      expect(screen.queryByText(/error/i)).not.toBeNull();
    });

    // Trigger recovery render.
    lastHandlers.onFileContent('index.qmd', 'fixed');
    await waitFor(() => {
      // Overlay clears (no "Error" affordance visible).
      expect(screen.queryByText(/^error$/i)).toBeNull();
    });
    // And the iframe got the new ast_json.
    const propsAfterRecovery = capturedIframeProps[capturedIframeProps.length - 1];
    expect(propsAfterRecovery.astJson).toBe('{"blocks":[{"recovered":true}]}');
  });

  // ──────────────────────────────────────────────────────────────
  // Phase F.1 (bd-kw93.14): cross-page navigation handler
  // ──────────────────────────────────────────────────────────────

  it('forwards projectFilePaths into Q2PreviewIframe so the link handler can recognise artifact-rooted .html', async () => {
    runtimeMockState.files = [
      { path: 'index.qmd', docId: 'automerge:i' },
      { path: 'about.qmd', docId: 'automerge:a' },
      { path: 'posts/first.qmd', docId: 'automerge:p1' },
    ];
    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });
    const props = capturedIframeProps[capturedIframeProps.length - 1];
    expect(props.projectFilePaths).toEqual([
      'index.qmd',
      'about.qmd',
      'posts/first.qmd',
    ]);
  });

  it('handleNavigate updates activeFile and preserves the guest role in history', async () => {
    window.history.replaceState({}, '', '/?role=guest');
    runtimeMockState.files = [
      { path: 'index.qmd', docId: 'automerge:i' },
      { path: 'about.qmd', docId: 'automerge:a' },
    ];
    const pushSpy = vi.spyOn(window.history, 'pushState');
    try {
      render(<PreviewApp />);
      await waitFor(() => {
        expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
      });
      const initial = capturedIframeProps[capturedIframeProps.length - 1];
      expect(initial.currentFilePath).toBe('index.qmd');

      // Simulate the iframe posting a NAVIGATE_TO_DOCUMENT — extract
      // the latest onNavigateToDocument and call it directly.
      const onNavigate = initial.onNavigateToDocument as
        | ((path: string, anchor: string | null) => void)
        | undefined;
      expect(typeof onNavigate).toBe('function');
      onNavigate!('about.qmd', null);

      await waitFor(() => {
        const latest = capturedIframeProps[capturedIframeProps.length - 1];
        return latest.currentFilePath === 'about.qmd';
      });

      // history.pushState was called with a URL whose `?page=` is the
      // new active file.
      expect(pushSpy).toHaveBeenCalled();
      const lastPush = pushSpy.mock.calls[pushSpy.mock.calls.length - 1];
      expect(lastPush[2]).toContain('page=about.qmd');
      expect(lastPush[2]).toContain('role=guest');
    } finally {
      pushSpy.mockRestore();
    }
  });

  it('handleNavigate with anchor bumps pendingAnchorEpoch on each call', async () => {
    runtimeMockState.files = [
      { path: 'index.qmd', docId: 'automerge:i' },
      { path: 'about.qmd', docId: 'automerge:a' },
    ];
    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });

    const initialEpoch = (
      capturedIframeProps[capturedIframeProps.length - 1].pendingAnchorEpoch as number | undefined
    ) ?? 0;

    const onNavigate = capturedIframeProps[capturedIframeProps.length - 1]
      .onNavigateToDocument as (path: string, anchor: string | null) => void;
    onNavigate('about.qmd', 'intro');

    await waitFor(() => {
      const latest = capturedIframeProps[capturedIframeProps.length - 1];
      expect(latest.pendingAnchor).toBe('intro');
      expect(latest.pendingAnchorEpoch).toBe(initialEpoch + 1);
    });

    // Click the same anchor again — epoch must advance again so the
    // iframe re-scrolls (deliberate "take me back there" gesture).
    onNavigate('about.qmd', 'intro');
    await waitFor(() => {
      const latest = capturedIframeProps[capturedIframeProps.length - 1];
      expect(latest.pendingAnchorEpoch).toBe(initialEpoch + 2);
    });
  });

  it('popstate restores activeFile + pendingAnchor from the URL', async () => {
    runtimeMockState.files = [
      { path: 'index.qmd', docId: 'automerge:i' },
      { path: 'about.qmd', docId: 'automerge:a' },
    ];

    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });

    // Simulate the user clicking back: location is restored to a
    // previous entry, then popstate fires. We mutate location's
    // search/hash via Object.defineProperty (jsdom doesn't have a
    // real history stack), then dispatch the event.
    const originalLocation = window.location;
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: { ...originalLocation, search: '?page=about.qmd', hash: '#section-2' },
    });

    try {
      window.dispatchEvent(new PopStateEvent('popstate'));
      await waitFor(() => {
        const latest = capturedIframeProps[capturedIframeProps.length - 1];
        expect(latest.currentFilePath).toBe('about.qmd');
        expect(latest.pendingAnchor).toBe('section-2');
      });
    } finally {
      Object.defineProperty(window, 'location', {
        configurable: true,
        value: originalLocation,
      });
    }
  });

  it('seeds pendingAnchor from a boot URL hash', async () => {
    runtimeMockState.files = [
      { path: 'index.qmd', docId: 'automerge:i' },
      { path: 'about.qmd', docId: 'automerge:a' },
    ];
    const originalLocation = window.location;
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: {
        ...originalLocation,
        search: '?page=about.qmd',
        hash: '#install',
      },
    });

    try {
      render(<PreviewApp />);
      await waitFor(() => {
        expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
      });
      const props = capturedIframeProps[capturedIframeProps.length - 1];
      expect(props.currentFilePath).toBe('about.qmd');
      expect(props.pendingAnchor).toBe('install');
      // Boot hash → epoch 1 (first scroll request); without a hash
      // the epoch stays at 0.
      expect(props.pendingAnchorEpoch).toBe(1);
    } finally {
      Object.defineProperty(window, 'location', {
        configurable: true,
        value: originalLocation,
      });
    }
  });

  it('shows engine errors via the stale-capture overlay (CaptureRef.lastError pass-through)', async () => {
    // Pin the existing pass-through in StaleCaptureOverlay (Phase
    // C.5) so a future refactor doesn't silently regress D.4.
    runtimeMockState.files = [{ path: 'index.qmd', docId: 'automerge:i' }];

    const runtime = await import('@quarto/preview-runtime');
    const setHandlersCallsBefore = (
      runtime.setSyncHandlers as ReturnType<typeof vi.fn>
    ).mock.calls.length;

    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });

    const setHandlersCalls = (
      runtime.setSyncHandlers as ReturnType<typeof vi.fn>
    ).mock.calls;
    const handlers = setHandlersCalls[setHandlersCallsBefore][0] as {
      onCapturesChange: (
        captures: Record<string, { captureDocId: string; state?: string; lastError?: string }>,
      ) => void;
    };

    // Inject a sidecar entry whose state === 'error' and carries a
    // user-facing message.
    handlers.onCapturesChange({
      'index.qmd': {
        captureDocId: 'automerge:cap',
        state: 'error',
        lastError: 'kernel died: ModuleNotFoundError: pandas',
      },
    });

    await waitFor(() => {
      expect(
        screen.queryByText(/kernel died.*pandas/i),
      ).not.toBeNull();
    });
  });

  // ─── bd-iuzmk: browser-tab title reflects the active doc's title ─────
  //
  // Today the SPA's <title> is hard-coded to "Quarto Preview" in
  // q2-preview.html. Once a render lands and the AST carries a
  // `meta.title`, the SPA should update `document.title` so users with
  // the published page and the preview open side-by-side can tell tabs
  // apart. Format: `<title> (Quarto Preview)` when a title is present;
  // fall back to "Quarto Preview" when it isn't.
  //
  // These tests assert the contract directly on `document.title` (not
  // a DOM node) because that's the value the browser tab reads.
  //
  // ⚠️  Earlier tests in this suite (the render-error-overlay cases
  // around line 415 / 460) call
  // `(runtime.renderPageForPreview).mockImplementation(...)` with
  // hardcoded return shapes. `vi.clearAllMocks()` in `beforeEach`
  // only clears call history, not implementations, so my tests would
  // inherit a stale stub that ignores `runtimeMockState.renderResult`
  // and short-circuits the title-extraction path. Each of the three
  // tests below re-installs the default closure-over-state mock at
  // the top so they observe their own renderResult mutation.

  async function resetRenderPageForPreviewMockToDefault() {
    const runtime = await import('@quarto/preview-runtime');
    (runtime.renderPageForPreview as ReturnType<typeof vi.fn>).mockImplementation(
      async (_p: string, _g?: unknown, _c?: Uint8Array) => runtimeMockState.renderResult,
    );
  }

  it('sets document.title to "<meta.title> (Quarto Preview)" after a render with a title', async () => {
    await resetRenderPageForPreviewMockToDefault();
    // The AST shape mirrors what pampa's JSON writer emits — meta is a
    // plain object at the top level, with each value tagged via
    // `t/c`. Pampa wraps a YAML `title: "Hello, world"` as MetaInlines
    // (the YAML scalar is parsed for inline-formatting opportunities),
    // so we use that shape here. The framework's `extractMetaString`
    // also accepts MetaString for completeness — covered in the
    // sibling test below.
    runtimeMockState.renderResult = {
      success: true,
      ast_json: JSON.stringify({
        blocks: [],
        meta: {
          title: {
            t: 'MetaInlines',
            c: [{ t: 'Str', c: 'Hello, world' }],
          },
        },
      }),
    };

    // Baseline before render. q2-preview.html ships with this literal.
    document.title = 'Quarto Preview';
    render(<PreviewApp />);

    await waitFor(() => {
      expect(document.title).toBe('Hello, world (Quarto Preview)');
    });
  });

  it('keeps document.title at "Quarto Preview" when meta.title is absent', async () => {
    await resetRenderPageForPreviewMockToDefault();
    // A doc with no `title:` in its frontmatter parses to a meta
    // object without that key (or with an undefined value). The SPA
    // must NOT clobber the existing title with "undefined (Quarto
    // Preview)" — it falls back to the bare suffix.
    runtimeMockState.renderResult = {
      success: true,
      ast_json: JSON.stringify({ blocks: [], meta: {} }),
    };

    document.title = 'Quarto Preview';
    render(<PreviewApp />);

    // Wait for the iframe to mount so we know the render effect
    // ran at least once. Title may still be the default, which is the
    // assertion this test wants to lock in.
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });

    expect(document.title).toBe('Quarto Preview');
  });

  it('updates document.title when subsequent renders carry a different title (live edit)', async () => {
    await resetRenderPageForPreviewMockToDefault();
    // Live-edit case: user retitles the doc in the QMD. The next
    // render's AST has the new meta.title, and the tab should
    // update — same render effect, same dependency.
    runtimeMockState.renderResult = {
      success: true,
      ast_json: JSON.stringify({
        blocks: [],
        meta: {
          title: { t: 'MetaString', c: 'Original' },
        },
      }),
    };
    document.title = 'Quarto Preview';
    render(<PreviewApp />);

    await waitFor(() => {
      expect(document.title).toBe('Original (Quarto Preview)');
    });

    // Simulate an edit: re-mock the next render with a different
    // title and trigger a re-render via the force-refresh button
    // (which bumps `contentTick`, the render effect's dep). Using
    // the existing affordance avoids reaching into PreviewApp's
    // internals to fire a fresh render manually.
    runtimeMockState.renderResult = {
      success: true,
      ast_json: JSON.stringify({
        blocks: [],
        meta: {
          title: { t: 'MetaString', c: 'Renamed' },
        },
      }),
    };
    const refreshBtn = screen.getByRole('button', { name: /refresh|reload|re-?render/i });
    fireEvent.click(refreshBtn);

    await waitFor(() => {
      expect(document.title).toBe('Renamed (Quarto Preview)');
    });
  });
});

// ────────────────────────────────────────────────────────────────────────────
// bd-b9kzg: render diagnostics surface (Phase D.4 follow-up)
// ────────────────────────────────────────────────────────────────────────────
//
// These tests pin the contract for the new PreviewDiagnosticsOverlay
// wiring (Phase 6): structured `diagnostics` / `warnings` /
// `pass1_failures` from the WASM render flow into the overlay, the
// `serverDiagnostics` lane is fed from `GET /api/preview/diagnostics`,
// and warnings on an otherwise-successful render surface a collapsed
// indicator rather than getting silently dropped.

describe('PreviewApp diagnostics surface (bd-b9kzg)', () => {
  // Extend the boot beforeEach fetch mock with a /api/preview/diagnostics
  // route — defaults to an empty list. Individual tests override per-need.
  let serverDiagnosticsFixture: unknown[] = [];

  beforeEach(async () => {
    serverDiagnosticsFixture = [];

    // Reset the renderPageForPreview mock to its default behaviour
    // (read from `runtimeMockState.renderResult`). The outer
    // beforeEach's `vi.clearAllMocks()` only resets call history,
    // not implementations — so a previous test's `mockImplementation`
    // (used to give different results on first vs second call)
    // would otherwise leak into the next test. Each test in this
    // block can set its own `runtimeMockState.renderResult` and
    // get the expected behaviour.
    const runtime = await import('@quarto/preview-runtime');
    (runtime.renderPageForPreview as ReturnType<typeof vi.fn>).mockImplementation(
      async (_path: string, _grammars?: unknown, _capture?: Uint8Array) =>
        runtimeMockState.renderResult,
    );

    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = typeof input === 'string' ? input : input.toString();
        if (url.endsWith('/health')) {
          return new Response(
            JSON.stringify({
              status: 'ok',
              index_document_id: 'automerge:test-index-doc',
            }),
            { status: 200, headers: { 'content-type': 'application/json' } },
          );
        }
        if (url.includes('/api/preview/diagnostics')) {
          return new Response(
            JSON.stringify({ diagnostics: serverDiagnosticsFixture }),
            { status: 200, headers: { 'content-type': 'application/json' } },
          );
        }
        if (url.includes('/api/preview/deps')) {
          return new Response(JSON.stringify({ deps: [] }), {
            status: 200,
            headers: { 'content-type': 'application/json' },
          });
        }
        return new Response('not found', { status: 404 });
      }),
    );
  });

  function synthDiagnostic(title: string, code?: string) {
    return {
      kind: 'warning',
      title,
      code,
      hints: [],
      details: [],
    };
  }

  it('surfaces structured warnings from a successful render via the diagnostics overlay', async () => {
    runtimeMockState.files = [{ path: 'index.qmd', docId: 'automerge:i' }];
    runtimeMockState.renderResult = {
      success: true,
      ast_json: '{"blocks":[]}',
      warnings: [
        synthDiagnostic('Body link references missing document', 'Q-13-4'),
      ],
    };

    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });

    // A successful render with warnings should surface the overlay
    // in collapsed warnings-mode — the iframe stays mounted, the
    // overlay is a non-intrusive indicator the user can expand.
    await waitFor(() => {
      expect(screen.queryByText(/warning/i)).not.toBeNull();
    });
    // And the iframe stays mounted — warnings don't take the user
    // back to "Initializing…".
    expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
  });

  it('forwards structured diagnostics + pass1_failures to the overlay on failure', async () => {
    runtimeMockState.files = [{ path: 'index.qmd', docId: 'automerge:i' }];

    const runtime = await import('@quarto/preview-runtime');
    let renderCallCount = 0;
    (runtime.renderPageForPreview as ReturnType<typeof vi.fn>).mockImplementation(
      async () => {
        renderCallCount += 1;
        if (renderCallCount === 1) {
          return { success: true, ast_json: '{"blocks":[]}' };
        }
        return {
          success: false,
          error: 'render failed',
          diagnostics: [synthDiagnostic('Parse error in active page')],
          pass1_failures: [
            {
              source_file: 'sibling.qmd',
              error: 'sibling parse error',
              diagnostics: [synthDiagnostic('Sibling parse problem')],
            },
          ],
        };
      },
    );

    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });

    const setHandlersCalls = (
      runtime.setSyncHandlers as ReturnType<typeof vi.fn>
    ).mock.calls;
    const lastHandlers = setHandlersCalls[setHandlersCalls.length - 1][0] as {
      onFileContent: (path: string, content: string) => void;
    };

    // Trigger the second (failing) render.
    lastHandlers.onFileContent('index.qmd', 'busted');

    // The overlay defaults to collapsed (Decision 2) — wait for
    // the indicator to appear, click it to expand, then assert
    // the structured content.
    await waitFor(() => {
      expect(screen.queryByText(/^error$/i)).not.toBeNull();
    });
    fireEvent.click(screen.getByText(/^error$/i));

    // Both the active-page diagnostic and the sibling pass1 failure
    // should reach the overlay's structured props (rendered as
    // visible text in expanded mode).
    await waitFor(() => {
      expect(screen.queryByText(/Parse error in active page/)).not.toBeNull();
    });
    await waitFor(() => {
      expect(screen.queryByText(/Sibling parse problem/)).not.toBeNull();
    });
  });

  it('clears the warnings overlay when the next render is clean', async () => {
    runtimeMockState.files = [{ path: 'index.qmd', docId: 'automerge:i' }];

    const runtime = await import('@quarto/preview-runtime');
    let renderCallCount = 0;
    (runtime.renderPageForPreview as ReturnType<typeof vi.fn>).mockImplementation(
      async () => {
        renderCallCount += 1;
        if (renderCallCount === 1) {
          return {
            success: true,
            ast_json: '{"blocks":[]}',
            warnings: [synthDiagnostic('Transient warning')],
          };
        }
        // Second render: clean.
        return { success: true, ast_json: '{"blocks":[]}' };
      },
    );

    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByText(/warning/i)).not.toBeNull();
    });

    // Trigger the clean re-render.
    const setHandlersCalls = (
      runtime.setSyncHandlers as ReturnType<typeof vi.fn>
    ).mock.calls;
    const lastHandlers = setHandlersCalls[setHandlersCalls.length - 1][0] as {
      onFileContent: (path: string, content: string) => void;
    };
    lastHandlers.onFileContent('index.qmd', 'clean content');

    // The overlay's warnings indicator should clear on the
    // successful re-render. Look for the collapsed-mode "warning"
    // label specifically; substrings of larger blocks of body
    // text could match — anchor on the affordance text.
    await waitFor(() => {
      expect(screen.queryByText(/^warning$/i)).toBeNull();
    });
  });

  it('shows the overlay in terminal mode with structured diagnostics on first-render failure', async () => {
    runtimeMockState.files = [{ path: 'index.qmd', docId: 'automerge:i' }];
    runtimeMockState.renderResult = {
      success: false,
      error: 'first render failed',
      diagnostics: [synthDiagnostic('First-render diagnostic', 'Q-FIRST-1')],
    };

    render(<PreviewApp />);

    // No iframe should mount (no good ast_json to fall back on),
    // and the structured diagnostic should reach the overlay.
    await waitFor(() => {
      expect(screen.queryByText(/First-render diagnostic/)).not.toBeNull();
    });
    expect(screen.queryByTestId('q2-preview-iframe-mock')).toBeNull();
  });

  it('fetches /api/preview/diagnostics and shows server-side diagnostics in the overlay', async () => {
    runtimeMockState.files = [{ path: 'index.qmd', docId: 'automerge:i' }];
    runtimeMockState.renderResult = { success: true, ast_json: '{"blocks":[]}' };

    serverDiagnosticsFixture = [
      {
        kind: 'warning',
        title: 'Eager capture failed',
        code: 'Q-CAP-1',
        hints: [],
        details: [],
      },
    ];

    render(<PreviewApp />);
    await waitFor(() => {
      expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull();
    });

    // The overlay defaults to collapsed (Decision 2). Wait for the
    // warning indicator, click to expand, then assert the
    // server-side diagnostic title shows up — the server-only
    // case populates the `serverDiagnostics` lane even with an
    // otherwise-successful render.
    await waitFor(() => {
      expect(screen.queryByText(/^warning$/i)).not.toBeNull();
    });
    fireEvent.click(screen.getByText(/^warning$/i));
    await waitFor(() => {
      expect(screen.queryByText(/Eager capture failed/)).not.toBeNull();
    });
  });

  it('shows both server-side and WASM diagnostics together when both are present', async () => {
    runtimeMockState.files = [{ path: 'index.qmd', docId: 'automerge:i' }];
    runtimeMockState.renderResult = {
      success: true,
      ast_json: '{"blocks":[]}',
      warnings: [synthDiagnostic('WASM-side warning', 'Q-13-4')],
    };
    serverDiagnosticsFixture = [
      {
        kind: 'warning',
        title: 'Server-side warning',
        code: 'Q-CAP-1',
        hints: [],
        details: [],
      },
    ];

    render(<PreviewApp />);
    // Wait for the warning indicator (collapsed mode is default
    // per Decision 2), then click to expand. Both lanes — WASM
    // warnings (rendered alongside `error.diagnostics`) and
    // serverDiagnostics (its own visual group) — should be
    // visible together once expanded.
    await waitFor(() => {
      expect(screen.queryByText(/^warning$/i)).not.toBeNull();
    });
    fireEvent.click(screen.getByText(/^warning$/i));
    await waitFor(() => {
      expect(screen.queryByText(/WASM-side warning/)).not.toBeNull();
    });
    await waitFor(() => {
      expect(screen.queryByText(/Server-side warning/)).not.toBeNull();
    });
  });
});

describe('PreviewApp: formats with no live preview (bd-kltzdhle, D5)', () => {
  it('explains a successful render that produced html instead of ast_json, naming the format', async () => {
    // `format: q2-html-render` (hub-client's full-DOM opt-out) — and any
    // other non-preview format such as `pdf` — comes back from the WASM
    // as a *successful* `html` render with no `ast_json`. The SPA has no
    // full-DOM renderer, so it must say so instead of logging
    // "renderPageInProject failed" and sitting on the boot screen.
    runtimeMockState.renderResult = {
      success: true,
      html: '<!DOCTYPE html><html><body><p>Opt-out.</p></body></html>',
      format: 'q2-html-render',
    };
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});

    render(<PreviewApp />);

    await waitFor(() => {
      expect(screen.queryByText(/no live preview/i)).not.toBeNull();
    });
    const message = screen.getByText(/no live preview/i).textContent ?? '';
    expect(message).toContain('q2-html-render');
    expect(message).toContain('q2 render');
    // A recognised, non-previewable format is not a failure worth an
    // error log.
    expect(consoleError).not.toHaveBeenCalled();
    consoleError.mockRestore();
  });
});


describe('PreviewApp: live PDF pane for typst pages (Plan 11)', () => {
  const latestPdf = () => capturedPdfProps[capturedPdfProps.length - 1];
  const handlers = async () => {
    const runtime = await import('@quarto/preview-runtime');
    const calls = (runtime.setSyncHandlers as ReturnType<typeof vi.fn>).mock.calls;
    return calls[calls.length - 1][0] as { onFileContent: (path: string, content: string) => void };
  };

  beforeEach(() => {
    window.history.replaceState(null, '', '/');
  });

  it('typst page renders PdfPane not iframe', async () => {
    runtimeMockState.formatKey = 'typst-pdf';
    render(<PreviewApp />);
    await waitFor(() => expect(screen.queryByTestId('pdf-pane-mock')).not.toBeNull());
    expect(screen.queryByTestId('q2-preview-iframe-mock')).toBeNull();
    expect(latestPdf().path).toBe('index.qmd');
    const runtime = await import('@quarto/preview-runtime');
    expect(runtime.renderPageForPreview).not.toHaveBeenCalled();
  });

  it('typst-pdf as the first page does not hang on the boot spinner', async () => {
    runtimeMockState.formatKey = 'typst-pdf';
    render(<PreviewApp />);
    await waitFor(() => expect(screen.queryByTestId('pdf-pane-mock')).not.toBeNull());
    expect(screen.queryByText(/initializing/i)).toBeNull();
  });

  it('html -> pdf -> html leaves no stale AST', async () => {
    const runtime = await import('@quarto/preview-runtime');
    render(<PreviewApp />);
    await waitFor(() => expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull());

    runtimeMockState.formatKey = 'typst-pdf';
    await act(async () => (await handlers()).onFileContent('index.qmd', 'format: typst'));
    await waitFor(() => expect(screen.queryByTestId('pdf-pane-mock')).not.toBeNull());
    expect(screen.queryByTestId('q2-preview-iframe-mock')).toBeNull();

    // Back to html, with a render that never finishes: the old AST must not come back.
    runtimeMockState.formatKey = undefined;
    (runtime.renderPageForPreview as ReturnType<typeof vi.fn>).mockImplementationOnce(() => new Promise(() => {}));
    capturedIframeProps.length = 0;
    await act(async () => (await handlers()).onFileContent('index.qmd', 'format: html'));
    await waitFor(() => expect(screen.queryByTestId('pdf-pane-mock')).toBeNull());
    expect(screen.queryByTestId('q2-preview-iframe-mock')).toBeNull();
    expect(capturedIframeProps).toHaveLength(0);
    expect(screen.queryByText(/initializing/i)).not.toBeNull();
  });

  it('a non-active-file edit (image, _quarto.yml) recompiles a typst page; an unrelated .qmd does not', async () => {
    runtimeMockState.formatKey = 'typst-pdf';
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input);
        if (url.endsWith('/health')) {
          return new Response(JSON.stringify({ status: 'ok', index_document_id: 'automerge:x' }), { status: 200 });
        }
        if (url.includes('/api/preview/deps')) {
          return new Response(JSON.stringify({ deps: ['images/fig.png', '_quarto.yml'] }), { status: 200 });
        }
        return new Response('not found', { status: 404 });
      }),
    );
    render(<PreviewApp />);
    await waitFor(() => expect(screen.queryByTestId('pdf-pane-mock')).not.toBeNull());
    // Let the dependency set arrive before editing (until then every change falls open).
    await waitFor(() =>
      expect((fetch as ReturnType<typeof vi.fn>).mock.calls.some(([u]) => String(u).includes('/api/preview/deps'))).toBe(true),
    );
    await act(async () => void (await new Promise((r) => setTimeout(r, 20))));
    const unrelatedBefore = latestPdf().contentTick;
    await act(async () => (await handlers()).onFileContent('unrelated.qmd', 'x'));
    expect(latestPdf().contentTick).toBe(unrelatedBefore);
    const base = latestPdf().contentTick;
    await act(async () => (await handlers()).onFileContent('images/fig.png', 'x'));
    expect(latestPdf().contentTick).toBe(base + 1);
    await act(async () => (await handlers()).onFileContent('_quarto.yml', 'x'));
    expect(latestPdf().contentTick).toBe(base + 2);
  });

  describe('Back button', () => {
    it('goes one step back when the SPA has history, tracked in history.state', async () => {
      runtimeMockState.files = [
        { path: 'index.qmd', docId: 'automerge:i' },
        { path: 'paper.qmd', docId: 'automerge:p' },
      ];
      runtimeMockState.pdfPaths = ['paper.qmd'];
      const back = vi.spyOn(window.history, 'back').mockImplementation(() => {});
      try {
        render(<PreviewApp />);
        await waitFor(() => expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull());
        const navigate = capturedIframeProps.at(-1)!.onNavigateToDocument as (p: string, a: string | null) => void;
        act(() => navigate('paper.qmd', null));
        await waitFor(() => expect(latestPdf()?.path).toBe('paper.qmd'));
        expect(window.history.state).toEqual({ q2NavIndex: 1 });
        act(() => latestPdf().onBack!());
        expect(back).toHaveBeenCalledOnce();
      } finally {
        back.mockRestore();
      }
    });

    it('falls back to the first page when the PDF page is the entry point', async () => {
      runtimeMockState.files = [
        { path: 'index.qmd', docId: 'automerge:i' },
        { path: 'paper.qmd', docId: 'automerge:p' },
      ];
      runtimeMockState.pdfPaths = ['paper.qmd'];
      window.history.replaceState(null, '', '/?page=paper.qmd');
      const back = vi.spyOn(window.history, 'back').mockImplementation(() => {});
      try {
        render(<PreviewApp />);
        await waitFor(() => expect(latestPdf()?.path).toBe('paper.qmd'));
        expect(latestPdf().onBack).not.toBeNull();
        act(() => latestPdf().onBack!());
        await waitFor(() => expect(capturedIframeProps.at(-1)?.currentFilePath).toBe('index.qmd'));
        expect(back).not.toHaveBeenCalled();
      } finally {
        back.mockRestore();
      }
    });

    it('is hidden when the pane is the only page', async () => {
      runtimeMockState.files = [{ path: 'paper.qmd', docId: 'automerge:p' }];
      runtimeMockState.pdfPaths = ['paper.qmd'];
      render(<PreviewApp />);
      await waitFor(() => expect(latestPdf()?.path).toBe('paper.qmd'));
      expect(latestPdf().onBack).toBeNull();
    });

    it('stays correct after browser Back and Forward', async () => {
      runtimeMockState.files = [
        { path: 'index.qmd', docId: 'automerge:i' },
        { path: 'about.qmd', docId: 'automerge:a' },
        { path: 'paper.qmd', docId: 'automerge:p' },
      ];
      runtimeMockState.pdfPaths = ['paper.qmd', 'about.qmd'];
      const back = vi.spyOn(window.history, 'back').mockImplementation(() => {});
      try {
        render(<PreviewApp />);
        await waitFor(() => expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull());
        const navigate = capturedIframeProps.at(-1)!.onNavigateToDocument as (p: string, a: string | null) => void;
        act(() => navigate('about.qmd', null)); // entry 1
        await waitFor(() => expect(latestPdf()?.path).toBe('about.qmd'));

        // The browser's own Back to the boot entry: it restores that entry's state and URL.
        window.history.replaceState({ q2NavIndex: 0 }, '', '/?page=paper.qmd');
        await act(async () => void window.dispatchEvent(new PopStateEvent('popstate')));
        await waitFor(() => expect(latestPdf()?.path).toBe('paper.qmd'));
        // Index 0 and not the first page: Back goes to the first page instead of leaving the SPA.
        act(() => latestPdf().onBack!());
        expect(back).not.toHaveBeenCalled();
        await waitFor(() => expect(capturedIframeProps.at(-1)?.currentFilePath).toBe('index.qmd'));
      } finally {
        back.mockRestore();
      }
    });
  });
});

describe('PreviewApp: the session’s --to / -M (F8)', () => {
  const FLAGS = { to: 'typst', metadata: { toc: true } };

  /** `GET /api/preview/config` answers `config` (a Response factory), `/health` as usual. */
  function stubConfig(config: () => Response | Promise<Response>) {
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = typeof input === 'string' ? input : input.toString();
        if (url.endsWith('/health')) {
          return new Response(JSON.stringify({ status: 'ok', index_document_id: 'automerge:test-index-doc' }), {
            status: 200,
            headers: { 'content-type': 'application/json' },
          });
        }
        if (url.endsWith('/api/preview/config')) return config();
        return new Response('not found', { status: 404 });
      }),
    );
  }
  const ok = (body: unknown) =>
    new Response(JSON.stringify(body), { status: 200, headers: { 'content-type': 'application/json' } });

  beforeEach(() => {
    window.history.replaceState(null, '', '/');
  });

  it('sends the render block, the capture gate, and the native capability to wasm, and the render block plus the native capability to the resolver', async () => {
    stubConfig(() => ok({ allowEdit: false, render: FLAGS }));
    const runtime = await import('@quarto/preview-runtime');
    render(<PreviewApp />);
    await waitFor(() => expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull());
    const renderMock = runtime.renderPageForPreview as ReturnType<typeof vi.fn>;
    expect(renderMock.mock.calls.at(-1)?.[3]).toEqual({ ...FLAGS, captureUntransformedAst: false, nativeRender: true });
    const resolveMock = runtime.resolvePandocFormats as ReturnType<typeof vi.fn>;
    expect(resolveMock.mock.calls.at(-1)?.[1]).toEqual({ ...FLAGS, nativeRender: true });
  });

  it('with no render flags only the capture gate and the native capability reach wasm', async () => {
    stubConfig(() => ok({ allowEdit: false }));
    const runtime = await import('@quarto/preview-runtime');
    render(<PreviewApp />);
    await waitFor(() => expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull());
    expect((runtime.renderPageForPreview as ReturnType<typeof vi.fn>).mock.calls.at(-1)?.[3]).toEqual({
      captureUntransformedAst: false,
      nativeRender: true,
    });
    expect((runtime.resolvePandocFormats as ReturnType<typeof vi.fn>).mock.calls.at(-1)?.[1]).toEqual({ nativeRender: true });
  });

  it('an older server (config 404) is also read-only and capture-off', async () => {
    stubConfig(() => new Response('nope', { status: 404 }));
    const runtime = await import('@quarto/preview-runtime');
    render(<PreviewApp />);
    await waitFor(() => expect(screen.queryByTestId('q2-preview-iframe-mock')).not.toBeNull());
    expect((runtime.renderPageForPreview as ReturnType<typeof vi.fn>).mock.calls.at(-1)?.[3]).toEqual({
      captureUntransformedAst: false,
      nativeRender: true,
    });
  });

  it('hands the render block to the PDF pane', async () => {
    stubConfig(() => ok({ allowEdit: false, render: { ...FLAGS, metadata: { 'book-scope': 'book' } } }));
    runtimeMockState.formatKey = 'typst-pdf';
    render(<PreviewApp />);
    await waitFor(() => expect(screen.queryByTestId('pdf-pane-mock')).not.toBeNull());
    expect(capturedPdfProps.at(-1)?.render).toEqual({ ...FLAGS, metadata: { 'book-scope': 'book' } });
  });

  it('a config fetch that keeps failing is an error, not an unflagged html preview', async () => {
    stubConfig(() => new Response('boom', { status: 500 }));
    const runtime = await import('@quarto/preview-runtime');
    render(<PreviewApp />);
    await waitFor(() => expect(screen.queryByText(/preview settings/i)).not.toBeNull(), { timeout: 5000 });
    expect(screen.queryByTestId('q2-preview-iframe-mock')).toBeNull();
    expect(runtime.renderPageForPreview).not.toHaveBeenCalled();
  });
});
