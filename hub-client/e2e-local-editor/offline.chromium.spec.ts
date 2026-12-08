import { expect, test } from './fixtures';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { IMPORT_RECORDINGS } from '../src/test-utils/pandocRecordings';
import {
  awaitEditorServiceWorker,
  createDefaultProject,
  downloadAs,
  downloadedBytes,
  importDocument,
  openLocalEditor,
  openTextFile,
  replaceActiveDocument,
  sandboxPreview,
} from './helpers';

const docx = () =>
  readFileSync(path.join(IMPORT_RECORDINGS, 'basic-docx/source.docx'));

test('cached app shell and Pandoc work offline while the cross-origin preview does not', async ({
  page,
  context,
}) => {
  test.setTimeout(300_000);
  if (process.env.Q2_LOCAL_EDITOR_TRACE) {
    page.on('console', (message) => console.log(`[browser:${message.type()}] ${message.text()}`));
    page.on('pageerror', (error) => console.log(`[pageerror] ${error.message}`));
    page.on('requestfailed', (request) =>
      console.log(`[requestfailed] ${request.url()} ${request.failure()?.errorText}`),
    );
    page.on('framenavigated', (frame) => console.log(`[framenavigated] ${frame.url()}`));
  }
  await openLocalEditor(page);
  await createDefaultProject(page, 'Offline converter');
  await openTextFile(page, 'index.qmd');
  await importDocument(page, {
    name: 'basic-docx.docx',
    mimeType: 'application/octet-stream',
    buffer: docx(),
  });
  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText(
    'Closing paragraph.',
  );
  await expect(sandboxPreview(page).locator('body')).toContainText('Closing paragraph.', {
    timeout: 60_000,
  });
  await awaitEditorServiceWorker(page);
  await page.reload();
  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText(
    'Closing paragraph.',
    { timeout: 60_000 },
  );
  await expect(sandboxPreview(page).locator('body')).toContainText('Closing paragraph.', {
    timeout: 60_000,
  });

  await context.setOffline(true);
  await page.reload();
  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText(
    'Closing paragraph.',
    { timeout: 60_000 },
  );
  await expect(sandboxPreview(page).locator('body')).not.toContainText('Closing paragraph.', {
    timeout: 15_000,
  });

  await importDocument(
    page,
    { name: 'cached-offline.docx', mimeType: 'application/octet-stream', buffer: docx() },
    { closeReport: false },
  );
  await expect(page.getByTestId('import-report')).toHaveCount(0);
  if (process.env.Q2_LOCAL_EDITOR_TRACE) {
    console.log(`[offline-import] ${page.url()} ${await page.locator('body').innerText()}`);
  }
  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText(
    'Closing paragraph.',
    { timeout: 60_000 },
  );
});

test('cached Typst exports PDF offline without caching the pdf.js application', async ({
  page,
  context,
}) => {
  test.setTimeout(300_000);
  await openLocalEditor(page);
  await createDefaultProject(page, 'Offline PDF');
  await replaceActiveDocument(
    page,
    '---\ntitle: Offline PDF\nformat: typst\n---\n\n# Offline PDF\n\nOffline PDF marker.\n',
  );
  const viewer = page.frameLocator('.pdf-preview-host iframe[title="PDF preview"]');
  await expect(viewer.locator('.textLayer').first()).toContainText('Offline PDF marker.', {
    timeout: 180_000,
  });
  await awaitEditorServiceWorker(page);
  await page.reload();
  await expect(viewer.locator('.textLayer').first()).toContainText('Offline PDF marker.', {
    timeout: 180_000,
  });

  await context.setOffline(true);
  await page.reload();
  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText(
    'Offline PDF marker.',
    { timeout: 60_000 },
  );
  await expect(viewer.locator('.textLayer').filter({ hasText: 'Offline PDF marker.' })).toHaveCount(
    0,
    { timeout: 15_000 },
  );

  const pdf = await downloadAs(page, 'PDF via Typst (.pdf)');
  expect(new TextDecoder().decode((await downloadedBytes(pdf)).slice(0, 5))).toBe('%PDF-');
});
