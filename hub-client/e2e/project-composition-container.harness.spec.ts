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

test('ProjectDocumentHeader wraps by its own container width', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await bootHarness(page, 'project-document-header-box', '.document-top-bar');

  await expect(page.locator('.document-top-bar')).toHaveCSS('flex-wrap', 'wrap');
  await expectNoHorizontalScroll(page, '.project-document-header');
});
