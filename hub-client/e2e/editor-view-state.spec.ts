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
  'format: q2-preview',
  '---',
  '',
  '# Foldable section',
  ...Array.from({ length: 45 }, (_, i) => `Fold body ${String(i + 1).padStart(3, '0')}`),
  '# Deep section',
  ...Array.from({ length: 70 }, (_, i) => `Deep body ${String(i + 1).padStart(3, '0')}${i === 69 ? ' SEARCHTARGET70' : ''}`),
].join('\n');

interface ViewStateSnapshot {
  cursor: { top: string; left: string };
  scrollTop: number;
}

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

async function cursorLineText(page: Page) {
  return page.locator('.monaco-editor').evaluate((editor) => {
    const cursor = editor.querySelector('.cursor') as HTMLElement | null;
    if (cursor === null) return null;
    const cursorTop = Number.parseFloat(cursor.style.top || '0');
    const lines = Array.from(editor.querySelectorAll('.view-line')) as HTMLElement[];
    const line = lines.reduce<HTMLElement | null>((nearest, candidate) => {
      if (nearest === null) return candidate;
      const candidateDistance = Math.abs(Number.parseFloat(candidate.style.top || '0') - cursorTop);
      const nearestDistance = Math.abs(Number.parseFloat(nearest.style.top || '0') - cursorTop);
      return candidateDistance < nearestDistance ? candidate : nearest;
    }, null);
    return line?.textContent ?? null;
  });
}

async function exerciseViewState(page: Page): Promise<ViewStateSnapshot> {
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

  const editor = page.locator('.monaco-editor');
  await editor.hover({ position: { x: 200, y: 200 } });
  await page.mouse.wheel(0, 1400);
  await expect.poll(() => monacoScrollTop(page)).toBeGreaterThan(300);
  await page.locator('.monaco-editor textarea').first().evaluate((element: HTMLTextAreaElement) => element.focus());
  await page.keyboard.press('Shift+ArrowRight');
  await expect(page.locator('.monaco-editor .selected-text')).toHaveCount(1);

  return { cursor: await cursorOffset(page), scrollTop: await monacoScrollTop(page) };
}

async function expectViewStateRestored(page: Page, snapshot: ViewStateSnapshot, checkFolding = true) {
  await page.locator('.monaco-editor textarea').first().evaluate((element: HTMLTextAreaElement) => element.focus());
  await expect(page.locator('.monaco-editor .selected-text')).toHaveCount(1);
  await expect.poll(async () => Math.abs((await monacoScrollTop(page)) - snapshot.scrollTop)).toBeLessThanOrEqual(2);
  await expect.poll(() => cursorOffset(page)).toEqual(snapshot.cursor);
  if (!checkFolding) return;

  await page.locator('.monaco-editor .view-lines').click();
  await page.keyboard.press('Control+g');
  const quickInput = page.locator('.quick-input-widget input');
  await expect(quickInput).toBeVisible();
  await quickInput.fill(':1');
  await quickInput.press('Enter');
  await expect(page.locator('.quick-input-widget')).not.toBeVisible();
  await expect(page.locator('.monaco-editor .codicon-folding-collapsed')).toHaveCount(1);
  await expect(page.locator('.monaco-editor .view-lines')).not.toContainText('Fold body 001');
}

test.describe('Editor view-state restoration', () => {
  test.setTimeout(90_000);

  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      localStorage.setItem('quartoDebug', '1');
      if (localStorage.getItem('quarto-hub:preferences') === null) {
        localStorage.setItem('quarto-hub:preferences', JSON.stringify({
          version: 1,
          scrollSyncEnabled: false,
          errorOverlayCollapsed: true,
          colorScheme: 'auto',
          documentBranches: true,
        }));
      }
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

  test('file switch restores cursor, selection, scroll, and folding', async ({ page }) => {
    const snapshot = await exerciseViewState(page);

    await page.locator('[data-tree-path="other.qmd"]').click();
    await expect(page.locator('.file-path')).toHaveText('other.qmd');
    await expect(page.locator('.monaco-editor .view-lines')).toContainText('Other document');
    await page.locator('[data-tree-path="index.qmd"]').click();
    await expect(page.locator('.file-path')).toHaveText('index.qmd');

    await expectViewStateRestored(page, snapshot);
  });

  test('branch switch restores cursor, selection, scroll, and folding', async ({ page }) => {
    const bar = page.locator('.branch-bar');
    await bar.getByText('Fork').click();
    await bar.locator('.branch-name-input').fill('view-state');
    await bar.locator('.branch-name-input').press('Enter');
    await expect(bar.locator('.branch-chip.active')).toContainText('view-state');
    await expect(page.locator('.monaco-editor .view-lines')).toContainText('Fold body 001');
    const snapshot = await exerciseViewState(page);

    await bar.locator('.branch-chip', { hasText: 'main' }).click();
    await expect(bar.locator('.branch-chip.active')).toHaveText('main');
    await bar.locator('.branch-chip', { hasText: 'view-state' }).click();
    await expect(bar.locator('.branch-chip.active')).toContainText('view-state');

    await expectViewStateRestored(page, snapshot);
  });

  test('fullscreen exit restores cursor, selection, scroll, and folding', async ({ page }) => {
    const snapshot = await exerciseViewState(page);

    await page.getByRole('button', { name: 'Fullscreen preview' }).click();
    await expect(page.locator('.monaco-editor')).toHaveCount(0);
    await page.getByRole('button', { name: 'Exit fullscreen preview' }).click();

    await expectViewStateRestored(page, snapshot);
  });

  test('a search match wins over the saved position', async ({ page }) => {
    await exerciseViewState(page);
    await page.locator('[data-tree-path="other.qmd"]').click();
    await expect(page.locator('.file-path')).toHaveText('other.qmd');

    await page.getByRole('button', { name: 'Search files' }).click();
    const dialog = page.getByRole('dialog', { name: 'Search files' });
    await dialog.getByRole('searchbox', { name: 'Search files' }).fill('SEARCHTARGET70');
    await expect(dialog.locator('.search-result')).toHaveCount(1);
    await dialog.locator('.search-result').click();

    await expect(page.locator('.file-path')).toHaveText('index.qmd');
    const targetLine = page.locator('.monaco-editor .view-line', { hasText: 'Deep body 070' });
    await expect(targetLine).toBeVisible();
    await expect(page.locator('.monaco-editor .selected-text')).toHaveCount(1);
    const geometry = await page.locator('.monaco-editor').evaluate((editor) => {
      const line = Array.from(editor.querySelectorAll('.view-line')).find((candidate) =>
        candidate.textContent?.includes('SEARCHTARGET70'),
      );
      const selection = editor.querySelector('.selected-text');
      if (!line || !selection) throw new Error('Target line or selection is missing');
      return { lineTop: line.getBoundingClientRect().top, selectionTop: selection.getBoundingClientRect().top };
    });
    expect(Math.abs(geometry.lineTop - geometry.selectionTop)).toBeLessThanOrEqual(1);
  });

  test('a saved position clamps to shortened content without throwing', async ({ page }) => {
    const errors: string[] = [];
    page.on('pageerror', (error) => errors.push(error.stack ?? error.message));
    await exerciseViewState(page);
    await page.waitForTimeout(300);
    await page.locator('[data-tree-path="other.qmd"]').click();
    await expect(page.locator('.file-path')).toHaveText('other.qmd');

    await page.evaluate(async () => {
      await window.quartoDebug!.writeFile('index.qmd', '# Short\n\nBody');
    });
    await page.locator('[data-tree-path="index.qmd"]').click();
    await expect(page.locator('.file-path')).toHaveText('index.qmd');
    await expect(page.locator('.monaco-editor .view-lines')).toContainText('Body');

    await expect.poll(() => cursorLineText(page)).toBe('Body');
    expect(errors).toEqual([]);
  });

  test('a restored scroll drives preview scroll sync exactly once', async ({ page }) => {
    await page.evaluate(() => {
      const key = 'quarto-hub:preferences';
      const preferences = JSON.parse(localStorage.getItem(key)!);
      preferences.scrollSyncEnabled = true;
      localStorage.setItem(key, JSON.stringify(preferences));
    });
    await page.addInitScript(() => {
      const original = Document.prototype.querySelectorAll;
      Document.prototype.querySelectorAll = function (selectors) {
        const top = window.top as (Window & { __viewRestoreSyncCalls?: number }) | null;
        if (top !== null && selectors === '[data-loc]') {
          top.__viewRestoreSyncCalls = (top.__viewRestoreSyncCalls ?? 0) + 1;
        }
        return original.call(this, selectors);
      };
    });
    await page.setViewportSize({ width: 1280, height: 500 });
    await page.reload();
    await expect(page.locator('.monaco-editor .view-lines')).toContainText('Fold body 001', {
      timeout: 30_000,
    });
    const snapshot = await exerciseViewState(page);

    await page.locator('[data-tree-path="other.qmd"]').click();
    await expect(page.locator('.file-path')).toHaveText('other.qmd');
    await expect(page.locator('iframe[src*="q2-preview.html"]')).toBeVisible();
    await expect(page.frameLocator('iframe[src*="q2-preview.html"]').locator('[data-loc]').first()).toBeAttached();
    const instrumentation = await page.evaluate(() => {
      const iframe = document.querySelector('iframe[src*="q2-preview.html"]') as HTMLIFrameElement;
      const located = iframe.contentDocument?.querySelector('[data-loc]') as HTMLElement | null;
      (window as Window & { __viewRestoreSyncCalls?: number }).__viewRestoreSyncCalls = 0;
      iframe.contentDocument?.querySelectorAll('[data-loc]');
      return {
        located: located !== null,
        count: (window as Window & { __viewRestoreSyncCalls?: number }).__viewRestoreSyncCalls,
      };
    });
    expect(instrumentation).toEqual({ located: true, count: 1 });
    await page.evaluate(() => {
      (window as Window & { __viewRestoreSyncCalls?: number }).__viewRestoreSyncCalls = 0;
    });

    await page.locator('[data-tree-path="index.qmd"]').click();
    await expectViewStateRestored(page, snapshot, false);
    const restoreScrollCount = () => page.evaluate(() =>
      (window as Window & { __viewRestoreSyncCalls?: number }).__viewRestoreSyncCalls,
    );
    await expect.poll(restoreScrollCount).toBe(1);
    await page.waitForTimeout(400);
    expect(await restoreScrollCount()).toBe(1);
  });
});
