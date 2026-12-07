/** The scripted driver (DM4): caption, type, check, pace; stop at the first failed check. */

export interface Step {
  id: string;
  caption: string;
  /** Typed into a terminal at a human pace (the host's unless `who` says otherwise). */
  command?: string | (() => string);
  who?: 'host' | 'guest';
  /** `all`: the command was copied, so it appears at once; default `auto` pastes only long tokens. */
  paste?: 'auto' | 'all' | 'none';
  /** A non-terminal action (a click in an editor, a command palette entry). */
  action?: () => Promise<void>;
  /** A retrying check; throws when the effect does not appear in time. */
  check: () => Promise<void>;
}

export interface DriverEnv {
  caption(text: string): void;
  type(command: string, who?: 'host' | 'guest', paste?: 'auto' | 'all' | 'none'): Promise<void>;
  /** Show a failure in the terminal. */
  fail(text: string): void;
  sleep(ms: number): Promise<void>;
  waitKey(): Promise<void>;
  /** The handoff key (plan 6.1); absent in runs that cannot be handed over (`--fast`, tests). */
  handoff?: { requested(): boolean; wait(): Promise<void> };
  log(entry: { id: string; caption: string; command?: string; result: 'pass' | 'fail'; error?: string; at: string }): void;
}

export interface DriverOptions {
  pace: 'auto' | 'key';
  dwellMs: number;
  /** No captions, no pacing; every command and check still runs. */
  fast: boolean;
}

export class StoryFailure extends Error {
  constructor(readonly stepId: string, message: string) {
    super(`${stepId}: ${message}`);
  }
}

/** What a story run ended with. `handoffAfter` is set when the viewer left the story (the id of the last finished step; absent before the first). */
export interface StoryResult {
  /** The viewer left the story with the handoff key. */
  handedOff?: true;
  handoffAfter?: string;
}

/** Wait for `p`, or for the handoff key; true when the key came first. */
async function orHandoff(env: DriverEnv, p: Promise<void>): Promise<boolean> {
  if (!env.handoff) return p.then(() => false);
  return Promise.race([p.then(() => false), env.handoff.wait().then(() => true)]);
}

export async function runStory(steps: Step[], env: DriverEnv, o: DriverOptions): Promise<StoryResult> {
  let last: string | undefined;
  for (const s of steps) {
    // The handoff is honored only between steps, so the windows and the hub are in a consistent state.
    if (env.handoff?.requested()) return { handedOff: true, handoffAfter: last };
    const command = typeof s.command === 'function' ? s.command() : s.command;
    const entry = { id: s.id, caption: s.caption, command, at: new Date().toISOString() };
    if (!o.fast) env.caption(s.caption);
    try {
      if (command !== undefined) await env.type(command, s.who ?? 'host', s.paste);
      if (s.action) await s.action();
      await s.check();
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      env.log({ ...entry, result: 'fail', error: msg });
      env.fail(`${s.id}: ${msg}`);
      throw new StoryFailure(s.id, msg);
    }
    env.log({ ...entry, result: 'pass' });
    last = s.id;
    if (env.handoff?.requested()) return { handedOff: true, handoffAfter: last };
    if (!o.fast) {
      const handedOff = await orHandoff(env, o.pace === 'key' ? env.waitKey() : env.sleep(o.dwellMs));
      if (handedOff) return { handedOff: true, handoffAfter: last };
    }
  }
  return {};
}
