/**
 * @vitest-environment jsdom
 */

import '@testing-library/jest-dom/vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import DocumentTopBar from '../components/DocumentTopBar';
import ModalDialog from '../components/ModalDialog';
import SidebarDrawer from '../components/SidebarDrawer';
import { useSidebarDrawer } from './useSidebarDrawer';

beforeEach(() => {
  vi.stubGlobal('matchMedia', (query: string) => ({
    matches: true,
    media: query,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }));
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function DrawerHarness({ label }: { label: string }) {
  const drawer = useSidebarDrawer();
  return (
    <>
      <DocumentTopBar
        currentFilePath={null}
        sidebarOpen={drawer.sidebarVisible}
        onToggleSidebar={drawer.toggle}
        sidebarToggleRef={drawer.toggleRef}
        sidebarDrawerId={drawer.drawerId}
      />
      <SidebarDrawer drawer={drawer}>
        <button type="button">{label}</button>
      </SidebarDrawer>
    </>
  );
}

function NestedDialogDrawer() {
  const drawer = useSidebarDrawer();
  const [dialogOpen, setDialogOpen] = useState(false);
  return (
    <>
      <DocumentTopBar
        currentFilePath={null}
        sidebarOpen={drawer.sidebarVisible}
        onToggleSidebar={drawer.toggle}
        sidebarToggleRef={drawer.toggleRef}
        sidebarDrawerId={drawer.drawerId}
      />
      <SidebarDrawer drawer={drawer}>
        <div className="qh-scope">
          <button type="button" onClick={() => setDialogOpen(true)}>Open dialog</button>
          {dialogOpen && (
            <ModalDialog title="Nested dialog" onClose={() => setDialogOpen(false)}>
              <button type="button">Dialog action</button>
            </ModalDialog>
          )}
        </div>
      </SidebarDrawer>
    </>
  );
}

describe('useSidebarDrawer composition', () => {
  it('gives each drawer a unique id referenced by its own toggle', () => {
    render(
      <>
        <DrawerHarness label="First drawer action" />
        <DrawerHarness label="Second drawer action" />
      </>,
    );

    const drawers = document.querySelectorAll<HTMLElement>('.sidebar-drawer');
    const toggles = screen.getAllByRole('button', { name: 'Toggle sidebar' });
    expect(drawers).toHaveLength(2);
    expect(new Set([...drawers].map((drawer) => drawer.id)).size).toBe(2);
    drawers.forEach((drawer, index) => {
      expect(drawer.id).not.toBe('sidebar-drawer');
      expect(toggles[index]).toHaveAttribute('aria-controls', drawer.id);
    });
  });

  it('keeps the drawer open when a nested dialog consumes Escape', () => {
    render(<NestedDialogDrawer />);

    const toggle = screen.getByRole('button', { name: 'Toggle sidebar' });
    fireEvent.click(toggle);
    fireEvent.click(screen.getByRole('button', { name: 'Open dialog' }));
    const dialog = screen.getByRole('dialog', { name: 'Nested dialog' });

    expect(fireEvent.keyDown(dialog, { key: 'Escape' })).toBe(false);
    expect(screen.queryByRole('dialog', { name: 'Nested dialog' })).not.toBeInTheDocument();
    expect(document.querySelector('.sidebar-drawer')).toHaveClass('open');
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
  });
});
