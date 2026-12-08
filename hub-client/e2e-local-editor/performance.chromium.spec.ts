import { createHash } from 'node:crypto';
import { strToU8, zipSync } from 'fflate';
import { expect, test } from './fixtures';
import {
  createDefaultProject,
  downloadedZip,
  editorUrl,
  openLocalEditor,
  openTextFile,
  replaceActiveDocument,
  saveActiveDocument,
} from './helpers';

const binary = Uint8Array.from({ length: 5 * 1024 * 1024 }, (_, index) => index % 251);
const archive = zipSync({
  '_quarto.yml': strToU8('project:\n  type: default\n'),
  'index.qmd': strToU8('# Performance\n\nStorage performance marker.\n'),
  'blob.bin': binary,
  ...Object.fromEntries(
    Array.from({ length: 99 }, (_, index) => [
      `docs/doc-${String(index).padStart(2, '0')}.qmd`,
      strToU8(`# Document ${index}\n`),
    ]),
  ),
});

function digest(bytes: Uint8Array) {
  return createHash('sha256').update(bytes).digest('hex');
}

function summarize(values: number[]) {
  if (values.length === 0) return { count: 0, meanMs: 0, p50Ms: 0, p95Ms: 0, maxMs: 0 };
  const sorted = [...values].sort((a, b) => a - b);
  return {
    count: values.length,
    meanMs: values.reduce((sum, value) => sum + value, 0) / values.length,
    p50Ms: sorted[Math.floor(sorted.length * 0.5)],
    p95Ms: sorted[Math.floor(sorted.length * 0.95)],
    maxMs: sorted.at(-1),
  };
}

test('storage performance: 100 edits, 100-document reopen, and 5 MiB round trip', async ({
  page,
}, testInfo) => {
  test.setTimeout(900_000);
  await page.addInitScript(() => {
    const target = window as unknown as { __storageLongTasks: number[] };
    target.__storageLongTasks = [];
    new PerformanceObserver((list) => {
      target.__storageLongTasks.push(...list.getEntries().map((entry) => entry.duration));
    }).observe({ type: 'longtask', buffered: true });
  });
  await openLocalEditor(page);
  await page.getByRole('button', { name: 'Import from ZIP', exact: true }).first().click();
  await page.getByLabel('ZIP file', { exact: true }).setInputFiles({
    name: 'Performance project.zip',
    mimeType: 'application/zip',
    buffer: Buffer.from(archive),
  });
  await page.getByRole('button', { name: 'Import', exact: true }).click();
  await expect(page).toHaveURL(/#\/p\//, { timeout: 120_000 });
  await openTextFile(page, 'index.qmd');

  const saveDurations: number[] = [];
  const autoSaved = page.getByText('Auto-saved', { exact: true });
  for (let cycle = 0; cycle < 100; cycle++) {
    await page.locator('.monaco-editor .view-lines').first().click();
    await page.keyboard.press('End');
    const started = performance.now();
    await page.keyboard.type('x');
    await expect(autoSaved).toHaveCount(0);
    await saveActiveDocument(page);
    saveDurations.push(performance.now() - started);
  }

  const editLongTasks = await page.evaluate(
    () => (window as unknown as { __storageLongTasks: number[] }).__storageLongTasks,
  );
  const reopenStarted = performance.now();
  await page.reload();
  const docsFolder = page.getByRole('treeitem', { name: /docs/ });
  await expect(docsFolder).toBeVisible({ timeout: 120_000 });
  const reopenMs = performance.now() - reopenStarted;
  await docsFolder.click();
  await expect(page.locator('.file-name', { hasText: 'doc-00.qmd' })).toBeVisible();
  await expect(page.locator('.file-name', { hasText: 'doc-98.qmd' })).toBeVisible();
  const reopenLongTasks = await page.evaluate(
    () => (window as unknown as { __storageLongTasks: number[] }).__storageLongTasks,
  );

  await page.goto('#/');
  await expect(page.locator('.projects-home')).toBeVisible({ timeout: 60_000 });
  await page.getByRole('button', { name: 'Actions for Performance project', exact: true }).click();
  const pending = page.waitForEvent('download', { timeout: 120_000 });
  await page.getByRole('menuitem', { name: 'Download as ZIP', exact: true }).click();
  const download = await pending;
  const entries = await downloadedZip(download);
  const root = download.suggestedFilename().replace(/\.zip$/, '');
  expect(Object.keys(entries).filter((name) => name.endsWith('.qmd'))).toHaveLength(100);
  expect(entries[`${root}/blob.bin`].byteLength).toBe(binary.byteLength);
  expect(digest(entries[`${root}/blob.bin`])).toBe(digest(binary));

  const report = {
    saveTransactions: summarize(saveDurations),
    reopenMs,
    editLongTasks: summarize(editLongTasks),
    reopenLongTasks: summarize(reopenLongTasks),
  };
  console.log(`local-editor storage performance ${JSON.stringify(report)}`);
  await testInfo.attach('storage-performance.json', {
    body: Buffer.from(JSON.stringify(report, null, 2)),
    contentType: 'application/json',
  });
});

test('storage performance at ninety percent of a browser-capped quota', async ({
  page,
  context,
}, testInfo) => {
  test.setTimeout(300_000);
  await openLocalEditor(page);
  await createDefaultProject(page, 'Quota performance');
  await openTextFile(page, 'index.qmd');
  const cdp = await context.newCDPSession(page);
  const origin = new URL(editorUrl).origin;
  const quotaSize = 256 * 1024 * 1024;
  await cdp.send('Storage.overrideQuotaForOrigin', {
    origin,
    quotaSize,
  });

  const estimate = await page.evaluate(async (quota) => {
    const cache = await caches.open('q2-storage-performance-fill');
    const bytes = new Uint8Array(1024 * 1024);
    for (let offset = 0; offset < bytes.byteLength; offset += 65_536) {
      crypto.getRandomValues(bytes.subarray(offset, offset + 65_536));
    }
    for (let index = 0; index < 256; index++) {
      const current = await navigator.storage.estimate();
      if ((current.usage ?? 0) / quota >= 0.9) return current;
      try {
        await cache.put(
          new Request(`${location.origin}/storage-performance-${index}`),
          new Response(bytes),
        );
      } catch (error) {
        return {
          ...(await navigator.storage.estimate()),
          failedAt: index,
          before: current,
          error: String(error),
        };
      }
    }
    return navigator.storage.estimate();
  }, quotaSize);
  expect((estimate.usage ?? 0) / quotaSize, JSON.stringify(estimate)).toBeGreaterThanOrEqual(0.9);

  await replaceActiveDocument(page, '# Quota performance\n\nNinety percent quota marker.');
  const started = performance.now();
  await saveActiveDocument(page);
  const saveMs = performance.now() - started;
  const report = { usage: estimate.usage, quota: quotaSize, saveMs };
  console.log(`local-editor capped-quota performance ${JSON.stringify(report)}`);
  await testInfo.attach('capped-quota-performance.json', {
    body: Buffer.from(JSON.stringify(report, null, 2)),
    contentType: 'application/json',
  });

  await page.evaluate(async () => {
    await caches.delete('q2-storage-performance-fill');
  });
  await cdp.send('Storage.overrideQuotaForOrigin', { origin });
});
