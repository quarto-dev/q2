/** The launcher (`npm run demo -w quarto-hub-vscode -- --preset hub-browser [options]`). */
import { createInterface } from 'node:readline';
import { Demo, defaultOptions } from './demo';
import { runStory, StoryFailure, type DriverEnv, type StoryResult } from './driver';
import { createHandoff } from './handoff';
import { storyFor } from '../stories';
import { endPlan } from './ending';
import { parseLauncherArgs } from './launcher-args';
import { timeoutDue } from './timeout';

const USAGE = `usage: npm run demo -w quarto-hub-vscode -- [options]
  --preset hub-browser|hub-vscode-host|hub-vscode-clone|vscode-share   (default hub-browser)
  --play                 run the scripted story (default: free play)
  --pace auto|key        pacing of the story (default auto)
  --dwell <ms>           dwell in auto pace (default 2500)
  --captions inline|strip|both|off   (default inline)
  --narration inline|strip|both|off  (default strip)
  --fast                 no pacing, no captions, every check (implies --play); every window is still shown
  --headless             do not show the browser windows (unattended runs; the tests always use it)
  --exit                 end the run when the story ends instead of staying up for free play (exit code 0, or 1 if a
                         step failed), so stories can run one after another without Ctrl-C
While a paced story plays without --exit, Ctrl-] in the host terminal (click it first) leaves the story at the end of the current step and
keeps every window for free play.
  --linger <ms>          with --exit: how long to leave the windows up first (default 5000)
  --timeout <seconds>    end the run this long after the first editor window is up, whatever the story is doing
                         (teardown as usual, exit code 0): a quick boot-look-quit cycle for repeating a run
  --screen <n>           monitor to place windows on (default 0)
  --display <WxH>        simulate a display of this full size (for example 1440x900) instead of reading the screen;
                         below 1440x900 the demo warns and still runs
  --seed <n>             seed of the typing tempo (default 1); one seed repeats a recorded run
  --root <dir>           demo root directory
`;

/** `handoff`: honor Ctrl-] in the host terminal (plan 6.1). The launcher turns it off with `--exit` and `--fast`, which end the run by themselves. */
export async function playStory(d: Demo, o: { handoff?: boolean } = {}): Promise<StoryResult> {
  const handoff = o.handoff && !d.o.fast ? createHandoff() : undefined;
  const keyWaiters: (() => void)[] = [];
  d.hostTerminal.onInput((data) => {
    if (handoff) return handoff.onInput(data);
    keyWaiters.splice(0).forEach((f) => f());
  });
  if (handoff) {
    const hint = 'Click this terminal and press Ctrl-] to leave the story and keep the windows';
    console.log(hint);
    d.say('narration', hint);
  }
  const env: DriverEnv = {
    caption: (t) => d.say('caption', t),
    type: (c, who) => d.type(c, who),
    fail: (t) => {
      // The tail of each terminal goes in the log, so a failed run can be read afterward.
      d.record('story', 'terminal-tail', t, { host: d.hostTerminal.output().slice(-1500), guest: d.guestTerminal?.output().slice(-1500) });
      d.say('warning', `FAILED ${t}`);
    },
    sleep: (ms) => new Promise((r) => setTimeout(r, ms)),
    waitKey: () => (handoff ? handoff.waitKey() : new Promise<void>((r) => keyWaiters.push(r))),
    handoff,
    log: (e) => d.record('story', e.result, e.id, e),
  };
  try {
    const result = await runStory(storyFor(d), env, { pace: d.o.pace, dwellMs: d.o.dwellMs, fast: d.o.fast });
    if (result.handedOff) {
      d.record('story', 'handoff', result.handoffAfter ?? 'start');
      d.clearStrip(); // the hint no longer applies
      d.say('narration', result.handoffAfter ? `You left the story after ${result.handoffAfter}. The windows are yours.` : 'You left the story before the first step. The windows are yours.');
    } else if (handoff) d.clearStrip();
    return result;
  } finally {
    handoff?.end(); // Ctrl-] is ordinary input again once the story is over
  }
}

function handoff_message(r: StoryResult): string {
  if (!r.handedOff) return 'story finished';
  return r.handoffAfter ? `story left after step ${r.handoffAfter}; the windows stay up for free play` : 'story left before the first step; the windows stay up for free play';
}

async function main() {
  const a = parseLauncherArgs(process.argv.slice(2));
  if (a.help) return void console.log(USAGE);
  const { preset, play } = a;
  const d = await Demo.create(defaultOptions(a.options));
  let code = 0;
  try {
    await d.openHostTerminal();
    if (play && d.kinds.host === 'vscode') await d.openHostVscodeEarly();
    if (!play) {
      if (preset === 'vscode-share') {
        await d.startQhubProcess();
        await d.vscodeShareAll();
      } else {
        await d.startHubProcess();
        await d.openEditors();
      }
    }
    d.startObserver();
    if (a.timeoutSeconds !== undefined) {
      const secs = a.timeoutSeconds;
      const timer = setInterval(() => {
        if (!timeoutDue(d.editorUpAt, Date.now(), secs)) return;
        clearInterval(timer);
        d.record('demo', 'timeout', `--timeout ${secs}s reached: ending the run`);
        console.log(`--timeout ${secs}s reached: ending the run`);
        void d.stop().finally(() => process.exit(0));
      }, 250);
      timer.unref();
    }
    console.log(`demo root: ${d.root}\nevent log: ${d.logs}/events.jsonl\nhub: ${d.hubUrl || '(started by the story)'}`);
    if (play) {
      const result = await playStory(d, { handoff: !a.exit });
      await d.recordFinalState();
      console.log(handoff_message(result));
    }
    const end = endPlan({ play, fast: !!a.options.fast, exit: a.exit, linger: a.linger });
    if (end.lingerMs > 0) {
      console.log(`leaving the windows up for ${Math.round(end.lingerMs / 1000)} s, then ending`);
      await new Promise((r) => setTimeout(r, end.lingerMs));
    }
    if (end.hold) {
      console.log('running; type reset and Enter to restore the starting state, Ctrl-C to stop');
      const rl = createInterface({ input: process.stdin });
      rl.on('line', (line) => {
        if (line.trim() !== 'reset') return;
        void d.reset().then(
          () => console.log('the journal has been restored to its starting state'),
          (e) => console.error('reset failed:', e),
        );
      });
      await new Promise<void>((r) => process.once('SIGINT', () => r()));
      rl.close();
    }
  } catch (e) {
    code = 1;
    console.error(e instanceof StoryFailure ? `story failed: ${e.message}` : e);
  } finally {
    await d.stop();
  }
  process.exit(code);
}

if (process.argv[1] && import.meta.url === new URL(`file://${process.argv[1]}`).href) void main();
