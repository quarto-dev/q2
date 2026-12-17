import { expect, type Download, type Page } from '@playwright/test';
import { readFile } from 'node:fs/promises';
import { strFromU8, unzipSync } from 'fflate';

export const editorUrl = process.env.Q2_LOCAL_EDITOR_URL ?? 'http://127.0.0.1:5180/';
export const sandboxUrl = process.env.Q2_LOCAL_EDITOR_SANDBOX_URL ?? 'http://127.0.0.1:5181/';

export async function enableDocumentBranches(page: Page) {
  await page.addInitScript(() => {
    localStorage.setItem(
      'quarto-hub:preferences',
      JSON.stringify({
        version: 1,
        scrollSyncEnabled: true,
        errorOverlayCollapsed: true,
        colorScheme: 'auto',
        documentBranches: true,
      }),
    );
  });
}

export async function openLocalEditor(page: Page) {
  await page.goto(editorUrl);
  await expect(page.locator('.projects-home')).toBeVisible({ timeout: 60_000 });
  await expect(page.getByTestId('login-screen')).toHaveCount(0);
}

export async function awaitEditorServiceWorker(page: Page) {
  await page.evaluate(async () => {
    await navigator.serviceWorker.ready;
    if (navigator.serviceWorker.controller) return;
    await new Promise<void>((resolve) => {
      navigator.serviceWorker.addEventListener('controllerchange', () => resolve(), { once: true });
    });
  });
}

export async function createDefaultProject(page: Page, name: string) {
  await page.getByRole('button', { name: '＋ New project', exact: true }).click();
  await page.getByRole('menuitem', { name: /^Templates/ }).click();
  await page.getByRole('menuitem', { name: /^Default/ }).click();
  await page.getByLabel('Name', { exact: true }).fill(name);
  await page.getByRole('button', { name: 'Create', exact: true }).click();
  await expect(page).toHaveURL(/#\/p\//, { timeout: 60_000 });
}

export async function openTextFile(page: Page, name: string) {
  await page.locator('.file-name', { hasText: name }).first().click();
  const monaco = page.getByRole('textbox', { name: 'Editor content', exact: true }).first();
  await expect(page.locator('.monaco-editor .view-lines').first()).toBeVisible({ timeout: 60_000 });
  await expect(monaco).toBeEditable();
  return monaco;
}

export function selectAllShortcut(browserName: string) {
  return browserName === 'webkit' ? 'Meta+A' : 'Control+A';
}

export async function replaceActiveDocument(page: Page, text: string) {
  const monaco = page.getByRole('textbox', { name: 'Editor content', exact: true }).first();
  await page.locator('.monaco-editor .view-lines').first().click();
  await expect(monaco).toBeFocused();
  const browserName = page.context().browser()?.browserType().name() ?? '';
  await page.keyboard.press(selectAllShortcut(browserName));
  await expect(page.locator('.monaco-editor .selected-text').first()).toBeVisible();
  await page.keyboard.type(text);
  const viewLines = page.locator('.monaco-editor .view-lines').first();
  await expect(viewLines).toContainText(text.split('\n').findLast((line) => line.trim().length > 0)!);
  await expect(viewLines.locator('.view-line')).toHaveCount(text.split('\n').length);
}

export async function forkActiveDocument(page: Page, name: string) {
  const bar = page.locator('.branch-bar');
  await expect(bar).toBeVisible();
  await bar.getByText('Fork').click();
  await bar.locator('.branch-name-input').fill(name);
  await bar.locator('.branch-name-input').press('Enter');
  await expect(bar.locator('.branch-chip', { hasText: name })).toHaveClass(/active/);
}

export async function saveActiveDocument(page: Page) {
  const monaco = page.getByRole('textbox', { name: 'Editor content', exact: true }).first();
  await page.locator('.monaco-editor .view-lines').first().click();
  await expect(monaco).toBeFocused();
  await page.keyboard.press('ControlOrMeta+s');
  await expect(page.getByText('Auto-saved', { exact: true })).toBeVisible({ timeout: 30_000 });
}

export function sandboxPreview(page: Page) {
  return page.frameLocator('iframe[title="q2-sandboxed-preview Renderer"]');
}

export async function importDocument(
  page: Page,
  file: { name: string; mimeType: string; buffer: Buffer },
  options: { closeReport?: boolean } = {},
) {
  await page.getByTestId('import-file-input').setInputFiles(file);
  const dialog = page.getByRole('dialog');
  await dialog.getByRole('button', { name: 'Import', exact: true }).click();
  const report = page.getByTestId('import-report');
  await expect(async () => {
    expect((await dialog.count()) === 0 || (await report.isVisible())).toBe(true);
  }).toPass({ timeout: 180_000 });
  if ((options.closeReport ?? true) && (await report.isVisible())) {
    await dialog.locator('.qh-btn.primary').click();
    await expect(dialog).toHaveCount(0);
  }
}

export async function downloadAs(page: Page, name: string | RegExp): Promise<Download> {
  await page.getByRole('button', { name: 'Download as' }).click();
  const pending = page.waitForEvent('download', { timeout: 180_000 });
  await page.getByRole('menuitem', { name }).click();
  return pending;
}

export async function downloadedBytes(download: Download) {
  const file = await download.path();
  expect(file).not.toBeNull();
  return new Uint8Array(await readFile(file!));
}

export async function downloadedZip(download: Download) {
  return unzipSync(await downloadedBytes(download));
}

export async function downloadedZipText(download: Download) {
  const entries = await downloadedZip(download);
  return Object.entries(entries)
    .filter(([name]) => /\.(?:xml|xhtml|html|opf|ncx)$/.test(name))
    .map(([, bytes]) => strFromU8(bytes))
    .join('\n');
}
