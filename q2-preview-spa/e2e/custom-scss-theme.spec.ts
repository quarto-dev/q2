/**
 * Custom `.scss` themes in `q2 preview` (bd-cmefgkq8, bd-3zm8g9ep).
 *
 * The theme and its partials must reach the browser's VFS, or the render
 * fails with Q-14-4, and the watcher must follow edits to them. Project mode
 * finds them by walking the directory; a single file has no walk, so they
 * come from `resolve_single_file_deps`.
 */

import { test, expect, type Page } from '@playwright/test';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';
import { startPreviewServer, type PreviewServerHandle } from './helpers/previewServer';

const RED = { hex: '#ff0102', rgb: 'rgb(255, 1, 2)' };
const BLUE = { hex: '#0102ff', rgb: 'rgb(1, 2, 255)' };

const FRONT_MATTER = `title: Themed
format:
  html:
    theme: theme.scss
`;
const THEME = `/*-- scss:defaults --*/
@import "colors";
$body-bg: $page-bg;
`;
const partial = (hex: string) => `$page-bg: ${hex};\n`;

const files = [
  { path: 'index.qmd', content: `---\n${FRONT_MATTER}---\n\nHello.\n` },
  { path: 'theme.scss', content: THEME },
  { path: '_colors.scss', content: partial(RED.hex) },
];

let server: PreviewServerHandle;

test.afterEach(async () => {
  await server?.stop();
});

async function expectBodyBackground(page: Page, rgb: string) {
  await expect
    .poll(
      () =>
        page.evaluate(() => {
          const body = document.querySelector('iframe')?.contentDocument?.body;
          return body ? getComputedStyle(body).backgroundColor : null;
        }),
      { timeout: 30_000 },
    )
    .toBe(rgb);
}

async function checkThemeAndPartialEdit(page: Page) {
  await page.goto(server.url);
  await expectBodyBackground(page, RED.rgb);
  await writeFile(path.join(server.projectDir, '_colors.scss'), partial(BLUE.hex));
  await expectBodyBackground(page, BLUE.rgb);
}

test('project: the theme applies and follows an edit to its partial', async ({ page }) => {
  server = await startPreviewServer({
    fixtureFiles: [{ path: '_quarto.yml', content: 'project:\n  type: website\n' }, ...files],
  });
  await checkThemeAndPartialEdit(page);
});

test('single file: the theme applies and follows an edit to its partial', async ({ page }) => {
  server = await startPreviewServer({ fixtureFiles: files, targetFile: 'index.qmd' });
  await checkThemeAndPartialEdit(page);
});
