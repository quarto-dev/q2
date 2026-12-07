import { expect, test } from './fixtures';
import { strFromU8, strToU8, zipSync } from 'fflate';
import {
  downloadedZip,
  openLocalEditor,
  openTextFile,
  replaceActiveDocument,
  saveActiveDocument,
  sandboxPreview,
} from './helpers';

const png = new Uint8Array([
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d,
  0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
  0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00,
  0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
  0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49,
  0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
]);

const archive = zipSync({
  '_quarto.yml': strToU8('project:\n  type: default\n'),
  'index.qmd': strToU8('---\ntitle: ZIP source\n---\n\n# ZIP source\n\nImported ZIP text.\n'),
  'logo.png': png,
});

test.setTimeout(240_000);

test('ZIP import, edit, render, and export preserve project files', async ({ page }) => {
  await openLocalEditor(page);
  await page.getByRole('button', { name: 'Import from ZIP', exact: true }).first().click();
  await page.getByLabel('ZIP file', { exact: true }).setInputFiles({
    name: 'Zip round trip.zip',
    mimeType: 'application/zip',
    buffer: Buffer.from(archive),
  });
  await expect(page.getByLabel('Name', { exact: true })).toHaveValue('Zip round trip');
  await page.getByRole('button', { name: 'Import', exact: true }).click();
  await expect(page).toHaveURL(/#\/p\//, { timeout: 60_000 });

  await openTextFile(page, 'index.qmd');
  await expect(page.locator('.file-name', { hasText: 'logo.png' })).toBeVisible();
  await replaceActiveDocument(
    page,
    '---\ntitle: Edited ZIP\n---\n\n# Edited ZIP\n\nEdited ZIP export marker.\n',
  );
  await expect(sandboxPreview(page).locator('body')).toContainText('Edited ZIP export marker.', {
    timeout: 60_000,
  });
  await saveActiveDocument(page);

  await page.goto('#/');
  await expect(page.locator('.projects-home')).toBeVisible({ timeout: 60_000 });
  await page.getByRole('button', { name: 'Actions for Zip round trip', exact: true }).click();
  const pending = page.waitForEvent('download', { timeout: 60_000 });
  await page.getByRole('menuitem', { name: 'Download as ZIP', exact: true }).click();
  const download = await pending;
  const entries = await downloadedZip(download);
  const root = download.suggestedFilename().replace(/\.zip$/, '');

  expect(strFromU8(entries[`${root}/_quarto.yml`])).toContain('type: default');
  expect(strFromU8(entries[`${root}/index.qmd`])).toContain('Edited ZIP export marker.');
  expect(new Uint8Array(entries[`${root}/logo.png`])).toEqual(png);
});
