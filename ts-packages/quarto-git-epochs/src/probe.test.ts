import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterAll, describe, expect, it } from 'vitest';
import { GitUnavailableError } from './probe-types.js';
import { createGitProbe } from './probe.js';
import { cleanupTempDirs, commitAll, git, hasCommand, initRepo, put, tempDir } from './repo-helper.js';

afterAll(cleanupTempDirs);

describe('probe: HEAD and identity', () => {
  it('reports null for an unborn HEAD and the commit id after the first commit', async () => {
    const dir = initRepo();
    const p = createGitProbe({ cwd: dir });
    expect(await p.headSha()).toBeNull();
    put(dir, 'a.qmd', 'one\n');
    const sha = commitAll(dir, 'base');
    expect(await p.headSha()).toBe(sha);
  });

  it('showPrefix is empty at the root and the sub path (no trailing slash) in a subdirectory', async () => {
    const dir = initRepo();
    put(dir, 'site/a.qmd', 'x\n');
    commitAll(dir, 'base');
    expect(await createGitProbe({ cwd: dir }).showPrefix()).toBe('');
    expect(await createGitProbe({ cwd: join(dir, 'site') }).showPrefix()).toBe('site');
  });

  it('rootCommits finds two roots', async () => {
    const dir = initRepo();
    put(dir, 'a.qmd', '1\n');
    const r1 = commitAll(dir, 'one');
    git(dir, 'switch', '-q', '--orphan', 'other');
    put(dir, 'b.qmd', '2\n');
    const r2 = commitAll(dir, 'two');
    git(dir, 'merge', '-q', '--allow-unrelated-histories', '-m', 'merge', 'main');
    const roots = await createGitProbe({ cwd: dir }).rootCommits();
    expect(roots.sort()).toEqual([r1, r2].sort());
  });

  it('isShallow is false for a repo and true for a --depth 1 clone through a file:// URL', async () => {
    const src = initRepo();
    put(src, 'a.qmd', '1\n');
    commitAll(src, 'one');
    put(src, 'a.qmd', '2\n');
    commitAll(src, 'two');
    const dest = join(tempDir(), 'clone');
    execFileSync('git', ['clone', '-q', '--depth', '1', `file://${src.startsWith('/') ? '' : '/'}${src.replace(/\\/g, '/')}`, dest]);
    expect(await createGitProbe({ cwd: src }).isShallow()).toBe(false);
    expect(await createGitProbe({ cwd: dest }).isShallow()).toBe(true);
  });
});

describe('probe: ls-tree and cat-file', () => {
  it('lists regular files under the prefix only, with modes 100644 and 100755, filtering symlinks and submodules', async () => {
    const dir = initRepo();
    put(dir, 'site/a.qmd', 'a\n');
    put(dir, 'site/deep/b.qmd', 'b\n');
    put(dir, 'site/run.sh', '#!/bin/sh\n');
    put(dir, 'other/x.qmd', 'x\n');
    git(dir, 'add', '-A');
    git(dir, 'update-index', '--chmod=+x', 'site/run.sh');
    const blob = git(dir, 'rev-parse', ':site/a.qmd');
    git(dir, 'update-index', '--add', '--cacheinfo', `120000,${blob},site/link`); // a symlink entry, on any platform
    git(dir, 'update-index', '--add', '--cacheinfo', `160000,${'1'.repeat(40)},site/sub`); // a gitlink (submodule)
    git(dir, 'commit', '-q', '-m', 'base');
    const files = await createGitProbe({ cwd: join(dir, 'site') }).lsTree();
    expect(files.map((f) => f.path).sort()).toEqual(['a.qmd', 'deep/b.qmd', 'run.sh']);
    expect(files.find((f) => f.path === 'run.sh')!.mode).toBe('100755');
    expect(files.find((f) => f.path === 'a.qmd')!.blob).toBe(blob);
  });

  it('lists nothing for an unborn repository', async () => {
    expect(await createGitProbe({ cwd: initRepo() }).lsTree()).toEqual([]);
  });

  it('cat-file --batch returns blob bytes; a missing id is absent; with core.autocrlf the stored blob is LF', async () => {
    const dir = initRepo({ autocrlf: true });
    put(dir, 'a.qmd', 'one\r\ntwo\r\n');
    put(dir, 'bin.dat', Buffer.from([0, 255, 1, 2, 10, 13]));
    commitAll(dir, 'base');
    const p = createGitProbe({ cwd: dir });
    const files = await p.lsTree();
    const a = files.find((f) => f.path === 'a.qmd')!;
    const bin = files.find((f) => f.path === 'bin.dat')!;
    const got = await p.catBlobs([a.blob, bin.blob, '0'.repeat(40)]);
    expect(Buffer.from(got.get(a.blob)!).toString('utf8')).toBe('one\ntwo\n');
    expect(Array.from(got.get(bin.blob)!)).toEqual([0, 255, 1, 2, 10, 13]);
    expect(got.has('0'.repeat(40))).toBe(false);
  });

  it('without core.autocrlf the CRLF bytes are stored as written', async () => {
    const dir = initRepo({ autocrlf: false });
    put(dir, 'a.qmd', 'one\r\n');
    commitAll(dir, 'base');
    const p = createGitProbe({ cwd: dir });
    const a = (await p.lsTree())[0];
    expect(Buffer.from((await p.catBlobs([a.blob])).get(a.blob)!).toString('utf8')).toBe('one\r\n');
  });
});

describe('probe: reflog', () => {
  function repoWithHistory() {
    const dir = initRepo();
    put(dir, 'a.qmd', '1\n');
    const c1 = commitAll(dir, 'base');
    git(dir, 'switch', '-q', '-c', 'side');
    put(dir, 'a.qmd', '2\n');
    const c2 = commitAll(dir, 'side');
    git(dir, 'switch', '-q', 'main');
    return { dir, c1, c2 };
  }

  it('returns every subject for a null mark and the tail mark of the newest entry', async () => {
    const { dir, c1 } = repoWithHistory();
    const s = (await createGitProbe({ cwd: dir }).reflogSince(null))!;
    expect(s.subjects).toHaveLength(4);
    expect(s.subjects[0]).toMatch(/^commit \(initial\): base/);
    expect(s.subjects[3]).toMatch(/^checkout: moving from side to main/);
    expect(s.tail).toEqual({ sha: c1, lines: 4 });
    expect(s.markFound).toBe(true);
  });

  it('returns the entries after a mark that appears twice: the last occurrence without a line count, the exact one with it', async () => {
    const { dir, c1 } = repoWithHistory();
    const p = createGitProbe({ cwd: dir });
    expect((await p.reflogSince({ sha: c1 }))!.subjects).toEqual([]); // last occurrence is the newest entry
    const exact = (await p.reflogSince({ sha: c1, lines: 1 }))!;
    expect(exact.subjects).toHaveLength(3);
  });

  it('returns every entry with markFound false when the sha is absent', async () => {
    const { dir } = repoWithHistory();
    const s = (await createGitProbe({ cwd: dir }).reflogSince({ sha: 'f'.repeat(40) }))!;
    expect(s.markFound).toBe(false);
    expect(s.subjects).toHaveLength(4);
  });

  it('picks up entries appended after a recorded tail', async () => {
    const { dir } = repoWithHistory();
    const p = createGitProbe({ cwd: dir });
    const tail = (await p.reflogSince(null))!.tail;
    git(dir, 'switch', '-q', 'side');
    const s = (await p.reflogSince(tail))!;
    expect(s.subjects).toHaveLength(1);
    expect(s.subjects[0]).toMatch(/^checkout: moving from main to side/);
  });

  it('returns null when there is no reflog, and cheapState reports no reflog without error', async () => {
    const dir = initRepo();
    git(dir, 'config', 'core.logAllRefUpdates', 'false');
    put(dir, 'a.qmd', '1\n');
    commitAll(dir, 'base');
    rmSync(join(dir, '.git', 'logs'), { recursive: true, force: true });
    const p = createGitProbe({ cwd: dir });
    await p.ready();
    expect(await p.reflogSince(null)).toBeNull();
    expect(p.cheapState().reflog).toBeNull();
  });
});

describe('probe: markers and cheapState', () => {
  it('sees index.lock in the git dir, and resolves it through --git-path for a linked worktree', async () => {
    const dir = initRepo();
    put(dir, 'a.qmd', '1\n');
    commitAll(dir, 'base');
    const wt = join(tempDir(), 'wt');
    git(dir, 'worktree', 'add', '-q', wt, '-b', 'wt-branch');
    const p = createGitProbe({ cwd: wt });
    await p.ready();
    expect(p.cheapState().markers).toEqual([]);
    const lockPath = git(wt, 'rev-parse', '--path-format=absolute', '--git-path', 'index.lock');
    expect(lockPath).toContain('worktrees');
    writeFileSync(lockPath, '');
    const m = p.cheapState().markers;
    expect(m.map((x) => [x.name, x.kind])).toEqual([['index.lock', 'lock']]);
    expect(m[0].mtimeMs).toBeGreaterThan(0);
  });

  it('sees the rebase markers of a stopped rebase as state markers', async () => {
    const dir = initRepo();
    put(dir, 'a.qmd', 'one\n');
    commitAll(dir, 'base');
    git(dir, 'switch', '-q', '-c', 'side');
    put(dir, 'a.qmd', 'side\n');
    commitAll(dir, 'side');
    git(dir, 'switch', '-q', 'main');
    put(dir, 'a.qmd', 'main2\n');
    commitAll(dir, 'main2');
    git(dir, 'switch', '-q', 'side');
    expect(() => git(dir, 'rebase', 'main')).toThrow();
    const p = createGitProbe({ cwd: dir });
    await p.ready();
    const names = p.cheapState().markers.map((x) => [x.name, x.kind]);
    expect(names).toContainEqual(['rebase-merge', 'state']);
    git(dir, 'rebase', '--abort');
    expect(p.cheapState().markers).toEqual([]);
  });

  it('sees a merge in progress (MERGE_HEAD)', async () => {
    const dir = initRepo();
    put(dir, 'a.qmd', 'one\n');
    commitAll(dir, 'base');
    git(dir, 'switch', '-q', '-c', 'side');
    put(dir, 'a.qmd', 'side\n');
    commitAll(dir, 'side');
    git(dir, 'switch', '-q', 'main');
    put(dir, 'a.qmd', 'main2\n');
    commitAll(dir, 'main2');
    expect(() => git(dir, 'merge', 'side')).toThrow();
    const p = createGitProbe({ cwd: dir });
    await p.ready();
    expect(p.cheapState().markers.map((x) => x.name)).toContain('MERGE_HEAD');
  });

  it('treats the colocated jj lock as a lock marker', async () => {
    const dir = initRepo();
    put(dir, 'a.qmd', '1\n');
    commitAll(dir, 'base');
    mkdirSync(join(dir, '.jj', 'working_copy'), { recursive: true });
    const p = createGitProbe({ cwd: dir });
    await p.ready();
    expect(p.isColocatedJj()).toBe(true);
    expect(p.cheapState().markers).toEqual([]);
    writeFileSync(join(dir, '.jj', 'working_copy', 'working_copy.lock'), '');
    expect(p.cheapState().markers.map((x) => [x.name, x.kind])).toEqual([['.jj/working_copy/working_copy.lock', 'lock']]);
  });

  it.skipIf(!hasCommand('jj'))('detects a real colocated jj repository', async () => {
    const dir = initRepo();
    put(dir, 'a.qmd', '1\n');
    commitAll(dir, 'base');
    execFileSync('jj', ['git', 'init', '--colocate'], { cwd: dir, stdio: 'ignore' });
    const p = createGitProbe({ cwd: dir });
    await p.ready();
    expect(p.isColocatedJj()).toBe(true);
    expect(existsSync(join(dir, '.jj'))).toBe(true);
  });
});

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const idxSig = (p: ReturnType<typeof createGitProbe>) => JSON.stringify(p.cheapState().index);

describe('probe: the git index stat (decision S)', () => {
  async function setupIndex() {
    const dir = initRepo();
    put(dir, 'a.qmd', 'one\n');
    put(dir, 'b.qmd', 'b\n');
    commitAll(dir, 'base');
    const p = createGitProbe({ cwd: dir });
    await p.ready();
    return { dir, p };
  }
  /** Runs `fn` after a pause longer than a coarse filesystem mtime tick, and reports whether the index stat changed. */
  async function changes(p: ReturnType<typeof createGitProbe>, fn: () => void): Promise<boolean> {
    const before = idxSig(p);
    await sleep(1100);
    fn();
    return idxSig(p) !== before;
  }

  it('reports the index file size and mtime', async () => {
    const { p } = await setupIndex();
    const ix = p.cheapState().index;
    expect(ix).not.toBeNull();
    expect(ix!.size).toBeGreaterThan(0);
    expect(ix!.mtimeMs).toBeGreaterThan(0);
  });

  // `changes` sleeps 1100 ms before each of its four checks, so this test spends 4.4 s asleep by design (4.7 s on a Mac,
  // 5.0 s on windows-latest in run 47244354658): vitest's 5 s default never fit it. The limit is that floor plus headroom,
  // and the git calls themselves are bounded by GIT_STUCK_MS and the probe's own timeout, so a stuck git still fails by name.
  it('changes on git restore, git checkout -- <path>, git stash pop, and git sparse-checkout set', { timeout: 20_000 }, async () => {
    const { dir, p } = await setupIndex();
    put(dir, 'a.qmd', 'dirty\n');
    expect(await changes(p, () => git(dir, 'restore', 'a.qmd'))).toBe(true);
    put(dir, 'a.qmd', 'dirty2\n');
    expect(await changes(p, () => git(dir, 'checkout', '--', 'a.qmd'))).toBe(true);
    put(dir, 'a.qmd', 'dirty3\n');
    git(dir, 'stash', 'push', '-q');
    expect(await changes(p, () => git(dir, 'stash', 'pop', '-q'))).toBe(true);
    expect(await changes(p, () => git(dir, 'sparse-checkout', 'set', '--no-cone', 'b.qmd'))).toBe(true);
  });

  it('does not change on git fetch or git stash drop', async () => {
    const { dir, p } = await setupIndex();
    const remote = initRepo();
    put(remote, 'r.qmd', 'r\n');
    commitAll(remote, 'r');
    git(dir, 'remote', 'add', 'origin', remote);
    expect(await changes(p, () => git(dir, 'fetch', '-q', 'origin'))).toBe(false);
    put(dir, 'a.qmd', 'dirty\n');
    git(dir, 'stash', 'push', '-q');
    expect(await changes(p, () => git(dir, 'stash', 'drop', '-q'))).toBe(false);
  });

  it('in a linked worktree it is the worktree\'s own index', async () => {
    const { dir } = await setupIndex();
    const wt = join(tempDir(), 'wt');
    git(dir, 'worktree', 'add', '-q', wt, '-b', 'wt-branch');
    const p = createGitProbe({ cwd: wt });
    await p.ready();
    const own = git(wt, 'rev-parse', '--path-format=absolute', '--git-path', 'index');
    expect(own).toContain('worktrees');
    expect(p.cheapState().index!.size).toBe(statSync(own).size);
    // A change in the main worktree's index does not move this one.
    const before = idxSig(p);
    await sleep(1100);
    put(dir, 'a.qmd', 'dirty\n');
    git(dir, 'restore', 'a.qmd');
    expect(idxSig(p)).toBe(before);
    await sleep(1100);
    put(wt, 'a.qmd', 'dirty\n');
    git(wt, 'restore', 'a.qmd');
    expect(idxSig(p)).not.toBe(before);
  });
});

describe('probe: SQUASH_MSG marker', () => {
  function sideRepo() {
    const dir = initRepo();
    put(dir, 'a.qmd', 'one\n');
    commitAll(dir, 'base');
    git(dir, 'switch', '-q', '-c', 'other');
    put(dir, 'b.qmd', 'b\n');
    commitAll(dir, 'other');
    git(dir, 'switch', '-q', 'main');
    return dir;
  }

  it('git merge --squash leaves SQUASH_MSG, a held state marker until the closing commit', async () => {
    const dir = sideRepo();
    const p = createGitProbe({ cwd: dir });
    await p.ready();
    git(dir, 'merge', '--squash', 'other');
    expect(p.cheapState().markers.map((x) => [x.name, x.kind])).toContainEqual(['SQUASH_MSG', 'state']);
    git(dir, 'commit', '-q', '-m', 'squashed');
    expect(p.cheapState().markers.map((x) => x.name)).not.toContain('SQUASH_MSG');
  });

  it('MERGE_MSG alone (after cherry-pick -n) does not hold the gate (pinning test)', async () => {
    const dir = sideRepo();
    const sha = git(dir, 'rev-parse', 'other');
    const p = createGitProbe({ cwd: dir });
    await p.ready();
    git(dir, 'cherry-pick', '-n', sha);
    expect(existsSync(join(dir, '.git', 'MERGE_MSG'))).toBe(true);
    expect(p.cheapState().markers.map((x) => x.name)).not.toContain('MERGE_MSG');
  });
});

describe('probe: skipWorktree', () => {
  it('reports a file marked by hand and every file a no-cone sparse checkout removes, not an ordinary file', async () => {
    const dir = initRepo();
    put(dir, 'a.qmd', 'a\n');
    put(dir, 'b.qmd', 'b\n');
    put(dir, 'dir/c.qmd', 'c\n');
    put(dir, 'dir/d.qmd', 'd\n');
    commitAll(dir, 'base');
    const p = createGitProbe({ cwd: dir });
    git(dir, 'update-index', '--skip-worktree', 'a.qmd');
    expect([...(await p.skipWorktree(['a.qmd', 'b.qmd', 'dir/c.qmd']))].sort()).toEqual(['a.qmd']);
    git(dir, 'update-index', '--no-skip-worktree', 'a.qmd');
    git(dir, 'sparse-checkout', 'set', '--no-cone', 'dir/');
    expect([...(await p.skipWorktree(['a.qmd', 'b.qmd', 'dir/c.qmd', 'dir/d.qmd']))].sort()).toEqual(['a.qmd', 'b.qmd']);
  });

  // This test took 0.5 s on a Mac and 6.0 s on windows-latest (run 47244354658), with no git call near the probe's 15 s
  // timeout: a 12x gap that is not yet explained, so the limit is NOT raised on a guess. Each step logs its elapsed time
  // (vitest prints it in the CI log even when the test passes) and every git call has a hard stuck limit, so the next Windows
  // run names the slow step, or names a stuck git call. The 60 s ceiling only keeps the test alive long enough to report.
  it('answers an empty set for no paths and handles more than one chunk', { timeout: 60_000 }, async () => {
    const steps: Array<[string, number]> = [];
    let t = performance.now();
    const lap = (label: string) => {
      const now = performance.now();
      steps.push([label, Math.round(now - t)]);
      t = now;
    };
    const dir = initRepo();
    lap('initRepo (git init + 3 config)');
    for (let i = 0; i < 600; i++) put(dir, `f${i}.qmd`, `${i}\n`);
    lap('write 600 files');
    git(dir, 'add', '-A');
    lap('git add -A (600 loose objects)');
    git(dir, 'commit', '-q', '-m', 'base');
    lap('git commit');
    const p = createGitProbe({ cwd: dir });
    expect((await p.skipWorktree([])).size).toBe(0);
    lap('skipWorktree([])');
    git(dir, 'sparse-checkout', 'set', '--no-cone', 'f0.qmd');
    lap('git sparse-checkout set (rewrites 599 files)');
    const all = Array.from({ length: 600 }, (_, i) => `f${i}.qmd`);
    expect((await p.skipWorktree(all)).size).toBe(599);
    lap('skipWorktree(600 paths, 2 chunks)');
    // stderr, not console: a reporter may hide the console output of a passing test.
    process.stderr.write(`[probe 600-file steps, ms] ${steps.map(([k, v]) => `${k}=${v}`).join('; ')}\n`);
    // The cause of a slow `git add` is unconfirmed (a per-object fsync? antivirus?). Time the same add with fsync off, in a second repo, and
    // log the git version and the fsync settings, so the next Windows run says whether fsync is the cost. Measurement only: nothing asserts on it.
    const twin = initRepo();
    for (let i = 0; i < 600; i++) put(twin, `f${i}.qmd`, `${i}\n`);
    const t0 = performance.now();
    git(twin, '-c', 'core.fsync=none', 'add', '-A');
    const noFsync = Math.round(performance.now() - t0);
    const cfg = (k: string) => {
      try {
        return git(twin, 'config', '--show-origin', '--get', k) || '(empty)';
      } catch {
        return '(unset)';
      }
    };
    process.stderr.write(
      `[probe git add timing] ${git(twin, '--version')}; git add -A of 600 files with core.fsync=none: ${noFsync} ms (default settings: ${steps[2]?.[1]} ms); ` +
        `core.fsync=${cfg('core.fsync')}; core.fsyncObjectFiles=${cfg('core.fsyncObjectFiles')}; core.fsyncMethod=${cfg('core.fsyncMethod')}\n`,
    );
  });
});

describe('probe: filterAttributes (participation, R1)', () => {
  it('marks filter, ident, and working-tree-encoding files; not unspecified or unset ones', async () => {
    const dir = initRepo();
    git(dir, 'config', 'filter.fake.clean', 'cat');
    git(dir, 'config', 'filter.fake.smudge', 'cat');
    put(
      dir,
      '.gitattributes',
      ['filtered.qmd filter=fake', 'unset.qmd -filter', 'ident.qmd ident', 'wte.qmd working-tree-encoding=utf-16', 'eol.qmd eol=crlf'].join('\n') + '\n',
    );
    for (const f of ['plain.qmd', 'filtered.qmd', 'unset.qmd', 'ident.qmd', 'eol.qmd']) put(dir, f, 'x\n');
    put(dir, 'wte.qmd', Buffer.from([0xff, 0xfe, 0x78, 0x00, 0x0a, 0x00]));
    const p = createGitProbe({ cwd: dir });
    const marked = await p.filterAttributes(['plain.qmd', 'filtered.qmd', 'unset.qmd', 'ident.qmd', 'wte.qmd', 'eol.qmd']);
    expect([...marked].sort()).toEqual(['filtered.qmd', 'ident.qmd', 'wte.qmd']);
  });

  it('an empty path list returns an empty set and starts no subprocess', async () => {
    const p = createGitProbe({ cwd: tempDir(), gitPath: join(tempDir(), 'no-such-git') });
    expect((await p.filterAttributes([])).size).toBe(0);
  });

  it('reports paths relative to the project directory', async () => {
    const dir = initRepo();
    put(dir, '.gitattributes', '*.qmd ident\n');
    put(dir, 'site/a.qmd', 'x\n');
    put(dir, 'site/b.txt', 'x\n');
    const p = createGitProbe({ cwd: join(dir, 'site') });
    expect([...(await p.filterAttributes(['a.qmd', 'b.txt']))]).toEqual(['a.qmd']);
  });
});

describe('probe: failure modes', () => {
  it('a missing git yields GitUnavailableError', async () => {
    const p = createGitProbe({ cwd: tempDir(), gitPath: join(tempDir(), 'no-such-git') });
    await expect(p.headSha()).rejects.toBeInstanceOf(GitUnavailableError);
  });

  it('a directory that is not a repository yields GitUnavailableError', async () => {
    await expect(createGitProbe({ cwd: tempDir() }).headSha()).rejects.toBeInstanceOf(GitUnavailableError);
  });

  it('a call that exceeds its timeout rejects', async () => {
    const dir = initRepo();
    const p = createGitProbe({ cwd: dir, timeoutMs: 1, gitPath: process.execPath });
    await expect(p.rootCommits()).rejects.toThrow();
  });
});

describe('probe module exports', () => {
  it('no longer exports contentKey (baselineKey replaced it)', async () => {
    expect('contentKey' in (await import('./probe.js'))).toBe(false);
  });
});
