import { test, expect, type Page } from '@playwright/test';
import {
  bootstrapProjectSet,
  createProjectOnServer,
  seedProjectInBrowser,
  getServerUrl,
} from './helpers/projectFactory';

const SOURCE = [
  '---',
  'title: View state',
  'format: q2-html-render',
  '---',
  '',
  '# Foldable section',
  ...Array.from({ length: 45 }, (_, i) => `Fold body ${String(i + 1).padStart(3, '0')}`),
  '# Deep section',
  ...Array.from({ length: 70 }, (_, i) => `Deep body ${String(i + 1).padStart(3, '0')}`),
].join('\n');

async function cursorOffset(page: Page) {
  return page.locator('.monaco-editor .cursor').first().evaluate((element) => {
    const style = (element as HTMLElement).style;
    return { top: style.top, left: style.left };
  });
}

async function monacoScrollTop(page: Page) {
  return page.locator('.monaco-editor .lines-content').evaluate(
    (element) => Math.abs(Number.parseFloat((element as HTMLElement).style.top || '0')),
  );
}

async function exerciseViewState(page: Page) {
  const initialCursor = await cursorOffset(page);
  const lineSix = page.locator('.monaco-editor .line-numbers', { hasText: /^6$/ });
  const folding = lineSix.locator('..').locator('.codicon-folding-expanded');
  await lineSix.hover();
  await folding.click();
  await expect(page.locator('.monaco-editor .codicon-folding-collapsed')).toHaveCount(1);
  await expect(page.locator('.monaco-editor .view-lines')).not.toContainText('Fold body 001');

  await page.locator('.monaco-editor .view-lines').click();
  await page.keyboard.press('Control+g');
  const quickInput = page.locator('.quick-input-widget input');
  await expect(quickInput).toBeVisible();
  await quickInput.fill(':80');
  await quickInput.press('Enter');
  await expect(page.locator('.quick-input-widget')).not.toBeVisible();
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Shift+ArrowRight');
  await expect(page.locator('.monaco-editor .selected-text')).toHaveCount(1);
  expect((await cursorOffset(page)).top).not.toBe(initialCursor.top);

  const editor = page.locator('.monaco-editor');
  await editor.hover({ position: { x: 200, y: 200 } });
  await page.mouse.wheel(0, 1400);
  await expect.poll(() => monacoScrollTop(page)).toBeGreaterThan(300);
  await expect(page.locator('.monaco-editor .view-lines')).toContainText('Deep body 028');

  return initialCursor;
}

async function expectViewStateReset(page: Page, initialCursor: { top: string; left: string }) {
  await expect(page.locator('.monaco-editor .view-lines')).toContainText('Fold body 001');
  await expect(page.locator('.monaco-editor .codicon-folding-collapsed')).toHaveCount(0);
  await expect.poll(() => monacoScrollTop(page)).toBe(0);
  await expect(page.locator('.monaco-editor .selected-text')).toHaveCount(0);
  await expect.poll(() => cursorOffset(page)).toEqual(initialCursor);
}

test.describe('Editor view-state reset characterization', () => {
  test.setTimeout(90_000);

  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      localStorage.setItem('quarto-hub:preferences', JSON.stringify({
        version: 1,
        scrollSyncEnabled: false,
        errorOverlayCollapsed: true,
        colorScheme: 'auto',
        documentBranches: true,
      }));
    });

    const serverUrl = getServerUrl();
    const indexDocId = await createProjectOnServer(serverUrl, [
      { path: 'index.qmd', content: SOURCE, contentType: 'text' },
      { path: 'other.qmd', content: '# Other document\n', contentType: 'text' },
    ]);
    await bootstrapProjectSet(page);
    const localId = await seedProjectInBrowser(page, indexDocId, serverUrl);
    await page.goto(`/#/p/${localId}/file/index.qmd`);
    await expect(page.locator('.monaco-editor .view-lines')).toContainText('Fold body 001', {
      timeout: 30_000,
    });
  });

  test('file switch resets cursor, selection, scroll, and folding', async ({ page }) => {
    const initialCursor = await exerciseViewState(page);

    await page.locator('[data-tree-path="other.qmd"]').click();
    await expect(page.locator('.file-path')).toHaveText('other.qmd');
    await expect(page.locator('.monaco-editor .view-lines')).toContainText('Other document');
    await page.locator('[data-tree-path="index.qmd"]').click();
    await expect(page.locator('.file-path')).toHaveText('index.qmd');

    await expectViewStateReset(page, initialCursor);
  });

  test('branch switch resets cursor, selection, scroll, and folding', async ({ page }) => {
    const bar = page.locator('.branch-bar');
    await bar.getByText('Fork').click();
    await bar.locator('.branch-name-input').fill('view-state');
    await bar.locator('.branch-name-input').press('Enter');
    await expect(bar.locator('.branch-chip.active')).toContainText('view-state');
    await expect(page.locator('.monaco-editor .view-lines')).toContainText('Fold body 001');
    const initialCursor = await exerciseViewState(page);

    await bar.locator('.branch-chip', { hasText: 'main' }).click();
    await expect(bar.locator('.branch-chip.active')).toHaveText('main');

    await expectViewStateReset(page, initialCursor);
  });

  test('fullscreen exit resets cursor, selection, scroll, and folding', async ({ page }) => {
    const initialCursor = await exerciseViewState(page);

    await page.getByRole('button', { name: 'Fullscreen preview' }).click();
    await expect(page.locator('.monaco-editor')).toHaveCount(0);
    await page.getByRole('button', { name: 'Exit fullscreen preview' }).click();

    await expectViewStateReset(page, initialCursor);
  });
});
