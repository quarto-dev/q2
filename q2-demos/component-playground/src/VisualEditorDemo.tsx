/**
 * embed4.html — the embedded editor with Quarto Rich Editor (the
 * q2-visual-editor repo) in place of hub-client's preview. Monaco on the
 * left and the visual editor on the right edit the same project file.
 *
 * PROTOTYPE. The visual editor is its built host package
 * (`quarto-rich-editor-dist`), which vite.config.ts aliases to a sibling
 * checkout. It takes a `TextDocument`; `hubTextDocument` below makes one
 * on the project the surrounding `ProjectProvider` already has open, so
 * both editors write through the same sync client.
 */

import { useEffect, useRef, useState } from 'react';
import {
  ProjectDocument,
  ProjectFileToolbar,
  ProjectFileTree,
  ProjectOutline,
  ProjectProvider,
  ProjectSyncStatus,
  SplitFrame,
  ThemeProvider,
  ViewToggleControl,
  useProject,
  type SplitFrameHandle,
} from 'hub-client/src/embed';
import {
  applyEditorOperations,
  getBinaryFileContent,
  getFileContent,
  getFileHandle,
} from '@quarto/preview-runtime';
import type { ProjectFiles, QmdDocument, QuartoProject, TextDocument, TextSnapshot } from 'quarto-rich-editor-dist';
import type { RichEditor as RichEditorComponent } from 'quarto-rich-editor-dist/react';
import 'quarto-rich-editor-dist/style.css';
import { FILE_PATH, INDEX_DOC_ID, SYNC_SERVER_URL } from './hubProject';
import './EmbedDemo.css';

/**
 * The project file at `path` as the visual editor's text document. Its
 * text follows the file's automerge doc (Monaco's edits and remote ones);
 * its edits are the same splices Monaco's are. A path with no file reads
 * as absent (null text) and stays that way.
 */
function hubTextDocument(path: string): TextDocument {
  const listeners = new Set<() => void>();
  const read = (): TextSnapshot => ({ text: getFileContent(path), connected: true, connecting: false, error: null });
  let snapshot = read();
  const refresh = () => {
    const text = getFileContent(path);
    if (text === snapshot.text) return;
    snapshot = { ...snapshot, text };
    for (const listener of [...listeners]) listener();
  };
  const handle = getFileHandle(path);
  handle?.on('change', refresh);
  return {
    subscribe(listener) {
      const call = () => listener();
      listeners.add(call);
      return () => listeners.delete(call);
    },
    getSnapshot: () => snapshot,
    applyEdits(changes) {
      if (snapshot.text === null) return;
      applyEditorOperations(path, changes.map((c) => ({ rangeOffset: c.offset, rangeLength: c.length, text: c.text })));
      // The handle has normally reported the change already, but make sure.
      refresh();
    },
    dispose() {
      handle?.off('change', refresh);
      listeners.clear();
    },
  };
}

/** The open project's files, for the visual editor's Quarto project (`_quarto.yml`, themes, images). */
const hubFiles: ProjectFiles = {
  open: hubTextDocument,
  openBinary(path) {
    const file = getBinaryFileContent(path);
    const snapshot = {
      content: file === null ? null : { bytes: file.content, mimeType: file.mimeType },
      connecting: false,
    };
    return { subscribe: () => () => {}, getSnapshot: () => snapshot, dispose() {} };
  },
};

/** The visual editor on the open file, where `ProjectPreview` would be. */
function ProjectVisualEditor() {
  const { project, currentFile } = useProject();
  const path = currentFile?.path ?? null;
  const projectId = project?.id ?? null;
  const [editor, setEditor] = useState<{ RichEditor: typeof RichEditorComponent; document: QmdDocument; path: string } | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (path === null || projectId === null || path.endsWith('.qmd') === false) return;
    const run = { cancelled: false };
    let quartoProject: QuartoProject | undefined;
    void (async () => {
      // Loaded on first use, as a host would.
      const [{ initWasm, createQuartoProject }, { RichEditor }] = await Promise.all([
        import('quarto-rich-editor-dist'),
        import('quarto-rich-editor-dist/react'),
      ]);
      await initWasm();
      if (run.cancelled === true) return;
      const made = createQuartoProject(hubFiles);
      quartoProject = made;
      setEditor({ RichEditor, document: made.document(path), path });
    })().catch((err: unknown) => {
      if (run.cancelled === false) setError(String(err));
    });
    return () => {
      run.cancelled = true;
      setEditor(null);
      quartoProject?.dispose();
    };
  }, [path, projectId]);

  if (error !== null) return <p role="alert" style={{ padding: 12 }}>{error}</p>;
  if (path !== null && path.endsWith('.qmd') === false) return <p style={{ padding: 12 }}>The visual editor opens .qmd files.</p>;
  if (editor === null || editor.path !== path) return <p style={{ padding: 12 }}>Loading the visual editor…</p>;
  return (
    <div style={{ height: '100%', display: 'flex', flexDirection: 'column', minHeight: 0 }}>
      <editor.RichEditor key={editor.path} document={editor.document} autoFocus={false} />
    </div>
  );
}

function Header({ split, onSplit }: { split: number; onSplit: (fraction: number) => void }) {
  const { project, currentFile, remoteUsers, error } = useProject();
  return (
    <header className="ed-header">
      <a href="index.html">← Demos</a>
      <strong>{project?.description ?? 'Opening…'}</strong>
      <span className="ed-path">{error ?? currentFile?.path ?? ''}</span>
      {remoteUsers.length > 0 && (
        <span className="ed-people">with {remoteUsers.map((user) => user.userName).join(', ')}</span>
      )}
      <span className="ed-spacer" />
      <ViewToggleControl fraction={split} onSelect={onSplit} />
    </header>
  );
}

function VisualEditorPage() {
  const splitFrame = useRef<SplitFrameHandle>(null);
  const [split, setSplit] = useState(0.5);
  return (
    <div className="ed-page">
      <Header split={split} onSplit={(fraction) => splitFrame.current?.setFraction(fraction)} />
      <div className="ed-body">
        <aside className="ed-side">
          <ProjectFileToolbar />
          <div className="ed-side-files">
            <ProjectFileTree />
          </div>
          <div className="ed-side-outline">
            <ProjectOutline />
          </div>
        </aside>
        <SplitFrame
          ref={splitFrame}
          left={<ProjectDocument />}
          right={<ProjectVisualEditor />}
          onFractionChange={setSplit}
          dividerLabel="Resize source and visual editor panes"
        />
      </div>
      <footer className="ed-footer">
        <ProjectSyncStatus scope="project" />
        <ProjectSyncStatus scope="document" />
      </footer>
    </div>
  );
}

export default function VisualEditorDemo() {
  return (
    <ThemeProvider>
      <ProjectProvider syncServer={SYNC_SERVER_URL} indexDocId={INDEX_DOC_ID} name="Embedded project" initialFile={FILE_PATH}>
        <VisualEditorPage />
      </ProjectProvider>
    </ThemeProvider>
  );
}
