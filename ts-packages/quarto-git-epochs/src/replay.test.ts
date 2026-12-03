/**
 * The reflog-only replay: runs every scenario that declares no `peers` through `decide` and checks each step's
 * `expect.rows`. Separate from scenarios.test.ts's `runScenario` on purpose (see GS-3b).
 */
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { afterAll, describe, expect, it } from 'vitest';
import { baselineKey } from './baseline.js';
import { decide, plainCommits } from './decide.js';
import { FIXTURES, readJson } from './fixture-io.js';
import { createGitProbe } from './probe.js';
import type { ReflogMark } from './probe-types.js';
import { cleanupTempDirs, put, tempDir } from './repo-helper.js';

afterAll(cleanupTempDirs);

const files = readdirSync(join(FIXTURES, 'scenarios')).filter((f) => f.endsWith('.json'));

async function runReplay(s: any): Promise<number> {
  const dir = tempDir('ge-replay-');
  const probe = createGitProbe({ cwd: dir });
  const binary = new Set<string>();
  const appliedBlob = new Map<string, string>();
  const synced = new Map<string, string>();
  let mark: ReflogMark | null = null;
  let asserted = 0;

  for (const step of s.steps) {
    if (step.write) {
      put(dir, step.write.path, step.write.content);
      binary.delete(step.write.path);
      synced.set(step.write.path, baselineKey(Buffer.from(step.write.content), false));
      continue;
    }
    if (step.writeBinary) {
      const bytes = Buffer.from(step.writeBinary.hex, 'hex');
      put(dir, step.writeBinary.path, bytes);
      binary.add(step.writeBinary.path);
      synced.set(step.writeBinary.path, baselineKey(bytes, true));
      continue;
    }
    if (step.remove) {
      rmSync(join(dir, step.remove));
      synced.delete(step.remove);
      continue;
    }
    let failed = false;
    try {
      execFileSync('git', step.git, { cwd: dir, stdio: ['ignore', 'pipe', 'pipe'] });
    } catch (e) {
      failed = true;
      if (!step.expectFail) throw e;
    }
    if (step.expectFail) expect(failed).toBe(true);

    await probe.ready();
    const head = await probe.headSha();
    if (head === null || probe.cheapState().markers.length > 0) continue; // the gate would hold
    const slice = await probe.reflogSince(mark);
    if (slice?.tail) mark = slice.tail;
    const plain = plainCommits(slice ? slice.subjects : null);
    const tracked = await probe.lsTree();
    const blobBytes = await probe.catBlobs(tracked.map((t) => t.blob));
    const inTree = new Set(tracked.map((t) => t.path));
    for (const p of [...appliedBlob.keys()]) {
      if (!inTree.has(p)) {
        appliedBlob.delete(p);
        synced.delete(p);
      }
    }
    const rows: Record<string, string> = {};
    const nextSynced = new Map<string, string>();
    for (const t of tracked) {
      const isBin = binary.has(t.path);
      let disk = '';
      try {
        disk = baselineKey(readFileSync(join(dir, t.path)), isBin);
      } catch {
        /* removed from disk */
      }
      const out = decide({
        peer: 'extension',
        role: 'owner',
        blobChanged: t.blob !== appliedBlob.get(t.path),
        plainCommits: plain,
        diskEqSynced: disk === (synced.get(t.path) ?? ''),
        diskEqBlob: disk === baselineKey(blobBytes.get(t.blob)!, isBin),
        stayDetached: false,
      });
      rows[t.path] = out ? String(out.row) : '-';
      if (out) {
        if (out.row >= 3) appliedBlob.set(t.path, t.blob);
        nextSynced.set(t.path, disk);
      }
    }
    for (const [p, k] of nextSynced) synced.set(p, k);
    if (step.expect?.rows) {
      for (const [p, want] of Object.entries<string>(step.expect.rows)) {
        expect(rows[p], `${s.id}: ${JSON.stringify(step.git)}: ${p}`).toBe(want);
        asserted++;
      }
    }
  }
  return asserted;
}

describe('reflog-only replay through decide', () => {
  for (const f of files) {
    const s = readJson(`scenarios/${f}`);
    if (s.peers !== undefined) {
      it.skip(`${s.id}: declares peers`, () => {});
      continue;
    }
    it(`${s.id}: ${s.title}`, async () => {
      const asserted = await runReplay(s);
      const wanted = s.steps.reduce((n: number, x: any) => n + Object.keys(x.expect?.rows ?? {}).length, 0);
      expect(asserted).toBe(wanted);
    }, 60_000);
  }
});
