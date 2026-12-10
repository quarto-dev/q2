/**
 * @vitest-environment jsdom
 *
 * The "＋ New" menu renders the project-choice registry as a tree
 * (bd-q33ylfxf): each choice's `path` becomes a submenu, so the skeleton
 * templates and the populated examples sit in separate groups and two
 * choices may share a display name without colliding.
 */
import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup, within } from '@testing-library/react';
import ProjectsHome from './ProjectsHome';
import { ThemeProvider } from './ThemeProvider';
import type { CollectionSnapshot } from '../services/projectSetService';

const choices = [
  { id: 'default', name: 'Default', description: 'A minimal Quarto project', path: ['Templates'] },
  { id: 'website', name: 'Website', description: 'A Quarto website with navigation', path: ['Templates'] },
  { id: 'presentation', name: 'Presentation', description: 'A reveal.js deck', path: ['Templates'] },
  { id: 'example-website', name: 'Website', description: 'A few pages and a tour', path: ['Examples'], seed: true },
  { id: 'example-article', name: 'Article', description: 'A short article', path: ['Examples'], seed: true },
];

const groups = [
  { path: ['Templates'], description: 'Bare skeletons with just enough structure to start writing' },
  { path: ['Examples'], description: 'Filled-in projects that show what each format can do' },
];

vi.mock('@quarto/preview-runtime', () => ({
  getProjectChoices: vi.fn(async () => choices),
  getProjectChoiceGroups: vi.fn(async () => groups),
  createProject: vi.fn(),
  importProjectFromZip: vi.fn(),
  exportProjectAsZip: vi.fn(),
  connect: vi.fn(),
  disconnect: vi.fn().mockResolvedValue(undefined),
  getFileContent: vi.fn(),
  getBinaryFileContent: vi.fn(),
  isFileBinary: vi.fn(),
}));

// Keep ProjectsHome's mount-time storage reads off fake-indexeddb: opening
// the DB runs schema migrations that console.log asynchronously, and these
// tests finish fast enough that the logs can outlive the file, failing the
// run with "Closing rpc while onUserConsoleLog was pending".
vi.mock('../services/projectStorage', () => ({
  listProjects: vi.fn().mockResolvedValue([]),
}));

vi.mock('../services/userSettings', () => ({
  getUserIdentity: vi.fn().mockResolvedValue(null),
  updateUserName: vi.fn(),
  updateUserColor: vi.fn(),
  resetUserIdentity: vi.fn(),
}));

afterEach(cleanup);

const rootSet: CollectionSnapshot = {
  docId: 'automerge:root1',
  syncServer: 'wss://sync.example.com',
  name: 'Personal',
  entries: [],
  isRoot: true,
};

function renderHome() {
  return render(
    <ThemeProvider>
      <ProjectsHome
        onSelectProject={vi.fn()}
        projectSetStatus="connected"
        projectSetEntries={[]}
        collections={[rootSet]}
      />
    </ThemeProvider>,
  );
}

describe('ProjectsHome New menu tree', () => {
  it('shows one submenu per path group instead of a flat list', async () => {
    renderHome();
    fireEvent.click(await screen.findByRole('button', { name: '＋ New ▾' }));
    const menu = await screen.findByRole('menu', { name: 'New project' });

    expect(within(menu).getByRole('menuitem', { name: /Templates/ })).toBeTruthy();
    expect(within(menu).getByRole('menuitem', { name: /Examples/ })).toBeTruthy();
    // Leaves are not visible until their group opens.
    expect(within(menu).queryByRole('menuitem', { name: /Default/ })).toBeNull();
    expect(within(menu).queryByRole('menuitem', { name: /Article/ })).toBeNull();
  });

  it('explains each group with subtext from the registry', async () => {
    renderHome();
    fireEvent.click(await screen.findByRole('button', { name: '＋ New ▾' }));
    const menu = await screen.findByRole('menu', { name: 'New project' });
    const templates = within(menu).getByRole('menuitem', { name: /Templates/ });
    await screen.findByText('Bare skeletons with just enough structure to start writing');
    expect(templates.textContent).toContain('Bare skeletons');
    // Group labels are bold like the leaves they hold.
    expect(templates.classList.contains('strong')).toBe(true);
    expect(within(menu).getByRole('menuitem', { name: /Examples/ }).textContent).toContain(
      'Filled-in projects',
    );
  });

  it('opens a group to reveal its choices in registry order', async () => {
    renderHome();
    fireEvent.click(await screen.findByRole('button', { name: '＋ New ▾' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: /Templates/ }));

    const submenu = await screen.findByRole('menu', { name: 'Templates' });
    const labels = within(submenu)
      .getAllByRole('menuitem')
      .map((el) => el.querySelector('.qh-menu-item-label')?.textContent);
    expect(labels).toEqual(['Default', 'Website', 'Presentation']);
  });

  it('keeps the two "Website" choices apart, one per group', async () => {
    renderHome();
    fireEvent.click(await screen.findByRole('button', { name: '＋ New ▾' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: /Examples/ }));

    const examples = await screen.findByRole('menu', { name: 'Examples' });
    const websiteInExamples = within(examples).getByRole('menuitem', { name: /Website/ });
    expect(websiteInExamples.textContent).toContain('A few pages and a tour');
    expect(within(examples).queryByRole('menuitem', { name: /Default/ })).toBeNull();
  });
});
