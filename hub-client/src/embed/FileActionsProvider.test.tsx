/**
 * @vitest-environment jsdom
 */

import '@testing-library/jest-dom/vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { useLayoutEffect } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type * as Monaco from 'monaco-editor';
import type { FileEntry } from '@quarto/preview-runtime';
import type { FileSidebarToolbarProps } from '../components/FileSidebarToolbar';
import type { FileTreeProps } from '../components/FileTree';
import type { ImportDialogProps } from '../components/ImportDialog';
import type { NewFileDialogProps } from '../components/NewFileDialog';
import type { SearchFilesDialogProps } from '../components/SearchFilesDialog';
import type { ImportFormats, ImportOutcome } from '../pandoc/importService';
import type { CommitResult } from '../services/importStorage';
import type { DroppedEntries } from '../utils/droppedEntries';
import { FileActionsProvider, type FileActionAdapters } from './useFileActions';
import {
  useFileActionCapabilities,
  useFileActions,
  type FileActions,
} from './fileActionsContext';
import { ProjectFileToolbar, ProjectFileTree } from './parts';

const indexFile = { path: 'index.qmd', docId: 'doc-index' };
const otherFile = { path: 'other.qmd', docId: 'doc-other' };
const formats: ImportFormats = {
  formats: [{ id: 'docx', label: 'Word', extensions: ['.docx'], mimeTypes: [] }],
  maxSourceBytes: 25 * 1024 * 1024,
};
const importOutcome: Extract<ImportOutcome, { ok: true }> = {
  ok: true,
  qmd: '# Imported',
  media: [],
  diagnostics: [],
};

const h = vi.hoisted(() => ({
  files: [] as FileEntry[],
  folders: [] as string[],
  fileContents: new Map<string, string>(),
  currentFile: null as FileEntry | null,
  editor: null as Monaco.editor.IStandaloneCodeEditor | null,
  replayActive: false,
  actions: null as FileActions | null,
  capabilities: null as ReturnType<typeof useFileActionCapabilities> | null,
  openFile: vi.fn(),
  setContent: vi.fn(),
  cancelEditorViewStateRestore: vi.fn(),
  createFile: vi.fn(),
  createBinaryFile: vi.fn(),
  createFolder: vi.fn(),
  deleteFile: vi.fn(),
  deleteFolder: vi.fn(),
  renameFile: vi.fn(),
  processFileForUpload: vi.fn(),
  validateFileSize: vi.fn(),
  collectDroppedEntries: vi.fn(),
  useProjectSearch: vi.fn(),
  searchFiles: vi.fn(),
  toolbarProps: null as Partial<FileSidebarToolbarProps> | null,
  treeProps: null as Partial<FileTreeProps> | null,
  searchProps: null as SearchFilesDialogProps | null,
  importProps: null as ImportDialogProps | null,
  newFileDialogProps: null as NewFileDialogProps | null,
  toolbarRenders: 0,
  treeRenders: 0,
}));

vi.mock('@quarto/preview-runtime', () => ({
  createFile: h.createFile,
  createBinaryFile: h.createBinaryFile,
  createFolder: h.createFolder,
  deleteFile: h.deleteFile,
  deleteFolder: h.deleteFolder,
  renameFile: h.renameFile,
  applyEditorOperations: vi.fn(),
  diffToEditorChanges: vi.fn(),
  getFileContent: vi.fn(),
  isWasmReady: () => false,
  vfsAddFile: vi.fn(),
}));

vi.mock('./projectContext', () => ({
  useProjectFiles: () => ({ files: h.files, folders: h.folders }),
  useProjectContent: () => ({ content: '', fileContents: h.fileContents }),
  useProjectSelection: () => ({
    currentFile: h.currentFile,
    openFile: h.openFile,
    editor: h.editor,
  }),
  useProjectReplay: () => ({ state: { isActive: h.replayActive } }),
  useProjectEditorRegistration: () => ({
    setContent: h.setContent,
    cancelEditorViewStateRestore: h.cancelEditorViewStateRestore,
  }),
  selectDefaultFile: (files: FileEntry[]) =>
    files.find((file) => file.path === 'index.qmd') ??
    files.find((file) => file.path.endsWith('.qmd')) ??
    files.find((file) => file.path === 'index.md') ??
    files.find((file) => file.path.endsWith('.md')) ??
    files[0] ??
    null,
}));

vi.mock('../components/FileSidebarToolbar', () => ({
  default: (props: FileSidebarToolbarProps) => {
    h.toolbarProps = props;
    h.toolbarRenders += 1;
    return <div data-testid="file-toolbar" />;
  },
}));

vi.mock('../components/FileTree', () => ({
  default: (props: FileTreeProps) => {
    h.treeProps = props;
    h.treeRenders += 1;
    return <div data-testid="file-tree" />;
  },
}));

vi.mock('../components/SearchFilesDialog', () => ({
  default: (props: SearchFilesDialogProps) => {
    h.searchProps = props;
    return props.isOpen ? <div role="dialog" aria-label="Search files" /> : null;
  },
}));

vi.mock('../components/NewFileDialog', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../components/NewFileDialog')>();
  return {
    default: (props: NewFileDialogProps) => {
      h.newFileDialogProps = props;
      return <actual.default {...props} />;
    },
  };
});

vi.mock('../components/ImportDialog', () => ({
  default: (props: ImportDialogProps) => {
    h.importProps = props;
    return (
      <div role="dialog" aria-label="Import document">
        <button
          onClick={async () => {
            const result = await props.commit(importOutcome, 'imported.qmd');
            if (result.ok) props.onClose();
          }}
        >
          Commit import
        </button>
      </div>
    );
  },
}));

vi.mock('../components/DocumentEditor', () => ({ default: () => null }));
vi.mock('../components/render/PreviewRouter', () => ({ default: () => null }));
vi.mock('../services/templateService', () => ({ discoverTemplates: vi.fn(async () => []) }));
vi.mock('../services/resourceService', () => ({
  FILE_SIZE_LIMITS: { MAX_FILE_SIZE: 10 * 1024 * 1024 },
  processFileForUpload: h.processFileForUpload,
  sanitizeFilename: (name: string) => name.replace(/[^a-zA-Z0-9._-]/g, '-'),
  validateFileSize: h.validateFileSize,
}));
vi.mock('../services/search/useProjectSearch', () => ({
  useProjectSearch: h.useProjectSearch,
}));
vi.mock('../utils/droppedEntries', () => ({
  collectDroppedEntries: h.collectDroppedEntries,
}));

function ActionCapture() {
  const actions = useFileActions();
  const capabilities = useFileActionCapabilities();
  useLayoutEffect(() => {
    h.actions = actions;
    h.capabilities = capabilities;
  });
  return null;
}

function renderProvider(adapters: FileActionAdapters = {}, parts = true) {
  return render(
    <FileActionsProvider adapters={adapters}>
      <ActionCapture />
      {parts && (
        <>
          <ProjectFileToolbar />
          <ProjectFileTree />
        </>
      )}
    </FileActionsProvider>,
  );
}

function actions(): FileActions {
  if (h.actions === null) throw new Error('Actions were not captured');
  return h.actions;
}

function dropped(files: File[], folders: string[] = []): DroppedEntries {
  return {
    files: files.map((file) => ({ file, relativePath: file.name })),
    folders,
  };
}

function editorDrop(data: {
  types: string[];
  files?: File[];
  entries?: DroppedEntries;
  internal?: string;
}): DragEvent {
  const dataTransfer = {
    types: data.types,
    files: data.files ?? [],
    entries: data.entries,
    getData: () => data.internal ?? '',
    dropEffect: 'copy',
  };
  return {
    dataTransfer,
    clientX: 10,
    clientY: 20,
    defaultPrevented: false,
    preventDefault: vi.fn(),
    stopPropagation: vi.fn(),
  } as unknown as DragEvent;
}

function fakeEditor() {
  const executeEdits = vi.fn();
  const setSelection = vi.fn();
  const revealRangeInCenter = vi.fn();
  const focus = vi.fn();
  const editor = {
    executeEdits,
    setSelection,
    revealRangeInCenter,
    focus,
    getTargetAtClientPoint: vi.fn(() => ({ position: { lineNumber: 2, column: 3 } })),
    getPosition: vi.fn(() => ({ lineNumber: 1, column: 1 })),
    getModel: vi.fn(() => ({
      getPositionAt: (offset: number) => ({ lineNumber: 1, column: offset + 1 }),
    })),
  } as unknown as Monaco.editor.IStandaloneCodeEditor;
  return { editor, executeEdits, setSelection, revealRangeInCenter, focus };
}

async function clickCreate() {
  fireEvent.click(await screen.findByRole('button', { name: 'Create' }));
  await act(async () => {
    await Promise.resolve();
  });
}

beforeEach(() => {
  h.files = [indexFile, otherFile];
  h.folders = [];
  h.fileContents = new Map([
    ['index.qmd', '# Index'],
    ['other.qmd', '# Other'],
  ]);
  h.currentFile = indexFile;
  h.editor = null;
  h.replayActive = false;
  h.actions = null;
  h.capabilities = null;
  h.toolbarProps = null;
  h.treeProps = null;
  h.searchProps = null;
  h.importProps = null;
  h.newFileDialogProps = null;
  h.toolbarRenders = 0;
  h.treeRenders = 0;
  for (const mock of [
    h.openFile,
    h.setContent,
    h.cancelEditorViewStateRestore,
    h.createFile,
    h.createBinaryFile,
    h.createFolder,
    h.deleteFile,
    h.deleteFolder,
    h.renameFile,
    h.processFileForUpload,
    h.validateFileSize,
    h.collectDroppedEntries,
    h.useProjectSearch,
    h.searchFiles,
  ]) mock.mockReset();
  h.createFile.mockResolvedValue({ path: 'new.qmd', docId: 'doc-new' });
  h.createBinaryFile.mockImplementation(async (path: string) => ({ path, docId: `doc-${path}` }));
  h.processFileForUpload.mockResolvedValue({ content: new Uint8Array([1, 2]), mimeType: 'image/png' });
  h.validateFileSize.mockReturnValue({ valid: true });
  h.useProjectSearch.mockReturnValue(h.searchFiles);
  h.collectDroppedEntries.mockImplementation(async (transfer: { entries?: DroppedEntries }) => transfer.entries ?? { files: [], folders: [] });
  vi.spyOn(window, 'confirm').mockImplementation(() => {
    throw new Error('native confirm must not be called');
  });
  vi.spyOn(window, 'alert').mockImplementation(() => {
    throw new Error('native alert must not be called');
  });
  vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => {
    callback(0);
    return 1;
  });
  vi.stubGlobal('cancelAnimationFrame', vi.fn());
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('FileActionsProvider composition and stable actions', () => {
  it.each([
    ['toolbar', <ProjectFileToolbar key="toolbar" />],
    ['tree', <ProjectFileTree key="tree" />],
  ])('throws for a bound %s without its provider', (_name, part) => {
    expect(() => render(part)).toThrow(/FileActionsProvider/);
  });

  it('owns one dialog queue and one persistent notification root for toolbar and tree', async () => {
    renderProvider();
    expect(screen.getAllByTestId('file-action-notifications')).toHaveLength(1);

    act(() => actions().onNewFile());
    expect(await screen.findAllByRole('dialog')).toHaveLength(1);
    expect(screen.getAllByTestId('file-action-notifications')).toHaveLength(1);
  });

  it('keeps actions stable and memoized parts unchanged when content updates; search indexes only while open', async () => {
    const view = renderProvider();
    const initialActions = actions();
    const initialCapabilities = h.capabilities;
    const toolbarRenders = h.toolbarRenders;
    const treeRenders = h.treeRenders;
    expect(h.useProjectSearch).not.toHaveBeenCalled();

    h.fileContents = new Map(h.fileContents).set('index.qmd', '# Typed');
    view.rerender(
      <FileActionsProvider>
        <ActionCapture />
        <>
          <ProjectFileToolbar />
          <ProjectFileTree />
        </>
      </FileActionsProvider>,
    );
    expect(actions()).toBe(initialActions);
    expect(h.capabilities).toBe(initialCapabilities);
    expect(h.toolbarRenders).toBe(toolbarRenders);
    expect(h.treeRenders).toBe(treeRenders);
    expect(h.useProjectSearch).not.toHaveBeenCalled();

    act(() => actions().onOpenSearch());
    expect(await screen.findByRole('dialog', { name: 'Search files' })).toBeTruthy();
    expect(h.useProjectSearch).toHaveBeenCalledTimes(1);
    act(() => h.searchProps?.onClose());
    expect(actions()).toBe(initialActions);
  });

  it('omits import and share capabilities in standalone mode', () => {
    renderProvider();
    expect(h.toolbarProps?.importDocument).toBeUndefined();
    expect(h.treeProps?.onOpenInNewTab).toBeUndefined();
    expect(h.treeProps?.onCopyLink).toBeUndefined();
  });
});

describe('file action parity', () => {
  it('leaves selection and the content mirror unchanged for unsupported binary files', () => {
    renderProvider();

    act(() => actions().onSelectFile({ path: 'report.pdf', docId: 'doc-report' }));

    expect(h.openFile).not.toHaveBeenCalled();
    expect(h.setContent).not.toHaveBeenCalled();
  });

  it('opens supported images and updates their content mirror', () => {
    renderProvider();
    const image = { path: 'diagram.png', docId: 'doc-diagram' };

    act(() => actions().onSelectFile(image));

    expect(h.openFile).toHaveBeenCalledExactlyOnceWith(image, { replace: true });
    expect(h.setContent).toHaveBeenCalledExactlyOnceWith('');
  });

  it('does not let a stale dialog completion dequeue a newer queued request', async () => {
    renderProvider();
    act(() => {
      actions().onOpenNewFileDialog('first.qmd');
      actions().onOpenNewFileDialog('second.qmd');
    });
    expect(await screen.findByLabelText('Filename:')).toHaveValue('first');
    const staleClose = h.newFileDialogProps!.onClose;

    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(await screen.findByLabelText('Filename:')).toHaveValue('second');
    act(() => staleClose());

    expect(screen.getByRole('dialog')).toBeInTheDocument();
    expect(screen.getByLabelText('Filename:')).toHaveValue('second');
  });

  it('keeps focus in a replacement dialog and restores the original trigger after the queue drains', async () => {
    render(
      <FileActionsProvider>
        <ActionCapture />
        <button>Open file dialog</button>
      </FileActionsProvider>,
    );
    const trigger = screen.getByRole('button', { name: 'Open file dialog' });
    trigger.focus();
    act(() => {
      actions().onOpenNewFileDialog('first.qmd');
      actions().onOpenNewFileDialog('second.qmd');
    });
    expect(await screen.findByLabelText('Filename:')).toHaveValue('first');

    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    const replacement = await screen.findByLabelText('Filename:');
    expect(replacement).toHaveValue('second');
    await waitFor(() => expect(document.activeElement).toBe(replacement));

    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(document.activeElement).toBe(trigger));
  });

  it('creates and opens an optimistic text file and updates the content mirror', async () => {
    renderProvider();
    act(() => actions().onOpenNewFileDialog('new.qmd'));
    await clickCreate();

    expect(h.createFile).toHaveBeenCalledExactlyOnceWith('new.qmd', '');
    expect(h.openFile).toHaveBeenCalledExactlyOnceWith({ path: 'new.qmd', docId: '' }, { navigate: false });
    expect(h.setContent).toHaveBeenCalledExactlyOnceWith('');
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('uploads binary files and creates dropped text files with optimistic content', async () => {
    const setEditorContent = vi.fn();
    renderProvider({ setEditorContent });
    const binary = new File(['bytes'], 'image.png', { type: 'image/png' });
    const text = new File(['hello'], 'notes.txt', { type: 'text/plain' });
    Object.defineProperty(text, 'text', { value: async () => 'hello' });

    act(() => actions().onDropFiles(dropped([binary, text]), 'assets'));
    await waitFor(() => expect(h.createBinaryFile).toHaveBeenCalledOnce());
    await waitFor(() => expect(h.createFile).toHaveBeenCalledOnce());

    expect(h.createBinaryFile.mock.calls[0].slice(0, 2)).toEqual(['assets/image.png', new Uint8Array([1, 2])]);
    expect(h.createFile).toHaveBeenCalledWith('assets/notes.txt', 'hello');
    expect(setEditorContent).toHaveBeenCalledWith('hello');
  });

  it('renames the current selection without adding navigation history', () => {
    renderProvider();
    act(() => actions().onRenameFile(indexFile, 'renamed.qmd'));

    expect(h.renameFile).toHaveBeenCalledExactlyOnceWith('index.qmd', 'renamed.qmd');
    expect(h.openFile).toHaveBeenCalledExactlyOnceWith(
      { ...indexFile, path: 'renamed.qmd' },
      { navigate: false },
    );
  });

  it('uses the default file fallback only after a confirmed successful delete', async () => {
    renderProvider();
    act(() => actions().onDeleteFile(indexFile));
    expect(h.deleteFile).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());

    expect(h.deleteFile).toHaveBeenCalledExactlyOnceWith('index.qmd');
    expect(h.openFile).toHaveBeenCalledExactlyOnceWith(otherFile, { navigate: false });
  });

  it('confirms folder deletion', async () => {
    renderProvider();
    act(() => actions().onDeleteFolder('empty'));
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }));

    await waitFor(() => expect(h.deleteFolder).toHaveBeenCalledExactlyOnceWith('empty'));
    expect(window.confirm).not.toHaveBeenCalled();
  });

  it('queues moves and surfaces folder conflicts without native alerts', () => {
    h.files = [{ path: 'source/a.qmd', docId: 'a' }, { path: 'target/source/a.qmd', docId: 'b' }];
    renderProvider();
    act(() => actions().onMoveFolder('source', 'target'));

    expect(screen.getByRole('alert')).toHaveTextContent('target/source');
    expect(h.renameFile).not.toHaveBeenCalled();
    expect(window.alert).not.toHaveBeenCalled();

    act(() => actions().onMoveFile(indexFile));
    act(() => actions().onMoveFile(otherFile));
    expect(screen.getAllByRole('dialog')).toHaveLength(1);
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.getAllByRole('dialog')).toHaveLength(1);
  });

  it('imports picked documents through the host commit adapter and opens the result', async () => {
    const result: CommitResult = {
      ok: true,
      qmdPath: 'imported.qmd',
      qmdDocId: 'doc-imported',
      qmd: '# Imported',
      diagnostics: [],
    };
    const commitImport = vi.fn(async () => result);
    const setEditorContent = vi.fn();
    renderProvider({ importFormats: formats, commitImport, setEditorContent });

    act(() => actions().onImportFile(new File(['doc'], 'report.docx')));
    fireEvent.click(await screen.findByRole('button', { name: 'Commit import' }));
    await waitFor(() => expect(commitImport).toHaveBeenCalledOnce());

    expect(commitImport).toHaveBeenCalledWith(importOutcome, 'imported.qmd');
    expect(h.openFile).toHaveBeenCalledWith({ path: 'imported.qmd', docId: 'doc-imported' }, { replace: true });
    expect(setEditorContent).toHaveBeenCalledWith('# Imported');
  });

  it('routes mixed drops to import and upload, including nested importable files as uploads', async () => {
    const commitImport = vi.fn(async (): Promise<CommitResult> => ({
      ok: true,
      qmdPath: 'imported.qmd',
      qmdDocId: 'doc-imported',
      qmd: '# Imported',
      diagnostics: [],
    }));
    renderProvider({ importFormats: formats, commitImport });
    const topLevel = new File(['doc'], 'report.docx');
    const nested = new File(['doc'], 'nested.docx');
    const image = new File(['image'], 'image.png', { type: 'image/png' });
    const entries: DroppedEntries = {
      files: [
        { file: topLevel, relativePath: 'report.docx' },
        { file: nested, relativePath: 'folder/nested.docx' },
        { file: image, relativePath: 'folder/image.png' },
      ],
      folders: ['folder'],
    };

    act(() => actions().onDropFiles(entries, 'assets'));
    expect(await screen.findByRole('dialog', { name: 'Import document' })).toBeTruthy();
    expect(h.importProps?.request.file).toBe(topLevel);
    await waitFor(() => expect(h.createBinaryFile).toHaveBeenCalledTimes(2));
    expect(h.createBinaryFile.mock.calls.map((call) => call[0])).toEqual([
      'assets/folder/nested.docx',
      'assets/folder/image.png',
    ]);
    expect(h.createFolder).toHaveBeenCalledWith('assets/folder');
    expect(h.processFileForUpload).toHaveBeenCalledWith(nested);
    expect(h.createFile).not.toHaveBeenCalled();
  });

  it('inserts a dropped image markdown reference at the Monaco drop position', async () => {
    const monaco = fakeEditor();
    h.editor = monaco.editor;
    h.createBinaryFile.mockResolvedValue({ path: 'assets/picture.png', docId: 'doc-picture' });
    renderProvider();
    const image = new File(['image'], 'picture.png', { type: 'image/png' });

    await act(async () => {
      actions().onEditorDrop(editorDrop({ types: ['Files'], files: [image], entries: dropped([image]) }));
      await Promise.resolve();
      await Promise.resolve();
    });
    await waitFor(() => expect(monaco.executeEdits).toHaveBeenCalledOnce());

    expect(monaco.executeEdits).toHaveBeenCalledWith('image-drop', [{
      range: { startLineNumber: 2, startColumn: 3, endLineNumber: 2, endColumn: 3 },
      text: '![](assets/picture.png)',
      forceMoveMarkers: true,
    }]);
  });

  it('inserts internal sidebar image and qmd links and reports editor drag presentation', () => {
    const monaco = fakeEditor();
    const onEditorDragOverChange = vi.fn();
    h.editor = monaco.editor;
    renderProvider({ onEditorDragOverChange });

    const over = editorDrop({ types: ['application/x-hub-file'] });
    act(() => actions().onEditorDragOver(over));
    expect(over.preventDefault).toHaveBeenCalled();
    expect(onEditorDragOverChange).toHaveBeenLastCalledWith(true);

    act(() => actions().onEditorDrop(editorDrop({
      types: ['application/x-hub-file'],
      internal: JSON.stringify({ path: 'assets/picture.png', type: 'image' }),
    })));
    expect(monaco.executeEdits).toHaveBeenLastCalledWith('file-drop', [expect.objectContaining({ text: '![](assets/picture.png)' })]);

    act(() => actions().onEditorDrop(editorDrop({
      types: ['application/x-hub-file'],
      internal: JSON.stringify({ path: 'other.qmd', type: 'qmd' }),
    })));
    expect(monaco.executeEdits).toHaveBeenLastCalledWith('file-drop', [expect.objectContaining({ text: '[other.qmd](other.qmd)' })]);
    expect(onEditorDragOverChange).toHaveBeenLastCalledWith(false);
  });

  it('handles enabled window drops and ignores them during replay', async () => {
    const view = renderProvider({ windowDrops: true });
    const image = new File(['image'], 'window.png', { type: 'image/png' });
    const event = new Event('drop', { bubbles: true, cancelable: true });
    Object.defineProperty(event, 'dataTransfer', {
      value: { types: ['Files'], entries: dropped([image]) },
    });

    fireEvent(document, event);
    await waitFor(() => expect(h.createBinaryFile).toHaveBeenCalledWith('window.png', expect.anything(), 'image/png'));
    h.createBinaryFile.mockClear();

    h.replayActive = true;
    view.rerender(
      <FileActionsProvider adapters={{ windowDrops: true }}>
        <ActionCapture />
        <>
          <ProjectFileToolbar />
          <ProjectFileTree />
        </>
      </FileActionsProvider>,
    );
    const replayEvent = new Event('drop', { bubbles: true, cancelable: true });
    Object.defineProperty(replayEvent, 'dataTransfer', {
      value: { types: ['Files'], entries: dropped([image]) },
    });
    fireEvent(document, replayEvent);
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(h.createBinaryFile).not.toHaveBeenCalled();
  });

  it('guards selection, import, and editor drops during replay', () => {
    const monaco = fakeEditor();
    h.editor = monaco.editor;
    h.replayActive = true;
    const commitImport = vi.fn();
    renderProvider({ importFormats: formats, commitImport });
    const image = new File(['image'], 'picture.png', { type: 'image/png' });

    act(() => {
      actions().onSelectFile(otherFile);
      actions().onImportFile(new File(['doc'], 'report.docx'));
      actions().onDropFiles(dropped([image]), '');
      actions().onEditorDrop(editorDrop({ types: ['Files'], files: [image], entries: dropped([image]) }));
    });

    expect(h.openFile).not.toHaveBeenCalled();
    expect(h.importProps).toBeNull();
    expect(h.createBinaryFile).not.toHaveBeenCalled();
    expect(monaco.executeEdits).not.toHaveBeenCalled();
    expect(h.toolbarProps?.importDocument?.disabled).toBe(true);
  });

  it('cancels view-state restoration and selects search matches after navigation', async () => {
    const monaco = fakeEditor();
    h.editor = monaco.editor;
    const view = renderProvider();
    act(() => actions().onOpenSearch());
    await screen.findByRole('dialog', { name: 'Search files' });

    act(() => h.searchProps?.onSelectFile(otherFile, { index: 2, length: 3 }));
    expect(h.cancelEditorViewStateRestore).not.toHaveBeenCalled();
    expect(h.openFile).toHaveBeenCalledWith(otherFile, { replace: true });

    const nextEditor = fakeEditor();
    h.currentFile = otherFile;
    h.editor = nextEditor.editor;
    view.rerender(
      <FileActionsProvider>
        <ActionCapture />
        <>
          <ProjectFileToolbar />
          <ProjectFileTree />
        </>
      </FileActionsProvider>,
    );
    await waitFor(() => expect(nextEditor.setSelection).toHaveBeenCalled());
    expect(h.cancelEditorViewStateRestore).toHaveBeenCalled();
  });
});

describe('failure feedback and local reclamation', () => {
  it('keeps create failures inline in the new-file dialog', async () => {
    h.createFile.mockRejectedValue(new Error('create failed'));
    renderProvider();
    act(() => actions().onNewFile());
    fireEvent.change(await screen.findByLabelText(/Filename/), { target: { value: 'broken' } });
    await clickCreate();

    expect(await screen.findByRole('dialog')).toHaveTextContent('create failed');
    expect(within(screen.getByTestId('file-action-notifications')).queryByRole('alert')).toBeNull();
    expect(window.alert).not.toHaveBeenCalled();
  });

  it('keeps upload failures inline in the asset dialog', async () => {
    h.createBinaryFile.mockRejectedValue(new Error('upload failed'));
    renderProvider();
    act(() => actions().onUploadFiles([new File(['x'], 'asset.png', { type: 'image/png' })], ''));
    fireEvent.click(await screen.findByRole('button', { name: 'Upload' }));

    expect(await screen.findByRole('dialog')).toHaveTextContent('upload failed');
    expect(within(screen.getByTestId('file-action-notifications')).queryByRole('alert')).toBeNull();
  });

  it('keeps place-dialog move failures inline instead of notifying', async () => {
    h.renameFile.mockImplementation(() => {
      throw new Error('move failed');
    });
    renderProvider();
    act(() => actions().onMoveFile(indexFile));
    fireEvent.change(await screen.findByLabelText(/Name/), { target: { value: 'moved.qmd' } });
    fireEvent.click(screen.getByRole('button', { name: 'Move' }));

    expect(await screen.findByRole('dialog')).toHaveTextContent('move failed');
    expect(within(screen.getByTestId('file-action-notifications')).queryByRole('alert')).toBeNull();
    expect(h.openFile).not.toHaveBeenCalled();
  });

  it('deduplicates inline rename failures in a dismissible persistent notification without moving focus', () => {
    h.renameFile.mockImplementation(() => {
      throw new Error('rename failed');
    });
    renderProvider();
    const trigger = document.createElement('button');
    document.body.appendChild(trigger);
    trigger.focus();

    act(() => {
      actions().onRenameFile(indexFile, 'one.qmd');
      actions().onRenameFile(indexFile, 'two.qmd');
    });

    const root = screen.getByTestId('file-action-notifications');
    expect(root.querySelectorAll('[role="alert"]')).toHaveLength(1);
    expect(root).toHaveTextContent('rename failed');
    expect(root).toHaveTextContent('×2');
    expect(root.querySelector('[aria-label="Error"]')).not.toBeNull();
    expect(document.activeElement).toBe(trigger);

    fireEvent.click(screen.getByRole('button', { name: /Dismiss/ }));
    expect(screen.queryByRole('alert')).toBeNull();
    trigger.remove();
  });

  it('aggregates skipped dropped files into one notification', () => {
    h.validateFileSize.mockReturnValue({ valid: false, error: 'too large' });
    renderProvider();

    act(() => actions().onDropFiles(dropped([
      new File(['a'], 'one.png', { type: 'image/png' }),
      new File(['b'], 'two.png', { type: 'image/png' }),
    ]), ''));

    const alerts = screen.getAllByRole('alert');
    expect(alerts).toHaveLength(1);
    expect(alerts[0]).toHaveTextContent('one.png');
    expect(alerts[0]).toHaveTextContent('two.png');
    expect(alerts[0]).toHaveTextContent('2');
  });

  it('shows direct drop failures as notifications', async () => {
    h.createBinaryFile.mockRejectedValue(new Error('drop failed'));
    renderProvider();
    act(() => actions().onDropFiles(dropped([new File(['x'], 'asset.png', { type: 'image/png' })]), ''));

    expect(await screen.findByRole('alert')).toHaveTextContent('drop failed');
    expect(window.alert).not.toHaveBeenCalled();
  });

  it('shows local reclamation failure in ConfirmDialog and does not fallback-select', async () => {
    const reclaim = vi.fn(async () => {
      throw new Error('reclaim failed');
    });
    renderProvider({ deleteFile: reclaim });
    act(() => actions().onDeleteFile(indexFile));
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }));

    expect(await screen.findByRole('dialog')).toHaveTextContent('reclaim failed');
    expect(reclaim).toHaveBeenCalledExactlyOnceWith(indexFile);
    expect(h.deleteFile).not.toHaveBeenCalled();
    expect(h.openFile).not.toHaveBeenCalled();
    expect(within(screen.getByTestId('file-action-notifications')).queryByRole('alert')).toBeNull();
    expect(window.confirm).not.toHaveBeenCalled();
  });
});
