/**
 * embed3.html — the embedded editor laid out as a Posit Connect page: the
 * host's top bar and sidebar sections around a card that holds the
 * document and preview. Same parts as EmbedDemo; only the layout differs.
 * View controls use the preferred semantic `useViewMode` API rather than
 * deriving the selected mode from divider geometry.
 */

import { useCallback, useEffect, useState } from 'react';
import {
  FileActionsProvider,
  ProjectDocument,
  ProjectFileToolbar,
  ProjectFileTree,
  ProjectHistory,
  ProjectOutline,
  ProjectPreview,
  ProjectProvider,
  ProjectSettings,
  ProjectSyncStatus,
  SplitFrame,
  ThemeProvider,
  ViewToggleControl,
  openPrintableDocument,
  usePreference,
  useProject,
  useProjectEditorRegistration,
  useProjectReplay,
  useViewMode,
  type RenderComment,
} from 'hub-client/src/embed';
import { CommentsShowIcon, GearIcon, PanelLeftIcon, PeopleIcon, PrintIcon } from 'hub-client/src/components/icons';
import Toast from 'hub-client/src/components/Toast';
import { FILE_PATH, INDEX_DOC_ID, SYNC_SERVER_URL } from './hubProject';
import './ConnectDemo.css';

// The built-in `Block` and `Inline` registry entries are the comment chrome;
// this module replaces both. Its `Block` takes comments (`[>> ...]` spans)
// out of the text; the host shows them in its own gutter instead, and posts
// the hovered comment's text here so its block can be outlined. Only the
// preview knows which comments share a block, so it posts that back. It
// runs inside the preview iframe, so it is source text, not an import.
//
// A comment typed in the gutter is posted here too, and added the way the
// built-in chrome adds one: the block's source node gets one more comment
// span and is committed as a node edit (`usePreviewEdit`), which the
// preview writes back to the file. The host never touches the source text.
//
// A block with no comment yet shows a "+" beside it while hovered. Clicking
// it posts the block's id to the host, which opens an empty thread for it
// in the gutter.
const HOVER_COMMENT = 'cn-hover-comment';
const COMMENT_BLOCKS = 'cn-comment-blocks';
const ADD_COMMENT = 'cn-add-comment';
const NEW_THREAD = 'cn-new-thread';
const HOVER_THREAD = 'cn-hover-thread';

/** A commented block as the preview reports it: its comments' texts, and an id to address it by. */
interface CommentBlock {
  id: number;
  texts: string[];
}

const RENDER_COMPONENTS = {
  comments: `
const React = window.React;
const {
  Block: B,
  Inline,
  inlinesToPlainText,
  usePreviewEdit,
  // The built-in chrome's own comment helpers.
  isComment,
  inlineSlot,
  commentLineBreaksAllowed,
  commentTextToInlines,
  makeCommentSpan,
  appendCommentToBlock,
  sameCommentableKind,
  COMMENT_EDIT,
} = window.__Q2_PREVIEW_RENDERER__;
export { Inline };

// Every commented block's id and comment texts, posted to the host whole on each change.
let nextId = 0;
const blocks = new Map();
const postBlocks = () => window.parent.postMessage({ type: '${COMMENT_BLOCKS}', blocks: [...blocks.values()] }, '*');

// The "+" ahead of a block with no comments: in the margin beside the
// block, and seen only while the block (or the "+") is hovered.
document.head.append(Object.assign(document.createElement('style'), {
  textContent:
    '.cn-plus { position: absolute; margin-left: -24px; width: 22px; height: 22px; padding: 0;' +
    ' border: 1px solid #c9d1d9; border-radius: 50%; background: #ffffff; cursor: pointer; opacity: 0; }' +
    ' .cn-plus:hover, .cn-plus:focus-visible, .cn-plus:has(+ :hover), li:hover > .cn-plus { opacity: 1; }',
}));

// Sits ahead of a block that can hold comments. It reports the block's
// comments to the host, outlines the block and scrolls it near the top of
// the preview while one of them is hovered there, and adds the comment the
// host sends for it. It is also the button beside the block (see its end).
// A Plain has no element of its own, so the outline falls back to the
// parent (the list item).
const Marker = ({ node, texts }) => {
  const ref = React.useRef(null);
  const [id] = React.useState(() => ++nextId);
  const edit = usePreviewEdit();

  // The block's source node, with one more comment at its end, committed
  // as a comment-only edit (those apply in Viewer mode too). The same
  // steps and refusals as the built-in chrome: no table cells (Opaque),
  // and no block whose source is another kind of node (a figure caption).
  const addComment = (text) => {
    const resolved = edit.resolveSource(node);
    if (resolved === null || resolved.sourceNode === undefined) return;
    if (resolved.reachabilityClass === 'Opaque' || sameCommentableKind(node, resolved.sourceNode) === false) return;
    const inlines = commentTextToInlines(text, { allowLineBreaks: commentLineBreaksAllowed(resolved.sourceNode) });
    if (inlines.length === 0) return;
    const modified = appendCommentToBlock(resolved.sourceNode, makeCommentSpan(inlines));
    if (modified === null) return;
    edit.commitSubtreeEdit(JSON.stringify(resolved.sourceEntry), modified, COMMENT_EDIT);
  };

  // Only commented blocks are reported: the host matches them to the file's comments.
  React.useEffect(() => {
    if (texts.length === 0) return;
    blocks.set(ref, { id, texts });
    postBlocks();
    return () => {
      blocks.delete(ref);
      postBlocks();
    };
  }, [JSON.stringify(texts)]);
  React.useEffect(() => {
    const onMessage = (event) => {
      if (event.data?.type === '${ADD_COMMENT}' && event.data.id === id) addComment(event.data.text);
      if (event.data?.type !== '${HOVER_COMMENT}') return;
      const block = ref.current.nextElementSibling ?? ref.current.parentElement;
      const hovered = texts.includes(event.data.text);
      block.style.outline = hovered ? '2px solid #e0a800' : '';
      // A little short of the top, so the block is not flush against the edge.
      block.style.scrollMarginTop = '48px';
      if (hovered) block.scrollIntoView({ block: 'start', behavior: 'smooth' });
    };
    window.addEventListener('message', onMessage);
    return () => window.removeEventListener('message', onMessage);
  });
  // The button beside the block. With no comments it is a "+", seen on
  // hover, that asks the host for a new thread. With comments it is an
  // icon that is always seen: hovering it has the host highlight the
  // block's thread, and clicking it puts the cursor in that thread's box.
  const post = (type, block) => window.parent.postMessage({ type, id: block }, '*');
  const stop = (event) => event.stopPropagation();
  return (
    <button
      ref={ref}
      className="cn-plus"
      style={texts.length > 0 ? { opacity: 1 } : undefined}
      aria-label="Add a comment"
      onMouseEnter={() => post('${HOVER_THREAD}', id)}
      onMouseLeave={() => post('${HOVER_THREAD}', null)}
      // The preview opens its block editor when the pointer is released (or
      // Enter pressed) anywhere in a block, and the button is inside one (a
      // list item, a section): keep its pointer and keys to itself.
      onPointerDown={stop}
      onPointerUp={stop}
      onPointerMove={stop}
      onKeyDown={stop}
      onClick={() => post('${NEW_THREAD}', id)}
    >
      {texts.length > 0 ? '💬' : '+'}
    </button>
  );
};

export const Block = ({ node, ...rest }) => {
  const inlines = inlineSlot(node);
  // Not a block that holds comments in its own text (a code block, a list).
  if (inlines === null) return <B node={node} {...rest} />;
  const comments = inlines.filter(isComment);
  const text = inlines.filter((inline) => isComment(inline) === false);
  const shown = node.t === 'Header' ? { ...node, c: [node.c[0], node.c[1], text] } : { ...node, c: text };
  return (
    <>
      <Marker node={node} texts={comments.map((comment) => inlinesToPlainText(comment.c[1]).trim())} />
      <B node={shown} {...rest} />
    </>
  );
};
`,
};

function postToPreview(message: object) {
  document.querySelector<HTMLIFrameElement>('.cn-split iframe')?.contentWindow?.postMessage(message, '*');
}

/** Tell the preview which comment is hovered in the gutter (null: none). */
function hoverComment(text: string | null) {
  postToPreview({ type: HOVER_COMMENT, text });
}

/** Have the preview add a comment to the end of a block's thread. */
function addComment(blockId: number, text: string) {
  postToPreview({ type: ADD_COMMENT, id: blockId, text });
}

/** The preview formats that have a printable version, as in hub-client's own top bar. */
const PRINTABLE_FORMATS = ['q2-preview', 'q2-slides', 'revealjs', 'q2-dashboard'];

/** The comments of one block; `blockId` is null for a comment no block claims. */
interface Thread {
  blockId: number | null;
  comments: RenderComment[];
}

/**
 * Split the file's comments (in document order) into one thread per block.
 * `blocks` is each commented block as the preview reported it; a comment
 * no block claims is a thread of its own.
 */
function groupByBlock(comments: RenderComment[], blocks: CommentBlock[]): Thread[] {
  const unused = [...blocks];
  const threads: Thread[] = [];
  for (let i = 0; i < comments.length;) {
    const at = unused.findIndex((block) => block.texts.every((text, j) => comments[i + j]?.text.trim() === text));
    const block = at === -1 ? null : unused.splice(at, 1)[0];
    const size = block === null ? 1 : block.texts.length;
    threads.push({ blockId: block === null ? null : block.id, comments: comments.slice(i, i + size) });
    i += size;
  }
  return threads;
}

/** The box that ends a thread: Enter adds what was typed as its next comment. */
function ReplyBox({ onAdd, autoFocus }: { onAdd: (text: string) => void; autoFocus?: boolean }) {
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        const input = event.currentTarget.elements.namedItem('reply') as HTMLInputElement;
        const text = input.value.trim();
        if (text === '') return;
        onAdd(text);
        input.value = '';
      }}
    >
      <input name="reply" aria-label="Add a comment" placeholder="Add a comment…" autoComplete="off" autoFocus={autoFocus} />
    </form>
  );
}

function ConnectPage() {
  const { project, currentFile, editor, error } = useProject();
  const [comments, setComments] = useState<RenderComment[]>([]);
  const [commentBlocks, setCommentBlocks] = useState<CommentBlock[]>([]);
  // The block a new thread is being typed for (its "+" was clicked in the preview), if any.
  const [draft, setDraft] = useState<number | null>(null);
  // The block whose icon is hovered in the preview, if any: its thread is highlighted.
  const [hoveredBlock, setHoveredBlock] = useState<number | null>(null);
  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      if (event.data?.type === COMMENT_BLOCKS) setCommentBlocks(event.data.blocks);
      if (event.data?.type === HOVER_THREAD) {
        setHoveredBlock(event.data.id);
        document.querySelector(`.cn-thread[data-block="${event.data.id}"]`)?.scrollIntoView({ block: 'nearest' });
      }
      if (event.data?.type === NEW_THREAD) {
        // The thread is in the gutter, so the gutter has to be showing.
        setGutter(true);
        // A block that has a thread gets the cursor in its reply box; any other, a new thread.
        const reply = document.querySelector<HTMLInputElement>(`.cn-thread[data-block="${event.data.id}"] input`);
        if (reply === null) setDraft(event.data.id);
        else reply.focus();
      }
    };
    window.addEventListener('message', onMessage);
    return () => window.removeEventListener('message', onMessage);
  }, []);
  const view = useViewMode();
  const [sidebar, setSidebar] = useState(true);
  const { attributionOn: authors } = useProjectReplay();
  const { setAttributionOn: setAuthors } = useProjectEditorRegistration();
  const [gutter, setGutter] = useState(true);
  const [previewEditing, setPreviewEditing] = usePreference('previewEditing');
  // Fullscreen: the preview alone fills the page, as in hub-client.
  const [fullscreen, setFullscreen] = useState(false);
  const [format, setFormat] = useState<string | null>(null);
  const [printing, setPrinting] = useState(false);
  const [copied, setCopied] = useState(false);
  // Stable, so a re-render does not restart the toast's timer.
  const hideCopied = useCallback(() => setCopied(false), []);
  const copyShareLink = () => {
    void navigator.clipboard.writeText('hello :)').then(() => setCopied(true));
  };
  const printPath = format !== null && PRINTABLE_FORMATS.includes(format) ? currentFile?.path : undefined;

  // The printable version opens in a new tab; the browser's Print takes it from there.
  const print = () => {
    if (printPath === undefined) return;
    setPrinting(true);
    openPrintableDocument(printPath, format)
      .catch((err: unknown) => window.alert(err instanceof Error ? err.message : String(err)))
      .finally(() => setPrinting(false));
  };

  return (
    <div className={fullscreen === true ? 'cn-page cn-fullscreen' : 'cn-page'}>
      {fullscreen === true && (
        <button className="cn-exit" onClick={() => setFullscreen(false)}><span>⛶</span>Exit fullscreen</button>
      )}
      {fullscreen === false && <header className="cn-top">
        <a href="index.html">‹ CONTENT</a>
        <span className="cn-title">{project?.description ?? 'Opening…'}</span>
        <button><span>●</span>Button</button>
        <button><GearIcon />Settings</button>
        <button><span>●</span>My Name</button>
      </header>}
      <div className="cn-body">
        {sidebar === true && fullscreen === false && (
          <aside className="cn-side">
            <details open>
              <summary>Files <ProjectSyncStatus scope="project" /></summary>
              <ProjectFileToolbar />
              {/* Passing `onCopyLink` adds "Copy share link" to a file's right-click menu. */}
              <ProjectFileTree onCopyLink={copyShareLink} />
            </details>
            <details open>
              <summary>Outlines</summary>
              <ProjectOutline />
            </details>
            <details>
              <summary>Settings</summary>
              <ProjectSettings />
            </details>
          </aside>
        )}
        <main className="cn-card">
          {fullscreen === false && <div className="cn-bar">
            <div className="cn-lead">
              <button aria-label="Toggle sidebar" onClick={() => setSidebar(sidebar === false)}><PanelLeftIcon /></button>
              <div>
                <small>Format type here</small>
                {error ?? currentFile?.path ?? ''}
              </div>
            </div>
            <ViewToggleControl viewMode={view.viewMode} onViewModeChange={view.setViewMode} />
            <div className="cn-actions">
              <select
                aria-label="Preview mode"
                value={previewEditing === true ? 'edit' : 'view'}
                onChange={(event) => setPreviewEditing(event.target.value === 'edit')}
              >
                <option value="edit">Editor</option>
                <option value="view">Viewer</option>
              </select>
              <button aria-pressed={authors} onClick={() => setAuthors(authors === false)}>
                <PeopleIcon size={16} />Authors
              </button>
              <button aria-pressed={gutter} onClick={() => setGutter(gutter === false)}>
                <CommentsShowIcon />Comments
              </button>
              <button disabled={printPath === undefined || printing === true} onClick={print}>
                <PrintIcon />{printing === true ? 'Preparing…' : 'Print'}
              </button>
              <button onClick={() => setFullscreen(true)}><span>⛶</span>Fullscreen</button>
            </div>
          </div>}
          <div className="cn-split">
            <SplitFrame
              ref={view.splitFrameRef}
              viewMode={view.viewMode}
              className="cn-panes"
              left={fullscreen === true ? null : <ProjectDocument />}
              right={
                <ProjectPreview
                  renderComponents={RENDER_COMPONENTS}
                  onCommentsChange={setComments}
                  onFormatChange={setFormat}
                />
              }
              dividerLabel="Resize editor and preview panes"
            />
            {gutter === true && fullscreen === false && (
              <aside className="cn-gutter">
                <small>Comments</small>
                {/* A new thread: gone once its comment is added, or the box is left. */}
                {draft !== null && (
                  <div key={draft} className="cn-thread" onBlur={() => setDraft(null)}>
                    <ReplyBox
                      autoFocus
                      onAdd={(text) => {
                        addComment(draft, text);
                        setDraft(null);
                      }}
                    />
                  </div>
                )}
                {groupByBlock(comments, commentBlocks).map(({ blockId, comments: thread }, i) => (
                  <div
                    key={i}
                    data-block={blockId ?? undefined}
                    className={blockId !== null && blockId === hoveredBlock ? 'cn-thread cn-active' : 'cn-thread'}
                    // Not while a new thread is being typed: the preview would scroll away from its block.
                    onMouseEnter={() => {
                      if (draft === null) hoverComment(thread[0].text.trim());
                    }}
                    onMouseLeave={() => hoverComment(null)}
                  >
                    {thread.map((comment, j) => (
                      <button key={j} onClick={() => editor?.revealLineInCenter(comment.start_line ?? 1)}>
                        {comment.text}
                      </button>
                    ))}
                    {/* Only a thread the preview has claimed: it is the preview that adds the comment. */}
                    {blockId !== null && <ReplyBox onAdd={(text) => addComment(blockId, text)} />}
                  </div>
                ))}
              </aside>
            )}
          </div>
          {fullscreen === false && <footer>
            <ProjectHistory statusSlot={<ProjectSyncStatus scope="document" />} />
          </footer>}
        </main>
      </div>
      <Toast message="Copied" visible={copied} onHide={hideCopied} />
    </div>
  );
}

export default function ConnectDemo() {
  return (
    <ThemeProvider>
      <ProjectProvider syncServer={SYNC_SERVER_URL} indexDocId={INDEX_DOC_ID} name="Embedded project" initialFile={FILE_PATH}>
        <FileActionsProvider>
          <ConnectPage />
        </FileActionsProvider>
      </ProjectProvider>
    </ThemeProvider>
  );
}
