import { describe, expect, it } from 'vitest';
import { runStory, StoryFailure, type DriverEnv, type Step } from '../../src/driver';
import { createHandoff } from '../../src/handoff';

function fakeEnv() {
  const calls: string[] = [];
  const log: any[] = [];
  const env: DriverEnv = {
    caption: (t) => void calls.push(`caption:${t}`),
    type: async (c) => void calls.push(`type:${c}`),
    fail: (t) => void calls.push(`fail:${t}`),
    sleep: async (ms) => void calls.push(`sleep:${ms}`),
    waitKey: async () => void calls.push('key'),
    log: (e) => void log.push(e),
  };
  return { env, calls, log };
}
const story = (checks: (() => Promise<void>)[] = []): Step[] => [
  { id: 's1', caption: 'one', command: 'git switch feature', check: checks[0] ?? (async () => {}) },
  { id: 's2', caption: 'two', action: async () => void 0, check: checks[1] ?? (async () => {}) },
];

describe('driver (DM4)', () => {
  it('auto holds the dwell after each passing check', async () => {
    const { env, calls } = fakeEnv();
    await runStory(story(), env, { pace: 'auto', dwellMs: 1500, fast: false });
    expect(calls).toEqual(['caption:one', 'type:git switch feature', 'sleep:1500', 'caption:two', 'sleep:1500']);
  });

  it('key waits for a key after each passing check', async () => {
    const { env, calls } = fakeEnv();
    await runStory(story(), env, { pace: 'key', dwellMs: 1500, fast: false });
    expect(calls).toEqual(['caption:one', 'type:git switch feature', 'key', 'caption:two', 'key']);
  });

  it('--fast skips captions, dwell, and key wait but still runs every command and check', async () => {
    const { env, calls } = fakeEnv();
    let checked = 0;
    await runStory(story([async () => void checked++, async () => void checked++]), env, { pace: 'auto', dwellMs: 1500, fast: true });
    expect(calls).toEqual(['type:git switch feature']);
    expect(checked).toBe(2);
  });

  it('the first failed check stops the run and writes the failure to the terminal', async () => {
    const { env, calls, log } = fakeEnv();
    const s = story([async () => { throw new Error('guest never swapped'); }]);
    await expect(runStory(s, env, { pace: 'auto', dwellMs: 10, fast: false })).rejects.toBeInstanceOf(StoryFailure);
    expect(calls).toContain('fail:s1: guest never swapped');
    expect(calls.some((c) => c.startsWith('caption:two'))).toBe(false);
    expect(log.at(-1)).toMatchObject({ id: 's1', result: 'fail' });
  });

  it('the step log matches the story: id, caption, command, result, in order', async () => {
    const { env, log } = fakeEnv();
    await runStory(story(), env, { pace: 'auto', dwellMs: 0, fast: true });
    expect(log).toEqual([
      expect.objectContaining({ id: 's1', caption: 'one', command: 'git switch feature', result: 'pass' }),
      expect.objectContaining({ id: 's2', caption: 'two', result: 'pass' }),
    ]);
  });

  it('hands a step\'s paste setting to the environment (default left to it)', async () => {
    const seen: (string | undefined)[] = [];
    const { env } = fakeEnv();
    env.type = async (_c, _w, paste) => void seen.push(paste);
    await runStory(
      [
        { id: 'a', caption: 'a', command: 'x', check: async () => {} },
        { id: 'b', caption: 'b', command: 'y', paste: 'all', check: async () => {} },
      ],
      env,
      { pace: 'auto', dwellMs: 0, fast: true },
    );
    expect(seen).toEqual([undefined, 'all']);
  });

  describe('handoff (plan 6.1)', () => {
    const three: Step[] = [
      { id: 's1', caption: 'one', command: 'a', check: async () => {} },
      { id: 's2', caption: 'two', command: 'b', check: async () => {} },
      { id: 's3', caption: 'three', command: 'c', check: async () => {} },
    ];

    it('in key pace a handoff press ends the story at the step boundary and reports the last finished step', async () => {
      const { env, calls } = fakeEnv();
      const h = createHandoff();
      env.handoff = h;
      env.waitKey = async () => {
        calls.push('key');
        await new Promise((r) => setTimeout(r, 0));
        h.onInput('\x1d'); // the viewer presses the handoff key while the story waits after s1
        await h.waitKey(); // the advance wait never ends: the handoff key is not the advance key
      };
      const r = await runStory(three, env, { pace: 'key', dwellMs: 0, fast: false });
      expect(r).toStrictEqual({ handedOff: true, handoffAfter: 's1' });
      expect(calls).toEqual(['caption:one', 'type:a', 'key']);
    });

    it('in auto pace the key is honored during the dwell', async () => {
      const { env, calls } = fakeEnv();
      const h = createHandoff();
      env.handoff = h;
      env.sleep = async (ms) => {
        calls.push(`sleep:${ms}`);
        h.onInput('\x1d');
        await new Promise(() => {}); // the dwell would never end by itself
      };
      const r = await runStory(three, env, { pace: 'auto', dwellMs: 1000, fast: false });
      expect(r).toStrictEqual({ handedOff: true, handoffAfter: 's1' });
      expect(calls).toEqual(['caption:one', 'type:a', 'sleep:1000']);
    });

    it('a press during a step takes effect at that step\'s boundary, never mid-step', async () => {
      const { env, calls } = fakeEnv();
      const h = createHandoff();
      env.handoff = h;
      const steps: Step[] = [
        { id: 's1', caption: 'one', command: 'a', check: async () => {} },
        {
          id: 's2',
          caption: 'two',
          command: 'b',
          check: async () => {
            h.onInput('\x1d'); // pressed while s2 is still checking
            await new Promise((r) => setTimeout(r, 5));
            calls.push('s2 check done');
          },
        },
        { id: 's3', caption: 'three', command: 'c', check: async () => {} },
      ];
      const r = await runStory(steps, env, { pace: 'auto', dwellMs: 0, fast: false });
      expect(r).toStrictEqual({ handedOff: true, handoffAfter: 's2' });
      expect(calls).toContain('s2 check done');
      expect(calls.some((c) => c.startsWith('caption:three'))).toBe(false);
    });

    it('a press before the first step hands over before anything runs', async () => {
      const { env, calls } = fakeEnv();
      const h = createHandoff();
      h.onInput('\x1d');
      env.handoff = h;
      const r = await runStory(three, env, { pace: 'auto', dwellMs: 0, fast: false });
      expect(r).toStrictEqual({ handedOff: true, handoffAfter: undefined });
      expect(calls).toEqual([]);
    });

    it('a story that finishes before any press ends as before', async () => {
      const { env } = fakeEnv();
      env.handoff = createHandoff();
      const r = await runStory(three, env, { pace: 'auto', dwellMs: 0, fast: false });
      expect(r).toStrictEqual({});
    });

    it('a failed step still ends the run with a failure, even after a press', async () => {
      const { env } = fakeEnv();
      const h = createHandoff();
      env.handoff = h;
      const steps: Step[] = [
        {
          id: 'bad',
          caption: 'bad',
          check: async () => {
            h.onInput('\x1d');
            throw new Error('nope');
          },
        },
      ];
      await expect(runStory(steps, env, { pace: 'auto', dwellMs: 0, fast: false })).rejects.toBeInstanceOf(StoryFailure);
    });
  });
});
