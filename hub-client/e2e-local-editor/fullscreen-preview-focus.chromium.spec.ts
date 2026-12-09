import { expect, test } from './fixtures';
import {
  createDefaultProject,
  openLocalEditor,
  openTextFile,
  replaceActiveDocument,
  sandboxPreview,
} from './helpers';

const SOURCE = [
  '---',
  'format: q2-slides',
  '---',
  '',
  '# Local first',
  '',
  '# Local second',
].join('\n');

test.setTimeout(180_000);

test('hosted local-editor q2-slides takes sandbox frame focus and navigates in fullscreen', async ({ page }) => {
  await openLocalEditor(page);
  await createDefaultProject(page, 'Fullscreen slides');
  await openTextFile(page, 'index.qmd');
  await replaceActiveDocument(page, SOURCE);
  const preview = sandboxPreview(page);
  const present = preview.locator('.reveal .slides > section.present');
  await expect(present).toContainText('Local first', { timeout: 60_000 });
  const frame = page.locator('iframe[title="q2-sandboxed-preview Renderer"]');
  const enter = page.getByRole('button', { name: 'Fullscreen preview' });
  await enter.focus();
  await page.keyboard.press('Enter');

  await expect(frame).toBeFocused();
  await page.keyboard.press('ArrowRight');
  await expect(present).toContainText('Local second');
  await page.keyboard.press('ArrowLeft');
  await expect(present).toContainText('Local first');

  await page.getByRole('button', { name: 'Exit fullscreen preview' }).click();
  await expect(enter).toBeFocused();
});
