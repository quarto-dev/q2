/**
 * axe-core scans of interactive gallery states — the open menu and the
 * visible tooltip — which the static per-page baseline scans never
 * render (Phase 2's extension of the Phase 0 axe coverage to every
 * gallery surface).
 *
 * Unlike the characterization baseline (which records existing
 * violations), these surfaces were built to the APG patterns in Phase 1,
 * so the contract is strict: any serious/critical violation inside the
 * interactive element fails. Scans are scoped with .include() so the
 * gallery page's own baselined contrast issues don't leak in.
 */

import { test, expect } from '@playwright/test';
import { AxeBuilder } from '@axe-core/playwright';
import { THEMES, bootHarness, type Theme } from './helpers/harness';

test.setTimeout(60_000);

async function expectNoBlockingViolations(page: Parameters<typeof bootHarness>[0], include: string) {
  const results = await new AxeBuilder({ page }).include(include).analyze();
  const blocking = results.violations.filter(
    (v) => v.impact === 'serious' || v.impact === 'critical',
  );
  expect(blocking.map((v) => `${v.id}: ${v.nodes.map((node) => node.target.join(' ')).join(', ')}`)).toEqual([]);
}

for (const theme of THEMES) {
  test(`axe: gallery menu open — ${theme} theme`, async ({ page }) => {
    await bootHarness(page, 'gallery', 'text=Component gallery', theme as Theme);
    await page.click('button:has-text("Gallery menu")');
    await expect(page.locator('[role="menu"]')).toBeVisible();
    await expectNoBlockingViolations(page, '[role="menu"]');
  });

  test(`axe: gallery tooltip visible — ${theme} theme`, async ({ page }) => {
    await bootHarness(page, 'gallery', 'text=Component gallery', theme as Theme);
    await page.getByRole('button', { name: 'Hover or focus me' }).focus();
    await expect(page.locator('[role="tooltip"]')).toBeVisible();
    await expectNoBlockingViolations(page, '[role="tooltip"]');
  });

  test(`axe: gallery split divider focused — ${theme} theme`, async ({ page }) => {
    await bootHarness(page, 'gallery', 'text=Component gallery', theme as Theme);
    const divider = page.getByRole('separator', { name: 'Resize panes' });
    await divider.focus();
    await expect(divider).toHaveAttribute('aria-valuenow', '50');
    await page.keyboard.press('ArrowRight');
    await expect(divider).toHaveAttribute('aria-valuenow', '55');
    await expect(divider).toBeFocused();
    expect(await divider.evaluate((element) => getComputedStyle(element).outlineStyle)).not.toBe('none');
    await expectNoBlockingViolations(page, '.split-frame');
  });

  test(`axe: gallery pending confirmation — ${theme} theme`, async ({ page }) => {
    await bootHarness(page, 'gallery', 'text=Component gallery', theme as Theme);
    await page.getByRole('button', { name: 'Pending confirmation' }).click();
    const dialog = page.getByRole('dialog', { name: 'Delete chapter.qmd?' });
    await dialog.getByRole('button', { name: 'Delete', exact: true }).click();
    await expect(dialog.getByRole('button', { name: 'Delete', exact: true })).toBeDisabled();
    await expectNoBlockingViolations(page, '.confirm-dialog');
  });

  test(`axe: gallery failed confirmation — ${theme} theme`, async ({ page }) => {
    await bootHarness(page, 'gallery', 'text=Component gallery', theme as Theme);
    await page.getByRole('button', { name: 'Failed confirmation' }).click();
    const dialog = page.getByRole('dialog', { name: 'Delete chapter.qmd?' });
    await dialog.getByRole('button', { name: 'Delete', exact: true }).click();
    await expect(dialog.locator('.qh-error.inline')).toHaveText('The file could not be deleted.');
    await expectNoBlockingViolations(page, '.confirm-dialog');
  });

  test(`axe: gallery persistent error notifications — ${theme} theme`, async ({ page }) => {
    await bootHarness(page, 'gallery', 'text=Component gallery', theme as Theme);
    await expect(page.locator('[data-testid="gallery-error-notifications"] [role="alert"]')).toHaveCount(2);
    await expectNoBlockingViolations(page, '[data-testid="gallery-error-notifications"]');
  });

  test(`axe: gallery project part states — ${theme} theme`, async ({ page }) => {
    await bootHarness(page, 'gallery', 'text=Component gallery', theme as Theme);
    await expect(page.locator('.project-part-placeholder')).toHaveCount(3);
    await expect(page.getByRole('status', { name: 'Loading document' })).toBeVisible();
    await expect(page.getByTestId('gallery-connection-status')).toBeVisible();
    await expectNoBlockingViolations(page, '[data-testid="gallery-project-parts"]');
  });

  test(`axe: gallery audited production parts — ${theme} theme`, async ({ page }) => {
    await bootHarness(page, 'gallery', 'text=Component gallery', theme as Theme);
    const parts = page.getByTestId('gallery-production-parts');
    await expect(parts.getByText('Gallery changes saved.')).toBeVisible();
    await expect(parts.getByRole('button', { name: /Offline — not synced/ })).toBeVisible();
    await expect(parts.getByTitle('q2-debug Renderer')).toBeVisible();
    await expect(page.frameLocator('iframe[title="q2-debug Renderer"]').getByText('Debug renderer content')).toBeVisible();
    await expect(page.getByTestId('gallery-audited-icons').locator('svg')).toHaveCount(5);
    await expectNoBlockingViolations(page, '[data-testid="gallery-inline-production-parts"]');
    await expectNoBlockingViolations(page, '[data-testid="gallery-audited-icons"]');
  });
}
