/** @vitest-environment jsdom */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import ProjectsHome from './ProjectsHome';
import { ThemeProvider } from './ThemeProvider';
import type { CollectionSnapshot } from '../services/projectSetService';

const mocks = vi.hoisted(() => ({
  connect: vi.fn(),
  disconnect: vi.fn(),
  createProject: vi.fn(),
  importProjectFromZip: vi.fn(),
  exportProjectAsZip: vi.fn(),
  getFileContent: vi.fn(),
  isFileBinary: vi.fn(),
  policies: [] as Array<{
    syncServer: string;
    resolvedSyncServer: string;
    storage: 'indexeddb';
    network: 'none';
    storageAdapter: { id: number };
  }>,
}));

vi.mock('@quarto/preview-runtime', () => ({
  getProjectChoices: vi.fn(async () => [
    { id: 'default', name: 'Default', description: 'A minimal project' },
  ]),
  getProjectChoiceGroups: vi.fn(async () => []),
  createProject: mocks.createProject,
  importProjectFromZip: mocks.importProjectFromZip,
  exportProjectAsZip: mocks.exportProjectAsZip,
  connect: mocks.connect,
  disconnect: mocks.disconnect,
  getFileContent: mocks.getFileContent,
  getBinaryFileContent: vi.fn(),
  isFileBinary: mocks.isFileBinary,
}));

vi.mock('../services/projectStorage', () => ({
  listProjects: vi.fn(async () => []),
  getProjectByIndexDocId: vi.fn(async () => null),
  addProject: vi.fn(),
  touchProject: vi.fn(async () => {}),
}));
vi.mock('../services/userSettings', () => ({
  getUserIdentity: vi.fn(async () => null),
  updateUserName: vi.fn(),
  updateUserColor: vi.fn(),
  resetUserIdentity: vi.fn(),
}));
vi.mock('../services/localDurability', () => ({
  isLocalEditor: vi.fn(() => true),
  disconnectProjectForRuntime: mocks.disconnect,
  reportLocalFlush: vi.fn(async (barrier: () => Promise<void>) => barrier()),
}));
vi.mock('../services/projectSetService', () => ({ flush: vi.fn(async () => {}) }));
vi.mock('../services/localReclamationRuntime', () => ({
  reclaimClosedLocalProject: vi.fn(),
}));
vi.mock('../services/repositoryPolicy', () => ({
  LOCAL_EDITOR_SYNC_SERVER: 'local://browser',
  defaultRepositorySyncServer: vi.fn(() => 'local://browser'),
  repositoryConnectionPolicy: vi.fn((syncServer: string) => {
    const policy = {
      syncServer: 'local://browser',
      resolvedSyncServer: 'local://browser',
      storage: 'indexeddb' as const,
      network: 'none' as const,
      storageAdapter: { id: mocks.policies.length },
    };
    mocks.policies.push(policy);
    expect(syncServer).toBe('wss://remote.example');
    return policy;
  }),
}));

import { repositoryConnectionPolicy } from '../services/repositoryPolicy';

const project = {
  indexDocId: 'automerge:project-1',
  syncServer: 'wss://remote.example',
  description: 'Local project',
  addedAt: '2026-12-01T00:00:00.000Z',
  lastAccessed: '2026-12-01T00:00:00.000Z',
};

function rootSet(entries: typeof project[] = [project]): CollectionSnapshot {
  return {
    docId: 'automerge:root',
    syncServer: 'local://browser',
    name: 'My projects',
    entries,
    isRoot: true,
  };
}

function renderHome(onProjectCreated = vi.fn(async () => {}), entries = [project]) {
  const onUpdateProjectSummary = vi.fn();
  render(
    <ThemeProvider>
      <ProjectsHome
        onSelectProject={vi.fn()}
        onProjectCreated={onProjectCreated}
        projectSetStatus="connected"
        projectSetEntries={entries}
        collections={[rootSet(entries)]}
        onUpdateProjectSummary={onUpdateProjectSummary}
      />
    </ThemeProvider>,
  );
  return { onProjectCreated, onUpdateProjectSummary };
}

function expectLocalConnect(call: number) {
  expect(mocks.connect).toHaveBeenNthCalledWith(
    call,
    'local://browser',
    project.indexDocId,
    undefined,
    undefined,
    undefined,
    {
      storage: 'indexeddb',
      network: 'none',
      storageAdapter: mocks.policies[call - 1]?.storageAdapter,
    },
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.policies.length = 0;
  mocks.connect.mockResolvedValue([{ path: 'index.qmd', docId: 'automerge:file' }]);
  mocks.disconnect.mockResolvedValue(undefined);
  mocks.createProject.mockResolvedValue({
    success: true,
    files: [{ path: 'index.qmd', content_type: 'text', content: '# New' }],
  });
  mocks.importProjectFromZip.mockReturnValue([
    { path: 'index.qmd', content_type: 'text', content: '# Imported' },
  ]);
  mocks.exportProjectAsZip.mockReturnValue(new Uint8Array([1, 2, 3]));
  mocks.getFileContent.mockReturnValue('# Source');
  mocks.isFileBinary.mockReturnValue(false);
  Object.defineProperty(window, 'matchMedia', {
    configurable: true,
    value: vi.fn(() => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    })),
  });
  Object.defineProperty(URL, 'createObjectURL', {
    configurable: true,
    value: vi.fn(() => 'blob:local-project'),
  });
  Object.defineProperty(URL, 'revokeObjectURL', {
    configurable: true,
    value: vi.fn(),
  });
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('ProjectsHome local repository operations', () => {
  it('exports ZIP through the repository policy with an explicit fresh adapter', async () => {
    renderHome();

    fireEvent.click(await screen.findByRole('button', { name: 'Actions for Local project' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Download as ZIP' }));

    await waitFor(() => expect(mocks.exportProjectAsZip).toHaveBeenCalledOnce());
    expect(repositoryConnectionPolicy).toHaveBeenCalledWith('wss://remote.example');
    expectLocalConnect(1);
  });

  it('duplicates through the repository policy without a storage fallback', async () => {
    const { onProjectCreated } = renderHome();

    fireEvent.click(await screen.findByRole('button', { name: 'Actions for Local project' }));
    fireEvent.click(screen.getByRole('menuitem', { name: /^Duplicate/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Duplicate' }));

    await waitFor(() => expect(onProjectCreated).toHaveBeenCalledOnce());
    expectLocalConnect(1);
    expect(onProjectCreated.mock.calls[0]?.[3]).toBe('local://browser');
  });

  it('refreshes peek details through the repository policy', async () => {
    const { onUpdateProjectSummary } = renderHome();

    fireEvent.click(await screen.findByRole('button', {
      name: "Peek — see what's inside Local project",
    }));
    fireEvent.click(screen.getByRole('button', { name: 'Load details' }));

    await waitFor(() => expect(onUpdateProjectSummary).toHaveBeenCalledOnce());
    expectLocalConnect(1);
  });

  it('uses the local sentinel for new and ZIP-imported project creation', async () => {
    const { onProjectCreated } = renderHome(vi.fn(async () => {}), []);
    fireEvent.click(await screen.findByRole('button', { name: '＋ New project' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: /Default/ }));
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'New local' } });
    fireEvent.click(screen.getByRole('button', { name: 'Create' }));
    await waitFor(() => expect(onProjectCreated).toHaveBeenCalledOnce());
    expect(onProjectCreated.mock.calls[0]?.[3]).toBe('local://browser');

    fireEvent.click(screen.getAllByRole('button', { name: 'Import from ZIP' })[0]);
    const input = screen.getByLabelText('ZIP file');
    const file = new File([new Uint8Array([1, 2, 3])], 'local.zip', { type: 'application/zip' });
    Object.defineProperty(file, 'arrayBuffer', {
      value: async () => new Uint8Array([1, 2, 3]).buffer,
    });
    Object.defineProperty(input, 'files', { configurable: true, value: [file] });
    fireEvent.change(input);
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Imported local' } });
    fireEvent.click(screen.getByRole('button', { name: 'Import' }));

    await waitFor(() => expect(onProjectCreated).toHaveBeenCalledTimes(2));
    expect(onProjectCreated.mock.calls[1]?.[3]).toBe('local://browser');
  });
});
