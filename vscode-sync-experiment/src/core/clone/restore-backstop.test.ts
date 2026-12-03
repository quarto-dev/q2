/**
 * F-1 for the clone peer (GS-13b): `git restore` and `git checkout -- file` on a synced dirty file detach it, and the
 * shared document keeps the edit; `git stash` is the control. These run with the real index trigger of GS-20b, so they
 * pin the end state; `backstop.test.ts` freezes the index stat and exercises the backstop itself. The sleeps are real
 * time past the 500 ms mtime skip (the mtime comes from the file system); GS-28 runs this on Windows.
 */
import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { cleanupGitTempDirs } from './git-fixtures';
import { abs, editDisk, git, makeCloneEnv, readDisk, type CloneEnv } from './clone-harness';
import { sleep, startHub, waitFor } from '../test-support';
import { ensureWasm } from '../wasm';

let hub: TestHub;
const envs: CloneEnv[] = [];
beforeAll(async () => {
  await ensureWasm();
  hub = await startHub();
});
afterAll(() => hub.stop());
afterEach(async () => {
  for (const e of envs.splice(0)) await e.stop();
  cleanupGitTempDirs();
});

describe('F-1: a discard that git leaves no trace of', () => {
  // `stash` is the control: it writes a reflog entry, so the gate closes and row 2 runs.
  for (const cmd of [['stash'], ['restore', 'a.qmd'], ['checkout', '--', 'a.qmd']]) {
    it(`git ${cmd.join(' ')} detaches the file and leaves the shared document alone`, async () => {
      const e = await makeCloneEnv(hub, { 'a.qmd': 'A\n' });
      envs.push(e);
      await editDisk(e, 'a.qmd', 'A edited\n');
      await waitFor(() => e.sync.docText('a.qmd') === 'A edited\n', 'the edit to sync');
      await sleep(600); // past the mtime skip
      git(e.clone, ...cmd);
      e.host.watcher.fire('change', abs(e, 'a.qmd')); // the real watcher reports git's write
      await e.settle();
      await sleep(600);
      await e.clock.advance(1_000);
      await e.settle();
      expect(await readDisk(e, 'a.qmd')).toBe('A\n');
      // Row 2 for a clone peer: detach, and do not merge the deletion into the shared document.
      expect(e.sync.cloneState()!.detached).toContain('a.qmd');
      expect(e.sync.docText('a.qmd')).toBe('A edited\n');
    });
  }
});
