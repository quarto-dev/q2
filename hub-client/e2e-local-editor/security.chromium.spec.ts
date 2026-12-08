import { expect, test } from './fixtures';
import {
  createDefaultProject,
  editorUrl,
  openLocalEditor,
  openTextFile,
  replaceActiveDocument,
  sandboxPreview,
  sandboxUrl,
  saveActiveDocument,
} from './helpers';

test('debug entries and application routes stay unavailable in the static artifact', async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem('quartoDebug', '1'));
  const requests: string[] = [];
  const webSockets: string[] = [];
  page.on('request', (request) => requests.push(request.url()));
  page.on('websocket', (socket) => webSockets.push(socket.url()));

  await openLocalEditor(page);
  expect(await page.evaluate(() => 'quartoDebug' in window)).toBe(false);
  await expect(page.getByRole('button', { name: /Share|Copy link|Open in new tab|Execute|Connection/ })).toHaveCount(0);

  for (const route of ['#/share/doc', '#/join-collection/collection', '#/link-project-set/doc', '#/classic', '#/dev/tokens', '#/debug']) {
    await page.goto(`${editorUrl}${route}`);
    await expect(page.locator('.projects-home')).toBeVisible({ timeout: 30_000 });
    await expect(page).toHaveURL(/#\/$/);
  }

  for (const entry of ['debug.html', 'q2-debug.html', 'q2-preview.html', 'q2-raw.html', 'q2-sandboxed-preview/']) {
    const response = await page.goto(`${editorUrl}${entry}`);
    expect(response?.status(), entry).toBe(404);
    await expect(page.locator('#root')).toHaveCount(0);
  }

  await page.goto(editorUrl);
  await expect(page.locator('.projects-home')).toBeVisible({ timeout: 30_000 });
  const unexpectedOrigins = requests
    .filter((request) => /^https?:/.test(request))
    .filter((request) => {
      const origin = new URL(request).origin;
      return ![
        new URL(editorUrl).origin,
        new URL(sandboxUrl).origin,
        'https://fonts.googleapis.com',
        'https://fonts.gstatic.com',
      ].includes(origin);
    });
  expect(unexpectedOrigins).toEqual([]);
  expect(webSockets).toEqual([]);
});

test('hostile frame messages are ignored and a second tab cannot mount the workspace', async ({ page, context }) => {
  await page.addInitScript(() => localStorage.setItem('quartoDebug', '1'));
  await openLocalEditor(page);
  await createDefaultProject(page, 'Static security');
  await openTextFile(page, 'index.qmd');
  await expect(sandboxPreview(page).locator('body')).toContainText('Quarto', { timeout: 60_000 });
  expect(await page.evaluate(() => 'quartoDebug' in window)).toBe(false);
  await expect(page.getByRole('button', { name: /Share|Copy link|Open in new tab|Execute|Connection/ })).toHaveCount(0);
  const sandboxFrame = page.frames().find((frame) => frame.url() === sandboxUrl);
  expect(sandboxFrame).toBeDefined();
  const sandboxDatabases = await sandboxFrame!.evaluate(async () =>
    (await indexedDB.databases()).map((database) => database.name),
  );
  expect(sandboxDatabases).not.toContain('automerge');
  expect(sandboxDatabases).not.toContain('quarto-hub');
  const originalUrl = page.url();

  await page.evaluate((expectedOrigin) => {
    const iframe = document.querySelector('iframe[title="q2-sandboxed-preview Renderer"]') as HTMLIFrameElement;
    for (const event of [
      new MessageEvent('message', {
        origin: 'https://attacker.invalid',
        source: iframe.contentWindow,
        data: { type: 'NAVIGATE_TO_DOCUMENT', path: 'attacker.qmd' },
      }),
      new MessageEvent('message', {
        origin: expectedOrigin,
        source: window,
        data: { type: 'NAVIGATE_TO_DOCUMENT', path: 'attacker.qmd' },
      }),
    ]) {
      window.dispatchEvent(event);
    }
  }, new URL(sandboxUrl).origin);
  await expect(page).toHaveURL(originalUrl);
  await expect(sandboxPreview(page).locator('body')).toContainText('Quarto');

  const navigatedUrl = `${editorUrl}q2-source.json`;
  await page.evaluate((url) => {
    const iframe = document.querySelector('iframe[title="q2-sandboxed-preview Renderer"]') as HTMLIFrameElement;
    iframe.src = url;
  }, navigatedUrl);
  await expect.poll(() => sandboxFrame!.url()).toBe(navigatedUrl);
  await page.evaluate((origin) => {
    const iframe = document.querySelector('iframe[title="q2-sandboxed-preview Renderer"]') as HTMLIFrameElement;
    window.dispatchEvent(new MessageEvent('message', {
      origin,
      source: iframe.contentWindow,
      data: { type: 'NAVIGATE_TO_DOCUMENT', path: 'attacker.qmd' },
    }));
  }, new URL(editorUrl).origin);
  await expect(page).toHaveURL(originalUrl);
  await page.reload();
  await expect(sandboxPreview(page).locator('body')).toContainText('Quarto', { timeout: 60_000 });

  const second = await context.newPage();
  await second.goto(editorUrl);
  await expect(second.getByRole('alert')).toContainText('Quarto is already open in another tab', {
    timeout: 30_000,
  });
  await expect(second.locator('.projects-home')).toHaveCount(0);
  await expect(page.locator('.file-sidebar')).toBeVisible();
  await expect(page).toHaveURL(originalUrl);
  await replaceActiveDocument(page, '# First tab\n\nFirst-tab integrity preserved.');
  await saveActiveDocument(page);
  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText(
    'First-tab integrity preserved.',
  );
  await expect(second.getByRole('alert')).toContainText('Quarto is already open in another tab');
});
