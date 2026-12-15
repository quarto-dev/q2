/** @vitest-environment jsdom */
import { render, screen } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import SignInStatus, { SignInStatusProvider } from './SignInStatus';

it('carries its style scope when mounted outside a project part', () => {
  render(
    <SignInStatusProvider value={{ email: 'user@example.com', onSignOut: vi.fn() }}>
      <SignInStatus />
    </SignInStatusProvider>,
  );
  expect(screen.getByTestId('auth-status').classList).toContain('qh-scope');
});
