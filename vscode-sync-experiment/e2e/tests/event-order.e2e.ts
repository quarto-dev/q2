/**
 * GS-28, the order of the save event and the file watcher in a real VS Code (a manual item, automated).
 *
 * The clone peer's bound-file backstop (GS-13b) depends on whether `onDidSaveTextDocument` fires before or after the
 * file watcher reports the written file. `FakeBufferHost.save` takes the order as a parameter and defaults to
 * `watcher-first`. This test types in a file, saves it, and records which of the two VS Code fires first and the gap,
 * ten times for a clean save and ten times for a save right after a git rewrite of the file. A test-only extension
 * (`fixtures/event-trace`) logs both events with one clock; it is VS Code's own order, so no hub or binding is needed.
 *
 * It is a measurement: it asserts that every iteration saw both events, never which came first. The summary goes to the
 * log (`EVENT-ORDER ...`) and to the test annotations. If the order differs from the fake's default, the contract's
 * buffer rule and `FakeBufferHost.save`'s default change (an inserted fix plan after GS-28).
 */
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { performance } from 'node:perf_hooks';
import { fileURLToPath } from 'node:url';
import { expect, test } from '@playwright/test';
import { git, makeGitRepo } from '../helpers/git';
import { tempDir } from '../helpers/hub';
import { launchVscode, type RunningVscode } from '../helpers/launch';
import { activeEditorText, openFile } from '../helpers/palette';

const here = path.dirname(fileURLToPath(import.meta.url));
const TRACE_EXTENSION = path.resolve(here, '..', 'fixtures', 'event-trace');
const RUNS = 10;
const now = () => performance.timeOrigin + performance.now();

let vscode: RunningVscode | undefined;
test.afterEach(async () => {
  await vscode?.close();
  vscode = undefined;
});

interface Ev {
  t: number;
  ev: string;
  name: string;
}
async function events(traceFile: string): Promise<Ev[]> {
  const text = await fs.readFile(traceFile, 'utf8').catch(() => '');
  return text
    .split('\n')
    .filter(Boolean)
    .map((l) => {
      const [t = '0', ev = '', name = ''] = l.split('\t');
      return { t: Number(t), ev, name };
    });
}

test('the save event and the file watcher: which fires first, ten times clean and ten times after a git rewrite', async () => {
  test.setTimeout(600_000);
  const { dir } = await makeGitRepo({ 'a.qmd': '# A\n\nbase\n' });
  const traceFile = path.join(await tempDir('qhv-trace-'), 'events.log');
  vscode = await launchVscode({
    workspace: dir,
    env: { QHV_TRACE_FILE: traceFile },
    extraExtensionPaths: [TRACE_EXTENSION],
    // Saves here are the keystroke's own; the default afterDelay autosave would add saves of its own.
    settings: { 'files.autoSave': 'off' },
  });
  const { page } = vscode;
  await expect.poll(async () => (await events(traceFile)).some((e) => e.ev === 'ready'), { timeout: 60_000, message: 'the trace extension activated' }).toBe(true);
  await openFile(page, 'a.qmd');
  await expect.poll(() => activeEditorText(page), { timeout: 30_000 }).toContain('base');
  const mod = process.platform === 'darwin' ? 'Meta' : 'Control';

  // The first event of each kind for a.qmd after `mark`, once both have arrived.
  const bothAfter = async (mark: number) => {
    let found: { save: Ev; watch: Ev } | undefined;
    await expect
      .poll(
        async () => {
          const evs = (await events(traceFile)).filter((e) => e.t > mark && e.name === 'a.qmd');
          const save = evs.find((e) => e.ev === 'save');
          const watch = evs.find((e) => e.ev === 'watch:change' || e.ev === 'watch:create');
          found = save && watch ? { save, watch } : undefined;
          return !!found;
        },
        { timeout: 20_000, message: 'both the save event and the watcher event arrived' },
      )
      .toBe(true);
    return found!;
  };
  const typeAndSave = async (text: string) => {
    await page.locator('.editor-instance .monaco-editor').first().click();
    await page.keyboard.press(`${mod}+End`);
    await page.keyboard.type(text);
    await page.keyboard.press(`${mod}+S`);
  };

  const gaps: Record<'clean' | 'after-rewrite', number[]> = { clean: [], 'after-rewrite': [] };
  for (let i = 0; i < RUNS; i++) {
    const mark = now();
    await typeAndSave(`clean${i} `);
    const { save, watch } = await bothAfter(mark);
    gaps.clean.push(watch.t - save.t);
  }
  for (let i = 0; i < RUNS; i++) {
    // Leave the file different from HEAD, rewrite it with git, wait for VS Code to take the new text, then save at once.
    const dirty = now();
    await typeAndSave(`pre${i} `);
    await bothAfter(dirty);
    const rewrite = now();
    await git(dir, 'checkout', '--', 'a.qmd');
    await expect.poll(async () => (await events(traceFile)).some((e) => e.t > rewrite && e.name === 'a.qmd' && e.ev.startsWith('watch:')), { timeout: 20_000 }).toBe(true);
    await expect.poll(() => activeEditorText(page), { timeout: 20_000 }).not.toContain(`pre${i}`);
    const mark = now();
    await typeAndSave(`after${i} `);
    const { save, watch } = await bothAfter(mark);
    gaps['after-rewrite'].push(watch.t - save.t);
  }

  const lines = (Object.keys(gaps) as Array<keyof typeof gaps>).map((k) => {
    const g = gaps[k];
    const saveFirst = g.filter((x) => x > 0).length;
    const sorted = [...g].sort((a, b) => a - b);
    return `${k}: save-event-first ${saveFirst}/${g.length}, watcher-first ${g.length - saveFirst}/${g.length}; watcher minus save (ms) min ${sorted[0]?.toFixed(1)}, median ${sorted[Math.floor(g.length / 2)]?.toFixed(1)}, max ${sorted[g.length - 1]?.toFixed(1)}`;
  });
  const summary = `EVENT-ORDER ${process.platform} VS Code ${process.env.QUARTO_HUB_E2E_VSCODE_VERSION ?? 'pinned'}: ${lines.join(' | ')}`;
  process.stdout.write(`${summary}\n`);
  test.info().annotations.push({ type: 'event-order', description: summary });
});
