/**
 * GS-21 (R3): editor-only refuses a folder that is not the hub's own checkout, before it tracks anything. The
 * repository identity (root commits and path prefix) and the hub's project root (`hubRoot`, recorded at Join) are both
 * checked offline at start; a project whose index has no `repo` entry starts as before.
 */
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { cleanupGitTempDirs, git, initRepo, repoWith, rootCommits } from './clone/git-fixtures';
import { createProjectFolder } from './create-folder';
import { HeadlessOwner } from '../headless/owner';
import { bindFolder } from './join';
import { EditorOnlyRefusedError, ProjectSync } from './project-sync';
import { FakeGitProbe, ManualClock, identity, makeFakeHost, startHub, tempDir, type FakeHost } from './test-support';
import { ensureWasm } from './wasm';

let hub: TestHub;
let parent: string;
let host: FakeHost;
let owner: HeadlessOwner;
const syncs: ProjectSync[] = [];

beforeAll(async () => {
  await ensureWasm();
  hub = await startHub();
});
afterAll(async () => {
  await hub.stop();
});
beforeEach(async () => {
  parent = await tempDir('gs21-');
  host = makeFakeHost();
});
afterEach(async () => {
  for (const s of syncs.splice(0)) await s.dispose().catch(() => {});
  await owner?.stop();
  cleanupGitTempDirs();
  await fs.rm(parent, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

interface Setup {
  /** Make the folder a git repository (committing the project files); returns nothing. */
  git?: boolean;
  /** The `hubRoot` to record: the folder itself, another path, or none. */
  hubRoot?: 'self' | 'other' | 'none';
}

async function start(o: Setup, shareRoots: 'real' | 'foreign' | 'none' = 'none', prefix = '') {
  // The repository the hub tracks; the folder gets its history (so the same root commits) when `git` is set.
  const origin = repoWith({ 'a.qmd': 'A1\n' });
  owner = await HeadlessOwner.create(hub, { 'a.qmd': 'A1\n' });
  if (shareRoots !== 'none') {
    await owner.setRepo({ roots: shareRoots === 'real' ? rootCommits(origin) : ['0'.repeat(40)], prefix });
  }
  // Created after the repo entry is on the hub, as Join does: the folder's local store then carries it.
  const root = await createProjectFolder(owner.indexDocId, parent, host.log, { syncServer: hub.url });
  if (o.git) {
    initRepo({ dir: root });
    git(root, 'fetch', '-q', `file://${origin}`, 'main');
    git(root, 'reset', '-q', 'FETCH_HEAD');
  }
  const hubRoot = o.hubRoot === 'self' ? root : o.hubRoot === 'other' ? path.join(parent, 'elsewhere') : undefined;
  const bound = await bindFolder({ root, indexDocId: owner.indexDocId, syncServer: hub.url, mode: 'editor-only', hubRoot });
  const clock = new ManualClock();
  const sync = new ProjectSync(root, bound, identity, host, { clock, gate: { probe: new FakeGitProbe(clock), clock } });
  syncs.push(sync);
  return { root, sync };
}

async function expectRefused({ root, sync }: { root: string; sync: ProjectSync }) {
  const files = async () => (await fs.readdir(root, { recursive: true })).filter((f) => !f.startsWith('.quarto-hub') && !f.startsWith('.git')).sort();
  const before = await files();
  await expect(sync.start()).rejects.toBeInstanceOf(EditorOnlyRefusedError);
  // nothing tracked: only the index doc is in the inventory; nothing written
  expect(sync.inventory()).toHaveLength(1);
  expect(await files()).toEqual(before);
  const errors = host.notifier.messages.filter((m) => m.level === 'error');
  expect(errors).toHaveLength(1);
  expect(errors[0]!.message).toMatch(/clone mode/i);
  expect(errors[0]!.message).toMatch(/mirror/i);
}

describe('editor-only identity check (GS-21)', () => {
  it('starts in the hub\'s own directory (matching identity, prefix, and hubRoot)', async () => {
    const s = await start({ git: true, hubRoot: 'self' }, 'real');
    await s.sync.start();
    expect(s.sync.inventory().length).toBeGreaterThan(1);
  });

  it('starts as before when the index has no repo entry, whatever the folder', async () => {
    const s = await start({ hubRoot: 'none' });
    await s.sync.start();
    expect(s.sync.inventory().length).toBeGreaterThan(1);
  });

  it('refuses a repository that shares no root commit with the repo entry', async () => {
    await expectRefused(await start({ git: true, hubRoot: 'self' }, 'foreign'));
  });

  it('refuses a folder that is not a git repository', async () => {
    await expectRefused(await start({ hubRoot: 'self' }, 'foreign'));
  });

  it('refuses a folder whose path is not the recorded hubRoot', async () => {
    await expectRefused(await start({ git: true, hubRoot: 'other' }, 'real'));
  });

  it('refuses a binding with no hubRoot (written before this check, or by a binder that does not know it)', async () => {
    await expectRefused(await start({ git: true, hubRoot: 'none' }, 'real'));
  });

  it('refuses a folder that shares a root commit but sits at a different prefix', async () => {
    // The folder is the repository root (prefix ''); the hub's project lives in "docs".
    await expectRefused(await start({ git: true, hubRoot: 'self' }, 'real', 'docs'));
  });
});
