import { expect, test } from '@playwright/test';

test('embed imports preserve host element and collision-probe styles', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await page.goto('/embed-host.html');

  await expect(page.locator('body')).toHaveCSS('margin', '23px');
  await expect(page.locator('body')).toHaveCSS('color', 'rgb(18, 52, 86)');
  await expect(page.locator('body')).toHaveCSS('background-color', 'rgb(247, 239, 228)');
  await expect(page.locator('body')).toHaveCSS('font-family', 'Georgia, serif');
  await expect(page.locator('body')).toHaveCSS('min-width', '0px');
  await expect(page.locator('body')).toHaveCSS('min-height', '0px');

  const link = page.locator('#host-link');
  await expect(link).toHaveCSS('color', 'rgb(137, 61, 22)');
  await expect(link).toHaveCSS('font-weight', '400');
  await expect(link).toHaveCSS('text-decoration-style', 'dotted');

  const button = page.locator('#host-button');
  await expect(button).toHaveCSS('cursor', 'crosshair');
  await expect(button).toHaveCSS('font-family', 'Georgia, serif');
  await expect(button).toHaveCSS('font-size', '19px');
  await expect(page.locator('#root')).toHaveCSS('min-height', '37px');

  const collisionProbes = [
    ['#host-dialog-header', '13px', 'rgb(21, 92, 46)'],
    ['#host-close-button', '7px', 'rgb(92, 21, 74)'],
    ['#host-dialog-content', '17px', 'rgb(38, 71, 104)'],
    ['#host-dialog-actions', '11px', 'rgb(83, 45, 19)'],
  ] as const;
  for (const [selector, padding, color] of collisionProbes) {
    await expect(page.locator(selector)).toHaveCSS('padding', padding);
    await expect(page.locator(selector)).toHaveCSS('color', color);
  }

  await expect(page.locator('#host-toast')).toHaveCSS('position', 'static');
  await expect(page.locator('#host-toast')).toHaveCSS('padding', '5px');
  await expect(page.locator('#host-toast')).toHaveCSS('border-top-width', '3px');
  await expect(page.locator('#host-empty-state')).toHaveCSS('padding', '6px');
  await expect(page.locator('#host-empty-state p')).toHaveCSS('margin', '4px');
  await expect(page.locator('#host-empty-state .hint')).toHaveCSS('font-size', '17px');
  await expect(page.locator('#host-section-header')).toHaveCSS('padding', '8px');
  await expect(page.locator('#host-section-content')).toHaveCSS('display', 'block');
  await expect(page.locator('#host-section-content')).toHaveCSS('animation-name', 'host-pulse');
  await expect(page.locator('#host-section-label')).toHaveCSS('flex-grow', '0');
  await expect(page.locator('#host-setting-toggle')).toHaveCSS('padding', '9px');
  await expect(page.locator('#host-warning-box')).toHaveCSS('padding', '10px');
  await expect(page.locator('#host-url-field')).toHaveCSS('margin-top', '3px');
  await expect(page.locator('#host-drop-zone')).toHaveCSS('padding', '12px');
  await expect(page.locator('#host-file-preview')).toHaveCSS('display', 'block');
  await expect(page.locator('#host-file-preview')).toHaveCSS('padding', '4px');
  await expect(page.locator('#host-project-header')).toHaveCSS('display', 'block');
  await expect(page.locator('#host-file-type-picker')).toHaveCSS('display', 'block');
  await expect(page.locator('#host-template-selector')).toHaveCSS('margin-bottom', '3px');
  await expect(page.locator('#host-file-action-notifications')).toHaveCSS('position', 'static');

  for (const selector of ['#host-project-part', '#host-project-settings', '#host-project-placeholder']) {
    await expect(page.locator(selector)).toHaveCSS('display', 'block');
  }
  await expect(page.locator('#host-pane')).toHaveCSS('flex-grow', '0');
  await expect(page.locator('#host-pane-divider')).toHaveCSS('cursor', 'crosshair');
  for (const selector of ['#host-file-item', '#host-folder-header', '#host-file-list', '#host-sidebar-header']) {
    await expect(page.locator(selector)).toHaveCSS('display', 'block');
    await expect(page.locator(selector)).toHaveCSS('position', 'static');
    await expect(page.locator(selector)).toHaveCSS('height', '37px');
    await expect(page.locator(selector)).toHaveCSS('padding', '14px');
  }
  for (const selector of ['#host-file-icon', '#host-file-name', '#host-folder-name', '#host-folder-chevron', '#host-folder-icon']) {
    await expect(page.locator(selector)).toHaveCSS('display', 'inline');
    await expect(page.locator(selector)).toHaveCSS('font-size', '18px');
  }
  for (const selector of ['#host-rename-input', '#host-drop-overlay']) {
    await expect(page.locator(selector)).toHaveCSS('display', 'block');
    await expect(page.locator(selector)).toHaveCSS('position', 'static');
    await expect(page.locator(selector)).toHaveCSS('padding', '15px');
  }
  for (const selector of ['#host-sidebar-sections', '#host-sidebar-section', '#host-sidebar-header-row']) {
    await expect(page.locator(selector)).toHaveCSS('display', 'block');
    await expect(page.locator(selector)).toHaveCSS('position', 'static');
    await expect(page.locator(selector)).toHaveCSS('width', '37px');
  }
  await expect(page.locator('#host-sidebar-disabled')).toHaveCSS('opacity', '1');
  await expect(page.locator('#host-sidebar-disabled')).toHaveCSS('pointer-events', 'auto');

  const motion = page.locator('#host-motion-probe');
  await expect(motion).toHaveCSS('animation-duration', '2s');
  await expect(motion).toHaveCSS('transition-duration', '2s');
  await expect(motion).toHaveCSS('animation-iteration-count', 'infinite');
});

test('embed forced-colors exception does not restyle host toasts', async ({ page }) => {
  await page.emulateMedia({ forcedColors: 'active' });
  await page.goto('/embed-host.html');
  await expect(page.locator('#host-toast')).toHaveCSS('border-top-width', '3px');
  await expect(page.locator('#host-file-action-notification')).toHaveCSS('border-top-width', '3px');
});

test('embed reduced-motion exception applies to the host page', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/embed-host.html');

  const motion = page.locator('#host-motion-probe');
  const durations = await motion.evaluate((element) => {
    const style = getComputedStyle(element);
    return {
      animation: style.animationDuration,
      transition: style.transitionDuration,
      iterations: style.animationIterationCount,
    };
  });
  expect(parseFloat(durations.animation)).toBeLessThan(0.001);
  expect(parseFloat(durations.transition)).toBeLessThan(0.001);
  expect(durations.iterations).toBe('1');
});
