/**
 * GS-25b, the real-VS-Code notice scenes: the owner's `git stash` of a browser edit (a row 2 discard on the hub) shows
 * `NOTICE_OWNER_DISCARDED_ONE` in a mirror, an editor-only, and a clone window that were open before the stash; a clone
 * peer's own stash shows `NOTICE_STOPPED_SYNCING_ONE`; and a dirty buffer that git replaced gets the refused-save error
 * with `NOTICE_REVERT_BUFFER`, then File > Revert File makes the next save succeed.
 *
 * The unit tests are the only automatic coverage of the notices: `vscode-extension-e2e.yml` is `workflow_dispatch` only
 * and `continue-on-error: true`, so nothing here gates a merge. Run by hand:
 * `npm run test:e2e:cross -w quarto-hub-vscode -- discard-notices` (a display is needed for the VS Code window).
 * The revert check was measured on macOS only (spike 3 and the 2026-12-01 revert check).
 *
 * A folder window passes no open document to `discardNotice`, so one discarded file reads "to 1 file". A window opened
 * after the stash shows no notice (decision AY): every window here is opened first.
 */
import { execFileSync } from 'node:child_process';
import { test, type Page } from '@playwright/test';
import { NOTICE_OWNER_DISCARDED_ONE, NOTICE_REVERT_BUFFER, NOTICE_STOPPED_SYNCING_ONE } from '@quarto/quarto-git-epochs';
import { MAIN_FILES } from '../../../../q2-preview-spa/e2e/helpers/gitRepo';
import { decision, expect, expectFile, read, Scene } from '../../helpers/cross-client';
import { ensureWasm } from '../../helpers/hub';
import { activeEditorText, openFile, runCommand, toastText } from '../../helpers/palette';
import { typeInEditor } from '../../../../q2-preview-spa/e2e/helpers/editor';
import { createProjectFolder } from '../../../src/core/create-folder';
import { bindFolder } from '../../../src/core/join';

let scene: Scene;
test.beforeAll(async () => {
  await ensureWasm();
});
test.beforeEach(() => {
  scene = new Scene();
});
test.afterEach(async () => {
  await scene.close();
});

const git = (cwd: string, ...args: string[]) => execFileSync('git', args, { cwd, encoding: 'utf8', env: { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null' } });
const statusText = (page: Page) => page.locator('.statusbar');

/** The owner types in a browser (so the hub's disk is dirty), then stashes: a row 2 discard on the hub. */
async function ownerStashes(hub: Awaited<ReturnType<Scene['trackingHub']>>, windowsHold: () => Promise<void>): Promise<void> {
  const guest = await scene.guest(hub.handle.url, 'a.qmd');
  await typeInEditor(guest.page, 'OWNER-DIRTY ');
  await expectFile(hub.dir, 'a.qmd', (t) => !!t && t.includes('OWNER-DIRTY'), 'the browser edit reaches the hub disk');
  await windowsHold();
  const before = (await (await fetch(new URL('api/preview/git-status', hub.handle.url))).json()).decisions.length;
  hub.repo.git('stash');
  const status = await decision(hub.handle.url, ['discarded']);
  expect(status.decisions.slice(before).some((d) => d.kind === 'discarded' && d.row === '2')).toBe(true);
}

test('N1 @exploratory: the owner stashes a browser edit: a mirror window shows "to 1 file"', async () => {
  const hub = await scene.trackingHub();
  // The folder the extension's own Join makes.
  const mirror = { dir: await createProjectFolder(hub.indexDocId, await scene.dir('ge25b-mirror-'), { appendLine() {} }, { syncServer: hub.wsUrl }) };
  const { page } = await scene.vscodeWindow(mirror.dir);
  await expect(statusText(page)).toContainText('Quarto Hub: mirror', { timeout: 60_000 });
  await ownerStashes(hub, async () => {
    await expectFile(mirror.dir, 'a.qmd', (t) => !!t && t.includes('OWNER-DIRTY'), 'the mirror holds the edit');
  });
  await expect.poll(() => toastText(page), { timeout: 60_000, message: 'the owner-discard notice' }).toContain(NOTICE_OWNER_DISCARDED_ONE);
});

test('N2 @exploratory: the owner stashes a browser edit: an editor-only window on the hub folder shows "to 1 file"', async () => {
  const hub = await scene.trackingHub();
  await bindFolder({ root: hub.dir, indexDocId: hub.indexDocId, syncServer: hub.wsUrl, mode: 'editor-only', hubRoot: hub.dir });
  const { page } = await scene.vscodeWindow(hub.dir);
  await expect(statusText(page)).toContainText('Quarto Hub: editor only', { timeout: 60_000 });
  await ownerStashes(hub, async () => {
    await openFile(page, 'a.qmd');
    await expect.poll(() => activeEditorText(page), { timeout: 60_000 }).toContain('OWNER-DIRTY');
  });
  await expect.poll(() => toastText(page), { timeout: 60_000, message: 'the owner-discard notice' }).toContain(NOTICE_OWNER_DISCARDED_ONE);
});

test('N3 @exploratory: the owner stashes a browser edit: a clone window shows "to 1 file"', async () => {
  const hub = await scene.trackingHub();
  const clone = await scene.clone(hub);
  await clone.peer.stop();
  const { page } = await scene.vscodeWindow(clone.dir);
  await expect(statusText(page)).toContainText('Quarto Hub: clone', { timeout: 60_000 });
  await ownerStashes(hub, async () => expectFile(clone.dir, 'a.qmd', (t) => !!t && t.includes('OWNER-DIRTY'), 'the clone holds the edit'));
  await expect.poll(() => toastText(page), { timeout: 60_000, message: 'the owner-discard notice' }).toContain(NOTICE_OWNER_DISCARDED_ONE);
});

test('N4 @exploratory: a clone peer that stashes its own changes is told its file stopped syncing', async () => {
  const hub = await scene.trackingHub();
  const guest = await scene.guest(hub.handle.url, 'a.qmd');
  const clone = await scene.clone(hub);
  await clone.peer.stop();
  const { page } = await scene.vscodeWindow(clone.dir);
  await expect(statusText(page)).toContainText('Quarto Hub: clone', { timeout: 60_000 });
  await typeInEditor(guest.page, 'CLONE-DIRTY ');
  await expectFile(clone.dir, 'a.qmd', (t) => !!t && t.includes('CLONE-DIRTY'), 'the clone holds the edit');
  git(clone.dir, 'stash');
  await expectFile(clone.dir, 'a.qmd', (t) => t === MAIN_FILES['a.qmd'], 'the stash restored HEAD on the clone disk');
  await expect.poll(() => toastText(page), { timeout: 60_000, message: 'the stopped-syncing notice' }).toContain(NOTICE_STOPPED_SYNCING_ONE);
});

test('N5 @exploratory: a dirty buffer that git replaced cannot be saved until File > Revert File', async () => {
  const hub = await scene.trackingHub();
  const clone = await scene.clone(hub);
  await clone.peer.stop();
  const { page } = await scene.vscodeWindow(clone.dir);
  await expect(statusText(page)).toContainText('Quarto Hub: clone', { timeout: 60_000 });
  await openFile(page, 'a.qmd');
  await expect.poll(() => activeEditorText(page), { timeout: 60_000 }).toContain('Version MAIN of a.');
  const save = () => page.keyboard.press(process.platform === 'darwin' ? 'Meta+S' : 'Control+S');
  const typeAtEnd = async (text: string) => {
    await page.locator('.editor-instance .monaco-editor').first().click();
    await page.keyboard.press(process.platform === 'darwin' ? 'Meta+End' : 'Control+End');
    await page.keyboard.type(text);
  };
  // Save one edit so the file differs from HEAD on disk (the stash then has something to discard), then leave a second
  // edit unsaved: the buffer is dirty when git rewrites the file underneath it.
  await typeAtEnd('SAVED ');
  await save();
  await expectFile(clone.dir, 'a.qmd', (t) => !!t && t.includes('SAVED'), 'the saved edit is on the clone disk');
  await typeAtEnd('UNSAVED ');
  git(clone.dir, 'stash');
  await expectFile(clone.dir, 'a.qmd', (t) => t === MAIN_FILES['a.qmd'], 'the stash restored HEAD on the clone disk');
  // The clone stopped syncing the file (the stash made its disk differ from the document) and the detach notice shows.
  await expect.poll(() => toastText(page), { timeout: 60_000, message: 'the stopped-syncing notice' }).toContain(NOTICE_STOPPED_SYNCING_ONE);
  // Decision AC says `NOTICE_REVERT_BUFFER` shows too, once per decision, for a dirty buffer. Measured 2026-12-03 on
  // macOS: it did not show here (see the plan's "Notes from the run"), so this is a soft check that reports the gap
  // and lets the revert flow below still run.
  expect.soft(await toastText(page), 'NOTICE_REVERT_BUFFER shows for the dirty buffer').toContain('Git replaced a.qmd while it had unsaved changes');
  // The save of the dirty buffer is refused (spike 3): VS Code shows its own error.
  await save();
  await expect.poll(() => toastText(page), { timeout: 30_000, message: 'the refused-save error' }).toMatch(/Failed to save/i);
  await runCommand(page, 'File: Revert File');
  await expect.poll(() => activeEditorText(page), { timeout: 30_000 }).not.toContain('UNSAVED');
  await typeAtEnd('AFTER-REVERT ');
  await save();
  await expectFile(clone.dir, 'a.qmd', (t) => !!t && t.includes('AFTER-REVERT'), 'the save after the revert succeeds');
});
