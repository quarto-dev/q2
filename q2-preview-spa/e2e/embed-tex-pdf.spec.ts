/**
 * Plan 8.8: `q2 preview --ui editor` (the hub-client embed) with a `format: pdf` (TeX) document, the TeX
 * counterpart of the typst test in `embed-typst-pdf.spec.ts`. The embed has no pandoc.wasm, so its PDF pane
 * asks the server's `POST /api/preview/pdf`, which runs the machine's pandoc and TeX. Needs a `q2` built with
 * the real embed (`cargo xtask build-hub-client-embed`, then `cargo build --bin q2`), pandoc and a TeX engine;
 * each missing prerequisite skips with its reason.
 */

import { test, expect, type Page } from '@playwright/test';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';
import { isEmbedBuilt, startPreviewServer, type PreviewServerHandle } from './helpers/previewServer';
import { BROKEN_TEX, SLOW_TEX, pandocAvailable, texDoc, texEngineDir, texEnv } from './helpers/tex';

let server: PreviewServerHandle | undefined;
test.setTimeout(180_000);

test.afterEach(async () => {
  await server?.stop();
  server = undefined;
});

async function startEditor(files: { path: string; content: string }[]): Promise<PreviewServerHandle> {
  test.skip(!pandocAvailable(), 'pandoc is not on PATH');
  test.skip(texEngineDir() === undefined, 'no TeX engine found (PATH, TINYTEX_DIR, TinyTeX directories)');
  server = await startPreviewServer({ fixtureFiles: files, ui: 'editor', extraEnv: texEnv() });
  test.skip(!(await isEmbedBuilt(server)), 'q2 was built without the hub-client embed (placeholder)');
  return server;
}

const pdfFrame = (page: Page) => page.locator('[data-testid="pdf-preview-pane"] iframe[title="PDF preview"]');

async function pdfText(page: Page): Promise<string> {
  const frame = page.frameLocator('[data-testid="pdf-preview-pane"] iframe[title="PDF preview"]');
  await frame.locator('.textLayer span').first().waitFor({ timeout: 120_000 });
  return (await frame.locator('.textLayer').first().innerText()) ?? '';
}

test.describe('q2 preview --ui editor: TeX PDF', () => {
  test('the PDF pane appears, an edit replaces it, a broken edit shows diagnostics and keeps the last PDF', async ({ page }) => {
    const s = await startEditor([{ path: 'index.qmd', content: texDoc('Alpha', 'First version token ALPHA.') }]);
    await page.goto(s.url);
    await expect(page.getByTestId('pdf-preview-pane')).toBeVisible({ timeout: 60_000 });
    await expect(pdfFrame(page)).toBeAttached({ timeout: 120_000 });
    expect(await pdfText(page)).toContain('ALPHA');

    await writeFile(path.join(s.projectDir, 'index.qmd'), texDoc('Beta', 'Second version token BETA.'));
    await expect.poll(async () => (await pdfText(page).catch(() => '')).includes('BETA'), { timeout: 120_000 }).toBe(true);

    await writeFile(path.join(s.projectDir, 'index.qmd'), texDoc('Beta', BROKEN_TEX));
    const error = page.getByTestId('pdf-preview-error');
    await expect(error).toBeVisible({ timeout: 120_000 });
    await expect(error).toContainText(/\.log/);
    await expect(pdfFrame(page)).toBeAttached();
    expect(await pdfText(page)).toContain('BETA');
  });

  test('a second build holding the compile lock shows "waiting" in the pane', async ({ page }) => {
    const slow = texDoc('Slow', SLOW_TEX);
    const s = await startEditor([
      { path: 'index.qmd', content: texDoc('Alpha', 'Token ALPHA.') },
      { path: 'slow.qmd', content: slow },
    ]);
    const hold = fetch(`${s.url.split('#')[0]}api/preview/pdf`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ path: 'slow.qmd', content: slow }),
    }).catch(() => undefined);
    await page.goto(s.url);
    await expect(page.getByText(/Waiting for another TeX build to finish/)).toBeVisible({ timeout: 60_000 });
    expect(await pdfText(page)).toContain('ALPHA');
    await hold;
  });
});
