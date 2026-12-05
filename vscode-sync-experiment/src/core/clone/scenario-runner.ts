/**
 * Test-only: the TypeScript interpreter for the shared JSON scenarios (GS-4). It plays a scenario's step list through the
 * clone harness (`makeCloneEnv`), so it drives the glue (watcher events, the gate, the controller), and checks document
 * text and disk text. A step kind maps to a handler through `registerStep`; a kind with no handler fails loudly, and the
 * plan that adds the harness capability a step needs registers that step. Not part of the extension bundle.
 */
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { findDoc } from '../repo';
import { sleep, waitFor, type SaveOrder } from '../test-support';
import type { TextDoc } from '../text-binding';
import { abs, makeCloneEnv, type CloneEnv } from './clone-harness';
import { gitTempDir, git } from './git-fixtures';

/** The shared scenario step lists. A relative path: the package's `exports` map does not expose the fixtures. */
export const SCENARIOS_DIR = path.resolve(__dirname, '../../../../ts-packages/quarto-git-epochs/fixtures/scenarios');

export interface ScenarioExpect {
  /** Decision row per path (`'-'`: not a candidate), compared with `CloneState.lastRows` (GS-13a). */
  rows?: Record<string, string>;
  /** Document text per path. */
  doc?: Record<string, string>;
  /** Disk text per path (`null`: the file is absent). */
  disk?: Record<string, string | null>;
  /** Per path: whether the owner's pointer kept or changed the document it had before the step. Checked only when the harness has an owner. */
  pointer?: Record<string, 'same' | 'flipped'>;
}

/** A step is one kind key (`git`, `docEdit`, ...) beside the meta keys. */
export type ScenarioStep = { peer?: 'hub' | 'clone' | 'owner'; expect?: ScenarioExpect; expectFail?: boolean } & Record<string, unknown>;

export interface Scenario {
  id: string;
  title?: string;
  peers?: string[];
  /** How many leading steps build the origin repository. Default: through the first `git commit` (GS-18c sets it to build two branches). */
  setup?: number;
  steps: ScenarioStep[];
}

export interface StepContext {
  /** The clone harness. `restart` replaces its engine in place, so read `ctx.env.sync` at call time. */
  env: CloneEnv;
  hub: TestHub;
  scenario: Scenario;
  /** The step's position, for messages. */
  index: number;
}

export type StepHandler = (step: ScenarioStep, ctx: StepContext) => void | Promise<void>;

const META_KEYS = new Set(['peer', 'expect', 'expectFail']);
const handlers = new Map<string, StepHandler>();

/** Registers the handler for a step kind. Registering a kind twice throws. */
export function registerStep(kind: string, handler: StepHandler): void {
  if (handlers.has(kind)) throw new Error(`step kind "${kind}" is already registered`);
  handlers.set(kind, handler);
}

export const stepKind = (step: ScenarioStep): string => {
  const kinds = Object.keys(step).filter((k) => !META_KEYS.has(k));
  if (kinds.length !== 1) throw new Error(`a scenario step names exactly one kind, got [${kinds.join(', ')}]: ${JSON.stringify(step)}`);
  return kinds[0]!;
};

export interface RunOptions {
  /** Called after each body step and its `expect` (GS-18c's invariant checks). `index` counts the scenario's steps. */
  afterStep?: (step: ScenarioStep, ctx: StepContext) => void | Promise<void>;
  /** Extra `ProjectSync` options for the clone (GS-18c's write hooks). */
  syncOptions?: import('../project-sync').SyncOptions;
  /** How long an `expect.doc` / `expect.disk` entry may take to match, in real milliseconds. Default 10 000. */
  expectTimeoutMs?: number;
}

const crlf = (t: string) => t.replace(/\r\n/g, '\n');
const norm = (t: string | null | undefined) => (t == null ? t : crlf(t));
const isString = (v: unknown): v is string => typeof v === 'string';

async function readTree(root: string): Promise<Map<string, string>> {
  const out = new Map<string, string>();
  const walk = async (dir: string, rel: string): Promise<void> => {
    for (const e of await fs.readdir(dir, { withFileTypes: true })) {
      if (e.name === '.git' || e.name === '.quarto-hub') continue;
      const r = rel ? `${rel}/${e.name}` : e.name;
      if (e.isDirectory()) await walk(path.join(dir, e.name), r);
      else if (e.isFile()) out.set(r, (await fs.readFile(path.join(dir, e.name))).toString('base64'));
    }
  };
  await walk(root, '');
  return out;
}

const fire = (env: CloneEnv, kind: 'change' | 'create' | 'delete', rel: string) => env.host.watcher.fire(kind, abs(env, rel));

/** Advance the fake clock until the gate is closed, then run `then` (the V3 lost-event case: an event while closed). */
async function whileClosed(env: CloneEnv, then: () => void): Promise<void> {
  await waitFor(
    async () => {
      await env.clock.advance(300);
      await sleep(20);
      return env.sync.cloneState()?.gateClosed;
    },
    'the gate to close',
    20_000,
  );
  then();
}

async function deliver(env: CloneEnv, when: unknown, fn: () => void): Promise<void> {
  if (when === 'while-closed') await whileClosed(env, fn);
  else fn();
}

// ---- the step handlers -------------------------------------------------------------------------------------------

const arg = <T>(step: ScenarioStep, kind: string): T => step[kind] as T;
const write = async (env: CloneEnv, rel: string, data: string | Buffer) => {
  const p = abs(env, rel);
  await fs.mkdir(path.dirname(p), { recursive: true });
  await fs.writeFile(p, data);
};

// `write`, `writeBinary`, and `remove` change the working tree and fire no watcher event (F-97): a scenario that wants
// one says `fsEvent`. That is the only way a scenario can create GS-14's lost-event case (V3).
// `append` (GS-18c's generated scenarios) adds a line to the file's current text instead of replacing it, so a token a
// step adds never erases another step's token.
const appended = (cur: string, line: string) => cur + (cur === '' || cur.endsWith('\n') ? '' : '\n') + line + '\n';
registerStep('write', async (step, { env }) => {
  const a = arg<{ path: string; content?: string; append?: string }>(step, 'write');
  const content = a.append !== undefined ? appended(await fs.readFile(abs(env, a.path), 'utf8').catch(() => ''), a.append) : a.content!;
  await write(env, a.path, content);
});
registerStep('writeBinary', async (step, { env }) => {
  const a = arg<{ path: string; hex: string }>(step, 'writeBinary');
  await write(env, a.path, Buffer.from(a.hex, 'hex'));
});
registerStep('remove', async (step, { env }) => {
  await fs.rm(abs(env, arg<string>(step, 'remove')), { force: true });
});

// A `git` step delivers no file event by itself (the harness watcher is a fake that fires only when told), so the
// interpreter compares the working tree before and after and fires one event per file that differs. Without this a
// scenario could not show a row 1 merge, and GS-14's lost-event case would pass for the wrong reason.
registerStep('git', async (step, { env }) => {
  const before = await readTree(env.clone);
  let failed = false;
  try {
    git(env.clone, ...arg<string[]>(step, 'git'));
  } catch (e) {
    failed = true;
    if (!step.expectFail) throw e;
  }
  if (step.expectFail && !failed) throw new Error(`git ${JSON.stringify(step.git)} was expected to fail`);
  const after = await readTree(env.clone);
  const events: ['change' | 'create' | 'delete', string][] = [];
  for (const [rel, c] of after) {
    if (!before.has(rel)) events.push(['create', rel]);
    else if (before.get(rel) !== c) events.push(['change', rel]);
  }
  for (const rel of before.keys()) if (!after.has(rel)) events.push(['delete', rel]);
  await deliver(env, step.when, () => events.forEach(([k, rel]) => fire(env, k, rel)));
});

registerStep('docEdit', async (step, { env }) => {
  const a = arg<{ path: string; content?: string; append?: string }>(step, 'docEdit');
  const id = env.sync.cloneState()?.attached[a.path];
  if (!id) throw new Error(`docEdit: "${a.path}" has no attached document (docEdit is valid only after the peer has started)`);
  if (a.append !== undefined) {
    const cur = (await docText(env, a.path)) ?? '';
    await env.other.append(id, appended(cur, a.append).slice(cur.length));
  } else await env.other.edit(id, a.content!);
});

registerStep('fsEvent', async (step, { env }) => {
  const a = arg<{ path: string; when?: string; kind?: 'change' | 'create' | 'delete' }>(step, 'fsEvent');
  await deliver(env, a.when, () => fire(env, a.kind ?? 'change', a.path));
});

registerStep('sync', async (_step, { env }) => {
  await env.settle();
});

const blobAt = (env: CloneEnv, rev: string, rel: string) => git(env.clone, 'rev-parse', `${rev}:${rel}`);

registerStep('peerRegister', async (step, { env }) => {
  const a = arg<{ path: string; at: string; doc: 'current' | 'new'; text?: string; gen?: number }>(step, 'peerRegister');
  const blob = blobAt(env, a.at, a.path);
  if (a.doc === 'new') await env.other.register(a.path, blob, a.text ?? '', a.gen);
  else {
    const id = env.sync.cloneState()?.attached[a.path];
    if (!id) throw new Error(`peerRegister: "${a.path}" has no attached document`);
    await env.other.registerCurrent(a.path, blob, id, a.gen);
  }
});

registerStep('peerRelabel', async (step, { env }) => {
  const a = arg<{ path: string; from: string; to: string }>(step, 'peerRelabel');
  const id = env.sync.cloneState()?.attached[a.path];
  if (!id) throw new Error(`peerRelabel: "${a.path}" has no attached document`);
  await env.other.relabel(a.path, blobAt(env, a.from, a.path), blobAt(env, a.to, a.path), id);
});

registerStep('restart', async (_step, { env }) => {
  await env.restart();
});

// The extension-only steps (decision BT). `bufferRevert` is GS-13c-1's, because it needs `reloadClean`.
registerStep('kill', async (_step, { env }) => {
  await env.kill();
});
registerStep('bufferOpen', async (step, { env }) => {
  const p = abs(env, arg<{ path: string }>(step, 'bufferOpen').path);
  env.host.buffers.open(p, await fs.readFile(p, 'utf8'));
  await waitFor(() => env.host.buffers.bindings.has(p) || undefined, 'the binding', 3000).catch(() => {}); // a detached or untracked file has none
});
registerStep('bufferType', async (step, { env }) => {
  const a = arg<{ path: string; text?: string; append?: string; when?: string }>(step, 'bufferType');
  const p = abs(env, a.path);
  const text = a.append !== undefined ? appended(env.host.buffers.getText(p) ?? '', a.append) : a.text!;
  await deliver(env, a.when, () => env.host.buffers.type(p, text)); // `while-closed`: typed during the pause (V4)
});
registerStep('bufferSave', async (step, { env }) => {
  const a = arg<{ path: string; order?: SaveOrder }>(step, 'bufferSave');
  await env.host.buffers.save(abs(env, a.path), { order: a.order }); // no order: the host's default, save event first (GS-28c)
});
// a save over a disk file that changed since the buffer loaded is the same write: the buffer's text replaces the disk's
registerStep('bufferOverwrite', async (step, { env }) => {
  const a = arg<{ path: string; order?: SaveOrder }>(step, 'bufferOverwrite');
  await env.host.buffers.save(abs(env, a.path), { order: a.order });
});
// git rewrote a clean buffer's file: VS Code reloads it (decision AA), so the buffer takes the disk text and the binding
// hears one splice 1 to 4 ms after the watcher's event
registerStep('bufferRevert', async (step, { env }) => {
  const p = abs(env, arg<{ path: string }>(step, 'bufferRevert').path);
  env.host.buffers.reloadClean(p, await fs.readFile(p, 'utf8'));
  await env.clock.advance(4);
});
registerStep('bufferClose', async (step, { env }) => {
  env.host.buffers.close(abs(env, arg<{ path: string }>(step, 'bufferClose').path));
});

// ---- expectations ------------------------------------------------------------------------------------------------

export async function docText(env: CloneEnv, rel: string): Promise<string | null> {
  const id = env.sync.cloneState()?.attached[rel];
  if (!id) return null;
  const h = await findDoc<TextDoc>(env.other.repo, id);
  return h.doc()?.text ?? null;
}

async function settles(what: string, read: () => Promise<string | null | undefined>, want: string | null, timeoutMs: number): Promise<void> {
  let last: string | null | undefined;
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    last = norm(await read());
    if (last === norm(want)) return;
    if (Date.now() > deadline) throw new Error(`${what}: expected ${JSON.stringify(want)}, last saw ${JSON.stringify(last)}`);
    await sleep(50);
  }
}

async function checkExpect(env: CloneEnv, step: ScenarioStep, idx: number, ctx: { before: Record<string, string>; decisions: number; timeoutMs: number }): Promise<void> {
  const ex = step.expect;
  if (!ex) return;
  const at = `step ${idx} (${stepKind(step)})`;
  for (const [p, want] of Object.entries(ex.doc ?? {})) await settles(`${at}: doc "${p}"`, () => docText(env, p), want, ctx.timeoutMs);
  for (const [p, want] of Object.entries(ex.disk ?? {})) {
    await settles(`${at}: disk "${p}"`, () => fs.readFile(abs(env, p), 'utf8').catch(() => null), want, ctx.timeoutMs);
  }
  // `rows` is the latest decision's state: a `git switch -c` leaves HEAD's sha alone, so `sync` can return before the
  // decision runs. Drive the clock until the decision has reported the path, then compare.
  if (ex.rows) {
    for (const [p, want] of Object.entries(ex.rows)) {
      const deadline = Date.now() + ctx.timeoutMs;
      while (env.sync.cloneState()?.lastRows[p] === undefined || (env.sync.cloneState()?.decisions ?? 0) <= ctx.decisions) {
        if (Date.now() > deadline) throw new Error(`${at}: no decision reported a row for "${p}"`);
        await env.clock.advance(300);
        await sleep(20);
      }
      const got = String(env.sync.cloneState()!.lastRows[p]);
      if (got !== want) throw new Error(`${at}: row for "${p}" is ${got}, expected ${want}`);
    }
  }

  if (ex.pointer && env.ownerId) {
    for (const [p, want] of Object.entries(ex.pointer)) {
      const same = env.pointerOf(p) === ctx.before[p];
      if ((want === 'same') !== same) throw new Error(`${at}: pointer for "${p}" expected ${want}, was ${same ? 'same' : 'flipped'}`);
    }
  }
}

// ---- the interpreter ---------------------------------------------------------------------------------------------

/** The setup ends at the first `git commit` (it builds the origin with plain git; the peer starts after it). */
const isCommit = (s: ScenarioStep) => Array.isArray(s.git) && (s.git as string[])[0] === 'commit';

export async function runScenario(hub: TestHub, scenario: Scenario, opts: RunOptions = {}): Promise<void> {
  const steps = scenario.steps.filter((s) => s.peer !== 'hub');
  const firstCommit = scenario.setup !== undefined ? scenario.setup - 1 : steps.findIndex(isCommit);
  if (firstCommit < 0) throw new Error(`scenario "${scenario.id}" has no \`git commit\` to end its setup`);

  // Setup: build the origin repository with plain git.
  const origin = gitTempDir('gs4-origin-');
  const cloneConfig: [string, string][] = [];
  for (const s of steps.slice(0, firstCommit + 1)) {
    const kind = stepKind(s);
    if (kind === 'git') {
      const g = s.git as string[];
      git(origin, ...g);
      if (g[0] === 'config' && g[1] === 'core.autocrlf') cloneConfig.push([g[1], g[2] ?? '']);
    } else if (kind === 'write') {
      const a = s.write as { path: string; content: string };
      const p = path.join(origin, ...a.path.split('/'));
      await fs.mkdir(path.dirname(p), { recursive: true });
      await fs.writeFile(p, a.content);
    } else if (kind === 'writeBinary') {
      const a = s.writeBinary as { path: string; hex: string };
      const p = path.join(origin, ...a.path.split('/'));
      await fs.mkdir(path.dirname(p), { recursive: true });
      await fs.writeFile(p, Buffer.from(a.hex, 'hex'));
    } else if (kind === 'remove') {
      await fs.rm(path.join(origin, ...(s.remove as string).split('/')), { force: true });
    } else throw new Error(`setup step ${kind} is not allowed before the first commit`);
  }

  // `cloneRepo` forces core.autocrlf=false on the clone; a scenario's own value reaches it through `prepare`.
  const env = await makeCloneEnv(hub, {}, {
    origin,
    options: opts.syncOptions,
    owner: !!scenario.peers?.includes('owner'),
    prepare: (clone) => {
      for (const [k, v] of cloneConfig) git(clone, 'config', k, v);
    },
  });
  try {
    await env.settle();
    const timeoutMs = opts.expectTimeoutMs ?? 10_000;
    for (let i = firstCommit + 1; i < steps.length; i++) {
      const step = steps[i]!;
      const kind = stepKind(step);
      const h = handlers.get(kind);
      if (!h) throw new Error(`scenario "${scenario.id}" step ${i}: scenario step kind "${kind}" has no registered handler`);
      const before: Record<string, string> = {};
      for (const [p, id] of Object.entries(env.sync.cloneState()?.attached ?? {})) before[p] = id;
      const decisions = env.sync.cloneState()?.decisions ?? 0;
      await h(step, { env, hub, scenario, index: i });
      await checkExpect(env, step, i, { before, decisions, timeoutMs });
      await opts.afterStep?.(step, { env, hub, scenario, index: i });
    }
  } finally {
    await env.stop();
  }
}
