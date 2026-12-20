import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import process from "node:process";
import { describe, test } from "node:test";

// The control server is a long-lived daemon that every later render reuses (found through the
// transport file in the runtime dir). `start_quartonotebookrunner_detached.jl` must therefore
// not let it inherit the launching render's working directory: once that directory is deleted
// (a temp dir, a removed checkout), `pwd()` inside the server throws, QuartoNotebookRunner turns
// that into `wd = ""`, and every later render fails with
// `ArgumentError: startpath must be non-empty` until the server is killed by hand.

const starter = join(
  import.meta.dirname,
  "..",
  "..",
  "_extensions",
  "julia-engine",
  "start_quartonotebookrunner_detached.jl",
);

const juliaPresent =
  spawnSync("julia", ["--version"], { encoding: "utf8" }).status === 0;

function waitFor(path: string, ms: number): boolean {
  const deadline = Date.now() + ms;
  while (Date.now() < deadline) {
    if (existsSync(path)) return true;
    spawnSync("sleep", ["0.1"]);
  }
  return existsSync(path);
}

describe("start_quartonotebookrunner_detached.jl", () => {
  test(
    "starts the server in the transport file's directory, not the launcher's cwd",
    { skip: !juliaPresent && "julia is not installed" },
    () => {
      // `.native` returns the long form on Windows (`runneradmin`); plain `realpathSync` keeps the
      // 8.3 short form from `os.tmpdir()` (`RUNNER~1`), which Julia's `realpath` expands.
      const root = realpathSync.native(
        mkdtempSync(join(tmpdir(), "qje-detached-")),
      );
      try {
        const launcherCwd = join(root, "launcher");
        const runtime = join(root, "runtime");
        mkdirSync(launcherCwd);
        mkdirSync(runtime);
        // A stand-in for quartonotebookrunner.jl: it records where it is running.
        const fakeServer = join(root, "fake_server.jl");
        const cwdFile = join(runtime, "server_cwd.txt");
        writeFileSync(
          fakeServer,
          `write(${JSON.stringify(cwdFile)}, realpath(pwd()))\n`,
        );
        const r = spawnSync(
          "julia",
          [
            "--startup-file=no",
            starter,
            "julia",
            runtime, // --project: an empty directory is enough for the stand-in
            fakeServer,
            join(runtime, "julia_transport.txt"),
            join(runtime, "julia_server_log.txt"),
          ],
          { cwd: launcherCwd, encoding: "utf8" },
        );
        assert.equal(r.status, 0, r.stderr);
        assert.ok(waitFor(cwdFile, 30_000), "the detached server never ran");
        const same = (a: string, b: string) =>
          process.platform === "win32"
            ? a.toLowerCase() === b.toLowerCase()
            : a === b;
        const actual = readFileSync(cwdFile, "utf8");
        assert.ok(same(actual, runtime), `${actual} !== ${runtime}`);
      } finally {
        rmSync(root, { recursive: true, force: true });
      }
    },
  );
});
