/**
 * GS-28, the hot-exit revert notice, with a person doing the quit. Playwright cannot get VS Code to write a hot-exit backup (its
 * `app.close()` skips VS Code's quit path), so this sets the scene up and lets you quit VS Code yourself.
 *
 * Run from the repository root (a display is needed; takes a few minutes):
 *
 *   npm run test:e2e:cross -w quarto-hub-vscode -- hot-exit-manual
 *
 * It prints each step. In short: type into a.qmd without saving, quit VS Code with Cmd+Q (Ctrl+Q on Windows and Linux),
 * rewrite a.qmd on disk while VS Code is closed (case `equal`: append exactly what you typed; case `different`: any other
 * change), then `touch` the file the script names. VS Code relaunches on the same user-data dir. The script reports whether
 * the revert notice showed and whether the restored buffer was dirty. It asserts nothing about the notice: it is a measurement.
 */
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { test, type Page } from '@playwright/test';
import { NOTICE_REVERT_BUFFER } from '@quarto/quarto-git-epochs';
import { expect, read, Scene } from '../../helpers/cross-client';
import { ensureWasm } from '../../helpers/hub';
import { activeEditorText, openFile, toastText } from '../../helpers/palette';

let scene: Scene;
test.beforeAll(async () => {
  await ensureWasm();
});
test.beforeEach(() => {
  scene = new Scene();
});
test.afterEach(async () => {
  await scene.close().catch(() => {});
});

const say = (s: string) => process.stdout.write(`\n[hot-exit] ${s}\n`);
const REVERT_HINT = NOTICE_REVERT_BUFFER.split(/[.\n]/)[0] ?? NOTICE_REVERT_BUFFER;
const isDirty = async (page: Page) => (await page.locator('.tabs-container .tab.dirty').count()) > 0;

test('hot exit @manual @gs28: you quit, you rewrite the disk, the script reports the notice', async () => {
  test.setTimeout(30 * 60_000);
  const hub = await scene.trackingHub();
  const clone = await scene.clone(hub);
  await clone.peer.stop();
  const userData = await scene.dir('qhv-ud-manual-');
  const settings = { 'files.autoSave': 'off', 'files.hotExit': 'onExit' };

  const first = await scene.vscodeWindow(clone.dir, { userDataDir: userData, settings });
  await expect(first.page.locator('.statusbar')).toContainText('Quarto Hub: clone', { timeout: 60_000 });
  await openFile(first.page, 'a.qmd');
  await expect.poll(() => activeEditorText(first.page), { timeout: 60_000 }).toContain('Version MAIN of a.');
  say(`VS Code is open on ${clone.dir}.`);
  say('1. Type something at the end of a.qmd. Do not save. Remember exactly what you typed.');
  say('2. Quit VS Code: Cmd+Q (macOS) or Ctrl+Q (Windows, Linux).');
  await first.app.waitForEvent('close', { timeout: 20 * 60_000 });

  const backups = ((await fs.readdir(path.join(userData, 'Backups'), { recursive: true }).catch(() => [])) as string[]).filter(
    (f) => !/workspaces\.json|folders\.json/.test(f),
  );
  say(`Backup files under the user-data dir: ${backups.length} ${backups.length ? '(hot exit ran)' : '(NONE: hot exit did not run, the result will mean nothing)'}`);
  const go = path.join(userData, 'continue');
  say(`3. VS Code is closed. Edit ${path.join(clone.dir, 'a.qmd')} on disk now (see the file header for the two cases).`);
  say(`4. Then run:  touch ${go}`);
  await expect.poll(() => fs.access(go).then(() => true, () => false), { timeout: 20 * 60_000, intervals: [1000] }).toBe(true);

  const second = await scene.vscodeWindow(clone.dir, { userDataDir: userData, settings });
  await expect(second.page.locator('.statusbar')).toContainText('Quarto Hub: clone', { timeout: 60_000 });
  let shown = false;
  for (let i = 0; i < 40 && !shown; i++) {
    shown = (await toastText(second.page)).includes(REVERT_HINT);
    if (!shown) await second.page.waitForTimeout(500);
  }
  const restored = await activeEditorText(second.page).catch(() => '(a.qmd is not the active editor)');
  say(`RESULT ${process.platform}: revert notice shown=${shown}; restored buffer dirty=${await isDirty(second.page)}; ` +
    `buffer ends with: ${JSON.stringify(restored.slice(-60))}; disk ends with: ${JSON.stringify(((await read(clone.dir, 'a.qmd')) ?? '').slice(-60))}`);
  say('Spurious means: notice shown=true while the buffer and disk end with the same text. Paste this RESULT line back to the agent.');
  test.info().annotations.push({ type: 'hot-exit', description: `notice shown=${shown}` });
});
