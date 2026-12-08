import { expect, test } from './fixtures';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { IMPORT_RECORDINGS } from '../src/test-utils/pandocRecordings';
import {
  createDefaultProject,
  importDocument,
  openLocalEditor,
  openTextFile,
  sandboxPreview,
} from './helpers';

const cases = [
  { fixture: 'basic-docx', extension: 'docx', marker: 'Closing paragraph.', media: true },
  { fixture: 'basic-odt', extension: 'odt', marker: 'Closing paragraph.', media: true },
  { fixture: 'basic-rtf', extension: 'rtf', marker: 'Closing paragraph.', media: true },
  { fixture: 'basic-epub', extension: 'epub', marker: 'Second heading', media: true },
  { fixture: 'basic-pptx', extension: 'pptx', marker: 'A paragraph on the second slide.', media: false },
] as const;

test.setTimeout(600_000);

test('all supported document imports produce QMD, media, and sandbox-rendered output', async ({ page }) => {
  await openLocalEditor(page);
  await createDefaultProject(page, 'Document imports');
  await openTextFile(page, 'index.qmd');

  for (const item of cases) {
    await test.step(item.fixture, async () => {
      const source = readFileSync(
        path.join(IMPORT_RECORDINGS, item.fixture, `source.${item.extension}`),
      );
      await importDocument(page, {
        name: `${item.fixture}.${item.extension}`,
        mimeType: 'application/octet-stream',
        buffer: source,
      });

      const qmdName = `${item.fixture}.qmd`;
      await expect(page).toHaveURL(new RegExp(`file/${qmdName.replace('.', '\\.')}`));
      const editor = page.locator('.monaco-editor .view-lines').first();
      await expect(editor).toContainText('First', { timeout: 60_000 });
      await expect(editor).toContainText(item.marker);
      if (item.media) {
        await expect(editor).toContainText(`${item.fixture}_media/e1d2966db753.png`);
        await expect(page.locator('.file-sidebar')).toContainText(`${item.fixture}_media`);
      } else {
        await expect(editor).toContainText('format: revealjs');
      }
      await expect(sandboxPreview(page).locator('body')).toContainText(item.marker, {
        timeout: 60_000,
      });
    });
  }
});
