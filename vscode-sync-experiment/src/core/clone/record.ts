/**
 * The persisted git-epochs record (GE-10, G10; version 2, GS-12a): `.quarto-hub/git-epochs.json`. It holds the HEAD last
 * decided on, whether the last run shut down cleanly, and one entry per synced file (its document, blob, generation,
 * state, baseline, and write intent). A version 1 record is no record. Written atomically (temp file and rename), retrying a rename that Windows
 * refuses with EPERM while a watcher or scanner holds the target.
 */
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { isValidEntry, type RecordEntry, type RecordV2 } from '@quarto/quarto-git-epochs';
import { META_DIR } from '../ignore';

export const RECORD_FILE = 'git-epochs.json';
const VERSION = 2;
let counter = 0;

export type EpochRecord = RecordV2 & { version: 2 };

const file = (root: string) => path.join(root, META_DIR, RECORD_FILE);

/** The record, or null when it is missing, unreadable, malformed, or not version 2 (the startup rule then treats this as a first run). */
export async function readRecord(root: string): Promise<EpochRecord | null> {
  try {
    const r = JSON.parse(await fs.readFile(file(root), 'utf8')) as Record<string, unknown>;
    if (r.version !== VERSION || typeof r.head !== 'string' || typeof r.clean !== 'boolean') return null;
    if (typeof r.files !== 'object' || r.files === null || Array.isArray(r.files)) return null;
    const files: Record<string, RecordEntry> = {};
    for (const [rel, e] of Object.entries(r.files)) if (isValidEntry(e)) files[rel] = e; // a corrupt entry is dropped: that file is decided as new
    return { version: VERSION, clean: r.clean, head: r.head, files };
  } catch {
    return null;
  }
}

export async function writeRecord(root: string, rec: RecordV2): Promise<void> {
  const target = file(root);
  await fs.mkdir(path.dirname(target), { recursive: true });
  const tmp = `${target}.${process.pid}.${counter++}.tmp`; // unique per write: persists can overlap
  const files: Record<string, RecordEntry> = {};
  for (const k of Object.keys(rec.files).sort()) files[k] = rec.files[k]!;
  const body: EpochRecord = { version: VERSION, clean: rec.clean, head: rec.head, files };
  await fs.writeFile(tmp, JSON.stringify(body, null, 2) + '\n');
  for (let attempt = 0; ; attempt++) {
    try {
      await fs.rename(tmp, target);
      return;
    } catch (err) {
      const code = (err as NodeJS.ErrnoException).code;
      if ((code === 'EPERM' || code === 'EBUSY') && attempt < 5) {
        await new Promise((r) => setTimeout(r, 20 * (attempt + 1)));
        continue;
      }
      await fs.rm(tmp, { force: true }).catch(() => {});
      throw err;
    }
  }
}

export async function removeRecord(root: string): Promise<void> {
  await fs.rm(file(root), { force: true });
}

/**
 * Serializes the record writes of one project. `request()` chains onto the previous write and takes its snapshot when
 * the write runs, so an older write can never overwrite a newer one; requests that arrive while a write runs
 * coalesce into one rerun. A null snapshot (no decided head yet) writes nothing.
 */
/** What `Attachments` persists through: the clone's `RecordQueue`, or `NO_RECORDS` for a mirror (GS-12e). */
export interface RecordSink {
  request(): Promise<void>;
  flush(): Promise<void>;
  kill(): void;
}

/** A mirror writes no record: every request resolves at once and nothing reaches the disk. */
export const NO_RECORDS: RecordSink = {
  request: () => Promise.resolve(),
  flush: () => Promise.resolve(),
  kill: () => {},
};

export class RecordQueue implements RecordSink {
  private current: Promise<void> = Promise.resolve();
  private queued: Promise<void> | null = null;
  private killed = false;
  private count = 0;

  constructor(
    private readonly root: string,
    private readonly snapshot: () => RecordV2 | null,
    private readonly log: (line: string) => void,
  ) {}

  /** Completed record writes (a test measurement). */
  get writes(): number {
    return this.count;
  }

  /** Resolves when a write that includes the state at call time has finished. */
  request(): Promise<void> {
    if (this.killed) return Promise.resolve();
    if (this.queued) return this.queued; // not started yet: it will snapshot when it runs, so it includes this call's state
    const p = this.current.then(async () => {
      if (this.queued === p) this.queued = null;
      if (this.killed) return;
      const snap = this.snapshot();
      if (snap === null) return;
      try {
        await writeRecord(this.root, snap);
        this.count++;
      } catch (e) {
        this.log(`could not write ${META_DIR}/${RECORD_FILE}: ${String(e)}`);
      }
    });
    this.queued = p;
    this.current = p;
    return p;
  }

  /** Waits for every write requested so far. */
  async flush(): Promise<void> {
    let seen: Promise<void>;
    do {
      seen = this.current;
      await seen;
    } while (seen !== this.current);
  }

  /** The test-only abrupt stop: drop queued writes and refuse new ones. */
  kill(): void {
    this.killed = true;
  }
}

