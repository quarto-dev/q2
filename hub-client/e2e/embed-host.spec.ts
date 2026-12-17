import { expect, test, type Page } from '@playwright/test';
import { createProjectOnServer, getServerUrl } from './helpers/projectFactory';

async function openHost(page: Page, mode: 'full' | 'document' | 'custom') {
  const indexDocId = await createProjectOnServer(getServerUrl(), [
    {
      path: 'index.qmd',
      content: '# Host Home\n\n## Outline target\n\nHost body.\n\n[Missing page](missing.qmd)\n',
      contentType: 'text',
    },
    {
      path: 'other.qmd',
      content: '# Other File\n\nOther body.\n',
      contentType: 'text',
    },
    {
      path: 'notes.txt',
      content: 'Plain text notes.\n',
      contentType: 'text',
    },
  ]);
  const query = new URLSearchParams({
    indexDocId,
    syncServer: '/ws',
    name: 'Isolated host',
    mode,
  });
  await page.goto(`/embed-host.html?${query}`);
}

async function openIsolatedHost(page: Page) {
  await openHost(page, 'full');
  await expect(page.locator('.file-path')).toHaveText('index.qmd', { timeout: 30_000 });
  const preview = page.frameLocator('iframe[src*="q2-preview.html"]');
  await expect(preview.locator('body')).toContainText('Host Home', { timeout: 30_000 });
  return preview;
}

test('self-connecting embed host supports the complete project composition', async ({ page }) => {
  test.setTimeout(120_000);
  const preview = await openIsolatedHost(page);

  await expect(page.locator('.monaco-editor .view-lines')).toContainText('Host body.');
  await page.locator('.monaco-editor .view-lines').click();
  await page.keyboard.press('ControlOrMeta+End');
  await page.keyboard.type('\nEdited from the isolated host.');
  await expect(page.locator('.monaco-editor .view-lines')).toContainText('Edited from the isolated host.');
  await expect(preview.locator('body')).toContainText('Edited from the isolated host.', { timeout: 30_000 });

  const outlineTarget = page.locator('.outline-button').filter({ hasText: 'Outline target' });
  await expect(outlineTarget).toBeVisible({ timeout: 30_000 });
  await outlineTarget.click();
  expect(await page.locator('.monaco-editor').evaluate((element) => element.contains(document.activeElement))).toBe(true);

  const separator = page.getByRole('separator', { name: 'Resize editor and preview panes' });
  const initialFraction = await separator.getAttribute('aria-valuenow');
  const dividerBox = await separator.boundingBox();
  expect(dividerBox).not.toBeNull();
  await page.mouse.move(dividerBox!.x + dividerBox!.width / 2, dividerBox!.y + 100);
  await page.mouse.down();
  await page.mouse.move(dividerBox!.x + dividerBox!.width / 2 + 80, dividerBox!.y + 100, { steps: 6 });
  await page.mouse.up();
  await expect(separator).not.toHaveAttribute('aria-valuenow', initialFraction!);

  await page.getByRole('button', { name: 'Version history' }).click();
  await expect(page.getByRole('button', { name: 'Close replay' })).toBeVisible();
  await expect(page.locator('.replay-mode-banner')).toBeVisible();
  await page.getByRole('button', { name: 'Close replay' }).click();
  await expect(page.locator('.replay-mode-banner')).toHaveCount(0);

  const externalStatus = page.getByTestId('embed-host-connection');
  await externalStatus.getByText('Connection status', { exact: true }).click();
  await expect(externalStatus.getByText('Browser network')).toBeVisible();
  await expect(externalStatus.getByText('WebSocket')).toBeVisible();
  await externalStatus.getByText('Connection status', { exact: true }).click();

  await page.getByRole('treeitem', { name: /other.qmd/ }).click();
  await expect(page.locator('.file-path')).toHaveText('other.qmd');
  await expect(preview.locator('body')).toContainText('Other File', { timeout: 30_000 });

  await page.getByRole('button', { name: 'New file' }).click();
  const newFileDialog = page.getByRole('dialog', { name: 'New file' });
  await newFileDialog.getByLabel('Filename:').fill('created');
  await newFileDialog.getByRole('button', { name: 'Create', exact: true }).click();
  await expect(newFileDialog).toHaveCount(0);
  await expect(page.locator('.file-path')).toHaveText('created.qmd', { timeout: 30_000 });

  await page.locator('.monaco-editor .view-lines').click();
  await page.keyboard.type('# Created Host\n\nUniqueCreatedToken\n');
  await expect(page.locator('.monaco-editor .view-lines')).toContainText('UniqueCreatedToken');
  await expect(preview.locator('body')).toContainText('UniqueCreatedToken', { timeout: 30_000 });

  await page.getByRole('treeitem', { name: /index.qmd/ }).click();
  await expect(page.locator('.file-path')).toHaveText('index.qmd');
  await page.getByRole('button', { name: 'Search files' }).click();
  const searchDialog = page.getByRole('dialog', { name: 'Search files' });
  await searchDialog.getByRole('searchbox', { name: 'Search files' }).fill('UniqueCreatedToken');
  await expect(searchDialog.locator('.search-result')).toHaveCount(1);
  await searchDialog.locator('.search-result').click();
  await expect(searchDialog).toHaveCount(0);
  await expect(page.locator('.file-path')).toHaveText('created.qmd');

  await expect(page.getByRole('button', { name: 'Share this project' })).toHaveCount(0);
  await expect(page.locator('.sync-status-badge')).toHaveCount(0);
  await page.getByRole('button', { name: 'Switch project' }).click();
  await expect(page).toHaveURL(/\/embed-host\.html$/);
  await expect(page.locator('#host-link')).toBeVisible();
});

test('semantic view modes preserve geometry, mounting, focus exclusion, and selection', async ({ page }) => {
  test.setTimeout(120_000);
  await openIsolatedHost(page);
  const markup = page.getByRole('button', { name: 'Markup view' });
  const split = page.getByRole('button', { name: 'Split view' });
  const preview = page.getByRole('button', { name: 'Preview view' });
  const separator = page.getByRole('separator', { name: 'Resize editor and preview panes', includeHidden: true });
  const frame = page.locator('.split-frame');
  const editor = page.locator('.editor-pane');
  const previewPane = page.locator('.preview-pane');
  const previewFrame = page.locator('iframe[src*="q2-preview.html"]');

  await expect(split).toHaveAttribute('aria-pressed', 'true');
  await expect(markup).toHaveAttribute('aria-pressed', 'false');
  await expect(preview).toHaveAttribute('aria-pressed', 'false');
  await expect(separator).toHaveAttribute('aria-valuenow', '50');

  await separator.focus();
  await page.keyboard.press('End');
  await expect(separator).toHaveAttribute('aria-valuenow', '85');
  await expect(split).toHaveAttribute('aria-pressed', 'true');
  await markup.click();
  await expect(markup).toHaveAttribute('aria-pressed', 'true');
  await expect(split).toHaveAttribute('aria-pressed', 'false');
  await expect(separator).toBeHidden();
  await expect(separator).toHaveAttribute('aria-valuenow', '85');
  await expect(editor).toBeVisible();
  await expect(previewPane).toBeHidden();
  await expect(previewFrame).toHaveCount(1);
  const markupWidths = await Promise.all([frame.boundingBox(), editor.boundingBox()]);
  expect(markupWidths[1]!.width).toBeCloseTo(markupWidths[0]!.width, 0);
  await previewFrame.evaluate((element) => element.focus());
  await expect(previewFrame).not.toBeFocused();

  await preview.click();
  await expect(preview).toHaveAttribute('aria-pressed', 'true');
  await expect(markup).toHaveAttribute('aria-pressed', 'false');
  await expect(separator).toBeHidden();
  await expect(separator).toHaveAttribute('aria-valuenow', '85');
  await expect(editor).toBeHidden();
  await expect(previewPane).toBeVisible();
  const previewWidths = await Promise.all([frame.boundingBox(), previewPane.boundingBox()]);
  expect(previewWidths[1]!.width).toBeCloseTo(previewWidths[0]!.width, 0);
  const hiddenEditorInput = page.locator('.monaco-editor textarea');
  await hiddenEditorInput.evaluate((element) => element.focus());
  await expect(hiddenEditorInput).not.toBeFocused();
  await page.keyboard.type('HiddenEditorToken');
  await expect(page.locator('.monaco-editor .view-lines')).not.toContainText('HiddenEditorToken');

  await split.click();
  await expect(separator).toBeVisible();
  await expect(separator).toHaveAttribute('aria-valuenow', '50');
  await separator.focus();
  await page.keyboard.press('Home');
  await expect(separator).toHaveAttribute('aria-valuenow', '15');
  await expect(split).toHaveAttribute('aria-pressed', 'true');

  async function dragDivider(clientX: number) {
    const dividerBox = await separator.boundingBox();
    const frameBox = await frame.boundingBox();
    await page.mouse.move(dividerBox!.x + dividerBox!.width / 2, frameBox!.y + 100);
    await page.mouse.down();
    await page.mouse.move(clientX, frameBox!.y + 100, { steps: 6 });
    await page.mouse.up();
  }

  let frameBox = await frame.boundingBox();
  await dragDivider(frameBox!.x - 100);
  await expect(separator).toHaveAttribute('aria-valuenow', '15');
  await expect(split).toHaveAttribute('aria-pressed', 'true');
  await split.click();
  await expect(separator).toHaveAttribute('aria-valuenow', '50');
  await expect(frame).not.toHaveClass(/split-frame--animating/);
  frameBox = await frame.boundingBox();
  await dragDivider(frameBox!.x + frameBox!.width + 100);
  await expect(separator).toHaveAttribute('aria-valuenow', '85');
  await expect(split).toHaveAttribute('aria-pressed', 'true');
  await split.click();
  await split.click();
  await expect(separator).toHaveAttribute('aria-valuenow', '50');

  await preview.click();
  await page.getByRole('treeitem', { name: /notes.txt/ }).click();
  await expect(page.locator('.file-path')).toHaveText('notes.txt');
  await expect(page.locator('.monaco-editor')).toBeVisible();
  await expect(page.locator('.preview-pane')).toHaveCount(0);
  await expect(separator).toHaveCount(0);
  await expect(preview).toBeDisabled();
  await expect(preview).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('treeitem', { name: /index.qmd/ }).click();
  await expect(page.locator('.file-path')).toHaveText('index.qmd');
  await expect(preview).toHaveAttribute('aria-pressed', 'true');
  await expect(editor).toBeHidden();
  await expect(previewPane).toBeVisible();
  await expect(separator).toBeHidden();
});

test('closing an earlier replay revision restores the current editor and preview', async ({ page }) => {
  test.setTimeout(90_000);
  const preview = await openIsolatedHost(page);
  const currentToken = 'CurrentAfterReplay';
  await page.locator('.monaco-editor .view-lines').click();
  await page.keyboard.press('ControlOrMeta+End');
  await page.keyboard.type(`\n${currentToken}`);
  await expect(preview.locator('body')).toContainText(currentToken, { timeout: 30_000 });

  await page.getByRole('button', { name: 'Version history' }).click();
  await page.getByRole('button', { name: 'Skip to start' }).click();
  await expect(page.getByRole('slider', { name: 'Replay position' })).toHaveValue('0');
  await expect(page.locator('.monaco-editor .view-lines')).not.toContainText(currentToken);
  await expect(preview.locator('body')).not.toContainText(currentToken, { timeout: 30_000 });

  await page.getByRole('button', { name: 'Close replay' }).click();
  await expect(page.locator('.monaco-editor .view-lines')).toContainText(currentToken);
  await expect(preview.locator('body')).toContainText(currentToken, { timeout: 30_000 });
});

test('closing an earlier replay revision in fullscreen restores the current preview and remounted editor', async ({ page }) => {
  test.setTimeout(90_000);
  const preview = await openIsolatedHost(page);
  const currentToken = 'CurrentAfterFullscreenReplay';
  await page.locator('.monaco-editor .view-lines').click();
  await page.keyboard.press('ControlOrMeta+End');
  await page.keyboard.type(`\n${currentToken}`);
  await expect(preview.locator('body')).toContainText(currentToken, { timeout: 30_000 });
  await page.getByRole('button', { name: 'Fullscreen preview' }).click();
  await expect(page.locator('.monaco-editor')).toHaveCount(0);

  await page.getByRole('button', { name: 'Version history' }).click();
  await page.getByRole('button', { name: 'Skip to start' }).click();
  await expect(page.getByRole('slider', { name: 'Replay position' })).toHaveValue('0');
  await expect(preview.locator('body')).not.toContainText(currentToken, { timeout: 30_000 });

  await page.getByRole('button', { name: 'Close replay' }).click();
  await expect(preview.locator('body')).toContainText(currentToken, { timeout: 30_000 });
  await page.getByRole('button', { name: 'Exit fullscreen preview' }).click();
  await expect(page.locator('.monaco-editor .view-lines')).toContainText(currentToken);
});

test('document-only host needs no file-action provider and renders unresolved links as text', async ({ page }) => {
  test.setTimeout(60_000);
  await openHost(page, 'document');

  await expect(page.locator('.monaco-editor')).toBeVisible({ timeout: 30_000 });
  const preview = page.frameLocator('iframe[src*="q2-preview.html"]');
  await expect(preview.locator('body')).toContainText('Host Home', { timeout: 30_000 });
  await expect(preview.getByText('Missing page', { exact: true })).toBeVisible();
  await expect(preview.getByRole('link', { name: 'Missing page' })).toHaveCount(0);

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

test('custom sidebar host controls composition and receives provider-owned dialogs', async ({ page }) => {
  test.setTimeout(60_000);
  await openHost(page, 'custom');

  await expect(page.locator('.section-label')).toHaveText(['Settings', 'Files'], { timeout: 30_000 });
  await expect(page.getByRole('button', { name: 'OUTLINE' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'PROJECT' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'STATUS' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'ABOUT' })).toHaveCount(0);
  await expect(page.locator('.editor-container')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'New file' })).toHaveCount(0);

  const scrollSync = page.getByRole('checkbox', { name: /Scroll sync/ });
  await expect(scrollSync).toBeChecked();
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
