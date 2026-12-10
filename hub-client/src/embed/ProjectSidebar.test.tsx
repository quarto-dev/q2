/**
 * @vitest-environment jsdom
 */

import '@testing-library/jest-dom/vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ProjectSidebar, ProjectSidebarSection } from './ProjectSidebar';

afterEach(cleanup);

describe('ProjectSidebar', () => {
  it('makes a disabled sidebar inert and exposes its disabled semantics', () => {
    const { rerender } = render(
      <ProjectSidebar disabled>
        <button type="button">Sidebar action</button>
      </ProjectSidebar>,
    );

    const sidebar = document.querySelector('.sidebar-sections');
    expect(sidebar).toHaveClass('sidebar-sections--disabled');
    expect(sidebar).toHaveAttribute('inert');
    expect(sidebar).toHaveAttribute('aria-disabled', 'true');

    rerender(
      <ProjectSidebar>
        <button type="button">Sidebar action</button>
      </ProjectSidebar>,
    );
    expect(sidebar).not.toHaveAttribute('inert');
    expect(sidebar).not.toHaveAttribute('aria-disabled');
  });
});

describe('ProjectSidebarSection', () => {
  it('uses unique disclosure and region ids for repeated sections', () => {
    render(
      <>
        <ProjectSidebar>
          <ProjectSidebarSection id="files" title="Files" defaultExpanded>
            First
          </ProjectSidebarSection>
        </ProjectSidebar>
        <ProjectSidebar>
          <ProjectSidebarSection id="files" title="Files" defaultExpanded>
            Second
          </ProjectSidebarSection>
        </ProjectSidebar>
      </>,
    );

    const buttons = screen.getAllByRole('button', { name: 'Files' });
    const regions = screen.getAllByRole('region', { name: 'Files' });
    expect(new Set(buttons.map((button) => button.id)).size).toBe(2);
    expect(new Set(regions.map((region) => region.id)).size).toBe(2);
    buttons.forEach((button, index) => {
      expect(button).toHaveAttribute('aria-expanded', 'true');
      expect(button).toHaveAttribute('aria-controls', regions[index].id);
      expect(regions[index]).toHaveAttribute('aria-labelledby', button.id);
      expect(button.querySelector('.section-chevron')).toHaveAttribute('aria-hidden', 'true');
    });
  });

  it('supports uncontrolled expansion and unmounts collapsed content', () => {
    render(
      <ProjectSidebar>
        <ProjectSidebarSection id="settings" title="Settings">
          <input aria-label="Setting value" />
        </ProjectSidebarSection>
      </ProjectSidebar>,
    );

    const button = screen.getByRole('button', { name: 'Settings' });
    expect(button).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument();

    fireEvent.click(button);
    expect(button).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByRole('textbox')).toBeInTheDocument();

    fireEvent.click(button);
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
  });

  it('supports controlled expansion without changing itself', () => {
    const onExpandedChange = vi.fn();
    const { rerender } = render(
      <ProjectSidebar>
        <ProjectSidebarSection id="files" title="Files" expanded={false} onExpandedChange={onExpandedChange}>
          File tree
        </ProjectSidebarSection>
      </ProjectSidebar>,
    );

    const button = screen.getByRole('button', { name: 'Files' });
    fireEvent.click(button);
    expect(onExpandedChange).toHaveBeenCalledWith(true);
    expect(button).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByText('File tree')).not.toBeInTheDocument();

    rerender(
      <ProjectSidebar>
        <ProjectSidebarSection id="files" title="Files" expanded onExpandedChange={onExpandedChange}>
          File tree
        </ProjectSidebarSection>
      </ProjectSidebar>,
    );
    expect(screen.getByRole('region', { name: 'Files' })).toHaveTextContent('File tree');
  });

  it('keeps header actions outside the disclosure button and preserves section order', () => {
    render(
      <ProjectSidebar>
        <ProjectSidebarSection id="settings" title="Settings" defaultExpanded>
          Settings content
        </ProjectSidebarSection>
        <ProjectSidebarSection
          id="files"
          title="Files"
          defaultExpanded
          headerActions={<button type="button">File status</button>}
        >
          Files content
        </ProjectSidebarSection>
      </ProjectSidebar>,
    );

    const sections = document.querySelectorAll('.sidebar-section');
    expect(sections[0]).toHaveTextContent('Settings content');
    expect(sections[1]).toHaveTextContent('Files content');
    const disclosure = screen.getByRole('button', { name: 'Files' });
    const action = screen.getByRole('button', { name: 'File status' });
    expect(disclosure).not.toContainElement(action);
    expect(disclosure.parentElement).toContainElement(action);
  });

  it('omits sections and chrome that a host does not compose', () => {
    render(
      <ProjectSidebar>
        <ProjectSidebarSection id="settings" title="Settings" defaultExpanded>
          Only settings
        </ProjectSidebarSection>
      </ProjectSidebar>,
    );

    expect(screen.getByText('Only settings')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Files' })).not.toBeInTheDocument();
    expect(screen.queryByRole('tree')).not.toBeInTheDocument();
    expect(document.querySelector('.project-column')).toBeNull();
  });
});
