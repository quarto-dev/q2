import { expect, test } from './fixtures';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { strFromU8 } from 'fflate';
import { IMPORT_RECORDINGS } from '../src/test-utils/pandocRecordings';
import {
  createDefaultProject,
  downloadAs,
  downloadedBytes,
  downloadedZip,
  enableDocumentBranches,
  forkActiveDocument,
  importDocument,
  openLocalEditor,
  replaceActiveDocument,
  sandboxPreview,
} from './helpers';
import { readLocalStorageSnapshot } from './indexedDb';

async function installQuotaFailures(page: Parameters<typeof openLocalEditor>[0]) {
  await page.addInitScript(() => {
    const original = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function (...args) {
      const stores = JSON.parse(localStorage.getItem('q2-test-quota-stores') ?? '[]') as string[];
      if (stores.includes(this.name)) {
        const error = new DOMException('Simulated quota failure', 'QuotaExceededError');
        this.transaction.abort();
        throw error;
      }
      return original.apply(this, args);
    };
  });
}

async function setQuotaFailure(
  page: Parameters<typeof openLocalEditor>[0],
  store: string,
  enabled: boolean,
) {
  await page.evaluate(
    ({ store, enabled }) => {
      localStorage.setItem('q2-test-quota-stores', JSON.stringify(enabled ? [store] : []));
    },
    { store, enabled },
  );
}

const persistenceWarning = (page: Parameters<typeof openLocalEditor>[0]) =>
  page.getByText(/Recent changes may not survive reload/);

test('an Automerge edit quota failure stays sticky and DOCX rescue uses the editor bytes', async ({
  page,
}) => {
  test.setTimeout(300_000);
  await installQuotaFailures(page);
  await openLocalEditor(page);
  await createDefaultProject(page, 'Edit quota');
  await expect(sandboxPreview(page).locator('body')).toContainText('Quarto enables', {
    timeout: 60_000,
  });
  await setQuotaFailure(page, 'documents', true);
  await replaceActiveDocument(page, '# Quota edit\n\nQuota edit rescue marker.');
  await expect(persistenceWarning(page)).toBeVisible({ timeout: 30_000 });

  const docx = await downloadAs(page, 'Word (.docx)');
  const entries = await downloadedZip(docx);
  expect(strFromU8(entries['word/document.xml'])).toContain('Quota edit rescue marker.');
  await expect(persistenceWarning(page)).toBeVisible();

});

test('an import persistence failure offers inspectable ZIP and QMD rescue copies', async ({
  page,
}) => {
  test.setTimeout(300_000);
  await installQuotaFailures(page);
  await openLocalEditor(page);
  await createDefaultProject(page, 'Import quota');
  await setQuotaFailure(page, 'documents', true);
  await importDocument(
    page,
    {
      name: 'basic-docx.docx',
      mimeType: 'application/octet-stream',
      buffer: readFileSync(path.join(IMPORT_RECORDINGS, 'basic-docx/source.docx')),
    },
    { closeReport: false },
  );
  await expect(page.getByRole('alert').filter({ hasText: /not saved/i })).toBeVisible();
  await expect(persistenceWarning(page)).toBeVisible();

  const zipPending = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download project ZIP', exact: true }).click();
  const zip = await downloadedZip(await zipPending);
  expect(strFromU8(zip['basic-docx.qmd'])).toContain('Closing paragraph.');

  const qmdPending = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download QMD', exact: true }).click();
  const qmd = await qmdPending;
  expect(new TextDecoder().decode(await downloadedBytes(qmd))).toContain('Closing paragraph.');
  await expect(persistenceWarning(page)).toBeVisible();
});

test('a branch-document quota failure stays sticky and DOCX rescue uses the branch bytes', async ({
  page,
}) => {
  test.setTimeout(300_000);
  await installQuotaFailures(page);
  await enableDocumentBranches(page);
  await openLocalEditor(page);
  await createDefaultProject(page, 'Branch quota');
  await expect(sandboxPreview(page).locator('body')).toContainText('Quarto enables', {
    timeout: 60_000,
  });
  await setQuotaFailure(page, 'branchDocuments', true);
  await forkActiveDocument(page, 'quota-branch');
  await replaceActiveDocument(page, '# Branch quota\n\nBranch quota rescue marker.');
  await expect(persistenceWarning(page)).toBeVisible({ timeout: 30_000 });

  const snapshot = await readLocalStorageSnapshot(page);
  expect(snapshot.branchMetadata).toEqual([]);
  expect(snapshot.branchDocuments).toEqual([]);

  const docx = await downloadAs(page, 'Word (.docx)');
  const entries = await downloadedZip(docx);
  expect(strFromU8(entries['word/document.xml'])).toContain('Branch quota rescue marker.');
  await expect(persistenceWarning(page)).toBeVisible();
});
