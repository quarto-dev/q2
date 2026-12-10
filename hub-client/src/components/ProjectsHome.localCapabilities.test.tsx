/**
 * @vitest-environment jsdom
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import ProjectsHome from './ProjectsHome';
import { ThemeProvider } from './ThemeProvider';
import type { CollectionSnapshot } from '../services/projectSetService';

const mocks = vi.hoisted(() => ({
  localEditor: false,
  connect: vi.fn(),
  disconnect: vi.fn(),
  reclaimClosedLocalProject: vi.fn(),
}));

vi.mock('@quarto/preview-runtime', () => ({
  getProjectChoices: vi.fn(async () => [{ id: 'default', name: 'Default', description: 'A minimal project' }]),
  getProjectChoiceGroups: vi.fn(async () => []),
  createProject: vi.fn(),
  importProjectFromZip: vi.fn(),
  exportProjectAsZip: vi.fn(),
  connect: mocks.connect,
  disconnect: mocks.disconnect,
  getFileContent: vi.fn(),
  getBinaryFileContent: vi.fn(),
  isFileBinary: vi.fn(),
}));

vi.mock('../services/projectStorage', () => ({
  listProjects: vi.fn(async () => []),
  getProjectByIndexDocId: vi.fn(async () => null),
  addProject: vi.fn(),
  touchProject: vi.fn(async () => undefined),
  importProjects: vi.fn(),
}));

vi.mock('../services/userSettings', () => ({
  getUserIdentity: vi.fn(async () => ({
    key: 'identity',
    userId: 'local-user',
    userName: 'Local User',
    userColor: '#E91E63',
    createdAt: '2026-12-01T00:00:00.000Z',
    updatedAt: '2026-12-01T00:00:00.000Z',
  })),
  updateUserName: vi.fn(),
  updateUserColor: vi.fn(),
  resetUserIdentity: vi.fn(),
}));

vi.mock('../services/localDurability', () => ({
  isLocalEditor: () => mocks.localEditor,
  disconnectProjectForRuntime: mocks.disconnect,
  reportLocalFlush: vi.fn(async (barrier: () => Promise<void>) => barrier()),
}));

vi.mock('../services/projectSetService', () => ({ flush: vi.fn(async () => undefined) }));
vi.mock('../services/localReclamationRuntime', () => ({
  reclaimClosedLocalProject: mocks.reclaimClosedLocalProject,
}));
vi.mock('./auth/SignInStatus', () => ({
  default: () => <div data-testid="sign-in-status" />,
}));

const project = {
  indexDocId: 'automerge:project-1',
  syncServer: 'wss://sync.example.com',
  description: 'Quarterly report',
  addedAt: '2026-12-01T00:00:00.000Z',
  lastAccessed: '2026-12-01T00:00:00.000Z',
  summary: {
    fileCount: 2,
    topFiles: ['index.qmd', 'notes.qmd'],
    contributors: [{ name: 'Remote Person', color: '#3F51B5' }],
    asOf: '2026-12-01T00:00:00.000Z',
  },
};

const rootSet: CollectionSnapshot = {
  docId: 'automerge:root',
  syncServer: 'wss://sync.example.com',
  name: 'Personal',
  entries: [project],
  isRoot: true,
};

const teamDocs: CollectionSnapshot = {
  docId: 'automerge:team',
  syncServer: 'wss://sync.example.com',
  name: 'Team docs',
  entries: [project],
  isRoot: false,
};

function renderHome(entries = [project]) {
  return render(
    <ThemeProvider>
      <ProjectsHome
        onSelectProject={vi.fn()}
        onProjectCreated={vi.fn()}
        projectSetDocId="automerge:root"
        projectSetSyncServer="wss://sync.example.com"
        projectSetStatus="connected"
        projectSetEntries={entries}
        collections={[
          { ...rootSet, entries },
          { ...teamDocs, entries },
        ]}
        onCreateCollection={vi.fn(async () => 'automerge:new-collection')}
        onUnsubscribeCollection={vi.fn()}
        onSubscribeCollection={vi.fn()}
        onSwitchToClassicUi={vi.fn()}
      />
    </ThemeProvider>,
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.localEditor = false;
  mocks.connect.mockResolvedValue([]);
  mocks.disconnect.mockResolvedValue(undefined);
  mocks.reclaimClosedLocalProject.mockResolvedValue({ reclaimedDocumentIds: [] });
  Object.defineProperty(window, 'matchMedia', {
    configurable: true,
    value: vi.fn(() => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    })),
  });
});

afterEach(cleanup);

describe('ProjectsHome local capabilities', () => {
  it('keeps local project and collection organization while hiding sharing, presence, and subscriptions', async () => {
    mocks.localEditor = true;
    renderHome();

    expect(document.querySelector('.qh-collection-people')).toBeNull();
    expect(document.querySelector('.qh-card-footer .qh-facepile')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Peek — see what\'s inside Quarterly report' }));
    expect(screen.queryByText(/Remote Person/)).toBeNull();
    expect(screen.queryByText(/sync\.example\.com/)).toBeNull();
    fireEvent.keyDown(window, { key: 'Escape' });

    fireEvent.click(screen.getByRole('button', { name: 'Actions for Quarterly report' }));
    const projectMenu = screen.getByRole('menu', { name: 'Actions for Quarterly report' });
    expect(within(projectMenu).getByRole('menuitem', { name: 'Open' })).toBeTruthy();
    expect(within(projectMenu).getByRole('menuitem', { name: /Duplicate/ })).toBeTruthy();
    expect(within(projectMenu).getByRole('menuitem', { name: 'Download as ZIP' })).toBeTruthy();
    expect(within(projectMenu).getByRole('menuitem', { name: 'Rename…' })).toBeTruthy();
    expect(within(projectMenu).getByRole('menuitem', { name: /Delete from this browser/ })).toBeTruthy();
    expect(within(projectMenu).getByRole('menuitem', { name: /Move to collection/ })).toBeTruthy();
    expect(within(projectMenu).queryByRole('menuitem', { name: /Share link/ })).toBeNull();
    expect(within(projectMenu).queryByRole('menuitem', { name: /Copy project ID/ })).toBeNull();
    fireEvent.keyDown(window, { key: 'Escape' });

    fireEvent.click(screen.getByRole('button', { name: 'Actions for Team docs' }));
    const collectionMenu = screen.getByRole('menu', { name: 'Actions for Team docs' });
    expect(within(collectionMenu).getByRole('menuitem', { name: /Rename collection/ })).toBeTruthy();
    expect(within(collectionMenu).queryByRole('menuitem', { name: /People & invite/ })).toBeNull();
    expect(within(collectionMenu).queryByRole('menuitem', { name: /Leave collection/ })).toBeNull();
    expect(screen.getByRole('button', { name: '＋ New collection' })).toBeTruthy();
  });

  it('offers ZIP import and local identity settings without server, auth, or classic-UI controls', async () => {
    mocks.localEditor = true;
    renderHome([]);

    expect(screen.queryByTestId('sign-in-status')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Connect / Import ▾' })).toBeNull();
    fireEvent.click(screen.getAllByRole('button', { name: 'Import from ZIP' })[0]);
    const importDialog = screen.getByRole('dialog', { name: 'Add an existing project' });
    expect(within(importDialog).getByRole('button', { name: 'Import from ZIP' })).toBeTruthy();
    expect(within(importDialog).queryByRole('button', { name: 'Connect by link or ID' })).toBeNull();
    expect(screen.queryByLabelText('Paste a share link or project ID')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));

    fireEvent.click(screen.getByRole('button', { name: '＋ New project' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: /Default/ }));
    expect(screen.queryByText(/Syncs to/)).toBeNull();
    expect(screen.queryByLabelText('Sync server')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));

    fireEvent.click(await screen.findByRole('button', { name: 'Account: Local User' }));
    expect(screen.queryByRole('button', { name: 'Link another browser…' })).toBeNull();
    expect(screen.queryByRole('button', { name: /Switch to classic UI/ })).toBeNull();
    expect(screen.getByRole('button', { name: 'Export project list (JSON)…' })).toBeTruthy();
  });

  it('retains the ordinary hub controls as a non-local control', async () => {
    renderHome();

    expect(screen.getByTestId('sign-in-status')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Connect / Import ▾' })).toBeTruthy();
    expect(document.querySelector('.qh-collection-people')).not.toBeNull();
    expect(document.querySelector('.qh-card-footer .qh-facepile')).not.toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Actions for Quarterly report' }));
    expect(screen.getByRole('menuitem', { name: /Share link/ })).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: /Copy project ID/ })).toBeTruthy();
    fireEvent.keyDown(window, { key: 'Escape' });

    fireEvent.click(screen.getByRole('button', { name: 'Actions for Team docs' }));
    expect(screen.getByRole('menuitem', { name: /People & invite/ })).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: /Leave collection/ })).toBeTruthy();
    fireEvent.keyDown(window, { key: 'Escape' });

    fireEvent.click(await screen.findByRole('button', { name: 'Account: Local User' }));
    expect(screen.getByRole('button', { name: 'Link another browser…' })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Switch to classic UI/ })).toBeTruthy();
    await waitFor(() => expect(screen.getByRole('button', { name: 'Export project list (JSON)…' })).toBeTruthy());
  });
});
