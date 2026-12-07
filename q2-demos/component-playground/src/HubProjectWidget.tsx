/**
 * The gallery's hub project widget: says whether the project the demos open
 * (its index doc) is on the sync server, and lets you point the demos at
 * another project or at a new one created here.
 *
 * Every check runs on a repo of its own with no storage, so "found" always
 * means the sync server sent the document, never that this browser has it.
 */

import { useEffect, useState, type KeyboardEvent } from 'react';
import { Repo, type AnyDocumentId, type DocHandle } from '@automerge/automerge-repo';
import { BrowserWebSocketClientAdapter } from '@automerge/automerge-repo-network-websocket';
import { CURRENT_SCHEMA_VERSION, type IndexDocument, type TextDocumentContent } from '@quarto/quarto-automerge-schema';
import { DEFAULT_INDEX_DOC_ID, FILE_PATH, INDEX_DOC_ID, SYNC_SERVER_URL, setIndexDocId, toIndexDocUrl } from './hubConfig';

const PEER_TIMEOUT_MS = 6000;
const FIND_TIMEOUT_MS = 15000;
const ACK_TIMEOUT_MS = 4000;

const NEW_FILE_TEXT = `---
title: Playground project
---

Created from the component playground.
`;

type Status =
  | { kind: 'connecting' }
  | { kind: 'unreachable' }
  | { kind: 'checking' }
  | { kind: 'found'; fileCount: number; hasDemoFile: boolean }
  | { kind: 'missing' }
  | { kind: 'error'; message: string };

function timeout(ms: number, message: string): Promise<never> {
  return new Promise((_, reject) => setTimeout(() => reject(new Error(message)), ms));
}

/**
 * Ask the sync server for `url`, reporting each step to `onStatus`.
 * Returns a function that abandons the check.
 */
function checkProject(url: string, onStatus: (status: Status) => void): () => void {
  let finished = false;
  const adapter = new BrowserWebSocketClientAdapter(SYNC_SERVER_URL);
  const repo = new Repo({ network: [adapter] });

  const finish = () => {
    if (finished) return;
    finished = true;
    clearTimeout(slow);
    repo.networkSubsystem.off('peer', onPeer);
    teardown();
  };
  // The repo connects its adapters a moment after it is built, and the
  // adapter's `disconnect` asserts that it has connected. A check abandoned
  // before then (React's dev double-mount does this) waits for the socket.
  const teardown = () => {
    if (adapter.socket === undefined) setTimeout(teardown, 50);
    else repo.networkSubsystem.removeNetworkAdapter(adapter);
  };
  const report = (status: Status) => {
    if (!finished) onStatus(status);
  };

  // Keeps waiting after this fires: the adapter retries, and a late peer
  // still gets its answer.
  const slow = setTimeout(() => report({ kind: 'unreachable' }), PEER_TIMEOUT_MS);

  // Only ask once the server is there: with no peer the repo calls every
  // document unavailable.
  const onPeer = () => {
    clearTimeout(slow);
    repo.networkSubsystem.off('peer', onPeer);
    report({ kind: 'checking' });
    void Promise.race([
      repo.find<IndexDocument>(url as AnyDocumentId),
      timeout(FIND_TIMEOUT_MS, 'The sync server did not answer.'),
    ])
      .then((handle) => {
        const paths = Object.keys(handle.doc()?.files ?? {});
        report({ kind: 'found', fileCount: paths.length, hasDemoFile: paths.includes(FILE_PATH) });
      })
      .catch((err: unknown) => {
        report(String(err).includes('unavailable')
          ? { kind: 'missing' }
          : { kind: 'error', message: err instanceof Error ? err.message : String(err) });
      })
      .finally(finish);
  };
  repo.networkSubsystem.on('peer', onPeer);

  return finish;
}

// The repo new projects are created on. It has no storage, so it stays
// connected for the page's lifetime to finish sending them.
let createRepo: Repo | undefined;

function waitForPeer(repo: Repo): Promise<void> {
  if (repo.peers.length > 0) return Promise.resolve();
  const connected = new Promise<void>((resolve) => {
    const onPeer = () => {
      repo.networkSubsystem.off('peer', onPeer);
      resolve();
    };
    repo.networkSubsystem.on('peer', onPeer);
  });
  return Promise.race([connected, timeout(PEER_TIMEOUT_MS, 'Could not reach the sync server.')]);
}

/** Resolves when the server reports heads for `handle`, or after a short wait. */
function waitForAck(handle: DocHandle<unknown>): Promise<void> {
  return new Promise((resolve) => {
    const done = () => {
      clearTimeout(timer);
      handle.off('remote-heads', done);
      resolve();
    };
    const timer = setTimeout(done, ACK_TIMEOUT_MS);
    handle.on('remote-heads', done);
  });
}

/** Create a project holding one `FILE_PATH` on the sync server; resolves to its index doc URL. */
async function createProject(): Promise<string> {
  createRepo ??= new Repo({ network: [new BrowserWebSocketClientAdapter(SYNC_SERVER_URL)] });
  const repo = createRepo;
  await waitForPeer(repo);
  const file = repo.create<TextDocumentContent>({ text: NEW_FILE_TEXT });
  const index = repo.create<IndexDocument>({
    files: { [FILE_PATH]: file.documentId },
    version: CURRENT_SCHEMA_VERSION,
    identities: {},
    folders: {},
  });
  // Give the server a moment to take both; the check that follows the id
  // change is what says whether it did.
  await Promise.all([waitForAck(file), waitForAck(index)]);
  return index.url;
}

function describe(status: Status): string {
  switch (status.kind) {
    case 'connecting': return 'Connecting to the sync server…';
    case 'unreachable': return 'Can\'t reach the sync server. Is the hub running, and are you signed in?';
    case 'checking': return 'Looking for the project…';
    case 'found': {
      const count = `${status.fileCount} ${status.fileCount === 1 ? 'file' : 'files'}`;
      return status.hasDemoFile
        ? `On the sync server · ${count}`
        : `On the sync server · ${count}, but no ${FILE_PATH}, which the Monaco and Preview demos open`;
    }
    case 'missing': return 'Not on the sync server.';
    case 'error': return status.message;
  }
}

export default function HubProjectWidget() {
  const [id, setId] = useState(INDEX_DOC_ID);
  const [draft, setDraft] = useState(INDEX_DOC_ID);
  const [attempt, setAttempt] = useState(0);
  const [result, setResult] = useState<{ key: string; status: Status } | null>(null);
  const [creating, setCreating] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);

  const key = `${id}\n${attempt}`;
  useEffect(() => checkProject(id, (status) => setResult({ key, status })), [id, key]);
  const status: Status = result !== null && result.key === key ? result.status : { kind: 'connecting' };

  const use = (url: string) => {
    setIndexDocId(url);
    setId(url);
    setDraft(url);
    setActionError(null);
  };

  const draftUrl = toIndexDocUrl(draft);
  const applyDraft = () => {
    if (draftUrl === null) setActionError('That is not an Automerge document id.');
    else if (draftUrl !== id) use(draftUrl);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') applyDraft();
    if (e.key === 'Escape') { setDraft(id); setActionError(null); }
  };

  const create = () => {
    setCreating(true);
    setActionError(null);
    void createProject()
      .then(use)
      .catch((err: unknown) => setActionError(err instanceof Error ? err.message : String(err)))
      .finally(() => setCreating(false));
  };

  return (
    <section className="dg-project">
      <div className="dg-project-head">
        <h2>Hub project</h2>
        <span className="dg-project-note">
          {id === DEFAULT_INDEX_DOC_ID ? 'The default project' : 'Remembered in this browser'} · opened by every demo but Simple auth
        </span>
      </div>
      <div className="dg-project-row">
        <input
          className="dg-project-id"
          aria-label="Project index document id"
          spellCheck={false}
          placeholder="automerge:…"
          value={draft}
          onChange={(e) => { setDraft(e.target.value); setActionError(null); }}
          onKeyDown={onKeyDown}
        />
        <button type="button" onClick={applyDraft} disabled={draftUrl === id}>Use</button>
      </div>
      <p className="dg-project-status" role="status">
        <span className={`dg-dot dg-dot-${status.kind}`} />
        {describe(status)}
      </p>
      {actionError !== null && <p className="dg-project-error" role="alert">{actionError}</p>}
      <div className="dg-project-actions">
        <button type="button" onClick={create} disabled={creating}>
          {creating ? 'Creating…' : 'New project'}
        </button>
        <button type="button" onClick={() => setAttempt((n) => n + 1)}>Check again</button>
        {id !== DEFAULT_INDEX_DOC_ID && (
          <button type="button" onClick={() => use(DEFAULT_INDEX_DOC_ID)}>Reset to default</button>
        )}
      </div>
    </section>
  );
}
