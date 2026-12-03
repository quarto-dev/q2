/**
 * GS-25c: read the newest change of a document through a raw `Repo` on a hub's `/ws`, the way a JavaScript peer sees
 * a change the Rust hub (samod) committed: its message, its `time` (Unix seconds), and the document's heads.
 */
import * as A from '@automerge/automerge/slim';
import * as fs from 'node:fs/promises';
import * as os from 'node:os';
import * as path from 'node:path';
import { findDoc, makeRepo } from '../../src/core/repo';
import type { TextDoc } from '../../src/core/text-binding';
import { ensureWasm } from '../../src/core/wasm';

export async function dumpMarker(wsUrl: string, docId: string): Promise<{ message: string | null; time: number; heads: string[] }> {
  await ensureWasm();
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'gs25c-marker-'));
  const repo = makeRepo(root, wsUrl);
  try {
    const handle = await findDoc<TextDoc>(repo, docId);
    const doc = handle.doc() as A.Doc<TextDoc>;
    const metas = A.getChangesMetaSince(doc, []).filter((c) => c.message === 'git:discarded');
    const m = metas.at(-1) ?? A.getChangesMetaSince(doc, []).at(-1)!;
    return { message: m.message ?? null, time: m.time, heads: A.getHeads(doc) };
  } finally {
    await repo.shutdown().catch(() => {});
    await fs.rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 }).catch(() => {});
  }
}

/** The text of a document as a fresh JavaScript peer reads it from the hub. */
export async function docText(wsUrl: string, docId: string): Promise<string | undefined> {
  await ensureWasm();
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'gs25c-text-'));
  const repo = makeRepo(root, wsUrl);
  try {
    return (await findDoc<TextDoc>(repo, docId)).doc()?.text;
  } finally {
    await repo.shutdown().catch(() => {});
    await fs.rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 }).catch(() => {});
  }
}
