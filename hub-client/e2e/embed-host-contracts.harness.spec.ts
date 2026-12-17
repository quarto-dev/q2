import { expect, test } from '@playwright/test';
import { bootHarness } from './helpers/harness';

test.setTimeout(60_000);

test('document + preview host omits application chrome and file-action capabilities', async ({ page }) => {
  await bootHarness(page, 'document-preview-host', '.monaco-editor');

  await expect(page.locator('.monaco-editor')).toBeVisible();
  await expect(page.locator('iframe[src*="q2-preview.html"]')).toBeVisible();

  for (const selector of [
    '.editor-container',
    '.project-header',
    '.project-document-header',
    '.sidebar-sections',
    '.document-bottom-bar',
    '[data-testid="file-action-notifications"]',
  ]) {
    await expect(page.locator(selector)).toHaveCount(0);
  }
  await expect(page.getByRole('button', { name: /create|new file/i })).toHaveCount(0);
});

test('custom sidebar controls section order and gets dialogs from the outer provider', async ({ page }) => {
  await bootHarness(page, 'custom-sidebar-host', '.sidebar-sections');

  await expect(page.locator('.section-label')).toHaveText(['Settings', 'Files']);
  const filesContent = page.locator('[data-section-id="files"] > .section-content');
  await expect(filesContent).toHaveCSS('flex-grow', '1');
  await expect(filesContent).toHaveCSS('min-height', '150px');
  await expect(page.getByRole('button', { name: 'OUTLINE' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'PROJECT' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'STATUS' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'ABOUT' })).toHaveCount(0);
  await expect(page.locator('.editor-container')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'New file' })).toHaveCount(0);

  const scrollSync = page.getByRole('checkbox', { name: /Scroll sync/ });
  const scrollSyncName = page.locator('.setting-toggle').filter({ hasText: 'Scroll sync' }).locator('.setting-name');
  await expect(scrollSync).toBeChecked();
  expect(await scrollSyncName.evaluate((element) => getComputedStyle(element, '::before').backgroundImage)).not.toBe('none');
  await scrollSync.focus();
  expect(await scrollSyncName.evaluate((element) => getComputedStyle(element, '::before').outlineStyle)).not.toBe('none');
  await page.locator('.setting-toggle').filter({ hasText: 'Scroll sync' }).click();
  await expect(scrollSync).not.toBeChecked();

  await page.getByRole('button', { name: 'Actions for index.qmd' }).click();
  await page.getByRole('menuitem', { name: 'Delete' }).click();
  const dialog = page.getByRole('dialog', { name: 'Delete index.qmd?' });
  await expect(dialog).toBeVisible();
  expect(await dialog.evaluate((element) => element.closest('.sidebar-sections') !== null)).toBe(false);
  await expect(dialog).toHaveClass(/qh-scope/);
  await expect(dialog.getByRole('button', { name: 'Cancel' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
});

test('every bound project part exposes its connecting placeholder', async ({ page }) => {
  await bootHarness(page, 'project-parts-host-connecting', '[data-testid="project-parts-host"]');

  const parts = [
    'document',
    'preview',
    'file-toolbar',
    'file-tree',
    'file-sidebar',
    'outline',
    'history',
    'sync-status',
    'connection-status',
    'project-header',
    'document-header',
    'content',
    'document-pane',
    'preview-pane',
    'editor',
  ];
  for (const part of parts) {
    const statuses = page.getByTestId(`host-part-${part}`).getByRole('status');
    await expect(statuses).toHaveCount(part === 'file-sidebar' ? 2 : 1);
    await expect(statuses.first()).toBeVisible();
  }
  await expect(page.locator('.monaco-editor')).toHaveCount(0);
  await expect(page.locator('iframe')).toHaveCount(0);
  await expect(page.getByTestId('host-part-settings').getByRole('checkbox').first()).toBeVisible();
  await expect(page.getByTestId('host-part-settings').getByRole('status')).toHaveCount(0);
});
