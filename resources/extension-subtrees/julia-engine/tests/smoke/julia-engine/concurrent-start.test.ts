import { assert, assertEquals } from "jsr:@std/assert";
import { copy } from "jsr:@std/fs/copy";
import { join, resolve } from "jsr:@std/path";

// Renders that begin before the control server has written its transport file must share one
// server. They used to each launch a server (several ports, each overwriting the transport file
// with its own key), so clients failed with "Incorrect HMAC digest" and the extra servers leaked.
// The render that takes the start lock launches the server and prints the "Starting julia control
// server process" message; the others wait for it and print nothing of the kind. That message is a
// deterministic count of launches, so the test does not depend on winning or losing a race.

const isWindows = Deno.build.os === "windows";
function quartoCmd(): string {
  return isWindows ? "quarto.cmd" : "quarto";
}
const N = 4;
// Each render is its own Quarto project, because concurrent renders in one project collide on the
// project cache ("database is locked"), which has nothing to do with the engine. Each project
// carries its own copy of the extension, as the repo root does for the other smoke tests.
const extensionSource = resolve("..", "_extensions", "julia-engine");

async function makeProjects(): Promise<{ root: string; dirs: string[] }> {
  const root = await Deno.makeTempDir({ prefix: "qje-concurrent-" });
  const dirs: string[] = [];
  for (let i = 1; i <= N; i++) {
    const dir = join(root, `p${i}`);
    await Deno.mkdir(dir);
    await Deno.writeTextFile(join(dir, "_quarto.yml"), "project:\n  type: default\n");
    await Deno.writeTextFile(
      join(dir, "doc.qmd"),
      `---\nengine: julia\n---\n\n\`\`\`{julia}\n${i} + 1\n\`\`\`\n`,
    );
    await copy(extensionSource, join(dir, "_extensions", "julia-engine"));
    dirs.push(dir);
  }
  return { root, dirs };
}

function quartoRuntimeDir(): string {
  let base: string;
  switch (Deno.build.os) {
    case "darwin":
      base = join(Deno.env.get("HOME")!, "Library", "Caches", "quarto");
      break;
    case "windows":
      base = join(Deno.env.get("LOCALAPPDATA")!, "quarto");
      break;
    default: {
      const xdgRuntime = Deno.env.get("XDG_RUNTIME_DIR");
      base = xdgRuntime
        ? join(xdgRuntime, "quarto")
        : join(
          Deno.env.get("XDG_CACHE_HOME") ?? join(Deno.env.get("HOME")!, ".cache"),
          "quarto",
        );
    }
  }
  return join(base, "julia");
}

function killServer(cwd: string) {
  const out = new Deno.Command(quartoCmd(), {
    args: ["call", "engine", "julia", "kill"],
    cwd,
  }).outputSync();
  assert(out.success, "quarto call engine julia kill failed");
}

async function removeIfPresent(path: string) {
  try {
    await Deno.remove(path);
  } catch {
    // not there
  }
}

Deno.test("concurrent first renders share one control server", async () => {
  const { root, dirs } = await makeProjects();
  killServer(dirs[0]);
  const runtime = quartoRuntimeDir();
  await removeIfPresent(join(runtime, "julia_transport.txt"));
  await removeIfPresent(join(runtime, "julia_server_start.lock"));

  try {
    const results = await Promise.all(
      dirs.map((dir) =>
        new Deno.Command(quartoCmd(), {
          args: ["render", "doc.qmd"],
          cwd: dir,
        }).output()
      ),
    );

    const decoder = new TextDecoder();
    const texts = results.map((r) =>
      decoder.decode(r.stdout) + decoder.decode(r.stderr)
    );
    results.forEach((r, i) =>
      assert(r.success, `render of project p${i + 1} failed:\n${texts[i]}`)
    );
    texts.forEach((t, i) =>
      assert(
        !t.includes("Incorrect HMAC digest"),
        `project p${i + 1} talked to a server it does not hold the key for:\n${t}`,
      )
    );

    const launches = texts.filter((t) =>
      t.includes("Starting julia control server process")
    ).length;
    assertEquals(launches, 1, "more than one render launched a server");

    // The launcher released the lock once the server was up.
    let lockLeft = true;
    try {
      await Deno.stat(join(runtime, "julia_server_start.lock"));
    } catch {
      lockLeft = false;
    }
    assertEquals(lockLeft, false, "the start lock was not released");
  } finally {
    killServer(dirs[0]);
    await Deno.remove(root, { recursive: true });
  }
});
