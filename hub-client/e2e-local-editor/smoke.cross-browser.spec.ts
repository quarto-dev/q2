import { expect, test } from './fixtures';
import {
  createDefaultProject,
  editorUrl,
  openLocalEditor,
  replaceActiveDocument,
  sandboxPreview,
  sandboxUrl,
  saveActiveDocument,
} from './helpers';
const documentText = '# Static smoke\n\nPersistent browser text.';

test.setTimeout(180_000);

test('post-deploy smoke: create, edit, render, save, and immediately reload', async ({ page }) => {
  const applicationRequests: string[] = [];
  const typstPackageRequests: string[] = [];
  const webSockets: string[] = [];
  const pageErrors: string[] = [];
  if (process.env.Q2_LOCAL_EDITOR_TRACE) {
    await page.addInitScript(() => {
      window.addEventListener('message', (event) => {
        const type = (event.data as { type?: unknown } | null)?.type;
        console.log(`[message] ${event.origin} ${String(type)}`);
      });
    });
    page.on('framenavigated', (frame) => console.log(`[framenavigated] ${frame.url()}`));
    page.on('console', (message) => console.log(`[browser:${message.type()}] ${message.text()}`));
    page.on('requestfailed', (request) =>
      console.log(`[requestfailed] ${request.url()} ${request.failure()?.errorText}`),
    );
    page.on('pageerror', (error) => console.log(`[pageerror] ${error.message}`));
  }
  page.on('request', (request) => {
    const url = new URL(request.url());
    if (/^\/(?:auth|api|health|ws)(?:\/|$)/.test(url.pathname)) applicationRequests.push(request.url());
    if (url.hostname === 'packages.typst.org') typstPackageRequests.push(request.url());
  });
  page.on('websocket', (socket) => webSockets.push(socket.url()));
  page.on('pageerror', (error) => pageErrors.push(error.message));

  await openLocalEditor(page);
  await createDefaultProject(page, 'Static smoke');
  await expect(sandboxPreview(page).locator('body')).toContainText('Quarto enables', {
    timeout: 60_000,
  });
  await replaceActiveDocument(page, documentText);
  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText(
    'Persistent browser text.',
  );

  const iframe = page.locator('iframe[title="q2-sandboxed-preview Renderer"]');
  await expect(iframe).toBeVisible({ timeout: 60_000 });
  const iframeSource = await iframe.getAttribute('src');
  expect(iframeSource).toBe(sandboxUrl);
  expect(new URL(iframeSource!, editorUrl).origin).toBe(new URL(sandboxUrl).origin);
  const preview = sandboxPreview(page);
  await expect(preview.locator('body')).toContainText('Static smoke', { timeout: 60_000 });
  await expect(preview.locator('body')).toContainText('Persistent browser text.', { timeout: 60_000 });

  await saveActiveDocument(page);
  await page.reload();
  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText(
    'Persistent browser text.',
    { timeout: 60_000 },
  );
  await expect(preview.locator('body')).toContainText('Persistent browser text.', {
    timeout: 60_000,
  });
  await expect(page.getByTestId('login-screen')).toHaveCount(0);

  expect(applicationRequests).toEqual([]);
  expect(typstPackageRequests).toEqual([]);
  expect(webSockets).toEqual([]);
  expect(pageErrors).toEqual([]);
});
