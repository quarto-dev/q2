#!/usr/bin/env node
// Coverage checks for the sharded Firefox harness run (bd-jwxyumy8).
//
// The Firefox harness specs run as `--shard=1/2` and `--shard=2/2` in two
// jobs fed by one build job (.github/workflows/hub-client-e2e.yml). Sharding
// must not lose a test silently, so:
//
//   check-partition  (build job) the shard listings are non-empty, pairwise
//                    disjoint, and together equal the unsharded listing.
//   check-results    (each shard) the tests the shard ran equal its listing,
//                    and every one of them was run or skipped by the runner.
//   check-build      (each shard) the downloaded build is this run's and
//                    this commit's.
//
// Listings come from `playwright test --list --reporter=json`, results from
// a run with the json reporter. A test is identified as
// `file::describe > ... > title::project`.
//
// Tests: node --test scripts/playwright-shards.test.mjs

import { appendFileSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

/**
 * Flatten a Playwright JSON report into one entry per test and project.
 * The top-level suites are files; nested suites are `describe` blocks.
 */
export function flattenReport(report) {
  const out = [];
  const walk = (suite, titles) => {
    for (const spec of suite.specs ?? []) {
      const file = String(spec.file ?? suite.file).replaceAll('\\', '/');
      const path = [...titles, spec.title].join(' > ');
      for (const test of spec.tests ?? []) {
        const project = test.projectName;
        out.push({
          id: `${file}::${path}::${project}`,
          project,
          status: test.status,
          runs: (test.results ?? []).length,
        });
      }
    }
    for (const child of suite.suites ?? []) walk(child, [...titles, child.title]);
  };
  for (const fileSuite of report.suites ?? []) walk(fileSuite, []);
  return out;
}

const shardLabel = (shard) => (shard ? `${shard.current}/${shard.total}` : null);

/**
 * The tests of one listing for `project`, as a Map id -> test. Tests of
 * another project and duplicate ids are reported and left out, so the set
 * comparisons that follow name each problem once.
 */
function projectTests(report, project, where, errors) {
  const tests = new Map();
  for (const t of flattenReport(report)) {
    if (t.project !== project) {
      errors.push(`${where} a ${t.project} test, expected ${project}: ${t.id}`);
    } else if (tests.has(t.id)) {
      errors.push(`${where} a test twice: ${t.id}`);
    } else {
      tests.set(t.id, t);
    }
  }
  return tests;
}

/**
 * Check that the shard listings partition the unsharded listing.
 * `shards[i]` must be the listing made with `--shard=${i + 1}/${shards.length}`.
 */
export function checkPartition({ project, full, shards }) {
  const errors = [];
  const total = shards.length;
  const version = full.config?.version;

  if (full.config?.shard) errors.push(`the unsharded listing was made with --shard=${shardLabel(full.config.shard)}`);
  const all = projectTests(full, project, 'the unsharded listing lists', errors);
  if (all.size === 0) errors.push('the unsharded listing lists no tests');

  const owner = new Map(); // id -> shard label
  const counts = [];
  shards.forEach((listing, i) => {
    const label = `${i + 1}/${total}`;
    const made = listing.config?.shard;
    if (shardLabel(made) !== label) {
      errors.push(`shard listing ${i + 1} was made with ${made ? `--shard=${shardLabel(made)}` : 'no --shard'}, expected --shard=${label}`);
    }
    if (listing.config?.version !== version) {
      errors.push(`shard ${label} was listed with Playwright ${listing.config?.version}, the unsharded list with ${version}`);
    }
    const tests = projectTests(listing, project, `shard ${label} lists`, errors);
    counts.push(tests.size);
    if (tests.size === 0) errors.push(`shard ${label} lists no tests`);
    for (const id of tests.keys()) {
      if (owner.has(id)) errors.push(`in shards ${owner.get(id)} and ${label}: ${id}`);
      else owner.set(id, label);
      if (!all.has(id)) errors.push(`in shard ${label} but not in the unsharded listing: ${id}`);
    }
  });
  for (const id of all.keys()) {
    if (!owner.has(id)) errors.push(`missing from every shard: ${id}`);
  }
  return { errors, counts: { full: all.size, shards: counts } };
}

/** Check that a shard's results cover exactly its listing, every test run or skipped by the runner. */
export function checkResults({ project, listing, results }) {
  const errors = [];
  const listed = projectTests(listing, project, 'the listing has', errors);
  const executed = projectTests(results, project, 'the results contain', errors);
  const counts = { listed: listed.size, executed: executed.size, expected: 0, flaky: 0, unexpected: 0, skipped: 0 };

  if (executed.size === 0) errors.push('the results contain no tests');
  const ranShard = shardLabel(results.config?.shard);
  const listedShard = shardLabel(listing.config?.shard);
  if (ranShard !== listedShard) {
    errors.push(`the results were run with --shard=${ranShard ?? '(none)'}, the listing with --shard=${listedShard ?? '(none)'}`);
  }
  if (results.config?.version !== listing.config?.version) {
    errors.push(`the results were run with Playwright ${results.config?.version}, the listing with ${listing.config?.version}`);
  }
  for (const e of results.errors ?? []) {
    const message = String(e.message ?? e).replace(/\u001b\[[0-9;]*m/g, '').split('\n')[0];
    errors.push(`the run reported an error outside any test: ${message}`);
  }
  for (const id of listed.keys()) {
    if (!executed.has(id)) errors.push(`listed but not in the results: ${id}`);
  }
  for (const [id, t] of executed) {
    if (!listed.has(id)) errors.push(`in the results but not listed: ${id}`);
    // An interrupted run still reports every test; the unreached ones have no result.
    else if (t.runs === 0) errors.push(`listed but never run: ${id}`);
    if (t.status in counts) counts[t.status] += 1;
  }
  return { errors, counts };
}

/** Check that a build-info.json was written by this run, for this commit and Playwright version. */
export function checkBuildInfo(info, { sha, runId, playwright }) {
  const errors = [];
  if (info.sha !== sha) errors.push(`the build is for commit ${info.sha ?? '(none)'}, this job checked out ${sha}`);
  if (runId !== undefined && String(info.runId) !== String(runId)) {
    errors.push(`the build is from run ${info.runId ?? '(none)'}, this is run ${runId}`);
  }
  if (playwright !== undefined && info.playwright !== playwright) {
    errors.push(`the build listed with Playwright ${info.playwright ?? '(none)'}, this job has ${playwright}`);
  }
  return { errors };
}

// ---------------------------------------------------------------------------
// CLI

const USAGE = `usage:
  playwright-shards.mjs check-partition --project <name> --full <full.json> <shard-1.json> ... <shard-n.json>
  playwright-shards.mjs check-results --project <name> <shard-listing.json> <results.json>
  playwright-shards.mjs check-build <build-info.json> --sha <sha> [--run-id <id>] [--playwright <version>]`;

class UsageError extends Error {}

function parseArgs(argv, flags) {
  const opts = {};
  const positional = [];
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith('--')) {
      const name = a.slice(2);
      if (!flags.includes(name) || i + 1 >= argv.length) throw new UsageError(`bad option ${a}`);
      opts[name] = argv[++i];
    } else {
      positional.push(a);
    }
  }
  return { opts, positional };
}

function readJson(file) {
  try {
    return JSON.parse(readFileSync(file, 'utf8'));
  } catch (e) {
    throw new Error(`cannot read ${file}: ${e.message}`);
  }
}

function summary(line) {
  console.log(line);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${line}\n`);
}

function finish(errors, okLine) {
  if (errors.length > 0) {
    for (const e of errors) console.error(`::error::${e}`);
    summary(`Coverage check failed (${errors.length} problem${errors.length === 1 ? '' : 's'}); see the step log.`);
    return 1;
  }
  summary(okLine);
  return 0;
}

export function main(argv) {
  const [command, ...rest] = argv;
  if (command === 'check-partition') {
    const { opts, positional } = parseArgs(rest, ['project', 'full']);
    if (!opts.project || !opts.full || positional.length === 0) throw new UsageError('check-partition needs --project, --full and shard listings');
    const { errors, counts } = checkPartition({ project: opts.project, full: readJson(opts.full), shards: positional.map(readJson) });
    return finish(errors, `Partition OK (${opts.project}): ${counts.full} tests, shards ${counts.shards.join(' + ')}, no overlap.`);
  }
  if (command === 'check-results') {
    const { opts, positional } = parseArgs(rest, ['project']);
    if (!opts.project || positional.length !== 2) throw new UsageError('check-results needs --project, a listing and a results file');
    const [listing, results] = positional.map(readJson);
    const { errors, counts: c } = checkResults({ project: opts.project, listing, results });
    return finish(
      errors,
      `Executed equals listed (${opts.project}, shard ${shardLabel(listing.config?.shard) ?? '(none)'}): ${c.executed} of ${c.listed} tests; ` +
        `${c.expected} passed, ${c.flaky} flaky, ${c.unexpected} failed, ${c.skipped} skipped.`,
    );
  }
  if (command === 'check-build') {
    const { opts, positional } = parseArgs(rest, ['sha', 'run-id', 'playwright']);
    if (!opts.sha || positional.length !== 1) throw new UsageError('check-build needs a build-info file and --sha');
    const info = readJson(positional[0]);
    const { errors } = checkBuildInfo(info, { sha: opts.sha, runId: opts['run-id'], playwright: opts.playwright });
    return finish(errors, `Build is this run's (${info.runId}) for ${info.sha}, Playwright ${info.playwright}, WASM key ${info.wasmKey}.`);
  }
  throw new UsageError(`unknown command ${command ?? '(none)'}`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (e) {
    if (e instanceof UsageError) {
      console.error(`${e.message}\n${USAGE}`);
      process.exitCode = 2;
    } else {
      console.error(`::error::${e.message}`);
      process.exitCode = 1;
    }
  }
}
