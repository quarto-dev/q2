/**
 * @vitest-environment jsdom
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import ProjectsHome from './ProjectsHome';
import { ThemeProvider } from './ThemeProvider';
import type { CollectionSnapshot } from '../services/projectSetService';

const mocks = vi.hoisted(() => ({
  createProject: vi.fn(),
  importProjectFromZip: vi.fn(),
  connect: vi.fn(),
  disconnect: vi.fn(),
  getFileContent: vi.fn(),
  isFileBinary: vi.fn(),
  localEditor: false,
  reclaimClosedLocalProject: vi.fn(),
  collectionFlush: vi.fn<() => Promise<void>>(),
  reportLocalFlush: vi.fn(async (barrier: () => Promise<void>) => barrier()),
}));

vi.mock('@quarto/preview-runtime', () => ({
  getProjectChoices: vi.fn(async () => [{ id: 'default', name: 'Default', description: 'A minimal project' }]),
  getProjectChoiceGroups: vi.fn(async () => []),
  createProject: mocks.createProject,
  importProjectFromZip: mocks.importProjectFromZip,
  exportProjectAsZip: vi.fn(),
  connect: mocks.connect,
  disconnect: mocks.disconnect,
  getFileContent: mocks.getFileContent,
  getBinaryFileContent: vi.fn(),
  isFileBinary: mocks.isFileBinary,
}));

vi.mock('../services/projectStorage', () => ({
  listProjects: vi.fn(async () => []),
}));

vi.mock('../services/userSettings', () => ({
  getUserIdentity: vi.fn(async () => null),
  updateUserName: vi.fn(),
  updateUserColor: vi.fn(),
  resetUserIdentity: vi.fn(),
}));

vi.mock('../services/localDurability', () => ({
  isLocalEditor: () => mocks.localEditor,
  disconnectProjectForRuntime: mocks.disconnect,
  reportLocalFlush: mocks.reportLocalFlush,
}));

vi.mock('../services/projectSetService', () => ({
  flush: mocks.collectionFlush,
}));

vi.mock('../services/localReclamationRuntime', () => ({
  reclaimClosedLocalProject: mocks.reclaimClosedLocalProject,
}));

vi.mock('../services/repositoryPolicy', () => ({
  defaultRepositorySyncServer: () => mocks.localEditor ? 'local://browser' : 'ws://sync.example',
  repositoryConnectionPolicy: (syncServer: string) => ({
    syncServer,
    resolvedSyncServer: syncServer,
    storage: 'indexeddb',
    network: 'websocket',
    storageAdapter: undefined,
  }),
}));

const rootSet: CollectionSnapshot = {
  docId: 'automerge:root',
  syncServer: 'ws://sync.example',
  name: 'Personal',
  entries: [],
  isRoot: true,
};

const project = {
  indexDocId: 'automerge:project-1',
  syncServer: 'ws://sync.example',
  description: 'Source project',
  addedAt: '2026-12-01T00:00:00.000Z',
  lastAccessed: '2026-12-01T00:00:00.000Z',
};

function deferred<T = void>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function renderHome(
  onProjectCreated: ReturnType<typeof vi.fn>,
  entries = [project],
  overrides: Record<string, unknown> = {},
) {
  return render(
    <ThemeProvider>
      <ProjectsHome
        onSelectProject={vi.fn()}
        onProjectCreated={onProjectCreated}
        projectSetStatus="connected"
        projectSetEntries={entries}
        collections={[{ ...rootSet, entries }]}
        {...overrides}
      />
    </ThemeProvider>,
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  Object.defineProperty(window, 'matchMedia', {
    configurable: true,
    value: vi.fn(() => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    })),
  });
  mocks.createProject.mockResolvedValue({
    success: true,
    files: [{ path: 'index.qmd', content_type: 'text', content: '# New' }],
  });
  mocks.importProjectFromZip.mockReturnValue([
    { path: 'index.qmd', content_type: 'text', content: '# Imported' },
  ]);
  mocks.connect.mockResolvedValue([{ path: 'index.qmd', docId: 'file-1' }]);
  mocks.disconnect.mockResolvedValue(undefined);
  mocks.getFileContent.mockReturnValue('# Source');
  mocks.isFileBinary.mockReturnValue(false);
  mocks.localEditor = false;
  mocks.reclaimClosedLocalProject.mockResolvedValue({ reclaimedDocumentIds: [] });
  mocks.collectionFlush.mockResolvedValue(undefined);
  mocks.reportLocalFlush.mockImplementation(async (barrier) => barrier());
  localStorage.clear();
});

afterEach(cleanup);

describe('ProjectsHome durability completion callbacks', () => {
  it('keeps the create dialog pending until project creation is durable', async () => {
    const completion = deferred();
    const onProjectCreated = vi.fn(() => completion.promise);
    renderHome(onProjectCreated, []);

    fireEvent.click(await screen.findByRole('button', { name: '＋ New ▾' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: /Default/ }));
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Durable project' } });
    fireEvent.click(screen.getByRole('button', { name: 'Create' }));
    await waitFor(() => expect(onProjectCreated).toHaveBeenCalledOnce());

    expect(screen.getByRole('dialog', { name: 'New default' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Creating…' })).toBeTruthy();

    await act(async () => completion.resolve());
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'New default' })).toBeNull());
  });

  it('keeps ZIP import pending until project creation is durable', async () => {
    const completion = deferred();
    const onProjectCreated = vi.fn(() => completion.promise);
    renderHome(onProjectCreated, []);

    fireEvent.click(await screen.findByRole('button', { name: 'Connect / Import ▾' }));
    fireEvent.click(screen.getByRole('button', { name: 'Import from ZIP' }));
    const input = screen.getByLabelText('ZIP file');
    const file = new File([new Uint8Array([1, 2, 3])], 'Imported.zip', { type: 'application/zip' });
    Object.defineProperty(file, 'arrayBuffer', { value: async () => new Uint8Array([1, 2, 3]).buffer });
    Object.defineProperty(input, 'files', { value: [file], configurable: true });
    fireEvent.change(input);
    fireEvent.click(screen.getByRole('button', { name: 'Import' }));
    await waitFor(() => expect(onProjectCreated).toHaveBeenCalledOnce());

    expect(screen.getByRole('dialog', { name: 'Add an existing project' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Importing…' })).toBeTruthy();

    await act(async () => completion.resolve());
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Add an existing project' })).toBeNull());
  });

  it('retains a pending collection assignment until its membership write is durable', async () => {
    mocks.localEditor = true;
    const completion = deferred();
    mocks.collectionFlush.mockReturnValue(completion.promise);
    const freshProject = { ...project, addedAt: new Date().toISOString() };
    localStorage.setItem('qh-collection-pending-v1', JSON.stringify({
      title: freshProject.description,
      collectionId: 'automerge:team',
      ts: Date.now(),
    }));
    const onAddProjectToCollection = vi.fn();
    renderHome(vi.fn(), [freshProject], { onAddProjectToCollection });

    await waitFor(() => expect(onAddProjectToCollection).toHaveBeenCalledOnce());
    expect(mocks.collectionFlush).toHaveBeenCalledOnce();
    expect(localStorage.getItem('qh-collection-pending-v1')).not.toBeNull();

    await act(async () => completion.resolve());
    await waitFor(() => expect(localStorage.getItem('qh-collection-pending-v1')).toBeNull());
  });

  it('does not let an older assignment flush remove a newer marker', async () => {
    mocks.localEditor = true;
    const completion = deferred();
    mocks.collectionFlush.mockReturnValue(completion.promise);
    const freshProject = { ...project, addedAt: new Date().toISOString() };
    const first = JSON.stringify({
      title: freshProject.description,
      collectionId: 'automerge:team',
      ts: Date.now(),
    });
    localStorage.setItem('qh-collection-pending-v1', first);
    renderHome(vi.fn(), [freshProject], { onAddProjectToCollection: vi.fn() });
    await waitFor(() => expect(mocks.collectionFlush).toHaveBeenCalledOnce());
    const newer = JSON.stringify({
      title: 'Newer project',
      collectionId: 'automerge:other',
      ts: Date.now(),
    });
    localStorage.setItem('qh-collection-pending-v1', newer);

    await act(async () => completion.resolve());

    expect(localStorage.getItem('qh-collection-pending-v1')).toBe(newer);
  });

  it('retries a failed membership flush without reloading the page', async () => {
    mocks.localEditor = true;
    mocks.collectionFlush.mockRejectedValueOnce(new Error('collection flush failed'));
    const freshProject = { ...project, addedAt: new Date().toISOString() };
    localStorage.setItem('qh-collection-pending-v1', JSON.stringify({
      title: freshProject.description,
      collectionId: 'automerge:team',
      ts: Date.now(),
    }));
    const onAddProjectToCollection = vi.fn();
    renderHome(vi.fn(), [freshProject], { onAddProjectToCollection });
    expect(await screen.findByText('collection flush failed')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));

    await waitFor(() => expect(onAddProjectToCollection).toHaveBeenCalledTimes(2));
    expect(mocks.collectionFlush).toHaveBeenCalledTimes(2);
    await waitFor(() => expect(localStorage.getItem('qh-collection-pending-v1')).toBeNull());
  });

  it('keeps duplicate pending until the new project is durable', async () => {
    const completion = deferred();
    const onProjectCreated = vi.fn(() => completion.promise);
    renderHome(onProjectCreated);

    fireEvent.click(await screen.findByRole('button', { name: 'Actions for Source project' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: /^Duplicate/ }));
    fireEvent.click(await screen.findByRole('button', { name: 'Duplicate' }));
    await waitFor(() => expect(onProjectCreated).toHaveBeenCalledOnce());

    expect(screen.getByRole('dialog', { name: 'Duplicate "Source project"' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Duplicating…' })).toBeTruthy();

    await act(async () => completion.resolve());
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Duplicate "Source project"' })).toBeNull());
  });
});

describe('ProjectsHome project reclamation', () => {
  const teamSet: CollectionSnapshot = {
    docId: 'automerge:team',
    syncServer: 'ws://sync.example',
    name: 'Team',
    entries: [project],
    isRoot: false,
  };

  function renderRemovalHome() {
    const onRemoveProjectFromSet = vi.fn();
    const onRemoveProjectFromCollection = vi.fn();
    renderHome(vi.fn(), [project], {
      collections: [{ ...rootSet, entries: [project] }, teamSet],
      onRemoveProjectFromSet,
      onRemoveProjectFromCollection,
    });
    return { onRemoveProjectFromSet, onRemoveProjectFromCollection };
  }

  async function openProjectAction(label: RegExp) {
    fireEvent.click(await screen.findByRole('button', { name: 'Actions for Source project' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: label }));
  }

  it('uses the local deletion label and irreversible-backup warning', async () => {
    mocks.localEditor = true;
    renderRemovalHome();

    await openProjectAction(/^Delete from this browser/);

    expect(screen.queryByRole('menuitem', { name: /Remove from this device/ })).toBeNull();
    expect(screen.getByRole('dialog', { name: 'Delete "Source project" from this browser?' })).toBeTruthy();
    expect(screen.getByText(/irreversible without a ZIP backup/i)).toBeTruthy();
  });

  it('awaits closed-project reclamation without repeating membership removal', async () => {
    mocks.localEditor = true;
    const callbacks = renderRemovalHome();
    await openProjectAction(/^Delete from this browser/);

    fireEvent.click(screen.getByRole('button', { name: 'Delete from this browser' }));

    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(mocks.reclaimClosedLocalProject).toHaveBeenCalledWith(project.indexDocId);
    expect(callbacks.onRemoveProjectFromSet).not.toHaveBeenCalled();
    expect(callbacks.onRemoveProjectFromCollection).not.toHaveBeenCalled();
  });

  it('keeps the dialog open and shows reclamation failure', async () => {
    mocks.localEditor = true;
    mocks.reclaimClosedLocalProject.mockRejectedValue(new Error('IndexedDB removal failed'));
    const callbacks = renderRemovalHome();
    await openProjectAction(/^Delete from this browser/);

    fireEvent.click(screen.getByRole('button', { name: 'Delete from this browser' }));

    expect((await screen.findByRole('alert')).textContent).toContain('IndexedDB removal failed');
    expect(screen.getByRole('dialog', { name: 'Delete "Source project" from this browser?' })).toBeTruthy();
    expect(callbacks.onRemoveProjectFromSet).not.toHaveBeenCalled();
    expect(callbacks.onRemoveProjectFromCollection).not.toHaveBeenCalled();
  });

  it('stays pending and prevents duplicate submission until reclamation settles', async () => {
    mocks.localEditor = true;
    const completion = deferred<{ reclaimedDocumentIds: string[] }>();
    mocks.reclaimClosedLocalProject.mockReturnValue(completion.promise);
    renderRemovalHome();
    await openProjectAction(/^Delete from this browser/);

    const confirm = screen.getByRole('button', { name: 'Delete from this browser' });
    fireEvent.click(confirm);
    fireEvent.click(confirm);

    expect(mocks.reclaimClosedLocalProject).toHaveBeenCalledOnce();
    expect((confirm as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('button', { name: 'Cancel' }) as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByRole('dialog', { name: 'Delete "Source project" from this browser?' })).toBeTruthy();

    await act(async () => completion.resolve({ reclaimedDocumentIds: [] }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('retains the ordinary hub label, copy, synchronous actions, and close', async () => {
    const callbacks = renderRemovalHome();

    await openProjectAction(/^Remove from this device/);
    expect(screen.queryByRole('menuitem', { name: /Delete from this browser/ })).toBeNull();
    expect(screen.getByText("This doesn't delete the project for others — anyone who has it keeps it.")).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Remove' }));

    expect(callbacks.onRemoveProjectFromCollection).toHaveBeenCalledWith(teamSet.docId, project.indexDocId);
    expect(callbacks.onRemoveProjectFromSet).toHaveBeenCalledWith(project.indexDocId);
    expect(mocks.reclaimClosedLocalProject).not.toHaveBeenCalled();
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});
