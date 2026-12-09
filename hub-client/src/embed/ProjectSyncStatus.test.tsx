/**
 * @vitest-environment jsdom
 */

import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ProjectSyncStatus } from './parts';

interface BadgeProps {
  scope: 'project' | 'document';
  currentFilePath?: string | null;
  verbose?: boolean;
  dotPosition?: 'start' | 'end';
}

const h = vi.hoisted(() => ({
  props: null as BadgeProps | null,
}));

vi.mock('../components/SyncStatusBadge', () => ({
  default: (props: BadgeProps) => {
    h.props = props;
    return <output data-testid="sync-status-badge" />;
  },
}));

vi.mock('../components/DocumentEditor', () => ({ default: () => null }));
vi.mock('../components/render/PreviewRouter', () => ({ default: () => null }));

vi.mock('./ProjectProvider', () => ({
  useProjectFiles: () => ({ project: {}, error: null }),
  useProjectSelection: () => ({
    currentFile: { path: 'chapter.qmd', docId: 'doc-chapter' },
  }),
}));

beforeEach(() => {
  h.props = null;
});

afterEach(cleanup);

describe('ProjectSyncStatus', () => {
  it('defaults to project scope and binds the current file', () => {
    render(<ProjectSyncStatus />);

    expect(screen.getByTestId('sync-status-badge')).toBeTruthy();
    expect(h.props).toEqual({
      scope: 'project',
      currentFilePath: 'chapter.qmd',
      verbose: false,
      dotPosition: 'start',
    });
  });

  it('forwards verbose and dotPosition to SyncStatusBadge', () => {
    render(
      <ProjectSyncStatus
        scope="document"
        verbose
        dotPosition="end"
      />,
    );

    expect(h.props).toEqual({
      scope: 'document',
      currentFilePath: 'chapter.qmd',
      verbose: true,
      dotPosition: 'end',
    });
  });

  it('hides the sync UI when disabled', () => {
    const { container } = render(<ProjectSyncStatus enabled={false} />);

    expect(container.firstChild).toBeNull();
    expect(screen.queryByTestId('sync-status-badge')).toBeNull();
    expect(h.props).toBeNull();
  });
});
