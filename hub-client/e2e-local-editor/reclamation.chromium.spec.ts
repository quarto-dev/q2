import { expect, test } from './fixtures';
import {
  createDefaultProject,
  enableDocumentBranches,
  forkActiveDocument,
  openLocalEditor,
  openTextFile,
  replaceActiveDocument,
  sandboxPreview,
  saveActiveDocument,
} from './helpers';
import { hasAutomergeDocument, readLocalStorageSnapshot } from './indexedDb';

async function createBranchedProject(page: Parameters<typeof openLocalEditor>[0], name: string) {
  if (process.env.Q2_LOCAL_EDITOR_TRACE) {
    page.on('console', (message) => console.log(`[browser:${message.type()}] ${message.text()}`));
    page.on('pageerror', (error) => console.log(`[pageerror] ${error.message}`));
  }
  await enableDocumentBranches(page);
  await openLocalEditor(page);
  await createDefaultProject(page, name);
  await expect(sandboxPreview(page).locator('body')).toContainText('Quarto enables', {
    timeout: 60_000,
  });
  await replaceActiveDocument(page, '# Reclamation\n\nReclaimed file text.');
  await forkActiveDocument(page, 'reclaimed-branch');
  await replaceActiveDocument(page, '# Reclamation branch\n\nReclaimed branch text.');
  await saveActiveDocument(page);
}

test('file deletion reclaims unreferenced documents and branch records after reload', async ({
  page,
}) => {
  test.setTimeout(240_000);
  await createBranchedProject(page, 'File reclamation');

  const before = await readLocalStorageSnapshot(page);
  const indexDocId = before.projects[0].indexDocId;
  const fileDocId = before.branchMetadata[0].docId;
  const collection = before.pointers.find((entry) => entry.key === 'collections')?.collections?.[0];
  expect(collection).toBeDefined();
  expect(hasAutomergeDocument(before, fileDocId)).toBe(true);

  await page.getByRole('button', { name: 'Actions for index.qmd', exact: true }).click();
  await page.getByRole('menuitem', { name: 'Delete', exact: true }).click();
  await page
    .getByRole('dialog', { name: 'Delete index.qmd?', exact: true })
    .getByRole('button', { name: 'Delete', exact: true })
    .click();
  await expect(page.locator('.file-name', { hasText: 'index.qmd' })).toHaveCount(0);
  await expect
    .poll(
      async () => {
        const snapshot = await readLocalStorageSnapshot(page);
        return (
          snapshot.branchMetadata.length === 0 &&
          snapshot.branchDocuments.length === 0 &&
          !hasAutomergeDocument(snapshot, fileDocId)
        );
      },
      { timeout: 60_000 },
    )
    .toBe(true);
  await page.reload();
  await expect(page.locator('.file-name', { hasText: 'index.qmd' })).toHaveCount(0);
  await openTextFile(page, '_quarto.yml');

  const after = await readLocalStorageSnapshot(page);
  expect(after.branchMetadata).toEqual([]);
  expect(after.branchDocuments).toEqual([]);
  expect(hasAutomergeDocument(after, fileDocId)).toBe(false);
  expect(hasAutomergeDocument(after, indexDocId)).toBe(true);
  expect(hasAutomergeDocument(after, collection!.projectSetDocId)).toBe(true);
});

test('project deletion reclaims its closure and preserves the root collection and identity', async ({
  page,
}) => {
  test.setTimeout(240_000);
  await createBranchedProject(page, 'Project reclamation');
  const before = await readLocalStorageSnapshot(page);
  const indexDocId = before.projects[0].indexDocId;
  const fileDocId = before.branchMetadata[0].docId;
  const collection = before.pointers.find((entry) => entry.key === 'collections')?.collections?.[0];
  expect(collection).toBeDefined();

  await page.goto('#/');
  await expect(page.locator('.projects-home')).toBeVisible();
  await page.getByRole('button', { name: 'Actions for Project reclamation', exact: true }).click();
  await page.getByRole('menuitem', { name: /Delete from this browser/ }).click();
  await page
    .getByRole('dialog')
    .getByRole('button', { name: 'Delete from this browser', exact: true })
    .click();
  await expect(page.getByText('No projects yet')).toBeVisible({ timeout: 60_000 });
  await expect
    .poll(
      async () => {
        const snapshot = await readLocalStorageSnapshot(page);
        return (
          snapshot.projects.length === 0 &&
          snapshot.branchMetadata.length === 0 &&
          snapshot.branchDocuments.length === 0 &&
          !hasAutomergeDocument(snapshot, indexDocId) &&
          !hasAutomergeDocument(snapshot, fileDocId)
        );
      },
      { timeout: 60_000 },
    )
    .toBe(true);
  await page.reload();
  await expect(page.getByText('No projects yet')).toBeVisible({ timeout: 60_000 });

  const after = await readLocalStorageSnapshot(page);
  expect(after.projects).toEqual([]);
  expect(after.branchMetadata).toEqual([]);
  expect(after.branchDocuments).toEqual([]);
  expect(hasAutomergeDocument(after, indexDocId)).toBe(false);
  expect(hasAutomergeDocument(after, fileDocId)).toBe(false);
  expect(hasAutomergeDocument(after, collection!.projectSetDocId)).toBe(true);
  expect(after.identity).toEqual(before.identity);
});
