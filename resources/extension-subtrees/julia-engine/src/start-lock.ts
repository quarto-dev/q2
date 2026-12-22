/*
 * start-lock.ts
 *
 * Serializes the launch of the shared Julia control server, so that renders that begin before the
 * server has written its transport file do not each start a server of their own.
 *
 * The server is found through a transport file, which it writes only after Julia has started.
 * A render that sees no transport file used to launch a server straight away, so several renders
 * starting together launched several servers. Each overwrote the transport file with its own port
 * and key; a client holding another server's key then failed with "Incorrect HMAC digest", and the
 * losing servers leaked. Here the render that creates the lock file (an atomic exclusive create)
 * launches the server and keeps the lock until it has seen the transport file; every other render
 * waits for the transport file and reuses that server.
 */

import {
  closeSync,
  existsSync,
  openSync,
  readFileSync,
  rmSync,
  statSync,
  writeSync,
} from "node:fs";
import process from "node:process";

export interface StartOrReuseOptions {
  /** The file the server writes once it is ready. Its existence means "reuse". */
  transportFile: string;
  /** The lock file; lives next to the transport file. */
  lockFile: string;
  /** Launches the server. It need not wait for the transport file. */
  start: () => Promise<void>;
  /** How often a waiting render looks again. */
  pollMs?: number;
  /**
   * A lock older than this is taken over even if its holder's pid is alive. It bounds the wait
   * after a holder that hung; the holder releases the lock as soon as the server is up.
   */
  staleMs?: number;
}

export interface StartResult {
  /** True when this render did not launch a server. */
  reused: boolean;
  /**
   * Releases the lock. The caller that launched the server (`reused: false`) must call it once
   * the transport file exists or the wait for it has failed. A no-op when `reused` is true.
   */
  release: () => void;
}

interface LockContents {
  pid: number;
  time: number;
}

const delay = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

function processAlive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    // EPERM means the process exists but belongs to someone else.
    return (e as NodeJS.ErrnoException).code === "EPERM";
  }
}

function readLock(lockFile: string): string | undefined {
  try {
    return readFileSync(lockFile, "utf8");
  } catch {
    return undefined;
  }
}

function isStale(lockFile: string, raw: string, staleMs: number): boolean {
  let lock: Partial<LockContents> = {};
  try {
    lock = JSON.parse(raw);
  } catch {
    // Empty or partial: the holder may be mid-write, or may have crashed before writing. Only
    // the file's age tells the two apart.
  }
  if (typeof lock.pid !== "number" || typeof lock.time !== "number") {
    try {
      return Date.now() - statSync(lockFile).mtimeMs > staleMs;
    } catch {
      return false; // already gone
    }
  }
  return Date.now() - lock.time > staleMs || !processAlive(lock.pid);
}

/** Atomically create the lock file; false when someone else holds it. */
function tryAcquire(lockFile: string): boolean {
  let fd: number;
  try {
    fd = openSync(lockFile, "wx");
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === "EEXIST") return false;
    throw e;
  }
  try {
    const contents: LockContents = { pid: process.pid, time: Date.now() };
    writeSync(fd, JSON.stringify(contents));
  } finally {
    closeSync(fd);
  }
  return true;
}

export async function startOrReuse(
  options: StartOrReuseOptions,
): Promise<StartResult> {
  const { transportFile, lockFile, start } = options;
  const pollMs = options.pollMs ?? 100;
  const staleMs = options.staleMs ?? 120_000;

  for (;;) {
    if (existsSync(transportFile)) {
      return { reused: true, release: () => {} };
    }
    if (tryAcquire(lockFile)) {
      const release = () => rmSync(lockFile, { force: true });
      // Another render may have finished starting a server between our check and the acquire.
      if (existsSync(transportFile)) {
        release();
        return { reused: true, release: () => {} };
      }
      try {
        await start();
      } catch (e) {
        release();
        throw e;
      }
      return { reused: false, release };
    }
    // Someone else is starting the server: wait for the transport file, the lock to go away
    // (the holder failed), or the lock to go stale.
    const raw = readLock(lockFile);
    if (raw !== undefined && isStale(lockFile, raw, staleMs)) {
      // Remove only the lock we judged stale; if it changed meanwhile, a new holder has it.
      if (readLock(lockFile) === raw) {
        rmSync(lockFile, { force: true });
      }
      continue;
    }
    await delay(pollMs);
  }
}
