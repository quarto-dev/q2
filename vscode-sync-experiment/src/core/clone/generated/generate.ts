/**
 * Test-only (GS-18c): a seeded generator of GS-1 scenarios. It walks the reference model (`@quarto/quarto-git-epochs/model`,
 * GS-3c) along events the model enables and that real git can carry out, and writes each event as the scenario steps
 * the interpreter (GS-4, with GS-13a's handlers) runs. Every edit carries a token the model names (`T4`, `T5`, ...), so
 * the invariants check a token for count and never for position. No `Math.random`: one seed gives one scenario.
 */
import { canStep, initialState, path, settle, step as modelStep, type ModelEvent, type ModelState } from '@quarto/quarto-git-epochs/model';
import type { Scenario, ScenarioStep } from '../scenario-runner';
import type { SaveOrder } from '../../test-support';

export interface GenerateOptions {
  /** Which files the events touch (the model always has two). Default 1. */
  files?: 1 | 2;
  /** The number of events (not steps: an event can be two steps). Default 12. */
  length?: number;
  /** Run the owner column (a folder that originates the project). Default false. */
  owner?: boolean;
  /** Allow `kill` and `restart` events. Default true. */
  restarts?: boolean;
}

/** mulberry32: a small seeded PRNG. */
export function prng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export const initialModel = (owner: boolean): ModelState =>
  initialState(owner ? 'owner' : 'clone', { stayDetached: true, staleBlobGuard: true, noRelabelDetached: true });

/** The two branches' file texts (the model's `head` and `alt`). */
const MAIN = ['T0', 'T2'];
const ALT = ['T1', 'T3'];
const git = (...g: string[]): ScenarioStep => ({ git: g });
const write = (p: string, content: string): ScenarioStep => ({ write: { path: p, content } });

/** The steps that build the origin: `main` holds T0/T2, `alt` holds T1/T3, the clone starts on `main`. */
function setupSteps(): ScenarioStep[] {
  return [
    git('init', '-b', 'main'),
    git('config', 'user.email', 't@example.com'),
    git('config', 'user.name', 'T'),
    git('config', 'core.autocrlf', 'false'),
    git('config', 'commit.gpgsign', 'false'),
    write('f0.qmd', `${MAIN[0]}\n`),
    write('f1.qmd', `${MAIN[1]}\n`),
    git('add', '.'),
    git('commit', '-m', 'main'),
    git('switch', '-c', 'alt'),
    write('f0.qmd', `${ALT[0]}\n`),
    write('f1.qmd', `${ALT[1]}\n`),
    git('commit', '-a', '-m', 'alt'),
    git('switch', 'main'),
  ];
}
export const SETUP_LENGTH = setupSteps().length;

/** Events that make a decision (the model sets `requested`). */
const TRIGGERS = new Set(['commit', 'switch', 'stash', 'restore', 'resetHard', 'kill', 'restart']);

const WEIGHTS: Record<string, number> = {
  collab: 4, diskEdit: 4, absent: 1, return: 2, restore: 1,
  bufOpen: 2, bufType: 3, bufSave: 2, bufClose: 1, revert: 1, overwrite: 1,
  peerRegister: 1,
  commit: 2, switch: 2, stash: 1, stashPop: 1, resetHard: 1, kill: 1, restart: 1, settle: 3,
};

interface Walk {
  m: ModelState;
  /** The branch the clone is on. */
  branch: 'main' | 'alt';
  /** Per file, the blob version HEAD had when the stash was made. */
  stashV: Record<number, number>;
  /** A decision trigger happened and no `sync` followed. */
  pending: boolean;
}

const dirty = (m: ModelState, f: number) => Array.isArray(m.files[f]!.disk) && (m.files[f]!.disk as string[]).join('\n') !== m.files[f]!.head.t.join('\n');
const anyAbsent = (m: ModelState) => m.files.some((x) => !Array.isArray(x.disk));

/** Whether real git can carry the event out; the model is more permissive about an absent file and about stash order. */
function realizable(w: Walk, e: ModelEvent, files: number): boolean {
  if ('f' in e && e.f >= files) return false;
  if (!canStep(w.m, e)) return false;
  switch (e.t) {
    case 'switch': case 'stash': case 'resetHard': return !anyAbsent(w.m);
    case 'commit': return dirtyPaths(w.m).length > 0;
    case 'stashPop':
      return w.m.files.every((x, f) => x.stash === null || (!dirty(w.m, f) && w.stashV[f] === x.head.v)) && w.m.files.some((x) => x.stash !== null);
    case 'return': return w.m.files[e.f]!.disk === 'absent' && w.m.files[e.f]!.hidden === null;
    case 'unreadable': case 'peerRelabel': case 'peerHold': return false;
    case 'restore': return Array.isArray(w.m.files[e.f]!.disk);
    default: return true;
  }
}
const dirtyPaths = (m: ModelState) => m.files.map((_, f) => f).filter((f) => dirty(m, f)).map(path);

/** The steps that carry out `e` on the model state `m` (before the event), and the token it adds, if any. */
function stepsFor(w: Walk, e: ModelEvent, order: SaveOrder): ScenarioStep[] {
  const p = 'f' in e ? path(e.f) : '';
  const tok = `T${w.m.nextToken}`;
  switch (e.t) {
    case 'collab': return [{ docEdit: { path: p, append: tok } }];
    case 'diskEdit': return [{ write: { path: p, append: tok } }, { fsEvent: { path: p, kind: 'change' } }];
    // A sparse checkout or `update-index --skip-worktree` takes a file off the disk: absent, not deleted (decision S). A
    // plain `remove` is the user deleting it, which the contract treats as a deletion, so the file is marked first.
    case 'absent': return [git('update-index', '--skip-worktree', p), { remove: p }, { fsEvent: { path: p, kind: 'delete' } }];
    case 'return': return [git('update-index', '--no-skip-worktree', p), git('checkout', 'HEAD', '--', p)];
    case 'restore': return [git('checkout', 'HEAD', '--', p)];
    case 'bufOpen': return [{ bufferOpen: { path: p } }];
    case 'bufType': return [{ bufferType: { path: p, append: tok } }];
    case 'bufSave': return [{ bufferSave: { path: p, order } }];
    case 'bufClose': return [{ bufferClose: { path: p } }];
    case 'revert': return [{ bufferRevert: { path: p } }];
    case 'overwrite': return [{ bufferOverwrite: { path: p, order } }];
    case 'peerRegister': return [{ peerRegister: { path: p, at: 'HEAD', doc: 'new', text: w.m.files[e.f]!.head.t.join('\n') + '\n' } }];
    case 'commit': return [git('commit', '-m', 'm', '--', ...dirtyPaths(w.m))];
    case 'switch': return [git('switch', w.branch === 'main' ? 'alt' : 'main')];
    case 'stash': return [git('stash')];
    case 'stashPop': return [git('stash', 'pop')];
    case 'resetHard': return [git('reset', '--hard')];
    case 'kill': return [{ kill: true }];
    case 'restart': return [{ restart: true }];
    case 'settle': return [{ sync: true }];
    default: throw new Error(`no steps for model event ${e.t}`);
  }
}

/** The model events a step stands for. `kill` and `restart` are the model's kill plus restart; an `fsEvent` stands for none. */
export function toModelEvents(step: ScenarioStep, m?: ModelState): ModelEvent[] | 'none' {
  const kind = Object.keys(step).find((k) => k !== 'peer' && k !== 'expect' && k !== 'expectFail')!;
  const arg = step[kind] as Record<string, unknown> | string | boolean;
  const file = (): number => Number((arg as { path: string }).path.match(/f(\d)\.qmd/)![1]);
  const ev = (t: string, f?: number) => [(f === undefined ? { t } : { t, f }) as ModelEvent];
  switch (kind) {
    case 'docEdit': return ev('collab', file());
    case 'write': return ev('diskEdit', file());
    case 'remove': return ev('absent', Number((arg as string).match(/f(\d)\.qmd/)![1]));
    case 'bufferOpen': return ev('bufOpen', file());
    case 'bufferType': return ev('bufType', file());
    case 'bufferSave': return ev('bufSave', file());
    case 'bufferClose': return ev('bufClose', file());
    case 'bufferRevert': return ev('revert', file());
    case 'bufferOverwrite': return ev('overwrite', file());
    case 'peerRegister': return ev('peerRegister', file());
    case 'sync': return ev('settle');
    case 'kill': case 'restart': return [{ t: 'kill' }, { t: 'restart' }];
    case 'git': {
      const g = arg as unknown as string[];
      if (g[0] === 'commit') return ev('commit');
      if (g[0] === 'switch') return ev('switch');
      if (g[0] === 'stash') return ev(g[1] === 'pop' ? 'stashPop' : 'stash');
      if (g[0] === 'reset') return ev('resetHard');
      if (g[0] === 'checkout') {
        const f = Number(g[3]!.match(/f(\d)\.qmd/)![1]);
        // `checkout HEAD -- file` is the model's `return` for an absent file and `restore` otherwise
        return ev(m && !Array.isArray(m.files[f]!.disk) ? 'return' : 'restore', f);
      }
      return 'none';
    }
    default: return 'none'; // fsEvent: the watcher's report of a step the model already counted
  }
}

/** Step kinds with no model event, so a scenario that holds one is compared at the settles only. */
export const NO_MODEL_EVENT = ['fsEvent', 'peerRelabel', 'writeBinary', 'git:update-index'] as const;

export function generate(seed: number, o: GenerateOptions = {}): Scenario {
  const files = o.files ?? 1;
  const length = o.length ?? 12;
  const rnd = prng(seed);
  // The save order comes from its own stream so that choosing it never moves the events the main stream picks (GS-28c).
  const orderRnd = prng(seed ^ 0x5a5a5a5a);
  const nextOrder = (): SaveOrder => (orderRnd() < 0.5 ? 'save-event-first' : 'watcher-first');
  const w: Walk = { m: initialModel(!!o.owner), branch: 'main', stashV: {}, pending: false };
  const steps = setupSteps();
  const body: ScenarioStep[] = [];
  for (let n = 0; n < length; n++) {
    const cands = [...Array(files).keys()]
      .flatMap((f) => Object.keys(WEIGHTS).filter((t) => !['commit', 'switch', 'stash', 'stashPop', 'resetHard', 'kill', 'restart', 'settle'].includes(t)).map((t) => ({ t, f }) as ModelEvent))
      .concat(['commit', 'switch', 'stash', 'stashPop', 'resetHard', ...(o.restarts === false ? [] : ['kill', 'restart']), 'settle'].map((t) => ({ t }) as ModelEvent))
      .filter((e) => realizable(w, e, files) && !(e.t === 'kill' && !w.m.alive));
    if (!cands.length) break;
    const total = cands.reduce((a, e) => a + WEIGHTS[e.t]!, 0);
    let r = rnd() * total;
    const e = cands.find((c) => (r -= WEIGHTS[c.t]!) < 0) ?? cands[cands.length - 1]!;
    // F2 needs the ordinary sync between two decisions: a decision after a decision gets a settle first.
    if (w.pending && TRIGGERS.has(e.t)) {
      body.push({ sync: true });
      w.m = settle(w.m);
      w.pending = false;
    }
    body.push(...stepsFor(w, e, e.t === 'bufSave' || e.t === 'overwrite' ? nextOrder() : 'save-event-first'));
    if (e.t === 'stash') for (let f = 0; f < 2; f++) if (dirty(w.m, f)) w.stashV[f] = w.m.files[f]!.head.v;
    if (e.t === 'switch') w.branch = w.branch === 'main' ? 'alt' : 'main';
    for (const me of e.t === 'kill' || e.t === 'restart' ? ([{ t: 'kill' }, { t: 'restart' }] as ModelEvent[]) : [e]) w.m = modelStep(w.m, me);
    if (e.t === 'settle') w.pending = false;
    else if (TRIGGERS.has(e.t)) w.pending = true;
  }
  body.push({ sync: true });
  return {
    id: `generated-${seed}`,
    title: `generated scenario, seed ${seed}`,
    peers: o.owner ? ['clone', 'owner'] : ['clone'],
    setup: steps.length,
    steps: [...steps, ...body],
  };
}
