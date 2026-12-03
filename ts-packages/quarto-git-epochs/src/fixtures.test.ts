/**
 * Validates every shared fixture against the row schemas in
 * claude-notes/designs/git-epoch-registry-contract.md (section "Row schemas").
 * The Rust crate (GE-2) and this package (GE-5) read the same files.
 */
import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import * as A from '@automerge/automerge';
import { describe, expect, it } from 'vitest';

const FIXTURES = join(dirname(fileURLToPath(import.meta.url)), '..', 'fixtures');
const readJson = (rel: string): any => JSON.parse(readFileSync(join(FIXTURES, rel), 'utf8'));

// The contract's vocabulary tables, copied here as the checked source.
const EVENTS = [
  'flipped',
  'switched',
  'detached',
  'reattached',
  'held',
  'reset',
  'retired',
  'moved-forward',
  'joined',
  'seeded',
  'discarded',
];
const ACTIONS = ['ordinary-sync', 'relabel', 'arrive', 'detach-notice', 'create-flip-seeded', 'detach-ask'];
/** Scenario step kinds that only the extension (clone peer) can run (decision BT). */
export const EXTENSION_ONLY_STEPS = [
  'restart',
  'kill',
  'bufferOpen',
  'bufferType',
  'bufferSave',
  'bufferClose',
  'bufferRevert',
  'bufferOverwrite',
];
const STEP_KINDS = [
  'git',
  'write',
  'remove',
  'writeBinary',
  'docEdit',
  'sync',
  'peerRegister',
  'peerRelabel',
  'fsEvent',
  ...EXTENSION_ONLY_STEPS,
];
const SWAP_EVENTS = ['pending', 'done', 'unavailable'];

function expectUniqueIds(rows: any[]) {
  const ids = rows.map((r) => r.id);
  for (const id of ids) expect(typeof id, 'row without a string id').toBe('string');
  expect(new Set(ids).size, 'duplicate ids').toBe(ids.length);
}

describe('decision tables', () => {
  it('classify rows have the contract fields', () => {
    const rows = readJson('decision-tables/classify.json');
    expect(rows.length).toBeGreaterThan(0);
    expectUniqueIds(rows);
    for (const r of rows) {
      expect(['hub', 'extension'], r.id).toContain(r.peer);
      expect(r.reflog === null || Array.isArray(r.reflog), r.id).toBe(true);
      expect(Array.isArray(r.changed), r.id).toBe(true);
      expect(['commit', 'checkout'], r.id).toContain(r.expected);
    }
  });

  it('arrival rows have a peer, a policy for the hub, and an expected step', () => {
    const rows = readJson('decision-tables/arrival.json');
    expect(rows.length).toBeGreaterThan(0);
    expectUniqueIds(rows);
    for (const r of rows) {
      expect(['hub', 'extension'], r.id).toContain(r.peer);
      if (r.peer === 'hub') expect(['ReadOnly', 'WriteBack'], r.id).toContain(r.policy);
      expect(['text', 'binary'], r.id).toContain(r.kind);
      expect(['none', 'canonical', 'other'], r.id).toContain(r.attached);
      expect(['1', '2a', '2b', '3', '4', '5'], r.id).toContain(r.expected?.step);
      expect(typeof r.expected?.action, r.id).toBe('string');
    }
  });

  it('startup rows cover the three cases', () => {
    const rows = readJson('decision-tables/startup.json');
    expectUniqueIds(rows);
    expect(new Set(rows.map((r: any) => r.expected))).toEqual(
      new Set(['reconcile', 'arrive-differing', 'arrive-all']),
    );
  });

  it('registry rows have an op and an expected value', () => {
    const rows = readJson('decision-tables/registry.json');
    expect(rows.length).toBeGreaterThan(0);
    expectUniqueIds(rows);
    for (const r of rows) {
      expect(typeof r.op, r.id).toBe('string');
      expect(Array.isArray(r.entries), r.id).toBe(true);
      expect(r.expected, r.id).toBeDefined();
    }
  });
});

const NEW_EVENTS = EVENTS;
const bool = (x: any) => typeof x === 'boolean';

describe('decide.json', () => {
  const rows: any[] = readJson('decision-tables/decide.json');
  it('rows have the schema', () => {
    expect(rows.length).toBeGreaterThan(0);
    expectUniqueIds(rows);
    for (const r of rows) {
      expect(['hub', 'extension'], r.id).toContain(r.peer);
      expect(['owner', 'clone'], r.id).toContain(r.role);
      if (r.peer === 'hub') {
        expect(r.role, r.id).toBe('owner');
        expect(r.stayDetached ?? false, `${r.id}: the hub has no detached state`).toBe(false);
      }
      if (r.policy !== undefined) expect(['WriteBack', 'ReadOnly'], r.id).toContain(r.policy);
      if (r.policy !== undefined) expect(r.peer, r.id).toBe('hub');
      if (r.jj !== undefined) expect(bool(r.jj), r.id).toBe(true);
      for (const k of ['blobChanged', 'plainCommits', 'diskEqSynced', 'diskEqBlob']) expect(bool(r[k]), `${r.id}.${k}`).toBe(true);
      if (r.stayDetached !== undefined) expect(bool(r.stayDetached), r.id).toBe(true);
      const e = r.expected;
      expect(['1', '2', '3', '4', '5', '6', '-'], r.id).toContain(e.row);
      if (e.row === '-') {
        expect(e.action, r.id).toBeUndefined();
        expect(e.event, r.id).toBeUndefined();
      } else {
        expect(ACTIONS, r.id).toContain(e.action);
        if (e.event !== undefined) expect(NEW_EVENTS, r.id).toContain(e.event);
      }
      if (e.row === '4') expect(e.arriveIfCanonicalElsewhere, r.id).toBe(r.diskEqBlob);
      else expect(e.arriveIfCanonicalElsewhere, r.id).toBeUndefined();
    }
  });

  it('every row evaluates to its expected row under the contract table', () => {
    for (const r of rows) {
      const detached = r.stayDetached ?? false;
      let row: string;
      const candidate = !detached && (r.blobChanged || !r.diskEqSynced);
      if (!candidate) row = '-';
      else if (!r.blobChanged) row = r.diskEqBlob ? '2' : '1';
      else if (r.plainCommits) row = '3';
      else if (r.diskEqSynced) row = '4';
      else row = r.diskEqBlob ? '5' : '6';
      // Under colocated jj, arrival is unsupported: row 5 takes the row 6 action (the row label stays 5).
      expect(r.expected.row, r.id).toBe(row);
    }
  });

  it('covers every peer and role at every row, plus the pinned cases', () => {
    const key = (r: any) => `${r.peer}/${r.role}/${r.expected.row}`;
    const seen = new Set(rows.map(key));
    for (const peer of ['hub/owner', 'extension/owner', 'extension/clone']) {
      for (const row of ['1', '2', '3', '4', '5', '6']) expect(seen.has(`${peer}/${row}`), `${peer}/${row}`).toBe(true);
    }
    const ids = rows.map((r) => r.id).join(' ');
    for (const needle of [
      'git-restore', 'checkout-dash-dash', 'checkout-rev-file', 'stash-pop', 'merge-squash-commit', 'cherry-pick-n-commit',
      'reset-soft', 'reset-mixed', 'ordinary-commit', 'jj', 'readonly', 'stay-detached', 'detached-blob-changed', 'detached-second-decision',
    ]) expect(ids, needle).toContain(needle);
    // An ordinary commit: all three true gives row 3, not row 5.
    const oc = rows.filter((r) => r.id.includes('ordinary-commit'));
    expect(oc.length).toBeGreaterThan(0);
    for (const r of oc) {
      expect([r.blobChanged, r.plainCommits, r.diskEqBlob]).toEqual([true, true, true]);
      expect(r.expected.row).toBe('3');
    }
    for (const who of ['hub-owner', 'ext-owner', 'ext-clone']) {
      expect(rows.some((r) => r.id.startsWith(who) && r.id.includes('git-restore') && r.expected.row === '2'), who).toBe(true);
    }
  });

  it('actions and events follow the Decide rows table', () => {
    for (const r of rows) {
      const { row, action, event } = r.expected;
      const jj = r.jj === true;
      const readonlyRow6 = row === '6' || (jj && row === '5');
      if (row === '-') continue;
      if (row === '1') expect([action, event], r.id).toEqual(['ordinary-sync', undefined]);
      if (row === '2') {
        if (r.role === 'clone') expect([action, event], r.id).toEqual(['detach-notice', 'detached']);
        else expect([action, event], r.id).toEqual(['ordinary-sync', 'discarded']);
      }
      if (row === '3' || row === '4') expect([action, event], r.id).toEqual(['relabel', 'moved-forward']);
      if (row === '5' && !jj) expect([action, event], r.id).toEqual(['arrive', undefined]);
      if (readonlyRow6) {
        if (r.role === 'clone') expect([action, event], r.id).toEqual(['detach-ask', 'detached']);
        else expect([action, event], r.id).toEqual(['create-flip-seeded', 'seeded']);
      }
    }
  });

  it('stayDetached rows pin decision BN', () => {
    const sd = rows.filter((r) => r.stayDetached === true);
    expect(sd.length).toBeGreaterThanOrEqual(2);
    for (const r of sd) {
      expect(r.peer, r.id).toBe('extension');
      expect(r.blobChanged, r.id).toBe(false);
      expect(r.expected.row, r.id).toBe('-');
    }
    const changed = rows.find((r) => r.id.includes('detached-blob-changed'));
    expect([changed.stayDetached ?? false, changed.diskEqSynced, changed.plainCommits]).toEqual([false, false, false]);
    expect(['5', '6']).toContain(changed.expected.row);
  });
});

describe('startup-decide.json', () => {
  const rows: any[] = readJson('decision-tables/startup-decide.json');
  it('rows have the schema', () => {
    expectUniqueIds(rows);
    for (const r of rows) {
      expect(typeof r.head, r.id).toBe('string');
      expect(r.record === null || r.record === 'v1' || typeof r.record === 'object', r.id).toBe(true);
      if (r.record && r.record !== 'v1') {
        expect(typeof r.record.head, r.id).toBe('string');
        for (const [p, e] of Object.entries<any>(r.record.files)) {
          expect(['attached', 'detached', 'removed'], `${r.id}:${p}`).toContain(e.state);
          if (e.doc === null) expect(e.state, `${r.id}:${p}: a null doc needs a detached entry`).toBe('detached');
          else expect(typeof e.doc, `${r.id}:${p}`).toBe('string');
          expect(e.baseline === null || (typeof e.baseline.key === 'string' && bool(e.baseline.headsKnown)), r.id).toBe(true);
        }
      }
      expect(Object.keys(r.expected).sort(), r.id).toEqual(Object.keys(r.blobs).sort());
      for (const x of Object.values<any>(r.expected)) {
        expect(bool(x.blobChanged) && bool(x.stayDetached), r.id).toBe(true);
        expect(['use', 'none'], r.id).toContain(x.baseline);
      }
    }
  });

  it('expected values follow the contract rules', () => {
    for (const r of rows) {
      const rec = r.record && r.record !== 'v1' ? r.record : null;
      for (const [p, blob] of Object.entries<string>(r.blobs)) {
        const e = rec?.files?.[p];
        const want = r.expected[p];
        expect(want.blobChanged, `${r.id}:${p}`).toBe(!e || e.blob !== blob);
        expect(want.stayDetached, `${r.id}:${p}`).toBe(!!e && e.state === 'detached' && e.blob === blob);
        const use = !!e && e.baseline !== null && e.baseline.headsKnown && e.doc !== null;
        expect(want.baseline, `${r.id}:${p}`).toBe(use ? 'use' : 'none');
      }
    }
  });

  it('covers the named situations', () => {
    const ids = new Set(rows.map((r) => r.id));
    for (const id of [
      'head-unchanged', 'head-changed-one-file', 'no-record', 'heads-unknown', 'file-with-no-entry', 'entry-baseline-null',
      'detached-blob-unchanged', 'detached-blob-changed', 'detached-null-doc-blob-unchanged', 'detached-null-doc-blob-changed',
      'removed-entry', 'record-v1',
    ]) expect(ids.has(id), id).toBe(true);
  });
});

describe('baseline.json', () => {
  it('rows have the schema', () => {
    const rows: any[] = readJson('decision-tables/baseline.json');
    expectUniqueIds(rows);
    for (const r of rows) {
      expect(['text', 'binary'], r.id).toContain(r.kind);
      expect(typeof r.disk, r.id).toBe('string');
      expect(r.checkpointHash, r.id).toMatch(/^sha256:[0-9a-f]{64}$/);
      expect(bool(r.expected.diskEqSynced), r.id).toBe(true);
      if (r.kind === 'binary') expect(r.disk, r.id).toMatch(/^([0-9a-f]{2})*$/);
    }
    const ids = rows.map((r) => r.id).join(' ');
    for (const n of ['same-text', 'lf-checkpoint-crlf-disk', 'crlf-checkpoint-lf-disk', 'edited', 'binary']) expect(ids).toContain(n);
  });
  it('checkpoint hashes are sha256 of the checkpoint bytes and expectations follow the line-ending rule', () => {
    const rows: any[] = readJson('decision-tables/baseline.json');
    const fold = (t: string) => t.replace(/\r\n?/g, '\n');
    for (const r of rows) {
      if (r.kind === 'text') {
        const cp = r.checkpointText;
        expect(typeof cp, r.id).toBe('string');
        expect(r.checkpointHash, r.id).toBe(`sha256:${createHash('sha256').update(Buffer.from(cp, 'utf8')).digest('hex')}`);
        expect(r.expected.diskEqSynced, r.id).toBe(fold(r.disk) === fold(cp));
      } else {
        expect(r.expected.diskEqSynced, r.id).toBe(r.checkpointHash === `sha256:${createHash('sha256').update(Buffer.from(r.disk, 'hex')).digest('hex')}`);
      }
    }
  });
});

describe('baseline-key.json', () => {
  it('rows have the schema and equal texts have equal keys', () => {
    const rows: any[] = readJson('decision-tables/baseline-key.json');
    expectUniqueIds(rows);
    for (const r of rows) {
      expect(['text', 'binary'], r.id).toContain(r.kind);
      if (r.kind === 'text') expect(typeof r.text, r.id).toBe('string');
      else expect(r.hex, r.id).toMatch(/^([0-9a-f]{2})*$/);
      expect(r.expected, r.id).toMatch(/^sha256:[0-9a-f]{64}$/);
    }
    const byId = Object.fromEntries(rows.map((r) => [r.id, r]));
    for (const id of ['same-text', 'same-text-crlf', 'same-text-lone-cr', 'edited', 'text-with-nul', 'binary']) expect(byId[id], id).toBeDefined();
    expect(byId['same-text-crlf'].expected).toBe(byId['same-text'].expected);
    expect(byId['same-text-lone-cr'].expected).toBe(byId['same-text'].expected);
    expect(byId['edited'].expected).not.toBe(byId['same-text'].expected);
    expect(byId['text-with-nul'].kind).toBe('text');
    // Text keys hash the line-ending-folded UTF-8; binary keys hash the bytes.
    for (const r of rows) {
      const bytes = r.kind === 'text' ? Buffer.from(r.text.replace(/\r\n?/g, '\n'), 'utf8') : Buffer.from(r.hex, 'hex');
      expect(r.expected, r.id).toBe(`sha256:${createHash('sha256').update(bytes).digest('hex')}`);
    }
  });
});

describe('arrival-cases.json', () => {
  const rows: any[] = readJson('decision-tables/arrival-cases.json');
  it('rows have the contract schema', () => {
    expectUniqueIds(rows);
    for (const r of rows) {
      expect(['hub', 'extension'], r.id).toContain(r.peer);
      expect(['owner', 'clone'], r.id).toContain(r.role);
      if (r.policy !== undefined) expect(['ReadOnly', 'WriteBack'], r.id).toContain(r.policy);
      expect(['text', 'binary'], r.id).toContain(r.kind);
      expect(typeof r.disk, r.id).toBe('string');
      expect(['none', 'canonical', 'other'], r.id).toContain(r.attached);
      for (const gone of ['blob', 'retiredByOther', 'jj', 'step']) expect(r[gone], `${r.id}.${gone}`).toBeUndefined();
      expect(['create', 'attach', 'join'], r.id).toContain(r.expected.case);
      expect(typeof r.expected.action, r.id).toBe('string');
      if (r.expected.event !== undefined) expect(NEW_EVENTS, r.id).toContain(r.expected.event);
      if (r.expected.case !== 'create') expect(typeof r.doc, r.id).toBe('string');
    }
  });
  it('has no step 2a, 2b, or dirty-file rows', () => {
    expect(rows.some((r) => /step2|step5|jj/.test(r.id))).toBe(false);
    const ids = rows.map((r) => r.id).join(' ');
    for (const n of ['create', 'attach', 'join', 'unavailable', 'fork', 'case-collision', 'readonly']) expect(ids).toContain(n);
  });
});

describe('registry-attach.json', () => {
  const rows: any[] = readJson('decision-tables/registry-attach.json');
  it('rows have an op, args, and an expected value', () => {
    expectUniqueIds(rows);
    for (const r of rows) {
      expect(['repair', 'needsReevaluation', 'relabel'], r.id).toContain(r.op);
      expect(Array.isArray(r.entries), r.id).toBe(true);
      expect(r.retired, r.id).toBeUndefined();
      expect(r.expected, r.id).toBeDefined();
      if (r.op === 'repair') for (const k of ['path', 'attachBlob', 'currentBlob', 'doc', 'generation']) expect(k in r.args, `${r.id}.${k}`).toBe(true);
      if (r.op === 'needsReevaluation') {
        for (const k of ['path', 'attachedDoc', 'blob']) expect(k in r.args, `${r.id}.${k}`).toBe(true);
        expect(bool(r.expected), r.id).toBe(true);
      }
      if (r.op === 'relabel') for (const k of ['path', 'oldBlob', 'newBlob', 'doc']) expect(k in r.args, `${r.id}.${k}`).toBe(true);
    }
  });
  it('covers the named situations', () => {
    const ids = rows.map((r) => r.id).join(' ');
    for (const n of [
      'repair-key-gone', 'repair-current-differs', 'repair-key-present', 'repair-no-attach-blob',
      'reevaluate-lost-tie', 'relabel-no-doc-at-new-blob', 'relabel-other-doc-at-new-blob', 'relabel-own-key-present', 'relabel-row-6-document',
    ]) expect(ids, n).toContain(n);
    for (const r of rows.filter((x) => x.op === 'relabel')) expect(r.expected.attachGeneration, r.id).toBe(r.expected.registeredGeneration);
  });
});

describe('plain-commits.json', () => {
  it('rows follow the exact-prefix rule', () => {
    const rows: any[] = readJson('decision-tables/plain-commits.json');
    expectUniqueIds(rows);
    const plain = (s: string) => ['commit:', 'commit (amend):', 'commit (initial):'].some((p) => s.startsWith(p));
    for (const r of rows) {
      expect(Array.isArray(r.reflog), r.id).toBe(true);
      expect(r.expected, r.id).toBe(r.reflog.length > 0 && r.reflog.every(plain));
    }
    const ids = rows.map((r) => r.id).join(' ');
    for (const n of ['empty', 'commits', 'checkout', 'reset', 'merge', 'cherry-pick', 'revert']) expect(ids).toContain(n);
  });
});

describe('golden attributes', () => {
  it('the root .gitattributes pins the golden documents as binary', () => {
    const attrs = readFileSync(join(FIXTURES, '..', '..', '..', '.gitattributes'), 'utf8');
    expect(attrs).toContain('ts-packages/quarto-git-epochs/fixtures/golden/*.bin binary');
  });
});

describe('scenarios', () => {
  const dir = join(FIXTURES, 'scenarios');
  const files = existsSync(dir) ? readdirSync(dir).filter((f) => f.endsWith('.json')) : [];
  it('has scenarios', () => expect(files.length).toBeGreaterThan(0));
  for (const f of files) {
    it(`${f} is a list of valid steps`, () => {
      const s = readJson(`scenarios/${f}`);
      expect(typeof s.id).toBe('string');
      expect(s.steps.length).toBeGreaterThan(0);
      if (s.peers !== undefined) {
        expect(Array.isArray(s.peers)).toBe(true);
        for (const p of s.peers) expect(['hub', 'clone', 'owner'], f).toContain(p);
      }
      for (const step of s.steps) {
        const kinds = STEP_KINDS.filter((k) => k in step);
        expect(kinds.length, JSON.stringify(step)).toBe(1);
        for (const k of Object.keys(step)) {
          expect([...STEP_KINDS, 'peer', 'expect', 'expectFail'], `${f}: ${k}`).toContain(k);
        }
        if (step.peer !== undefined) expect(['hub', 'clone'], f).toContain(step.peer);
        validateStepBody(f, kinds[0], step[kinds[0]]);
        if (step.expect) {
          const e = step.expect;
          if (s.peers === undefined) expect(['commit', 'checkout', 'none'], f).toContain(e.verdict);
          for (const key of Object.keys(e)) {
            expect(['verdict', 'rows', 'doc', 'disk', 'pointer'], `${f}: expect.${key}`).toContain(key);
          }
          for (const r of Object.values<string>(e.rows ?? {})) expect(['1', '2', '3', '4', '5', '6', '-'], f).toContain(r);
          for (const t of [...Object.values<any>(e.doc ?? {}), ...Object.values<any>(e.disk ?? {})]) {
            expect(typeof t, f).toBe('string');
          }
          for (const v of Object.values<string>(e.pointer ?? {})) expect(['same', 'flipped'], f).toContain(v);
        }
      }
    });
  }

  it('lists the eight extension-only step kinds', () => {
    expect(EXTENSION_ONLY_STEPS.length).toBe(8);
    expect(new Set(EXTENSION_ONLY_STEPS).size).toBe(8);
  });

  it('every existing scenario step with a verdict has the row expectations of the plan', () => {
    const want: Record<string, Record<string, Record<string, string>>> = EXISTING_ROWS;
    for (const [file, byStep] of Object.entries(want)) {
      const s = readJson(`scenarios/${file}`);
      const withVerdict = s.steps.filter((x: any) => x.expect?.verdict !== undefined);
      for (const [stepKey, rows] of Object.entries(byStep)) {
        const hit = withVerdict.filter((x: any) => JSON.stringify(x.git) === stepKey);
        expect(hit.length, `${file}: step ${stepKey}`).toBe(1);
        if (Object.keys(rows).length === 0) expect(hit[0].expect.rows, file).toBeUndefined();
        else expect(hit[0].expect.rows, `${file}: ${stepKey}`).toEqual(rows);
      }
    }
  });

  for (const name of ['runner-smoke.json', 'blob-changed-while-skipped.json']) {
    it(`${name} declares the hub and the clone peer`, () => {
      const s = readJson(`scenarios/${name}`);
      expect(s.peers).toEqual(['hub', 'clone']);
    });
  }

  it('runner-smoke.json has the steps of the plan, in order', () => {
    const s = readJson('scenarios/runner-smoke.json');
    expect(s.steps.some((x: any) => 'peer' in x)).toBe(false);
    const kinds = s.steps.map((x: any) => STEP_KINDS.find((k) => k in x));
    expect(kinds).toEqual([
      'git', 'git', 'git', 'git', 'git', 'write', 'git', 'git', 'docEdit', 'sync', 'write', 'fsEvent', 'sync',
    ]);
    expect(s.steps[0].git).toEqual(['init', '-b', 'main']);
    expect(s.steps.find((x: any) => x.docEdit).docEdit).toEqual({ path: 'a.qmd', content: 'one\ntwo\n' });
    const last = s.steps[s.steps.length - 1];
    expect(last.expect.doc).toEqual({ 'a.qmd': 'one\ntwo\nthree\n' });
    expect(last.expect.disk).toEqual({ 'a.qmd': 'one\ntwo\nthree\n' });
  });

  it('blob-changed-while-skipped.json ends on row 5, never row 2', () => {
    const s = readJson('scenarios/blob-changed-while-skipped.json');
    const last = s.steps[s.steps.length - 1];
    expect(last.expect.rows).toEqual({ 'a.qmd': '5' });
    expect(last.expect.pointer).toEqual({ 'a.qmd': 'flipped' });
    expect(last.expect.doc).toEqual({ 'a.qmd': 'two\n' });
    expect(last.expect.disk).toEqual({ 'a.qmd': 'two\n' });
    const absent = s.steps.find((x: any) => x.expect?.rows?.['a.qmd'] === '-');
    expect(absent, 'the absent-disk step').toBeDefined();
  });
});

function validateStepBody(f: string, kind: string, v: any) {
  const str = (x: any) => expect(typeof x, `${f}: ${kind}`).toBe('string');
  switch (kind) {
    case 'git':
      expect(Array.isArray(v), f).toBe(true);
      v.forEach(str);
      break;
    case 'write':
    case 'docEdit':
      str(v.path);
      str(v.content);
      break;
    case 'writeBinary':
      str(v.path);
      str(v.hex);
      break;
    case 'remove':
      str(v);
      break;
    case 'sync':
    case 'restart':
    case 'kill':
      expect(v, f).toBe(true);
      break;
    case 'peerRegister':
      str(v.path);
      str(v.at);
      expect(['current', 'new'], f).toContain(v.doc);
      if (v.doc === 'new') str(v.text);
      if (v.gen !== undefined) expect(Number.isInteger(v.gen), f).toBe(true);
      break;
    case 'peerRelabel':
      str(v.path);
      str(v.from);
      str(v.to);
      break;
    case 'fsEvent':
      str(v.path);
      expect(['now', 'while-closed'], f).toContain(v.when);
      break;
    case 'bufferType':
      str(v.path);
      str(v.text);
      if (v.when !== undefined) expect(['now', 'while-closed'], f).toContain(v.when);
      break;
    default:
      // the remaining buffer steps
      str(v.path);
  }
}

// Row expectations the plan adds to the existing scenarios (keyed by the step's git arguments).
const EXISTING_ROWS: Record<string, Record<string, Record<string, string>>> = {
  'amend.json': { '["commit","--amend","-m","two again"]': { 'a.qmd': '-' } },
  'autocrlf-checkout.json': { '["switch","main"]': { 'a.qmd': '5' } },
  'binary-changed-by-checkout.json': { '["switch","main"]': { 'img.png': '5', 'a.qmd': '-' } },
  'commit.json': { '["commit","-m","two"]': { 'a.qmd': '3' } },
  'file-added-and-removed-by-checkout.json': {
    '["switch","main"]': { 'a.qmd': '-' },
    '["switch","side"]': { 'a.qmd': '-', 'b.qmd': '5' },
  },
  'pull.json': { '["merge","--ff-only","up"]': { 'a.qmd': '5' } },
  'rebase-stopped.json': {},
  'reset-hard.json': { '["reset","--hard"]': { 'a.qmd': '2' } },
  'save-then-commit.json': { '["commit","-am","saved"]': { 'a.qmd': '3' } },
  'stash-and-pop.json': { '["stash"]': { 'a.qmd': '2' }, '["stash","pop"]': { 'a.qmd': '1' } },
  'switch-and-back.json': { '["switch","main"]': { 'a.qmd': '5' }, '["switch","side"]': { 'a.qmd': '5' } },
};

describe('vocabulary', () => {
  it('matches the contract tables', () => {
    const v = readJson('vocabulary.json');
    expect(v.events).toEqual(EVENTS);
    expect(v.swapEvents).toEqual(SWAP_EVENTS);
    expect(v.actions).toEqual(ACTIONS);
    expect(v.discardChangeMessage).toBe('git:discarded');
  });
});

const plain = (v: any): any => {
  if (A.isImmutableString(v)) return v.toString();
  if (Array.isArray(v)) return v.map(plain);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, plain(x)]));
  return v;
};

describe('golden documents', () => {
  it('each binary has a manifest entry', () => {
    const manifest = readJson('golden/manifest.json');
    const bins = readdirSync(join(FIXTURES, 'golden')).filter((f) => f.endsWith('.bin'));
    expect(bins.length).toBeGreaterThan(0);
    expect(Object.keys(manifest).sort()).toEqual(bins.sort());
  });

  it('every binary decodes to the entries in the manifest', () => {
    const manifest = readJson('golden/manifest.json');
    for (const [file, expected] of Object.entries<any>(manifest)) {
      const doc: any = A.load(readFileSync(join(FIXTURES, 'golden', file)));
      if (expected.index) {
        expect(plain(doc.epochs), file).toBe(expected.index.epochs);
        expect(plain(doc.owner), file).toBe(expected.index.owner);
        expect(plain(doc.repo), file).toEqual(expected.index.repo);
        expect(doc.version, file).toBe(4);
      } else {
        const dump = (m: string) =>
          Object.keys(doc[m]).sort().map((key) => ({ key, gen: doc[m][key] }));
        expect({ entries: dump('entries'), retired: dump('retired') }, file).toEqual(expected);
      }
    }
  });

  it('the two index forms differ in storage: Text object versus scalar string', () => {
    const t: any = A.load(readFileSync(join(FIXTURES, 'golden', 'index-v4-text-form.bin')));
    const s: any = A.load(readFileSync(join(FIXTURES, 'golden', 'index-v4-scalar-form.bin')));
    expect(A.isImmutableString(t.epochs)).toBe(false); // Text object, read as a string
    expect(A.isImmutableString(s.epochs)).toBe(true); // scalar string
  });
});
