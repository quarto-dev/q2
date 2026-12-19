import assert from "node:assert/strict";
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, test } from "node:test";

import { startOrReuse } from "../../src/start-lock.ts";

// The control server is shared by every render on the machine, found through the transport file,
// which the server writes only after Julia has started (about a second). Renders that begin in
// that window used to each see "no transport file" and each launch a server: six servers on six
// ports, each overwriting the transport file with its own key, so a client holding another
// server's key failed with "Incorrect HMAC digest" and the losers leaked. `startOrReuse`
// serializes the launch with a lock file so exactly one render starts the server.

const delay = (ms: number) => new Promise((r) => setTimeout(r, ms));

let dir: string;
let transportFile: string;
let lockFile: string;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "qje-lock-"));
  transportFile = join(dir, "julia_transport.txt");
  lockFile = join(dir, "julia_server_start.lock");
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

/** A fake launcher: the "server" writes the transport file `startupMs` after launch. */
function launcher(startupMs: number, counter: { n: number }) {
  return async () => {
    counter.n += 1;
    setTimeout(() => writeFileSync(transportFile, "{}\n"), startupMs);
  };
}

/** What the engine does around `startOrReuse`: wait for the transport file, then release. */
async function render(
  start: () => Promise<void>,
  opts: { staleMs?: number } = {},
): Promise<{ reused: boolean }> {
  const r = await startOrReuse({
    transportFile,
    lockFile,
    start,
    pollMs: 10,
    ...opts,
  });
  try {
    for (let i = 0; i < 300 && !existsSync(transportFile); i++) {
      await delay(10);
    }
  } finally {
    r.release();
  }
  return { reused: r.reused };
}

describe("startOrReuse", () => {
  test("concurrent renders launch exactly one server", async () => {
    const counter = { n: 0 };
    const start = launcher(300, counter);
    const results = await Promise.all(
      Array.from({ length: 8 }, () => render(start)),
    );
    assert.equal(counter.n, 1, "more than one server was launched");
    assert.equal(results.filter((r) => !r.reused).length, 1);
    assert.equal(existsSync(lockFile), false, "the lock was not released");
  });

  test("reuses an existing server without taking the lock", async () => {
    writeFileSync(transportFile, "{}\n");
    const counter = { n: 0 };
    const r = await render(launcher(0, counter));
    assert.deepEqual(r, { reused: true });
    assert.equal(counter.n, 0);
    assert.equal(existsSync(lockFile), false);
  });

  test("a failed launch releases the lock", async () => {
    await assert.rejects(
      startOrReuse({
        transportFile,
        lockFile,
        pollMs: 10,
        start: () => Promise.reject(new Error("launch failed")),
      }),
      /launch failed/,
    );
    assert.equal(existsSync(lockFile), false);
  });

  test("takes over a lock whose holder process is gone", async () => {
    // pid 2^22 + 1 is above the default pid_max on Linux and unused on macOS.
    writeFileSync(
      lockFile,
      JSON.stringify({ pid: 4194305, time: Date.now() }),
    );
    const counter = { n: 0 };
    const r = await render(launcher(20, counter));
    assert.deepEqual(r, { reused: false });
    assert.equal(counter.n, 1);
  });

  test("takes over a lock older than staleMs even if its pid is alive", async () => {
    writeFileSync(
      lockFile,
      JSON.stringify({ pid: process.pid, time: Date.now() - 60_000 }),
    );
    const counter = { n: 0 };
    const r = await render(launcher(20, counter), { staleMs: 1_000 });
    assert.deepEqual(r, { reused: false });
    assert.equal(counter.n, 1);
  });

  test("takes over an unparseable lock once it is older than staleMs", async () => {
    // A holder that crashed between creating the file and writing it leaves an empty lock.
    writeFileSync(lockFile, "");
    const counter = { n: 0 };
    const r = await render(launcher(20, counter), { staleMs: 150 });
    assert.deepEqual(r, { reused: false });
    assert.equal(counter.n, 1);
  });

  test("waits for a live holder, then reuses its server", async () => {
    writeFileSync(lockFile, JSON.stringify({ pid: process.pid, time: Date.now() }));
    const counter = { n: 0 };
    setTimeout(() => {
      writeFileSync(transportFile, "{}\n");
      rmSync(lockFile);
    }, 150);
    const r = await render(launcher(0, counter));
    assert.deepEqual(r, { reused: true });
    assert.equal(counter.n, 0);
  });

  test("the lock file records the holder", async () => {
    let seen: { pid: number } | undefined;
    await startOrReuse({
      transportFile,
      lockFile,
      pollMs: 10,
      start: async () => {
        seen = JSON.parse(readFileSync(lockFile, "utf8"));
      },
    }).then((r) => r.release());
    assert.equal(seen?.pid, process.pid);
  });
});
