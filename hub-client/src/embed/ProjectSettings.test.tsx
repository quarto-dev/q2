/**
 * @vitest-environment jsdom
 */

import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { ProjectSettings } from './ProjectSettings';
import { usePreference } from '../hooks/usePreference';

function ScrollSyncReader() {
  const [enabled] = usePreference('scrollSyncEnabled');
  return <output data-testid="scroll-sync-reader">{String(enabled)}</output>;
}

beforeEach(() => {
  localStorage.clear();
});

afterEach(() => {
  cleanup();
  localStorage.clear();
});

describe('ProjectSettings', () => {
  it('renders every preference without a project provider', () => {
    render(<ProjectSettings />);

    expect(screen.getAllByRole('checkbox')).toHaveLength(5);
    for (const name of [
      /Scroll sync/,
      /Collapse error overlay/,
      /Nesting cursor/,
      /Rich-text editor/,
      /Document branches/,
    ]) {
      expect(screen.getByRole('checkbox', { name })).toBeTruthy();
    }
  });

  it('reads, persists, and synchronizes the scroll-sync preference', () => {
    localStorage.setItem('quarto-hub:preferences', JSON.stringify({
      version: 1,
      scrollSyncEnabled: false,
      errorOverlayCollapsed: true,
      colorScheme: 'auto',
    }));
    render(
      <>
        <ProjectSettings />
        <ScrollSyncReader />
      </>,
    );

    const toggle = screen.getByRole('checkbox', { name: /Scroll sync/ }) as HTMLInputElement;
    expect(toggle.checked).toBe(false);
    expect(screen.getByTestId('scroll-sync-reader').textContent).toBe('false');

    fireEvent.click(toggle);

    expect(toggle.checked).toBe(true);
    expect(screen.getByTestId('scroll-sync-reader').textContent).toBe('true');
    expect(JSON.parse(localStorage.getItem('quarto-hub:preferences')!).scrollSyncEnabled).toBe(true);
  });
});
