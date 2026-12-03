/**
 * GS-17b, the first live samod check: a `git:discarded` change message that crosses the real Rust hub (samod loads the
 * change into its own Automerge document and relays sync messages from it) still reaches an `automerge-repo` follower
 * with its message. The writer is a raw `Repo` on the hub's `/ws`; the receiver is a headless mirror, whose notifier
 * shows the aggregate notice. If this fails, samod drops change messages and the ephemeral-message fallback applies
 * (see the plan's step for the `git show` that recovers its spec).
 */
import * as fs from 'node:fs/promises';
import * as os from 'node:os';
import * as path from 'node:path';
import { test } from '@playwright/test';
import { DISCARD_CHANGE_MESSAGE, NOTICE_OWNER_DISCARDED_ONE } from '@quarto/quarto-git-epochs';
import type { IndexDocument } from '@quarto/quarto-automerge-schema';
import { findDoc, makeRepo } from '../../../src/core/repo';
import type { TextDoc } from '../../../src/core/text-binding';
import { asString } from '@quarto/quarto-git-epochs';
import { Scene, expect } from '../../helpers/cross-client';
import { ensureWasm } from '../../helpers/hub';

let scene: Scene;
test.beforeAll(async () => {
  await ensureWasm();
});
test.beforeEach(() => {
  scene = new Scene();
});
test.afterEach(async () => {
  await scene.close();
});

test('@permanent a discard marker written through the real hub reaches a follower with its change message', async () => {
  const hub = await scene.trackingHub();
  const { peer } = await scene.mirror(hub.wsUrl, hub.indexDocId);
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'gs17b-writer-'));
  const repo = makeRepo(root, hub.wsUrl);
  try {
    const index = await findDoc<IndexDocument>(repo, hub.indexDocId);
    const files = (index.doc() as { files: Record<string, unknown> }).files;
    const rel = Object.keys(files).find((p) => p.endsWith('.qmd')) ?? Object.keys(files)[0]!;
    const handle = await findDoc<TextDoc>(repo, asString(files[rel]));
    const heads = handle.heads();
    handle.changeAt(heads, (d) => void (d.text = ''), { message: DISCARD_CHANGE_MESSAGE });
    scene.log(`wrote the marker on ${rel} (${handle.documentId}) through ${hub.wsUrl}`);
    await expect
      .poll(() => peer.host.notifier.messages.map((m) => m.message), { timeout: 30_000, message: 'the follower showed the notice' })
      .toContain(NOTICE_OWNER_DISCARDED_ONE);
  } finally {
    await repo.shutdown().catch(() => {});
    await fs.rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 }).catch(() => {});
  }
});
