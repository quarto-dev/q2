/** @vitest-environment jsdom */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/react';
import type { ReactElement, ReactNode } from 'react';

const mocks = vi.hoisted(() => ({
  render: vi.fn(),
  restore: vi.fn(),
  save: vi.fn(),
  setupUpdates: vi.fn(),
}));

vi.mock('react-dom/client', () => ({
  createRoot: () => ({ render: mocks.render }),
}));
vi.mock('@react-oauth/google', () => ({
  GoogleOAuthProvider: ({ children }: { children: ReactNode }) => (
    <div data-testid="google-oauth-provider">{children}</div>
  ),
}));
vi.mock('./App', () => ({ default: () => <div>App</div> }));
vi.mock('./components/ThemeProvider', () => ({
  ThemeProvider: ({ children }: { children: ReactNode }) => children,
}));
vi.mock('./components/UpdateAvailableToast', () => ({ default: () => null }));
vi.mock('./auth/AuthProvider', () => ({
  AuthProviderRoot: ({ children }: { children: ReactNode }) => (
    <div data-testid="auth-provider-root">{children}</div>
  ),
}));
vi.mock('./auth/authProviderContext', () => ({ noopAuthProvider: {} }));
vi.mock('./auth/GoogleAuthProvider', () => ({ googleAuthProvider: {} }));
vi.mock('./utils/routing', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./utils/routing')>()),
  restorePreAuthHash: () => mocks.restore(),
  savePreAuthHash: () => mocks.save(),
}));
vi.mock('./pwa', () => ({ setupSwUpdates: () => mocks.setupUpdates() }));
vi.mock('./pwaPrompt', () => ({ pwaPrompt: vi.fn() }));
vi.mock('./pandoc/devHarness', () => ({ installDevHarness: vi.fn() }));

beforeEach(() => {
  document.body.innerHTML = '<div id="root"></div>';
  mocks.restore.mockReturnValue(false);
});

afterEach(() => {
  vi.clearAllMocks();
  vi.unstubAllEnvs();
  vi.resetModules();
  delete (window as Window & { __quartoTestReady?: Promise<unknown> }).__quartoTestReady;
});

describe('local editor root bootstrap', () => {
  it('mounts no auth state, pre-auth hash handling, or E2E hooks', async () => {
    vi.stubEnv('VITE_LOCAL_EDITOR', '1');
    vi.stubEnv('VITE_PREVIEW_EMBED', '0');
    vi.stubEnv('VITE_GOOGLE_CLIENT_ID', '');
    vi.stubEnv('VITE_E2E', '1');

    await import('./main');

    expect(mocks.restore).not.toHaveBeenCalled();
    expect(mocks.save).not.toHaveBeenCalled();
    expect(window.__quartoTestReady).toBeUndefined();
    const root = mocks.render.mock.calls[0][0] as ReactElement;
    const view = render(root);
    expect(view.queryByTestId('google-oauth-provider')).toBeNull();
    expect(view.queryByTestId('auth-provider-root')).toBeNull();
  });

  it('retains authenticated-hub providers and pre-auth hash handling', async () => {
    vi.stubEnv('VITE_LOCAL_EDITOR', '0');
    vi.stubEnv('VITE_PREVIEW_EMBED', '0');
    vi.stubEnv('VITE_GOOGLE_CLIENT_ID', 'client-id');

    await import('./main');

    expect(mocks.restore).toHaveBeenCalledOnce();
    const root = mocks.render.mock.calls[0][0] as ReactElement;
    const view = render(root);
    expect(view.getByTestId('google-oauth-provider')).toBeTruthy();
    expect(view.getByTestId('auth-provider-root')).toBeTruthy();
  });
});
