/**
 * Shared database initialization.
 *
 * Both projectStorage and userSettings import getDb from here,
 * ensuring the upgrade callback always runs when the database is first created.
 */

import { openDB } from 'idb';
import type { IDBPDatabase } from 'idb';
import { DB_NAME, STORES } from './types';
import { CURRENT_DB_VERSION, getStructuralMigrations } from './migrations';
import { logMigration, runMigrations } from './migrationRunner';
import { isEphemeralStorage } from '../ephemeralStorage';
import { persistenceReporter } from '../indexedDbPersistence';
import { createMemoryHubDatabase } from './memoryDb';

/**
 * Cached database promise.
 * Reset to null if database needs to be reopened.
 */
let dbPromise: Promise<IDBPDatabase> | null = null;

/**
 * Get or open the database, running migrations as needed.
 *
 * This function:
 * 1. Opens the database with the current version
 * 2. Runs structural migrations (store/index creation) in the upgrade callback
 * 3. Runs data transformation migrations after the database is open
 *
 * The database instance is cached — subsequent calls return the same promise.
 *
 * Ephemeral storage mode (bd-sw4xy1vw, q2 preview embed build) never
 * opens IndexedDB: each preview session is a fresh origin, so persisted
 * records would never be read again. A fresh in-memory facade stands in
 * for the database; migrations are pointless against an empty store, so
 * the facade is pre-seeded at the current schema version instead.
 */
export async function getDb(): Promise<IDBPDatabase> {
  if (!dbPromise) {
    dbPromise = isEphemeralStorage()
      ? Promise.resolve(createMemoryHubDatabase())
      : openRealDb();
  }
  return dbPromise;
}

export async function putRecord(
  db: IDBPDatabase,
  store: string,
  value: unknown,
): Promise<void> {
  try {
    const tx = db.transaction(store, 'readwrite');
    if (!('done' in tx)) {
      await db.put(store, value);
      return;
    }
    try {
      await tx.objectStore(store).put(value);
      await tx.done;
    } catch (error) {
      await tx.done.catch(() => {});
      throw error;
    }
  } catch (error) {
    persistenceReporter.report({ operation: 'save', error });
    throw error;
  }
}

export async function deleteRecord(
  db: IDBPDatabase,
  store: string,
  key: IDBValidKey,
): Promise<void> {
  try {
    const tx = db.transaction(store, 'readwrite');
    if (!('done' in tx)) {
      await db.delete(store, key);
      return;
    }
    try {
      await tx.objectStore(store).delete(key);
      await tx.done;
    } catch (error) {
      await tx.done.catch(() => {});
      throw error;
    }
  } catch (error) {
    persistenceReporter.report({ operation: 'remove', error });
    throw error;
  }
}

async function openRealDb(): Promise<IDBPDatabase> {
  const db = await openDB(DB_NAME, CURRENT_DB_VERSION, {
    upgrade(db, oldVersion, _newVersion, transaction) {
      // Create projects store if this is a fresh database
      if (!db.objectStoreNames.contains(STORES.PROJECTS)) {
        const store = db.createObjectStore(STORES.PROJECTS, { keyPath: 'id' });
        store.createIndex('indexDocId', 'indexDocId', { unique: true });
        store.createIndex('lastAccessed', 'lastAccessed');
      }

      // Run structural migrations for version upgrades
      // oldVersion is 0 for new databases, so we start from 1
      const fromVersion = oldVersion || 1;
      const structuralMigrations = getStructuralMigrations(fromVersion);

      for (const migration of structuralMigrations) {
        if (migration.structural) {
          logMigration(`Running structural migration v${migration.version}: ${migration.description}`);
          migration.structural(db, transaction);
        }
      }
    },
  });

  // Run data transformation migrations after the database is open
  await runMigrations(db);

  return db;
}

/**
 * Wait for an in-flight database open, migrations included, to finish.
 * Resolves immediately if nothing has opened the database; open failures are
 * swallowed (the caller that triggered the open already sees them).
 *
 * The integration-test setup calls this after every test: components open
 * the database from mount effects without awaiting it, and migration work
 * that outlives a test file fails the run at worker teardown.
 */
export async function settleDb(): Promise<void> {
  await dbPromise?.catch(() => {});
}

/**
 * Reset the cached database promise.
 * Call this if the database connection is lost or needs to be reopened.
 */
export function resetDbPromise(): void {
  dbPromise = null;
}
