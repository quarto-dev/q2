import { expect, test } from '@playwright/test';
import { expectNoHorizontalScroll } from './helpers/harness';

test('standalone embed drawer follows its host container and preserves modal focus', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/embed-host.html?mode=drawer');

  const host = page.getByTestId('drawer-host');
  const columns = page.getByTestId('drawer-host-columns');
  const drawer = page.locator('.sidebar-drawer');
  const sidebar = page.getByTestId('drawer-sidebar');
  const toggle = page.getByRole('button', { name: 'Toggle sidebar' });

  await expect(host).toHaveCSS('width', '600px');
  await expect(page.locator('#host-style-probes')).toHaveCount(0);
  await expect(page.locator('.editor-container')).toHaveCount(0);
  await expect(drawer).toHaveCSS('position', 'absolute');
  await expect(drawer).toHaveAttribute('inert', '');
  await expect(toggle).toHaveAttribute('aria-expanded', 'false');
  const closedBox = await drawer.boundingBox();
  const columnsBox = await columns.boundingBox();
  expect(closedBox).not.toBeNull();
  expect(columnsBox).not.toBeNull();
  expect(closedBox!.x + closedBox!.width).toBeLessThanOrEqual(columnsBox!.x);
  await expectNoHorizontalScroll(page, '[data-testid="drawer-host-columns"]');

  await toggle.click();
  const scrim = page.locator('.drawer-scrim');
  await expect(drawer).toHaveClass(/open/);
  await expect(drawer).toBeInViewport();
  await expect(sidebar.getByRole('button', { name: 'Drawer action' })).toBeFocused();
  expect(await drawer.getAttribute('inert')).toBeNull();
  await expect(scrim).toBeVisible();
  const scrimBox = await scrim.boundingBox();
  const openColumnsBox = await columns.boundingBox();
  expect(scrimBox).not.toBeNull();
  expect(openColumnsBox).not.toBeNull();
  expect(scrimBox!.x).toBe(openColumnsBox!.x);
  expect(scrimBox!.y).toBe(openColumnsBox!.y);
  expect(scrimBox!.width).toBe(openColumnsBox!.width);
  expect(scrimBox!.height).toBe(openColumnsBox!.height);

  await page.keyboard.press('Escape');
  await expect(scrim).toHaveCount(0);
  await expect(toggle).toBeFocused();
  await expect(drawer).toHaveAttribute('inert', '');
  await expect(toggle).toHaveAttribute('aria-expanded', 'false');

  await host.evaluate((element) => { element.style.width = '1000px'; });
  await expect(host).toHaveCSS('width', '1000px');
  await expect(drawer).toHaveCSS('display', 'contents');
  await expect(sidebar).toBeVisible();
  await expect(toggle).toHaveAttribute('aria-expanded', 'true');
  expect(await drawer.getAttribute('inert')).toBeNull();
  await expectNoHorizontalScroll(page, '[data-testid="drawer-host-columns"]');

  await host.evaluate((element) => { element.style.width = '600px'; });
  await expect(host).toHaveCSS('width', '600px');
  await expect(drawer).toHaveCSS('display', 'block');
  await expect(drawer).toHaveAttribute('inert', '');
  await expect(toggle).toHaveAttribute('aria-expanded', 'false');
  await expect.poll(async () => {
    const box = await drawer.boundingBox();
    return box ? box.x + box.width : Number.POSITIVE_INFINITY;
  }).toBeLessThanOrEqual(openColumnsBox!.x);
  await expectNoHorizontalScroll(page, '[data-testid="drawer-host-columns"]');
});
