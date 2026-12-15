/** @vitest-environment jsdom */

import { afterEach, describe, expect, it, vi } from 'vitest';

afterEach(() => {
  vi.unstubAllEnvs();
  vi.resetModules();
});

describe('resolveEditorRuntime', () => {
  it('selects the hosted local editor only for its dedicated build', async () => {
    vi.stubEnv('VITE_LOCAL_EDITOR', '1');
    vi.stubEnv('VITE_PREVIEW_EMBED', '0');
    vi.stubEnv('VITE_GOOGLE_CLIENT_ID', '');
    vi.resetModules();

    const { resolveEditorRuntime } = await import('./editorRuntime');

    expect(resolveEditorRuntime().kind).toBe('local-editor');
  });

  it('keeps an ordinary OIDC build on the authenticated hub runtime', async () => {
    vi.stubEnv('VITE_LOCAL_EDITOR', '0');
    vi.stubEnv('VITE_PREVIEW_EMBED', '0');
    vi.stubEnv('VITE_GOOGLE_CLIENT_ID', 'test-client-id');
    window.history.replaceState(null, '', '/?editorMode=local');
    vi.resetModules();

    const { resolveEditorRuntime } = await import('./editorRuntime');

    expect(resolveEditorRuntime().kind).toBe('hub-authenticated');
  });

  it('rejects ambiguous local and preview build flags', async () => {
    vi.stubEnv('VITE_LOCAL_EDITOR', '1');
    vi.stubEnv('VITE_PREVIEW_EMBED', '1');
    vi.resetModules();

    const { resolveEditorRuntime } = await import('./editorRuntime');

    expect(() => resolveEditorRuntime()).toThrow('mutually exclusive');
  });

  it('describes the restrictive local capabilities explicitly', async () => {
    vi.stubEnv('VITE_LOCAL_EDITOR', '1');
    vi.stubEnv('VITE_PREVIEW_EMBED', '0');
    vi.stubEnv('VITE_EPHEMERAL_STORAGE', '1');
    vi.stubEnv('VITE_Q2_SANDBOXED_PREVIEW_URL', 'https://quarto-dev.github.io/q2-sandbox/');
    vi.resetModules();

    const { resolveEditorRuntime } = await import('./editorRuntime');

    expect(resolveEditorRuntime()).toMatchObject({
      kind: 'local-editor',
      collaboration: false,
      presence: false,
      persistence: 'indexeddb',
      serverApis: {
        auth: false,
        preview: false,
        health: false,
        execution: false,
        diagnostics: false,
      },
      repositoryPolicy: {
        network: 'none',
        server: 'local://browser',
      },
      sandboxUrl: 'https://quarto-dev.github.io/q2-sandbox/',
    });
  });
});
