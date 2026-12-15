import { test, expect, type BrowserContext } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { AUTHOR_E2E_INFO_PATH, type AuthorE2EInfo } from './setup';

const info: AuthorE2EInfo = JSON.parse(readFileSync(AUTHOR_E2E_INFO_PATH, 'utf-8'));
const workspaceSelector = '.projects-home, .project-selector, .editor-container';

test.setTimeout(60_000);

async function enableAuth(context: BrowserContext): Promise<void> {
  await context.addInitScript(() => {
    (window as Window & { __QUARTO_TEST_AUTH_ENABLED__?: boolean })
      .__QUARTO_TEST_AUTH_ENABLED__ = true;
  });
}

test('signed out without a cookie cannot mount the workspace or open sync', async ({ browser }) => {
  const context = await browser.newContext();
  await enableAuth(context);
  const page = await context.newPage();
  const syncSockets: string[] = [];
  page.on('websocket', (socket) => {
    if (new URL(socket.url()).pathname === '/ws') syncSockets.push(socket.url());
  });

  await page.goto(info.proxyAuthUrl);
  await expect(page.getByTestId('login-screen')).toBeVisible();
  await expect(page.getByTestId('continue-offline')).toHaveCount(0);
  await expect(page.locator(workspaceSelector)).toHaveCount(0);
  expect(syncSockets).toEqual([]);

  await context.close();
});

test('a valid Alice session cookie reaches the workspace', async ({ browser }) => {
  const context = await browser.newContext();
  await context.addCookies([
    {
      name: 'quarto_hub_token',
      value: info.alice.session,
      domain: '127.0.0.1',
      path: '/',
    },
  ]);
  await enableAuth(context);
  const page = await context.newPage();

  await page.goto(info.proxyAuthUrl);
  await expect(page.locator('.projects-home')).toBeVisible();
  await expect(page.getByTestId('login-screen')).toHaveCount(0);

  await context.close();
});
