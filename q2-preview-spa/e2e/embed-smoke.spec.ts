import { test, expect, type Page } from '@playwright/test';
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import {
  isEmbedBuilt,
  startJoinGuest,
  startPreviewServer,
  type JoinGuestHandle,
  type PreviewServerHandle,
} from './helpers/previewServer';

const FILES = [
  { path: 'index.qmd', content: '# Smoke home\n\nOriginal source.\n\n[Other page](other.qmd)\n' },
  { path: 'other.qmd', content: '# Other page\n\nOther source.\n' },
];

let host: PreviewServerHandle | undefined;
let guest: JoinGuestHandle | undefined;
test.afterEach(async () => {
  await guest?.stop();
  await host?.stop();
  guest = host = undefined;
});

async function startHost({ allowEdit = false, share = false } = {}) {
  host = await startPreviewServer({ fixtureFiles: FILES, ui: 'editor', allowEdit, share });
  test.skip(!(await isEmbedBuilt(host)), 'q2 was built without the hub-client embed (placeholder)');
  return host;
}

const treeItem = (page: Page, name: string) =>
  page.getByRole('treeitem', { name: new RegExp(`^(?:[▶▼]\\s*)?${name.replace(/\./g, '\\.')}`) }).first();
const preview = (page: Page) => page.frameLocator('iframe[src*="q2-preview.html"]');

async function openProject(page: Page, url: string) {
  await page.goto(url);
  await expect(treeItem(page, 'index.qmd')).toBeVisible({ timeout: 90_000 });
  await expect(preview(page).locator('body')).toContainText('Smoke home', { timeout: 60_000 });
}

async function appendEdit(page: Page, token: string) {
  await page.locator('.monaco-editor .view-lines').first().click();
  await page.keyboard.press('ControlOrMeta+End');
  await page.keyboard.type(`\n${token}`);
  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText(token);
}

test('boot, edit, navigation, back, and reload preserve an ephemeral session but not disk writes', async ({ page }) => {
  test.setTimeout(180_000);
  const server = await startHost();
  await openProject(page, server.url);
  await expect(page.locator('.ephemeral-session-banner')).toBeVisible();

  await appendEdit(page, 'Ephemeral edit token');
  await expect(preview(page).locator('body')).toContainText('Ephemeral edit token', { timeout: 60_000 });

  await page.getByRole('button', { name: 'Editing on' }).click();
  await expect(page.getByRole('button', { name: 'Editing off' })).toHaveAttribute('aria-pressed', 'false');
  await preview(page).getByRole('link', { name: 'Other page' }).click();
  await expect(page.locator('.file-path')).toHaveText('other.qmd');
  await expect(preview(page).locator('body')).toContainText('Other page', { timeout: 60_000 });

  await page.goBack();
  await expect(page.locator('.file-path')).toHaveText('index.qmd');
  await expect(preview(page).locator('body')).toContainText('Ephemeral edit token', { timeout: 60_000 });

  await page.reload();
  await expect(treeItem(page, 'index.qmd')).toBeVisible({ timeout: 90_000 });
  await expect(preview(page).locator('body')).toContainText('Ephemeral edit token', { timeout: 60_000 });
  // Let the disk writer's one-second flush window expire before asserting no write.
  await page.waitForTimeout(1_200);
  expect(await readFile(path.join(server.projectDir, 'index.qmd'), 'utf8')).not.toContain('Ephemeral edit token');
});

test('--allow-edit writes the ordinary Monaco edit that reaches preview back to disk', async ({ page }) => {
  test.setTimeout(180_000);
  const server = await startHost({ allowEdit: true });
  await openProject(page, server.url);
  await expect(page.locator('.ephemeral-session-banner')).toHaveCount(0);

  await appendEdit(page, 'Persistent edit token');
  await expect(preview(page).locator('body')).toContainText('Persistent edit token', { timeout: 60_000 });
  await expect
    .poll(async () => (await readFile(path.join(server.projectDir, 'index.qmd'), 'utf8')).includes('Persistent edit token'), { timeout: 30_000 })
    .toBe(true);
});

test('ordinary edits propagate from host to guest and from guest to host', async ({ page, browser }) => {
  test.setTimeout(240_000);
  const server = await startHost({ share: true });
  guest = await startJoinGuest(await server.joinTicket());
  const guestPage = await browser.newPage();
  try {
    await openProject(page, server.url);
    await openProject(guestPage, guest.url);

    await appendEdit(page, 'Host to guest token');
    await expect(preview(guestPage).locator('body')).toContainText('Host to guest token', { timeout: 90_000 });

    await appendEdit(guestPage, 'Guest to host token');
    await expect(preview(page).locator('body')).toContainText('Guest to host token', { timeout: 90_000 });
  } finally {
    await guestPage.close();
  }
});
