/**
 * Read the hub's index pointers (`files[path]` -> document id) from the test process (GS-25a). The status route does
 * not carry them, and "the pointer keeps the same document id" is what only the per-file decision's row 2 produces
 * (the old behavior retired the document and moved the pointer). A throwaway memory-backed sync client joins the hub
 * as one more peer, reads the entries `connect` returns, and leaves.
 */

import 'fake-indexeddb/auto';
import { createSyncClient } from '@quarto/quarto-sync-client';

/** `path -> document id` for every file the hub's index lists right now. */
export async function indexPointers(baseUrl: string): Promise<Record<string, string>> {
  const health = (await (await fetch(new URL('health', baseUrl))).json()) as { index_document_id: string };
  const ws = new URL('ws', baseUrl);
  ws.protocol = ws.protocol === 'https:' ? 'wss:' : 'ws:';
  const client = createSyncClient({
    onFileAdded: () => {},
    onFileChanged: () => {},
    onFileRemoved: () => {},
    onBinaryChanged: () => {},
  });
  try {
    const entries = await client.connect(ws.toString(), health.index_document_id.replace(/^automerge:/, ''), undefined, undefined, undefined, {
      storage: 'memory',
      peerTimeoutMs: 10_000,
    });
    return Object.fromEntries(entries.map((e) => [e.path, e.docId]));
  } finally {
    await client.disconnect();
  }
}
