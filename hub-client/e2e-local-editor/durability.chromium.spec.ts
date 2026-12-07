import { chromium } from '@playwright/test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { expect, test } from './fixtures';
import {
  awaitEditorServiceWorker,
  createDefaultProject,
  editorUrl,
  enableDocumentBranches,
  forkActiveDocument,
  openLocalEditor,
  replaceActiveDocument,
  sandboxPreview,
  saveActiveDocument,
} from './helpers';
import { hasAutomergeDocument, readLocalStorageSnapshot } from './indexedDb';

const mainText = '# Durable main\n\nMain browser text.';
const branchText = '# Durable branch\n\nBranch browser text.';

async function createBranchProject(page: Parameters<typeof openLocalEditor>[0]) {
  await enableDocumentBranches(page);
  await openLocalEditor(page);
  await createDefaultProject(page, 'Durable project');
  await expect(sandboxPreview(page).locator('body')).toContainText('Quarto enables', {
    timeout: 60_000,
  });
  await replaceActiveDocument(page, mainText);
  await saveActiveDocument(page);

  await forkActiveDocument(page, 'my-idea');
  await replaceActiveDocument(page, branchText);
  await saveActiveDocument(page);
  return page.url();
}

async function expectBranchProject(page: Parameters<typeof openLocalEditor>[0], url: string) {
  await page.goto(url);
  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText(
    'Main browser text.',
    { timeout: 60_000 },
  );
  const branchChip = page.locator('.branch-bar .branch-chip', { hasText: 'my-idea' });
  await branchChip.click();
  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText(
    'Branch browser text.',
  );
}

test('project, collection, identity, and branch bytes survive page and browser-process restarts', async () => {
  test.setTimeout(300_000);
  const profile = mkdtempSync(path.join(tmpdir(), 'q2-local-editor-profile-'));
  let context = await chromium.launchPersistentContext(profile, { headless: true });
  try {
    let page = context.pages()[0];
    const projectUrl = await createBranchProject(page);
    const before = await readLocalStorageSnapshot(page);

    expect(before.hubVersion).toBe(5);
    expect(before.schema.version).toBe(6);
    expect(before.projects).toHaveLength(1);
    expect(before.identity?.userId).toEqual(expect.any(String));
    expect(before.branchMetadata).toHaveLength(1);
    expect(before.branchMetadata[0].branches[0].name).toBe('my-idea');
    expect(before.branchDocuments).toHaveLength(1);
    expect(before.branchDocuments[0].byteLength).toBeGreaterThan(0);

    const project = before.projects[0];
    const collections = before.pointers.find((entry) => entry.key === 'collections');
    const collection = collections?.collections?.[0];
    expect(collections?.collections).toHaveLength(1);
    expect(collection?.syncServer).toBe('local://browser');
    for (const documentId of [
      String(project.indexDocId),
      before.branchMetadata[0].docId,
      String(collection?.projectSetDocId),
    ]) {
      expect(hasAutomergeDocument(before, documentId), documentId).toBe(true);
    }

    await page.close();
    page = await context.newPage();
    await expectBranchProject(page, projectUrl);
    await context.close();

    context = await chromium.launchPersistentContext(profile, { headless: true });
    page = context.pages()[0];
    await expectBranchProject(page, projectUrl);
    const after = await readLocalStorageSnapshot(page);
    expect(after.identity).toEqual(before.identity);
    expect(after.branchMetadata).toEqual(before.branchMetadata);
    expect(after.branchDocuments).toEqual(before.branchDocuments);
    expect(after.pointers).toEqual(before.pointers);
    expect(after.projects[0].indexDocId).toBe(project.indexDocId);
    for (const documentId of [
      String(project.indexDocId),
      before.branchMetadata[0].docId,
      String(collection?.projectSetDocId),
    ]) {
      expect(hasAutomergeDocument(after, documentId), documentId).toBe(true);
    }
  } finally {
    await context.close();
    rmSync(profile, { recursive: true, force: true });
  }
});

test('branch merge survives an immediate reload', async ({ page }) => {
  test.setTimeout(180_000);
  await createBranchProject(page);
  const branchChip = page.locator('.branch-bar .branch-chip', { hasText: 'my-idea' });

  await page.getByRole('button', { name: 'Merge to main', exact: true }).click();
  await expect(branchChip).toHaveCount(0);
  await page.reload();

  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText(
    'Branch browser text.',
    { timeout: 60_000 },
  );
  await expect(page.locator('.branch-bar .branch-chip', { hasText: 'main' })).toHaveClass(/active/);
});

test('the production artifact migrates a v4 metadata database without losing projects', async ({
  page,
}) => {
  test.setTimeout(240_000);
  const projectUrl = await createSimpleProject(page);
  const before = await readLocalStorageSnapshot(page);
  const collection = before.pointers.find((entry) => entry.key === 'collections')?.collections?.[0];
  expect(collection).toBeDefined();

  await page.goto(`${editorUrl}q2-source.json`);
  await page.evaluate(
    async ({ projects, identity, collection }) => {
      const deleted = indexedDB.deleteDatabase('quarto-hub');
      await new Promise<void>((resolve, reject) => {
        deleted.onsuccess = () => resolve();
        deleted.onerror = () => reject(deleted.error);
        deleted.onblocked = () => reject(new Error('Deleting quarto-hub was blocked'));
      });
      const opening = indexedDB.open('quarto-hub', 4);
      opening.onupgradeneeded = () => {
        const db = opening.result;
        const projectStore = db.createObjectStore('projects', { keyPath: 'id' });
        projectStore.createIndex('indexDocId', 'indexDocId', { unique: true });
        projectStore.createIndex('lastAccessed', 'lastAccessed', { unique: false });
        db.createObjectStore('userSettings', { keyPath: 'key' });
        db.createObjectStore('projectSet', { keyPath: 'key' });
        db.createObjectStore('_meta', { keyPath: 'key' });
      };
      const db = await new Promise<IDBDatabase>((resolve, reject) => {
        opening.onsuccess = () => resolve(opening.result);
        opening.onerror = () => reject(opening.error);
      });
      const transaction = db.transaction(['projects', 'userSettings', 'projectSet', '_meta'], 'readwrite');
      for (const project of projects) transaction.objectStore('projects').put(project);
      transaction.objectStore('userSettings').put(identity);
      transaction.objectStore('projectSet').put({
        key: 'projectSet',
        projectSetDocId: collection.projectSetDocId,
        syncServer: collection.syncServer,
      });
      transaction.objectStore('_meta').put({ key: 'schema', version: 4, migrationsApplied: [] });
      await new Promise<void>((resolve, reject) => {
        transaction.oncomplete = () => resolve();
        transaction.onerror = () => reject(transaction.error);
        transaction.onabort = () => reject(transaction.error);
      });
      db.close();
    },
    { projects: before.projects, identity: before.identity!, collection: collection! },
  );

  await page.goto(projectUrl);
  await expect(page.locator('.monaco-editor .view-lines').first()).toContainText(
    'Main browser text.',
    { timeout: 60_000 },
  );
  const after = await readLocalStorageSnapshot(page);
  expect(after.hubVersion).toBe(5);
  expect(after.schema.version).toBe(6);
  expect(after.identity).toEqual(before.identity);
  expect(after.projects).toHaveLength(1);
  expect(after.projects[0].indexDocId).toBe(before.projects[0].indexDocId);
  expect(after.projects[0].syncServer).toBe('local://browser');
  expect(after.pointers.find((entry) => entry.key === 'projectSet')).toBeDefined();
  expect(after.pointers.find((entry) => entry.key === 'collections')?.collections).toEqual([
    collection,
  ]);
  expect(after.branchMetadata).toEqual([]);
  expect(after.branchDocuments).toEqual([]);
});

test('a same-origin static-artifact upgrade preserves local workspace data', async ({ page }) => {
  test.setTimeout(240_000);
  const swPath = path.resolve('dist-local-editor/sw.js');
  const indexPath = path.resolve('dist-local-editor/index.html');
  const originalSw = readFileSync(swPath, 'utf8');
  const originalIndex = readFileSync(indexPath, 'utf8');
  try {
    const projectUrl = await createBranchProject(page);
    const before = await readLocalStorageSnapshot(page);
    await awaitEditorServiceWorker(page);

    writeFileSync(
      indexPath,
      originalIndex.replace('<html', '<html data-static-upgrade="marker"'),
    );
    const upgradedSw = originalSw.replace(
      /(url:"index\.html",revision:")[^"]+(")/,
      '$1static-upgrade-marker$2',
    );
    expect(upgradedSw).toContain('url:"index.html",revision:"static-upgrade-marker"');
    writeFileSync(swPath, `${upgradedSw}\nvoid 0;\n`);
    await page.evaluate(async () => {
      const registration = await navigator.serviceWorker.ready;
      await registration.update();
    });
    await expect(page.getByText('A new version is available.')).toBeVisible({ timeout: 30_000 });
    await page.getByRole('button', { name: 'Reload', exact: true }).click();

    await expect(page.locator('html')).toHaveAttribute('data-static-upgrade', 'marker');
    await expectBranchProject(page, projectUrl);
    const after = await readLocalStorageSnapshot(page);
    expect(after.identity).toEqual(before.identity);
    expect(after.pointers).toEqual(before.pointers);
    expect(after.branchMetadata).toEqual(before.branchMetadata);
    expect(after.branchDocuments).toEqual(before.branchDocuments);
  } finally {
    writeFileSync(swPath, originalSw);
    writeFileSync(indexPath, originalIndex);
  }
});

test('a static-server restart at the same origin preserves local projects', async ({
  page,
  context,
  staticServerControls,
}) => {
  test.setTimeout(240_000);
  const projectUrl = await createSimpleProject(page);
  const before = await readLocalStorageSnapshot(page);
  await page.close();

  await staticServerControls.restartEditor();
  const reopened = await context.newPage();
  await reopened.goto(projectUrl);
  await expect(reopened.locator('.monaco-editor .view-lines').first()).toContainText(
    'Main browser text.',
    { timeout: 60_000 },
  );
  const after = await readLocalStorageSnapshot(reopened);
  expect(after.identity).toEqual(before.identity);
  expect(after.pointers).toEqual(before.pointers);
  expect(after.projects[0].indexDocId).toBe(before.projects[0].indexDocId);
});

async function createSimpleProject(page: Parameters<typeof openLocalEditor>[0]) {
  await openLocalEditor(page);
  await createDefaultProject(page, 'Durable project');
  await expect(sandboxPreview(page).locator('body')).toContainText('Quarto enables', {
    timeout: 60_000,
  });
  await replaceActiveDocument(page, mainText);
  await saveActiveDocument(page);
  return page.url();
}
