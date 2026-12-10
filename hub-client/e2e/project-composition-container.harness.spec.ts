import { test, expect } from '@playwright/test';
import { bootHarness, expectNoHorizontalScroll } from './helpers/harness';

test('ProjectEditor responds to a narrow host box instead of the wide viewport', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await bootHarness(page, 'project-editor-box', '.editor-container');

  const host = page.getByTestId('project-editor-box');
  await expect(host).toHaveCSS('width', '600px');
  await expect(page.locator('.sidebar-drawer')).not.toBeInViewport();
  await page.getByRole('button', { name: 'Toggle sidebar' }).click();
  await expect(page.locator('.sidebar-drawer')).toBeInViewport();
  await expect(page.locator('.drawer-scrim')).toBeVisible();
  await expectNoHorizontalScroll(page, '.editor-main');
});

test('ProjectEditor fills its host height instead of the viewport', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await bootHarness(page, 'project-editor-box', '.editor-container');

  const hostBox = await page.getByTestId('project-editor-box').boundingBox();
  const editorBox = await page.locator('.editor-container').boundingBox();
  expect(hostBox).not.toBeNull();
  expect(editorBox).not.toBeNull();
  expect(editorBox!.height).toBe(500);
  expect(editorBox!.y).toBe(hostBox!.y);
  expect(editorBox!.y + editorBox!.height).toBeLessThanOrEqual(hostBox!.y + hostBox!.height);
});

test('ProjectEditor dialogs fit inside a narrow, short host', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await bootHarness(page, 'project-editor-box', '.editor-container');

  const host = page.getByTestId('project-editor-box');
  await host.evaluate((element) => {
    element.style.width = '320px';
    element.style.height = '240px';
    element.style.transform = 'translateZ(0)';
  });
  await page.getByRole('button', { name: 'Toggle sidebar' }).click();
  await page.locator('.new-file-btn').click();

  const backdropBox = await page.locator('.qh-dialog-backdrop').boundingBox();
  const dialogBox = await page.getByRole('dialog', { name: 'New file' }).boundingBox();
  expect(backdropBox).not.toBeNull();
  expect(dialogBox).not.toBeNull();
  expect(backdropBox!.width).toBe(320);
  expect(backdropBox!.height).toBe(240);
  expect(dialogBox!.x).toBeGreaterThanOrEqual(backdropBox!.x);
  expect(dialogBox!.y).toBeGreaterThanOrEqual(backdropBox!.y);
  expect(dialogBox!.x + dialogBox!.width).toBeLessThanOrEqual(backdropBox!.x + backdropBox!.width);
  expect(dialogBox!.y + dialogBox!.height).toBeLessThanOrEqual(backdropBox!.y + backdropBox!.height);
});

test('ProjectDocumentHeader wraps by its own container width', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await bootHarness(page, 'project-document-header-box', '.document-top-bar');

  await expect(page.locator('.document-top-bar')).toHaveCSS('flex-wrap', 'wrap');
  await expectNoHorizontalScroll(page, '.project-document-header');
});
