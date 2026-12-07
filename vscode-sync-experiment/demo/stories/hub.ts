/**
 * The scripted hub story (DM7) for `hub-browser` and `hub-vscode-host`: four beats on one hub and one repository.
 * Each side's editor is a browser or a VS Code window (`Demo.kinds`); the checks read both through `Demo.shown`.
 */
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { expect } from '@playwright/test';
import { gitStatus, pausedIndicator } from '../../../q2-preview-spa/e2e/helpers/editor';
import type { Step } from '../src/driver';
import { Demo, PY_PAPER, R_PAPER } from '../src/demo';
import { EDITS } from '../src/journal-content';

export const disk = (d: Demo, rel: string) => readFileSync(path.join(d.journal, rel), 'utf8');
export const T = 30_000;
/** A file on Myra's disk with whitespace collapsed: typed paragraphs are hard-wrapped, so a needle may span lines. */
export const diskFlat = (d: Demo, rel: string) => disk(d, rel).replace(/\s+/g, ' ');

export async function until(what: string, f: () => boolean | Promise<boolean>, timeout = 30_000): Promise<void> {
  await expect.poll(async () => f(), { timeout, message: what }).toBe(true);
}

/**
 * `shows`, after bringing the row holding `anchor` into view: text lower in a long paper is rendered only while in view, and
 * the editor scrolls only if it has to (`Demo.scrollToRow`). Use an anchor that stays on the page, such as the end of the
 * paragraph an edit joined.
 */
export async function showsNear(d: Demo, who: 'host' | 'guest', anchor: string, needle: string): Promise<void> {
  await d.scrollToRow(who, anchor);
  await shows(d, who, needle);
}

/** Wait for an editor to show (or stop showing) `needle`. Monaco renders only the visible lines: needles are near the top. */
export async function shows(d: Demo, who: 'host' | 'guest', needle: string | RegExp, present = true): Promise<void> {
  let last = '';
  const test = (text: string) => (typeof needle === 'string' ? text.includes(needle) : needle.test(text));
  const poll = (timeout: number) =>
    until(
      `${who} editor ${present ? 'shows' : 'does not show'} ${needle}`,
      async () => {
        // Monaco wraps long lines, so a phrase can be split across rendered lines: compare with whitespace collapsed.
        last = (await d.shown(who)).replace(/\s+/g, ' ');
        return test(last) === present;
      },
      timeout,
    );
  try {
    const scans = present && typeof needle === 'string';
    if (scans) {
      // Monaco renders only the rows in view, and a small window shows few of them: give the text a moment to arrive,
      // then scroll down the paper until it is drawn rather than failing on a needle that is merely below the fold. The
      // text may arrive after one scan has passed it (a branch switch lands late), so scan again until the deadline.
      const deadline = Date.now() + T;
      for (;;) {
        const seen = await poll(2_000).then(() => true, () => false);
        if (seen || (await d.scrollUntilShown(who, test))) break;
        if (Date.now() > deadline) break;
      }
    }
    await poll(scans ? 5_000 : T);
  } catch (e) {
    // Keep the evidence: a screenshot of the window and the whole text read from it.
    const page = d.kinds[who] === 'vscode' ? d.vscode[who]?.page : (who === 'host' ? d.hostEditor : d.guestEditor)?.page;
    await page?.screenshot({ path: path.join(d.logs, `fail-${who}.png`) }).catch(() => {});
    writeFileSync(path.join(d.logs, `fail-${who}.txt`), last);
    throw new Error(`${(e as Error).message}\nthe ${who} editor showed: ${last.slice(0, 300)}`);
  }
}

export function hubStory(d: Demo): Step[] {
  let decisions = 0;
  const mark = async () => void (decisions = (await gitStatus(d.hubHttp)).decisions.length);
  const newDecision = async (kinds: string[]) =>
    (await gitStatus(d.hubHttp)).decisions.slice(decisions).some((x) => kinds.includes(x.kind));
  const guest: 'host' | 'guest' = 'guest';

  return [
    {
      id: 'start-hub',
      caption: 'Myra starts the hub on her journal, following git.',
      command: d.o.typedHub ? d.hubCommandLine() : undefined,
      action: async () => {
        if (d.o.typedHub) {
          await d.waitForHub();
          await d.openEditors();
        }
      },
      check: async () => {
        await shows(d, 'host', 'Fusion spectra');
        // Under --share Maurice has not joined yet: he needs the ticket first.
        if (!d.shares) await shows(d, 'guest', 'Fusion spectra');
        expect((await gitStatus(d.hubHttp)).tracking).toBe(d.o.hubGit === 'track');
      },
    },
    ...(d.shares ? shareSteps(d) : []),
    {
      id: 'maurice-types',
      caption: 'Maurice, the guest, types into his paper.',
      action: async () => {
        await d.typeUnder(guest, 'Introduction', EDITS.maurice);
        await mark();
      },
      check: async () => {
        await until("the hub wrote Maurice's text", () => diskFlat(d, PY_PAPER).includes(EDITS.mauriceNeedle));
        await shows(d, 'host', EDITS.mauriceNeedle);
      },
    },
    {
      id: 'commit',
      caption: 'Myra commits. Nothing swaps and no notice appears.',
      command: "git add -A && git commit -qm 'Spectra: motivate the periodogram'",
      check: async () => {
        // An untracked hub (the E8 control) records no decisions.
        if (d.o.hubGit === 'track') await until('the hub moved forward', () => newDecision(['moved-forward']));
        for (const who of ['host', 'guest'] as const) expect(await d.notices(who)).toBe(0);
        await shows(d, guest, EDITS.mauriceNeedle);
        await shows(d, 'host', EDITS.mauriceNeedle);
      },
    },
    {
      id: 'switch-feature',
      caption: 'Myra switches to the feature branch: the guests follow.',
      command: 'git switch feature',
      action: mark,
      check: async () => {
        await shows(d, 'host', 'After reanalysis');
        await until('the guest paper holds the new code', () => disk(d, PY_PAPER).includes('0.9 *'));
        await until('the guest saw the swap notice', async () => (await d.notices(guest)) === 1);
        await until('the corrigendum appeared on disk', () => disk(d, 'celia-2026-corrigendum-variance-components.qmd').length > 0);
        await until('the pilot study left the project', () => !d.git('ls-files').includes('rott-mildew'));
      },
    },
    {
      id: 'switch-main',
      caption: 'And back to main: everything reverses.',
      command: 'git switch main',
      action: mark,
      check: async () => {
        await shows(d, 'host', 'After reanalysis', false);
        await until('the guest paper holds the main code', () => disk(d, PY_PAPER).includes('0.6 *'));
        await until('the pilot study is back', () => disk(d, 'rott-mildew-2025-preliminary-fusion.qmd').length > 0);
      },
    },
    {
      id: 'guest-edit',
      caption: 'Maurice has an unsaved idea...',
      action: async () => {
        await d.typeUnder(guest, 'Introduction', EDITS.idea);
        await until('the hub wrote the idea', () => diskFlat(d, PY_PAPER).includes(EDITS.ideaNeedle));
        await mark();
      },
      check: async () => {
        await shows(d, guest, EDITS.ideaNeedle);
        await shows(d, 'host', EDITS.ideaNeedle);
      },
    },
    {
      id: 'reset-hard',
      caption: "...and Myra runs git reset --hard. The same document takes the committed text back, so the guest's edit disappears, and the status reports a discard.",
      command: 'git reset --hard -q',
      check: async () => {
        await shows(d, guest, EDITS.ideaNeedle, false);
        await shows(d, 'host', EDITS.ideaNeedle, false);
        await until('the status reports the discard (row 2, no flip)', async () => {
          const fresh = (await gitStatus(d.hubHttp)).decisions.slice(decisions);
          return fresh.some((x) => x.kind === 'discarded' && x.row === '2') && !fresh.some((x) => x.kind === 'flipped');
        });
      },
    },
    {
      id: 'rebase',
      caption: 'A rebase onto revision stops on a conflict: sync pauses.',
      command: 'git rebase revision',
      action: mark,
      check: async () => {
        await until('the hub paused', async () => (await gitStatus(d.hubHttp)).paused);
        if (d.kinds.host === 'browser') await expect(pausedIndicator(d.hostEditor!.page)).toBeVisible({ timeout: T });
        await shows(d, 'host', /<<<<<<<|>>>>>>>/, false);
      },
    },
    {
      id: 'resolve',
      caption: 'Myra keeps her wording and continues the rebase: one swap.',
      command: `git checkout --theirs ${R_PAPER} ${PY_PAPER} && git add -A && git rebase --continue`,
      check: async () => {
        await until('the hub resumed', async () => !(await gitStatus(d.hubHttp)).paused);
        if (d.kinds.host === 'browser') await expect(pausedIndicator(d.hostEditor!.page)).toHaveCount(0, { timeout: T });
        await shows(d, 'host', 'shows a reliable peak');
        await shows(d, guest, 'shows a reliable peak');
        await shows(d, 'host', EDITS.mauriceNeedle);
        await shows(d, guest, EDITS.mauriceNeedle);
        await shows(d, 'host', /<<<<<<<|>>>>>>>/, false);
      },
    },
    {
      id: 'maurice-retypes',
      caption: 'The rebase is over and sync is back: Maurice retypes the thought he lost, in different words, and it reaches Myra.',
      action: async () => {
        // After the Introduction's last paragraph: he scrolls down to the end of it and continues from there.
        await d.typeAfterRow(guest, EDITS.introEnd, EDITS.ideaAgain);
      },
      check: async () => {
        await until("the hub wrote Maurice's retyped thought", () => diskFlat(d, PY_PAPER).includes(EDITS.ideaAgainNeedle));
        await showsNear(d, 'host', EDITS.introEnd, EDITS.ideaAgainNeedle);
        await showsNear(d, guest, EDITS.introEnd, EDITS.ideaAgainNeedle);
        // The wording that was discarded stays gone.
        expect(diskFlat(d, PY_PAPER)).not.toContain(EDITS.ideaNeedle);
      },
    },
    {
      id: 'myra-replies',
      caption: 'Myra answers his question. Each has now seen the other type after the rebase: they have converged.',
      action: async () => {
        await d.typeAfter('host', EDITS.ideaAgain, EDITS.myraReply);
      },
      check: async () => {
        await until("the hub wrote Myra's reply", () => diskFlat(d, PY_PAPER).includes(EDITS.myraReplyNeedle));
        await showsNear(d, 'host', EDITS.introEnd, EDITS.myraReplyNeedle);
        await showsNear(d, guest, EDITS.introEnd, EDITS.myraReplyNeedle);
        // Both directions in the one file: Maurice's retyped question is still there beside it.
        await showsNear(d, guest, EDITS.introEnd, EDITS.ideaAgainNeedle);
      },
    },
  ];
}

/** `--share`: Myra reads the join string the hub printed and sends it; Maurice pastes it into his own terminal. */
export function shareTicketStep(d: Demo): Step {
  return {
    id: 'share-ticket',
    caption: 'The hub prints a join string for the shared session. Myra copies it and sends it to Maurice.',
    command: () => d.joinStringCommandLine(),
    check: async () => {
      expect(d.joinCommand).toMatch(/^q2 preview --join q2preview[a-z0-9]+$/);
      // Long enough that the echoed grep pattern cannot match.
      await d.waitOutput(/q2preview[a-z0-9]{40,}/, 'host', 15_000);
    },
  };
}

function shareSteps(d: Demo): Step[] {
  return [
    shareTicketStep(d),
    {
      id: 'guest-join',
      caption: 'Maurice pastes it into his terminal. His preview is a local proxy to her session, over an encrypted peer-to-peer tunnel.',
      command: () => d.guestPreviewCommandLine(),
      who: 'guest',
      paste: 'all', // sent by Myra, so it appears at once
      action: async () => {
        await d.waitForGuestPreview();
        await d.openGuestBrowser(d.guestPreviewUrl, PY_PAPER);
      },
      check: async () => {
        await shows(d, 'guest', 'Fusion spectra');
      },
    },
  ];
}
