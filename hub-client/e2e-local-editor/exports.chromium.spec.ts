import { expect, test } from './fixtures';
import { strFromU8, strToU8, zipSync } from 'fflate';
import {
  createDefaultProject,
  downloadAs,
  downloadedBytes,
  downloadedZip,
  downloadedZipText,
  openLocalEditor,
  openTextFile,
  replaceActiveDocument,
} from './helpers';

const marker = 'Browser export marker.';
const bookArchive = zipSync({
  '_quarto.yml': strToU8(
    'project:\n  type: book\nbook:\n  title: Small Book\n  chapters:\n    - index.qmd\n    - one.qmd\n    - two.qmd\n',
  ),
  'index.qmd': strToU8('# Preface\n\nHello preface.\n'),
  'one.qmd': strToU8('# One\n\nFirst chapter text.\n'),
  'two.qmd': strToU8('# Two\n\nSecond chapter text.\n'),
});

test.setTimeout(600_000);

test('all exports have valid containers and inspectable content, including both EPUB scopes', async ({ page }) => {
  await openLocalEditor(page);
  await createDefaultProject(page, 'Export matrix');
  await openTextFile(page, 'index.qmd');
  await replaceActiveDocument(
    page,
    `---\ntitle: Export matrix\n---\n\n# Export matrix\n\n${marker}\n`,
  );

  const docx = await downloadAs(page, 'Word (.docx)');
  const docxEntries = await downloadedZip(docx);
  expect(strFromU8(docxEntries['word/document.xml'])).toContain(marker);

  const odt = await downloadAs(page, 'OpenDocument (.odt)');
  const odtEntries = await downloadedZip(odt);
  expect(strFromU8(odtEntries['mimetype'])).toBe(
    'application/vnd.oasis.opendocument.text',
  );
  expect(strFromU8(odtEntries['content.xml'])).toContain(marker);

  const pptx = await downloadAs(page, 'PowerPoint (.pptx)');
  const pptxEntries = await downloadedZip(pptx);
  const slideText = Object.entries(pptxEntries)
    .filter(([name]) => /^ppt\/slides\/slide\d+\.xml$/.test(name))
    .map(([, bytes]) => strFromU8(bytes))
    .join('\n');
  expect(slideText).toContain(marker);

  const epub = await downloadAs(page, 'EPUB (.epub)');
  const epubEntries = await downloadedZip(epub);
  expect(strFromU8(epubEntries['mimetype'])).toBe('application/epub+zip');
  expect(await downloadedZipText(epub)).toContain(marker);

  const typst = await downloadAs(page, 'Typst source (.typ)');
  const typstText = new TextDecoder().decode(await downloadedBytes(typst));
  expect(typstText).toContain(marker);
  expect(typstText).toContain('#show: doc => article(');

  const pdf = await downloadAs(page, 'PDF via Typst (.pdf)');
  const pdfBytes = await downloadedBytes(pdf);
  expect(new TextDecoder().decode(pdfBytes.slice(0, 5))).toBe('%PDF-');
  const pdfText = await page.evaluate(async (base64) => {
    const bytes = Uint8Array.from(atob(base64), (character) => character.charCodeAt(0));
    const pdfjs = await import('/pdfjs/build/pdf.mjs');
    pdfjs.GlobalWorkerOptions.workerSrc = '/pdfjs/build/pdf.worker.mjs';
    const document = await pdfjs.getDocument({ data: bytes }).promise;
    const pages = [];
    for (let number = 1; number <= document.numPages; number++) {
      const page = await document.getPage(number);
      const content = await page.getTextContent();
      pages.push(content.items.map((item) => item.str ?? '').join(' '));
    }
    return pages.join('\n');
  }, Buffer.from(pdfBytes).toString('base64'));
  expect(pdfText).toContain(marker);

  await page.goto('#/');
  await expect(page.locator('.projects-home')).toBeVisible({ timeout: 60_000 });
  await page.getByRole('button', { name: 'Import from ZIP', exact: true }).first().click();
  await page.getByLabel('ZIP file', { exact: true }).setInputFiles({
    name: 'Small Book.zip',
    mimeType: 'application/zip',
    buffer: Buffer.from(bookArchive),
  });
  await page.getByRole('button', { name: 'Import', exact: true }).click();
  await expect(page).toHaveURL(/#\/p\//, { timeout: 60_000 });
  await openTextFile(page, 'one.qmd');

  const wholeBook = await downloadAs(page, 'Download book as EPUB (.epub)');
  const wholeBookText = await downloadedZipText(wholeBook);
  for (const text of ['Hello preface.', 'First chapter text.', 'Second chapter text.']) {
    expect(wholeBookText).toContain(text);
  }

  const chapter = await downloadAs(page, /This chapter only.*EPUB/);
  const chapterText = await downloadedZipText(chapter);
  expect(chapterText).toContain('First chapter text.');
  expect(chapterText).not.toContain('Second chapter text.');
});
