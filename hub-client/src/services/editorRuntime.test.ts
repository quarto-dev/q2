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
    vi.resetModules();

    const { resolveEditorRuntime } = await import('./editorRuntime');

    expect(resolveEditorRuntime().kind).toBe('hub-authenticated');
  });
});
