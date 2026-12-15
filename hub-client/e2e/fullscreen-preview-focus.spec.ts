import { test, expect, type Page } from '@playwright/test';
import {
  bootstrapProjectSet,
  createProjectOnServer,
  seedProjectInBrowser,
  getServerUrl,
} from './helpers/projectFactory';

const Q2_PREVIEW_FRAME = 'iframe[title="q2-preview Renderer"]';

async function openDocument(page: Page, source: string) {
  const serverUrl = getServerUrl();
  const indexDocId = await createProjectOnServer(serverUrl, [
    { path: 'index.qmd', content: source, contentType: 'text' },
  ]);
  await bootstrapProjectSet(page);
  const localId = await seedProjectInBrowser(page, indexDocId, serverUrl);
  await page.goto(`/#/p/${localId}/file/index.qmd`);
  await expect(page.locator('.monaco-editor')).toBeVisible({ timeout: 30_000 });
}

test.describe('fullscreen preview focus', () => {
  test.setTimeout(120_000);

  test('q2-preview focuses main content without revealing its skip link', async ({ page }) => {
    await openDocument(page, ['---', 'format: q2-preview', '---', '', '# Framed document'].join('\n'));
    const preview = page.frameLocator(Q2_PREVIEW_FRAME);
    await expect(preview.getByRole('heading', { name: 'Framed document' })).toBeVisible({ timeout: 45_000 });
    const frame = page.locator(Q2_PREVIEW_FRAME);
    const main = preview.locator('#quarto-document-content');
    const skipLink = preview.locator('#quarto-skip-link');
    const enter = page.getByRole('button', { name: 'Fullscreen preview' });
    await enter.focus();
    await page.keyboard.press('Enter');

    await expect(main).toBeFocused();
    await expect(skipLink).not.toBeFocused();
    await expect(skipLink).toHaveCSS('width', '1px');
    await expect(skipLink).toHaveCSS('height', '1px');

    await page.keyboard.press('Shift+Tab');
    await expect(preview.locator('#quarto-content')).toBeFocused();

    await page.keyboard.press('Shift+Tab');
    await expect(skipLink).toBeFocused();
    await expect(skipLink).not.toHaveCSS('width', '1px');

    await page.keyboard.press('Shift+Tab');
    const exit = page.getByRole('button', { name: 'Exit fullscreen preview' });
    await expect(exit).toBeFocused();
    await page.keyboard.press('Enter');

    await expect(enter).toBeFocused();
    await expect(frame).toHaveCount(1);
  });

  test('revealjs handles fragments and horizontal slides immediately in fullscreen', async ({ page }) => {
    await openDocument(page, [
      '---',
      'format: revealjs',
      '---',
      '',
      '# First slide',
      '',
      '::: {.fragment}',
      'First fragment',
      ':::',
      '',
      '# Second slide',
      '',
      'Second body',
    ].join('\n'));
    const preview = page.frameLocator(Q2_PREVIEW_FRAME);
    const present = preview.locator('.reveal .slides > section.present');
    await expect(present).toContainText('First slide', { timeout: 45_000 });
    const enter = page.getByRole('button', { name: 'Fullscreen preview' });
    await enter.focus();
    await page.keyboard.press('Enter');
    await expect(page.locator(Q2_PREVIEW_FRAME)).toBeFocused();

    await page.keyboard.press('ArrowRight');
    await expect(present).toContainText('First slide');
    await expect(present.locator('.fragment.visible')).toContainText('First fragment');
    await page.keyboard.press('ArrowRight');
    await expect(present).toContainText('Second slide');
    await expect(present).toContainText('Second body');
    await page.keyboard.press('ArrowLeft');
    await expect(present).toContainText('First slide');
  });

  test('hub q2-slides focuses the exit button and navigates with arrow keys', async ({ page }) => {
    await openDocument(page, [
      '---',
      'format: q2-slides',
      '---',
      '',
      '# Generic first',
      '',
      '# Generic second',
    ].join('\n'));
    await expect(page.locator('.preview-pane')).toContainText('1 / 2', { timeout: 45_000 });
    await expect(page.locator('.preview-pane iframe')).toHaveCount(0);
    const enter = page.getByRole('button', { name: 'Fullscreen preview' });
    await enter.focus();
    await page.keyboard.press('Enter');
    const exit = page.getByRole('button', { name: 'Exit fullscreen preview' });
    await expect(exit).toBeFocused();

    await page.keyboard.press('ArrowRight');
    await expect(page.locator('.preview-pane')).toContainText('2 / 2');
    await expect(page.locator('.preview-pane')).toContainText('Generic second');
    await page.keyboard.press('ArrowLeft');
    await expect(page.locator('.preview-pane')).toContainText('1 / 2');
    await page.keyboard.press('Enter');
    await expect(enter).toBeFocused();
  });
});
