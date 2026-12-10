/**
 * @vitest-environment jsdom
 */

import '@testing-library/jest-dom/vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import SidebarTabs from './SidebarTabs';

afterEach(cleanup);

function sidebar() {
  return <SidebarTabs>{(id) => <span>{`${id} content`}</span>}</SidebarTabs>;
}

describe('SidebarTabs disclosure contract', () => {
  it('labels regions and unmounts collapsed content', () => {
    render(sidebar());

    const files = screen.getByRole('button', { name: /FILES/ });
    const region = screen.getByRole('region', { name: /FILES/ });
    expect(files).toHaveAttribute('aria-expanded', 'true');
    expect(files).toHaveAttribute('aria-controls', region.id);
    expect(region).toHaveAttribute('aria-labelledby', files.id);
    expect(region).toHaveTextContent('files content');
    expect(screen.queryByText('project content')).not.toBeInTheDocument();

    fireEvent.click(files);
    expect(files).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByText('files content')).not.toBeInTheDocument();
  });

  it('uses unique ids and hides decorative chevrons with two sidebars', () => {
    render(<>{sidebar()}{sidebar()}</>);

    const buttons = screen.getAllByRole('button', { name: /FILES/ });
    const regions = screen.getAllByRole('region', { name: /FILES/ });
    expect(new Set(buttons.map((button) => button.id)).size).toBe(2);
    expect(new Set(regions.map((region) => region.id)).size).toBe(2);
    buttons.forEach((button, index) => {
      expect(button).toHaveAttribute('aria-controls', regions[index].id);
      expect(button.querySelector('.section-chevron')).toHaveAttribute('aria-hidden', 'true');
    });
  });
});
