/**
 * @vitest-environment jsdom
 */

import { act, cleanup, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type * as Monaco from 'monaco-editor';
import type { FileEntry } from '@quarto/preview-runtime';
import type { PresenceState } from '../services/presenceService';
import type { DocumentEditorHandle, DocumentEditorProps } from '../components/DocumentEditor';
import { ProjectDocument } from './parts';
import {
  ProjectProvider,
  useProject,
  type ProjectContextValue,
} from './ProjectProvider';
import type { ProjectConnection } from './useProjectConnection';

const h = vi.hoisted(() => ({
  props: null as DocumentEditorProps | null,
  handle: null as DocumentEditorHandle | null,
}));

vi.mock('@quarto/preview-runtime', () => ({
  applyEditorOperations: vi.fn(),
  diffToEditorChanges: vi.fn(),
  getFileContent: vi.fn(),
  isWasmReady: () => false,
  vfsAddFile: vi.fn(),
}));

vi.mock('../components/ThemeContext', () => ({
  useTheme: () => ({ effectiveTheme: 'light' }),
}));

vi.mock('../components/render/PreviewRouter', () => ({
  default: () => null,
}));

vi.mock('../components/DocumentEditor', async () => {
  const React = await import('react');
  return {
    default: React.forwardRef<DocumentEditorHandle, DocumentEditorProps>((props, ref) => {
      h.props = props;
      React.useImperativeHandle(ref, () => h.handle as DocumentEditorHandle);
      return null;
    }),
  };
});

let session: ProjectContextValue | null = null;

function SessionCapture() {
  session = useProject();
  return null;
}

function connectionWith(file: FileEntry): ProjectConnection {
  return {
    project: null,
    files: [file],
    folders: [],
    fileContents: new Map([[file.path, '# Live']]),
    binaryFileVersions: new Map(),
    identities: {},
    captures: {},
    isOnline: true,
    error: null,
  };
}

beforeEach(() => {
  session = null;
  h.props = null;
  h.handle = {
    editor: null,
    applyingRemoteRef: { current: false },
    setContent: vi.fn(),
    rewriteContent: vi.fn(),
  };
});

afterEach(cleanup);

describe('ProjectDocument callback composition', () => {
  it('composes host mount, content, and presence callbacks with session registration', () => {
    const file = { path: 'index.qmd', docId: 'doc-index' };
    const onMount = vi.fn();
    const onUnmount = vi.fn();
    const onContentChange = vi.fn();
    const onPresenceChange = vi.fn();
    render(
      <ProjectProvider connection={connectionWith(file)}>
        <SessionCapture />
        <ProjectDocument
          onMount={onMount}
          onUnmount={onUnmount}
          onContentChange={onContentChange}
          onPresenceChange={onPresenceChange}
        />
      </ProjectProvider>,
    );

    const props = h.props as DocumentEditorProps;
    const editor = {
      id: 'editor',
      saveViewState: vi.fn(() => null),
    } as unknown as Monaco.editor.IStandaloneCodeEditor;
    const monaco = {} as typeof Monaco;
    h.handle = { ...h.handle, editor } as DocumentEditorHandle;

    act(() => props.onMount?.(editor, monaco));
    expect(onMount).toHaveBeenCalledExactlyOnceWith(editor, monaco);
    expect(session?.editor).toBe(editor);
    expect(session?.editorReady).toBe(true);

    act(() => props.onContentChange?.('# Edited'));
    expect(onContentChange).toHaveBeenCalledExactlyOnceWith('# Edited');
    expect(session?.content).toBe('# Edited');

    const presence = [{ peerId: 'peer-1' } as PresenceState];
    act(() => props.onPresenceChange?.(presence));
    expect(onPresenceChange).toHaveBeenCalledExactlyOnceWith(presence);
    expect(session?.remoteUsers).toBe(presence);

    act(() => props.onUnmount?.(editor, monaco));
    expect(onUnmount).toHaveBeenCalledExactlyOnceWith(editor, monaco);
    expect(session?.editor).toBeNull();
    expect(session?.editorReady).toBe(false);
  });
});
