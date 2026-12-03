/**
 * Test-only (GS-18c): runs one generated scenario through GS-4's interpreter over `makeCloneEnv` (real git in a temp
 * repository, the extension's clone harness, the `FakeBufferHost`) and checks the invariants after every settle: the
 * snapshot invariants, conformance to the GS-3c model, and invariant 4's second decision (a check the runner makes, not
 * a scenario step). Returns the first violation with its step index.
 */
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { settle as modelSettle, step as modelStep, canStep, type ModelState } from '@quarto/quarto-git-epochs/model';
import { sleep } from '../../test-support';
import { stepKind, runScenario, type Scenario, type ScenarioStep } from '../scenario-runner';
import type { CloneEnv } from '../clone-harness';
import { check, checkIdempotent, snapshot, tokensOf, type Ctx, type Snapshot, type Violation } from './invariants';
import { initialModel, toModelEvents } from './generate';

export interface RunOptions {
  /** Files the scenario touches (the model always holds two; conformance covers both). Default: every file the scenario names. */
  files?: number;
  owner?: boolean;
  /** Compare with the model after each settle. Default true; a scenario with injected kills runs without it. */
  conformance?: boolean;
  /** Hold the n-th (1-based) call of a disk-write hook, then kill the peer: a kill point inside a decision (GS-12d). */
  killAt?: { hook: 'beforeDiskWrite' | 'afterDiskWrite'; n: number };
  /** A test-only invariant over each settle's snapshot (the shrinker's planted failure). */
  extra?: (s: Snapshot, ctx: Ctx) => Violation[];
  /** Skip invariant 4's second decision. */
  noIdempotence?: boolean;
}

export interface RunResult {
  status: 'ok' | 'violation' | 'invalid';
  /** For `violation`: every violation of the first failing settle, and where. */
  violations: Violation[];
  at: number;
  /** For `invalid`: why the scenario could not be carried out (real git refused a step the model allowed). */
  reason?: string;
  /** Document tokens of every file at the end. */
  finalTokens: string[];
  /** `RecordQueue.writes` after each body step (the missing kill granularity, printed in the report). */
  writes: number[];
  hooks: { before: number; after: number };
  /** The attachments' baselines before and after each kill, for the BJ comparison (invariant 6). */
  bj: { before: string | null; after: string | null }[];
  settles: number;
}

class Stop extends Error {}
const INVALID = /Command failed: git|was expected to fail|has no attached document|no \$git/;

export async function runGenerated(hub: TestHub, scenario: Scenario, o: RunOptions = {}): Promise<RunResult> {
  const rels = ['f0.qmd', 'f1.qmd'].slice(0, o.files ?? 2);
  const res: RunResult = { status: 'ok', violations: [], at: -1, finalTokens: [], writes: [], hooks: { before: 0, after: 0 }, bj: [], settles: 0 };
  let model: ModelState = initialModel(!!o.owner);
  let conform = o.conformance ?? true;
  const ctx: Ctx = { inserted: [], excused: [], owner: !!o.owner };
  let prev = null as Snapshot | null;
  let killed = false;
  let envRef: CloneEnv | null = null;

  const hook = (which: 'beforeDiskWrite' | 'afterDiskWrite') => async (): Promise<void> => {
    const key = which === 'beforeDiskWrite' ? 'before' : 'after';
    res.hooks[key]++;
    if (o.killAt?.hook === which && o.killAt.n === res.hooks[key] && !killed) {
      killed = true;
      const env = envRef!;
      const before = Object.fromEntries(rels.map((r) => [r, JSON.stringify(env.sync.attachmentOf(r)?.baseline?.key ?? null)]));
      // the held write never resolves: abort the engine from outside, as a process kill would
      setTimeout(() => void env.kill().then(() => rels.forEach((r) => res.bj.push({ before: before[r]!, after: env.sync.attachmentOf(r)?.baseline ? 'set' : null }))), 0);
      await new Promise<void>(() => {});
    }
  };

  const fail = (vs: Violation[], at: number): never => {
    res.status = 'violation';
    res.violations = vs;
    res.at = at;
    throw new Stop();
  };

  const afterStep = async (step: ScenarioStep, { env, index }: { env: CloneEnv; index: number }) => {
    envRef = env;
    res.writes.push(env.sync.cloneRecordWrites());
    const events = toModelEvents(step, model);
    if (conform && events !== 'none') {
      for (const e of events) {
        if (!canStep(model, e)) {
          conform = false; // a shrunk scenario can leave the model's menu; the invariants still run
          break;
        }
        // The step names its token; a shrunk scenario no longer matches the model's own numbering, so the model follows the step.
        const named = String(Object.values(step).map((v) => (v as { append?: string } | undefined)?.append).find((a) => typeof a === 'string') ?? '').match(/^T(\d+)$/);
        if (named) model = { ...model, nextToken: Number(named[1]) };
        const before = model.inserted.length;
        model = modelStep(model, e);
        ctx.inserted.push(...model.inserted.slice(before));
      }
    }
    if (stepKind(step) !== 'sync') return;
    res.settles++;
    const snap = await quiesce(env, rels);
    if (conform) {
      model = modelSettle(model);
      ctx.excused = [...model.discarded];
    }
    const vs = [...check(snap, prev, ctx), ...(o.extra?.(snap, ctx) ?? [])];
    if (conform) vs.push(...conformance(snap, model, rels));
    if (vs.length) fail(vs, index);
    if (!o.noIdempotence && !snap.files.some((f) => f.dirty)) {
      const before = env.sync.cloneState()?.decisions ?? 0;
      env.sync.requestDecision();
      for (let i = 0; i < 30; i++) {
        await env.clock.advance(300);
        await sleep(20);
        const s = env.sync.cloneState();
        if ((s?.decisions ?? 0) > before && !s?.gateClosed) break;
      }
      const again = await snapshot(env, rels);
      const iv = checkIdempotent(snap, again);
      if (iv.length) fail(iv, index);
      prev = again;
    } else prev = snap;
  };

  try {
    await runScenario(hub, scenario, {
      afterStep,
      syncOptions: { clone: { writeHooks: { beforeDiskWrite: hook('beforeDiskWrite'), afterDiskWrite: hook('afterDiskWrite') } } },
    });
  } catch (e) {
    if (e instanceof Stop) {
      const last0 = prev;
      res.finalTokens = last0 ? last0.files.flatMap((f) => tokensOf(f.doc)) : [];
      return res;
    }
    const msg = (e as Error).message ?? String(e);
    if (INVALID.test(msg)) {
      res.status = 'invalid';
      res.reason = msg.split('\n')[0];
    } else {
      fail([{ invariant: 0, message: `the run threw: ${msg.split('\n')[0]}` }], -1);
    }
  }
  const last = prev;
  res.finalTokens = last ? last.files.flatMap((f) => tokensOf(f.doc)) : [];
  return res;
}

/**
 * `env.settle` returns when the controller has decided on HEAD; the ordinary merges that follow (a watcher event, a
 * collaborator's edit arriving over the hub) take a few more ticks. Poll, advancing the fake clock, until two
 * snapshots in a row agree. A file that never converges is then reported by invariant 2, not hidden here.
 */
async function quiesce(env: CloneEnv, rels: string[]): Promise<Snapshot> {
  let last = JSON.stringify(await snapshot(env, rels));
  let snap = JSON.parse(last) as Snapshot;
  for (let i = 0, stable = 0; i < 60 && stable < 3; i++) {
    await env.clock.advance(300);
    await sleep(25);
    const cur = await snapshot(env, rels);
    const j = JSON.stringify(cur);
    stable = j === last ? stable + 1 : 0;
    last = j;
    snap = cur;
  }
  return snap;
}

/** The model's token set and attachment state against the extension's, per file. */
function conformance(s: Snapshot, m: ModelState, rels: string[]): Violation[] {
  const out: Violation[] = [];
  rels.forEach((rel, f) => {
    const att = m.files[f]!.att;
    const real = s.files.find((x) => x.rel === rel)!;
    if (att && real.state && att.state !== real.state) out.push({ invariant: 0, message: `${rel}: model state ${att.state}, extension state ${real.state}` });
    if (att && att.state === 'attached' && att.doc !== null && real.state === 'attached') {
      const want = [...m.docs[att.doc]!].sort().join(',');
      const got = [...tokensOf(real.doc)].sort().join(',');
      if (want !== got) out.push({ invariant: 0, message: `${rel}: model document tokens [${want}], extension document tokens [${got}]` });
    }
  });
  return out;
}
