import { expect, test } from './fixtures';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { IMPORT_RECORDINGS } from '../src/test-utils/pandocRecordings';
import {
  createDefaultProject,
  importDocument,
  openLocalEditor,
  openTextFile,
} from './helpers';

const source = (fixture: string, extension = 'docx') =>
  readFileSync(path.join(IMPORT_RECORDINGS, fixture, `source.${extension}`));

async function closeImportDialog(page: Parameters<typeof openLocalEditor>[0]) {
  await page.getByRole('dialog').getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
}

test.describe('conversion diagnostics', () => {
  test.setTimeout(300_000);

  test('unsupported, corrupt, and warning imports retain actionable diagnostics', async ({ page }) => {
    await openLocalEditor(page);
    await createDefaultProject(page, 'Conversion diagnostics');
    await openTextFile(page, 'index.qmd');

    await page.getByTestId('import-file-input').setInputFiles({
      name: 'unsupported.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from('a,b\n1,2\n'),
    });
    await expect(page.getByText(/\[Q-24-1\]/)).toBeVisible();
    await expect(page.getByRole('dialog').getByRole('button', { name: 'Import', exact: true })).toBeDisabled();
    await closeImportDialog(page);

    await importDocument(
      page,
      { name: 'corrupt-docx.docx', mimeType: 'application/octet-stream', buffer: source('corrupt-docx') },
      { closeReport: false },
    );
    await expect(page.getByTestId('import-report')).toContainText('Q-24-3');
    await page.getByRole('dialog').locator('.qh-btn.primary').click();

    await importDocument(
      page,
      { name: 'emf-docx.docx', mimeType: 'application/octet-stream', buffer: source('emf-docx') },
      { closeReport: false },
    );
    const report = page.getByTestId('import-report');
    await expect(report).toContainText('Q-24-10');
    await expect(report).toContainText('Q-24-9');
    await page.getByRole('dialog').locator('.qh-btn.primary').click();
    const editor = page.locator('.monaco-editor .view-lines').first();
    await expect(editor).toContainText(/emf-docx_media\/[0-9a-f]{12}\.svg/);
    await expect(editor).toContainText(/emf-docx_media\/[0-9a-f]{12}\.wmf/);
  });
});

test('cancelling a first-use converter download writes nothing and permits a retry', async ({ page }) => {
  test.setTimeout(300_000);
  await openLocalEditor(page);
  await createDefaultProject(page, 'Conversion cancellation');
  await openTextFile(page, 'index.qmd');

  let release: (() => void) | undefined;
  const requested = new Promise<void>((resolve) => {
    void page.route('**/pandoc/pandoc.wasm.gz', (route) => {
      release = () => void route.abort();
      resolve();
    });
  });
  await page.getByTestId('import-file-input').setInputFiles({
    name: 'basic-docx.docx',
    mimeType: 'application/octet-stream',
    buffer: source('basic-docx'),
  });
  await page.getByRole('dialog').getByRole('button', { name: 'Import', exact: true }).click();
  await requested;
  await page.getByRole('dialog').getByRole('button', { name: 'Cancel', exact: true }).click();
  release?.();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.locator('.file-name', { hasText: 'basic-docx.qmd' })).toHaveCount(0);

  await page.unroute('**/pandoc/pandoc.wasm.gz');
  await importDocument(page, {
    name: 'basic-docx.docx',
    mimeType: 'application/octet-stream',
    buffer: source('basic-docx'),
  });
  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText('Closing paragraph.');
});

test('an offline uncached converter reports how to recover', async ({ page, context }) => {
  test.setTimeout(300_000);
  await openLocalEditor(page);
  await createDefaultProject(page, 'Offline conversion');
  await openTextFile(page, 'index.qmd');
  await context.setOffline(true);

  await importDocument(
    page,
    { name: 'basic-docx.docx', mimeType: 'application/octet-stream', buffer: source('basic-docx') },
    { closeReport: false },
  );
  await expect(page.getByTestId('import-report')).toContainText(
    'You are offline and the converter is not saved yet. Connect once to download it',
  );
  await expect(page.locator('.file-name', { hasText: 'basic-docx.qmd' })).toHaveCount(0);
  await context.setOffline(false);
});
