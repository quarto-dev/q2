// node --test scripts/playwright-shards.test.mjs
//
// Coverage checks for the sharded Firefox harness run (bd-jwxyumy8): the
// partition check (build job) and the executed-equals-listed check (each
// shard). The report builders below mirror Playwright's JSON reporter
// output, as captured from `--list --reporter=json` and from real runs with
// Playwright 1.66: a file suite per spec file, nested suites per describe,
// one test per project under each spec, and `results: []` for a test the
// runner never reached (`--list`, or an interrupted run).

import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { checkBuildInfo, checkPartition, checkResults, flattenReport } from './playwright-shards.mjs';

const here = dirname(fileURLToPath(import.meta.url));

// A test is `file::describe > ... > title`, plus optional fields.
function report(tests, { shard = null, version = '1.66.0', project = 'firefox', errors = [] } = {}) {
  const files = new Map();
  for (const t of tests) {
    const spec = typeof t === 'string' ? { id: t } : t;
    const [file, path] = spec.id.split('::');
    const titles = path.split(' > ');
    const title = titles.pop();
    if (!files.has(file)) files.set(file, { title: file, file, line: 0, column: 0, specs: [], suites: [] });
    let suite = files.get(file);
    for (const d of titles) {
      let next = suite.suites.find((s) => s.title === d);
      if (!next) {
        next = { title: d, file, line: 1, column: 1, specs: [], suites: [] };
        suite.suites.push(next);
      }
      suite = next;
    }
    const results = (spec.results ?? []).map((status) => ({ status, retry: 0, errors: [] }));
    suite.specs.push({
      title,
      ok: true,
      tags: [],
      file,
      line: 1,
      column: 1,
      tests: [
        {
          projectId: spec.project ?? project,
          projectName: spec.project ?? project,
          status: spec.status ?? 'skipped',
          expectedStatus: 'passed',
          annotations: [],
          results,
        },
      ],
    });
  }
  return {
    config: { version, shard, projects: [{ name: 'chromium' }, { name: 'firefox' }, { name: 'webkit' }] },
    suites: [...files.values()],
    errors,
    stats: {},
  };
}

// What a finished run reports for each listed test.
const ran = (ids, status = 'expected') => ids.map((id) => ({ id, status, results: [status === 'skipped' ? 'skipped' : 'passed'] }));

const A = 'a.harness.spec.ts::first';
const B = 'a.harness.spec.ts::group > inner > second';
const C = 'b.harness.spec.ts::third';
const D = 'c.harness.spec.ts::fourth';
const id = (t) => `${t}::firefox`;
const shard = (current, total = 2) => ({ current, total });

describe('flattenReport', () => {
  it('names a test file::describe > ... > title::project', () => {
    const tests = flattenReport(report([A, B]));
    assert.deepEqual(
      tests.map((t) => t.id),
      ['a.harness.spec.ts::first::firefox', 'a.harness.spec.ts::group > inner > second::firefox'],
    );
  });

  it('normalizes Windows separators in the file path', () => {
    const r = report(['sub\\a.harness.spec.ts::first']);
    assert.deepEqual(flattenReport(r).map((t) => t.id), ['sub/a.harness.spec.ts::first::firefox']);
  });

  it('keeps the project, status and number of results of each test', () => {
    const [t] = flattenReport(report([{ id: A, status: 'flaky', results: ['failed', 'passed'] }]));
    assert.equal(t.project, 'firefox');
    assert.equal(t.status, 'flaky');
    assert.equal(t.runs, 2);
  });
});

describe('checkPartition', () => {
  const full = report([A, B, C, D]);

  it('passes when the shards are disjoint and their union is the full list', () => {
    const r = checkPartition({
      project: 'firefox',
      full,
      shards: [report([A, B], { shard: shard(1) }), report([C, D], { shard: shard(2) })],
    });
    assert.deepEqual(r.errors, []);
    assert.deepEqual(r.counts, { full: 4, shards: [2, 2] });
  });

  it('fails and names a test missing from every shard', () => {
    const r = checkPartition({
      project: 'firefox',
      full,
      shards: [report([A, B], { shard: shard(1) }), report([C], { shard: shard(2) })],
    });
    assert.deepEqual(r.errors, [`missing from every shard: ${id(D)}`]);
  });

  it('fails and names a test in two shards', () => {
    const r = checkPartition({
      project: 'firefox',
      full,
      shards: [report([A, B, C], { shard: shard(1) }), report([C, D], { shard: shard(2) })],
    });
    assert.deepEqual(r.errors, [`in shards 1/2 and 2/2: ${id(C)}`]);
  });

  it('fails on an empty shard', () => {
    const r = checkPartition({
      project: 'firefox',
      full,
      shards: [report([A, B, C, D], { shard: shard(1) }), report([], { shard: shard(2) })],
    });
    assert.deepEqual(r.errors, ['shard 2/2 lists no tests']);
  });

  it('fails on a test of another project', () => {
    const r = checkPartition({
      project: 'firefox',
      full,
      shards: [
        report([A, B], { shard: shard(1) }),
        report([C, { id: D, project: 'chromium' }], { shard: shard(2) }),
      ],
    });
    assert.deepEqual(r.errors, [
      `shard 2/2 lists a chromium test, expected firefox: ${D}::chromium`,
      `missing from every shard: ${id(D)}`,
    ]);
  });

  it('fails when a listing was made with another shard count', () => {
    const r = checkPartition({
      project: 'firefox',
      full,
      shards: [report([A, B], { shard: shard(1, 3) }), report([C, D], { shard: shard(2) })],
    });
    assert.deepEqual(r.errors, ['shard listing 1 was made with --shard=1/3, expected --shard=1/2']);
  });

  it('fails when the unsharded listing is sharded or empty', () => {
    assert.deepEqual(
      checkPartition({ project: 'firefox', full: report([A], { shard: shard(1) }), shards: [report([A], { shard: shard(1, 1) })] })
        .errors,
      ['the unsharded listing was made with --shard=1/2'],
    );
    assert.deepEqual(
      checkPartition({ project: 'firefox', full: report([]), shards: [report([], { shard: shard(1, 1) })] }).errors,
      ['the unsharded listing lists no tests', 'shard 1/1 lists no tests'],
    );
  });

  it('fails when the listings come from different Playwright versions', () => {
    const r = checkPartition({
      project: 'firefox',
      full,
      shards: [report([A, B], { shard: shard(1) }), report([C, D], { shard: shard(2), version: '1.65.0' })],
    });
    assert.deepEqual(r.errors, ['shard 2/2 was listed with Playwright 1.65.0, the unsharded list with 1.66.0']);
  });
});

describe('checkResults', () => {
  const listing = report([A, B, C], { shard: shard(1) });

  it('passes when every listed test ran or was skipped by the runner', () => {
    const results = report(
      [
        ...ran([A]),
        { id: B, status: 'flaky', results: ['failed', 'passed'] },
        ...ran([C], 'skipped'),
      ],
      { shard: shard(1) },
    );
    const r = checkResults({ project: 'firefox', listing, results });
    assert.deepEqual(r.errors, []);
    assert.deepEqual(r.counts, { listed: 3, executed: 3, expected: 1, flaky: 1, unexpected: 0, skipped: 1 });
  });

  it('fails and names a listed test missing from the results', () => {
    const r = checkResults({ project: 'firefox', listing, results: report(ran([A, B]), { shard: shard(1) }) });
    assert.deepEqual(r.errors, [`listed but not in the results: ${id(C)}`]);
  });

  it('fails and names a test that ran but was not listed', () => {
    const r = checkResults({ project: 'firefox', listing, results: report(ran([A, B, C, D]), { shard: shard(1) }) });
    assert.deepEqual(r.errors, [`in the results but not listed: ${id(D)}`]);
  });

  it('fails on a listed test the run never reached', () => {
    // An interrupted run (webServer abort, --max-failures, global timeout)
    // still reports every test, but with no results.
    const results = report([...ran([A, B]), { id: C, status: 'skipped', results: [] }], { shard: shard(1) });
    const r = checkResults({ project: 'firefox', listing, results });
    assert.deepEqual(r.errors, [`listed but never run: ${id(C)}`]);
  });

  it('fails when the run reports no tests, whatever Playwright exited with', () => {
    const r = checkResults({ project: 'firefox', listing, results: report([], { shard: shard(1) }) });
    assert.equal(r.errors[0], 'the results contain no tests');
    assert.equal(r.counts.executed, 0);
  });

  it('fails on a result of another project', () => {
    const results = report([...ran([A, B]), { id: C, project: 'chromium', status: 'expected', results: ['passed'] }], {
      shard: shard(1),
    });
    const r = checkResults({ project: 'firefox', listing, results });
    assert.deepEqual(r.errors, [
      `the results contain a chromium test, expected firefox: ${C}::chromium`,
      `listed but not in the results: ${id(C)}`,
    ]);
  });

  it('fails when the run used another shard or Playwright version than the listing', () => {
    const r = checkResults({ project: 'firefox', listing, results: report(ran([A, B, C]), { shard: shard(2), version: '1.65.0' }) });
    assert.deepEqual(r.errors, [
      'the results were run with --shard=2/2, the listing with --shard=1/2',
      'the results were run with Playwright 1.65.0, the listing with 1.66.0',
    ]);
  });

  it('fails on errors outside any test', () => {
    const results = report(ran([A, B, C]), { shard: shard(1), errors: [{ message: 'Error: Process from config.webServer exited early.' }] });
    const r = checkResults({ project: 'firefox', listing, results });
    assert.deepEqual(r.errors, ['the run reported an error outside any test: Error: Process from config.webServer exited early.']);
  });

  it('strips terminal colors from those errors', () => {
    const message = '\u001b[31mTesting stopped early after 1 maximum allowed failures.\u001b[39m';
    const results = report(ran([A, B, C]), { shard: shard(1), errors: [{ message }] });
    const r = checkResults({ project: 'firefox', listing, results });
    assert.deepEqual(r.errors, ['the run reported an error outside any test: Testing stopped early after 1 maximum allowed failures.']);
  });
});

describe('checkBuildInfo', () => {
  const info = { sha: 'abc123', runId: '42', playwright: '1.66.0', wasmKey: 'hub-client-wasm-v2-x' };

  it('passes for this run and commit', () => {
    assert.deepEqual(checkBuildInfo(info, { sha: 'abc123', runId: '42', playwright: '1.66.0' }).errors, []);
  });

  it('fails on another commit, run or Playwright version', () => {
    assert.deepEqual(checkBuildInfo(info, { sha: 'def456', runId: '43', playwright: '1.65.0' }).errors, [
      'the build is for commit abc123, this job checked out def456',
      'the build is from run 42, this is run 43',
      'the build listed with Playwright 1.66.0, this job has 1.65.0',
    ]);
  });

  it('fails on a build-info without a commit', () => {
    assert.deepEqual(checkBuildInfo({}, { sha: 'abc123' }).errors, ['the build is for commit (none), this job checked out abc123']);
  });
});

describe('CLI', () => {
  const cli = join(here, 'playwright-shards.mjs');
  const run = (args) => spawnSync(process.execPath, [cli, ...args], { encoding: 'utf8', env: { ...process.env, GITHUB_STEP_SUMMARY: '' } });
  const withFiles = (files, fn) => {
    const dir = mkdtempSync(join(tmpdir(), 'playwright-shards-'));
    try {
      for (const [name, body] of Object.entries(files)) writeFileSync(join(dir, name), JSON.stringify(body));
      return fn((name) => join(dir, name));
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  };

  it('check-partition exits 0 on a good partition and 1 on a bad one', () => {
    withFiles(
      {
        'full.json': report([A, B, C]),
        'shard-1.json': report([A, B], { shard: shard(1) }),
        'shard-2.json': report([C], { shard: shard(2) }),
        'short-2.json': report([B], { shard: shard(2) }),
      },
      (p) => {
        const good = run(['check-partition', '--project', 'firefox', '--full', p('full.json'), p('shard-1.json'), p('shard-2.json')]);
        assert.equal(good.status, 0, good.stderr);
        assert.match(good.stdout, /3 tests, shards 2 \+ 1/);
        const bad = run(['check-partition', '--project', 'firefox', '--full', p('full.json'), p('shard-1.json'), p('short-2.json')]);
        assert.equal(bad.status, 1);
        assert.match(bad.stderr, new RegExp(`missing from every shard: ${id(C)}`));
      },
    );
  });

  it('check-results exits 1 when the results file is missing', () => {
    withFiles({ 'shard-1.json': report([A], { shard: shard(1, 1) }) }, (p) => {
      const r = run(['check-results', '--project', 'firefox', p('shard-1.json'), p('absent.json')]);
      assert.equal(r.status, 1);
      assert.match(r.stderr, /absent\.json/);
    });
  });

  it('check-build exits 1 on a build for another commit', () => {
    withFiles({ 'build-info.json': { sha: 'abc123', runId: '42', playwright: '1.66.0' } }, (p) => {
      const good = run(['check-build', p('build-info.json'), '--sha', 'abc123', '--run-id', '42', '--playwright', '1.66.0']);
      assert.equal(good.status, 0, good.stderr);
      const bad = run(['check-build', p('build-info.json'), '--sha', 'def456', '--run-id', '42', '--playwright', '1.66.0']);
      assert.equal(bad.status, 1);
      assert.match(bad.stderr, /commit abc123, this job checked out def456/);
    });
  });

  it('rejects an unknown command', () => {
    const r = run(['frobnicate']);
    assert.equal(r.status, 2);
    assert.match(r.stderr, /usage/i);
  });
});
