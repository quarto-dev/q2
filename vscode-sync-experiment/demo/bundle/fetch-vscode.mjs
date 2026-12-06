/**
 * Downloads VS Code (the version pinned in e2e/helpers/launch.ts) into the extension's `.vscode-test` cache and prints
 * the path of its executable. The demo bundle's bootstrap script (plan 3.2) runs this on first use.
 *
 * Started the way `demo/launch.mjs` starts the demo: a child `node --conditions=source --import <tsx>` that can load the
 * TypeScript helper. The child is this same file, marked by an environment variable.
 */
import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));

if (process.env.QHV_FETCH_VSCODE_CHILD === '1') {
  const { vscodeExecutable } = await import(pathToFileURL(join(here, '..', '..', 'e2e', 'helpers', 'launch.ts')).href);
  console.log(await vscodeExecutable());
} else {
  const require = createRequire(import.meta.url);
  const tsx = require.resolve('tsx');
  const child = spawn(process.execPath, ['--conditions=source', '--import', pathToFileURL(tsx).href, fileURLToPath(import.meta.url), ...process.argv.slice(2)], {
    stdio: 'inherit',
    env: { ...process.env, QHV_FETCH_VSCODE_CHILD: '1' },
  });
  for (const sig of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(sig, () => child.kill(sig));
  child.on('exit', (code, signal) => process.exit(code ?? (signal ? 1 : 0)));
}
