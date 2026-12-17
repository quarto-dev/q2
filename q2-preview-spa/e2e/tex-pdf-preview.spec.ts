/**
 * Live PDF preview of `format: pdf` (TeX) pages in the viewer SPA (plan 8.8), the TeX counterpart of
 * `typst-pdf-preview.spec.ts`. Spawns the real `q2 preview`; the server runs the machine's pandoc and TeX
 * (`POST /api/preview/pdf`) and the SPA shows the bytes in the bundled pdf.js. Skips without pandoc or a TeX
 * engine, and when the embedded SPA is the placeholder tree. Matrix cells covered: the PDF appears, a
 * superseding edit replaces it, diagnostics with the log path appear, progress (a second build holding the
 * compile lock shows "waiting"), and `QUARTO_PREVIEW_TEX_TIMEOUT` ends a build.
 */

import { test, expect, type FrameLocator, type Page } from '@playwright/test';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';
import { startPreviewServer, type FixtureFile, type PreviewServerHandle } from './helpers/previewServer';
import { BROKEN_TEX, SLOW_TEX, pandocAvailable, texDoc, texEngineDir, texEnv } from './helpers/tex';

let server: PreviewServerHandle | undefined;

// A cold TeX compile (font cache) plus pdf.js startup outlasts the 30 s default.
test.setTimeout(150_000);

test.beforeEach(() => {
  test.skip(!pandocAvailable(), 'native pandoc is not on PATH');
  test.skip(texEngineDir() === undefined, 'no TeX engine found (PATH, TINYTEX_DIR, TinyTeX directories)');
});

test.afterEach(async () => {
  await server?.stop();
  server = undefined;
});

async function start(fixtureFiles: FixtureFile[], extraEnv: Record<string, string> = {}): Promise<PreviewServerHandle> {
  server = await startPreviewServer({ fixtureFiles, extraEnv: { ...texEnv(), ...extraEnv } });
  const probe = await fetch(`${server.url}pdfjs/web/viewer.html`);
  test.skip(!probe.ok, 'the embedded SPA is the placeholder: no pdf.js tree to load');
  return server;
}

const pdfFrame = (page: Page): FrameLocator => page.frameLocator('iframe[title="PDF preview"]');
const textLayer = (page: Page) => pdfFrame(page).locator('.textLayer');

test('a TeX page shows a PDF with its heading in the text layer', async ({ page }) => {
  const s = await start([{ path: 'index.qmd', content: texDoc('Alpha heading') }]);
  await page.goto(s.url);
  await expect(textLayer(page)).toContainText('Alpha heading', { timeout: 120_000 });
  await expect(page.locator('iframe[src*="q2-preview.html"]')).toHaveCount(0);
});

test('a superseding edit replaces the PDF', async ({ page }) => {
  const s = await start([{ path: 'index.qmd', content: texDoc('Alpha heading') }]);
  await page.goto(s.url);
  await expect(textLayer(page)).toContainText('Alpha heading', { timeout: 120_000 });
  await writeFile(path.join(s.projectDir, 'index.qmd'), texDoc('Beta heading'));
  await expect(textLayer(page)).toContainText('Beta heading', { timeout: 120_000 });
});

test('a failing document shows its diagnostics with the log path and keeps the last PDF', async ({ page }) => {
  const s = await start([{ path: 'index.qmd', content: texDoc('Alpha heading') }]);
  await page.goto(s.url);
  await expect(textLayer(page)).toContainText('Alpha heading', { timeout: 120_000 });
  await writeFile(path.join(s.projectDir, 'index.qmd'), texDoc('Alpha heading', BROKEN_TEX));
  const alert = page.getByRole('alert');
  await expect(alert).toBeVisible({ timeout: 120_000 });
  await expect(alert).toContainText(/Too many|extra|brace|did not compile/i);
  await expect(alert).toContainText(/\.log/);
  await expect(textLayer(page)).toContainText('Alpha heading');
});

test('a second build holding the compile lock shows "waiting" in the pane', async ({ page }) => {
  // `slow.qmd` is built from outside the browser to hold the machine-wide compile lock; the page the viewer
  // shows must then wait for it.
  const slow = texDoc('Slow', SLOW_TEX);
  const s = await start([
    { path: 'index.qmd', content: texDoc('Alpha heading') },
    { path: 'slow.qmd', content: slow },
  ]);
  const hold = fetch(new URL("api/preview/pdf", s.url), {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ path: 'slow.qmd', content: slow }),
  }).catch(() => undefined);
  await page.goto(s.url);
  await expect(page.getByText(/Waiting for another TeX build to finish/)).toBeVisible({ timeout: 60_000 });
  await expect(textLayer(page)).toContainText('Alpha heading', { timeout: 120_000 });
  await hold;
});

test('QUARTO_PREVIEW_TEX_TIMEOUT ends a build with a diagnostic', async ({ page }) => {
  const s = await start([{ path: 'index.qmd', content: texDoc('Slow', SLOW_TEX) }], { QUARTO_PREVIEW_TEX_TIMEOUT: '1' });
  await page.goto(s.url);
  await expect(page.getByRole('alert')).toBeVisible({ timeout: 120_000 });
  await expect(page.getByRole('alert')).toContainText(/time|10/i);
});
