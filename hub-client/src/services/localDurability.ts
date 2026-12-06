import { disconnect, flush, getDocInventory } from '@quarto/preview-runtime';
import {
  getPersistenceRevision as getBranchPersistenceRevision,
  whenIdle as whenBranchWritesIdle,
} from './branchService';
import { resolveEditorRuntime } from './editorRuntime';
import { persistenceReporter, type PersistenceReporter } from './indexedDbPersistence';
import { flush as flushProjectSets, listCollections } from './projectSetService';

export function isLocalEditor(): boolean {
  return resolveEditorRuntime().kind === 'local-editor';
}

export async function reportLocalFlush(
  barrier: () => Promise<void>,
  reporter: PersistenceReporter = persistenceReporter,
): Promise<void> {
  try {
    await barrier();
  } catch (error) {
    reporter.report({ operation: 'flush', error });
    throw error;
  }
}

export async function flushLocalProject(
  reporter: PersistenceReporter = persistenceReporter,
): Promise<void> {
  if (!isLocalEditor()) return;
  await reportLocalFlush(async () => {
    const results = await Promise.allSettled([
      flush(),
      flushProjectSets(),
      whenBranchWritesIdle(),
    ]);
    const failure = results.find((result) => result.status === 'rejected');
    if (failure) throw failure.reason;
  }, reporter);
}

async function flushBranchesUntilStable(): Promise<void> {
  while (true) {
    const before = getBranchPersistenceRevision();
    await whenBranchWritesIdle();
    if (before === getBranchPersistenceRevision()) return;
  }
}

export async function disconnectProjectForRuntime(
  reporter: PersistenceReporter = persistenceReporter,
): Promise<void> {
  if (!isLocalEditor()) {
    await disconnect();
    return;
  }
  await reportLocalFlush(async () => {
    await flushBranchesUntilStable();
    await disconnect({ flush: true });
    await flushBranchesUntilStable();
  }, reporter);
}

function projectRevision(): string {
  return JSON.stringify({
    documents: getDocInventory().map(({ docId, path, heads }) => ({ docId, path, heads })),
    branches: getBranchPersistenceRevision(),
    collections: listCollections(),
  });
}

export async function flushLocalSave(
  reporter: PersistenceReporter = persistenceReporter,
): Promise<boolean> {
  const before = projectRevision();
  await flushLocalProject(reporter);
  if (reporter.getSnapshot()) return false;
  return before === projectRevision();
}
