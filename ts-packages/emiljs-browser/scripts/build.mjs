#!/usr/bin/env node
// Builds vendor/emiljs-browser.mjs from a built checkout of emil.js.
//
//   node scripts/build.mjs /path/to/emil.js
//
// See ../README.md. Not part of any build or test: the bundle is committed.
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const checkout = process.argv[2];
if (!checkout) {
  console.error('usage: node scripts/build.mjs /path/to/emil.js');
  process.exit(2);
}
const here = path.dirname(fileURLToPath(import.meta.url));
const pkg = (name) => path.join(path.resolve(checkout), 'packages', name, 'dist', 'index.js');
const stub = path.join(here, 'node-module-stub.mjs');
const outfile = path.join(here, '..', 'vendor', 'emiljs-browser.mjs');

const result = await build({
  entryPoints: [path.join(here, 'entry.mjs')],
  bundle: true,
  format: 'esm',
  platform: 'browser',
  minify: true,
  legalComments: 'none',
  outfile,
  metafile: true,
  // The host page's React, not a second copy.
  external: ['react', 'react-dom', 'react/jsx-runtime', 'react-dom/client'],
  alias: {
    '@emiljs/react': pkg('react'),
    '@emiljs/core': pkg('core'),
    '@emiljs/editor': pkg('editor'),
    'node:module': stub,
    module: stub,
  },
  // Third-party packages resolve from the checkout's own node_modules.
  absWorkingDir: path.resolve(checkout),
  nodePaths: [path.join(path.resolve(checkout), 'node_modules')],
});

const bytes = readFileSync(outfile);
writeFileSync(`${outfile}.sha256`, `${createHash('sha256').update(bytes).digest('hex')}\n`);

// The packages inside, for LICENSE-3RD-PARTY.txt.
const packages = new Set();
for (const input of Object.keys(result.metafile.inputs)) {
  const at = input.lastIndexOf('node_modules/');
  if (at < 0) continue;
  const parts = input.slice(at + 'node_modules/'.length).split('/');
  packages.add(parts[0].startsWith('@') ? `${parts[0]}/${parts[1]}` : parts[0]);
}
console.log(`${outfile}: ${bytes.length} bytes`);
console.log(`bundled packages: ${[...packages].sort().join(', ')}`);
