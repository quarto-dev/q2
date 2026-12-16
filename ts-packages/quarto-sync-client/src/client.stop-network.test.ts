/**
 * stopNetwork(): a terminal stop of the websocket transport that keeps
 * the loaded project readable and editable in memory. hub-client calls
 * it when an ephemeral `q2 preview` server is gone, so the page stays
 * put instead of dropping back to the project selector.
 */

import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';

import { createSyncClient, type SyncClient } from './client.js';
import { startTestHub, type TestHub } from './test-hub.js';

let hub: TestHub;
const liveClients: SyncClient[] = [];

beforeEach(async () => {
  hub = await startTestHub();
});

afterEach(async () => {
  for (const c of liveClients.splice(0)) {
    await c.disconnect().catch(() => {});
  }
  await hub.stop();
});

const noFileCallbacks = {
  onFileAdded: () => {},
  onFileChanged: () => {},
  onFileRemoved: () => {},
};

async function waitFor(cond: () => boolean, what: string, timeoutMs = 8000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (cond()) return;
    await new Promise((r) => setTimeout(r, 25));
  }
  throw new Error(`timed out waiting for ${what}`);
}

describe('stopNetwork', () => {
  it('stops syncing for good but keeps the project in memory', async () => {
    const creator = createSyncClient(noFileCallbacks);
    liveClients.push(creator);
    const { indexDocId } = await creator.createNewProject({
      syncServer: hub.url,
      files: [{ path: 'main.qmd', content: 'before\n', contentType: 'text' }],
      storage: 'memory',
      peerTimeoutMs: 10000,
      requireOnline: true,
    });
    expect(await hub.hubHasHeadsOf(creator, 8000)).toBe(true);
    await creator.disconnect();

    const onConnectionChange = vi.fn();
    const reader = createSyncClient({ ...noFileCallbacks, onConnectionChange });
    liveClients.push(reader);
    await reader.connect(hub.url, indexDocId, undefined, undefined, undefined, {
      storage: 'memory',
      peerTimeoutMs: 10000,
      requireOnline: true,
      retryIntervalMs: 100,
    });
    const saw = (value: boolean) => onConnectionChange.mock.calls.some(([v]) => v === value);
    await waitFor(() => saw(true), 'initial Online');
    onConnectionChange.mockClear();

    reader.stopNetwork();

    await waitFor(() => saw(false), 'Offline after stopNetwork');
    expect(reader.getFileContent('main.qmd')).toBe('before\n');
    reader.updateFileContent('main.qmd', 'after\n');
    expect(reader.getFileContent('main.qmd')).toBe('after\n');

    // Well past several retry intervals: the transport must not come back,
    // so the edit never reaches the hub.
    await new Promise((r) => setTimeout(r, 1000));
    expect(saw(true)).toBe(false);
    const file = reader.getDocInventory().find((entry) => entry.path === 'main.qmd')!;
    expect(await hub.hubHasHeads(file.docId, file.heads!, 500)).toBe(false);
  }, 30000);
});
