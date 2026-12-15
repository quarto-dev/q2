import { expect, test } from './fixtures';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { strFromU8 } from 'fflate';
import { IMPORT_RECORDINGS } from '../src/test-utils/pandocRecordings';
import {
  createDefaultProject,
  downloadAs,
  downloadedBytes,
  downloadedZip,
  importDocument,
  openLocalEditor,
  openTextFile,
  replaceActiveDocument,
  sandboxPreview,
} from './helpers';

test.setTimeout(600_000);

test('DOCX import/export and Typst PDF export/view work without application services', async ({ page }) => {
  await openLocalEditor(page);
  await createDefaultProject(page, 'Cross-browser conversion');
  await openTextFile(page, 'index.qmd');
  await importDocument(page, {
    name: 'basic-docx.docx',
    mimeType: 'application/octet-stream',
    buffer: readFileSync(path.join(IMPORT_RECORDINGS, 'basic-docx/source.docx')),
  });
  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText(
    'Closing paragraph.',
    { timeout: 60_000 },
  );
  await expect(sandboxPreview(page).locator('body')).toContainText('Closing paragraph.', {
    timeout: 60_000,
  });

  const docx = await downloadAs(page, 'Word (.docx)');
  const docxEntries = await downloadedZip(docx);
  expect(strFromU8(docxEntries['word/document.xml'])).toContain('Closing paragraph.');

  await openTextFile(page, 'index.qmd');
  await replaceActiveDocument(
    page,
    '---\ntitle: PDF smoke\nformat: typst\n---\n\n# PDF smoke\n\nCross-browser PDF marker.\n',
  );
  const viewer = page.frameLocator('.pdf-preview-host iframe[title="PDF preview"]');
  await expect(viewer.locator('.textLayer').first()).toContainText('Cross-browser PDF marker.', {
    timeout: 180_000,
  });

  const pdf = await downloadAs(page, 'PDF via Typst (.pdf)');
  const pdfBytes = await downloadedBytes(pdf);
  expect(new TextDecoder().decode(pdfBytes.slice(0, 5))).toBe('%PDF-');
});
