// bd-cmefgkq8: does `q2 preview` apply a custom SCSS theme, and follow edits?
//
//   node check-preview-theme.mjs <q2-binary> [preview-dir]
//
// Each case is written to its own temp directory and previewed with a real
// server and headless Chromium. All cases run at the same time. A case passes
// when the page body gets the expected background; `edit` then changes a file
// on disk and expects the open page to follow without a reload.
// CHROMIUM=<path> uses an already installed browser build.
import { spawn } from 'node:child_process';
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(resolve('package.json')); // run from the repo root
const { chromium } = require('playwright');
const [q2, previewDir] = process.argv.slice(2);
if (!q2) throw new Error('usage: check-preview-theme.mjs <q2-binary> [preview-dir]');

const RED = '#ff0102', BLUE = '#0102ff';
const rgb = (h) => `rgb(${[1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16)).join(', ')})`;
const yml = (theme, type = 'website') =>
  `project:\n  type: ${type}\nformat:\n  html:\n    theme: ${theme}\n`;
const doc = '---\ntitle: T\n---\n\nHello.\n';
const defaults = (body) => `/*-- scss:defaults --*/\n${body}\n`;
const partial = (c) => `$repro-bg: ${c};\n`;
const viaImport = defaults('@import "_colors";\n$body-bg: $repro-bg;');

const cases = {
  'website, theme.scss + _colors.scss partial (the strand)': {
    files: { '_quarto.yml': yml('[theme.scss]'), 'theme.scss': viaImport, '_colors.scss': partial(RED), 'index.qmd': doc },
    edit: { '_colors.scss': partial(BLUE) },
  },
  'website, document two directories down': {
    files: { '_quarto.yml': yml('[theme.scss]'), 'theme.scss': viaImport, '_colors.scss': partial(RED), 'index.qmd': doc, 'a/b/index.qmd': doc },
    open: 'a/b/index.qmd',
    edit: { 'theme.scss': defaults(`$body-bg: ${BLUE};`) },
  },
  'default project, theme.scss': {
    files: { '_quarto.yml': yml('theme.scss', 'default'), 'theme.scss': defaults(`$body-bg: ${RED};`), 'index.qmd': doc },
    edit: { 'theme.scss': defaults(`$body-bg: ${BLUE};`) },
  },
  'single file, no _quarto.yml': {
    files: { 'theme.scss': defaults(`$body-bg: ${RED};`), 'doc.qmd': '---\ntitle: T\nformat:\n  html:\n    theme: theme.scss\n---\n\nHello.\n' },
    open: 'doc.qmd',
    edit: { 'theme.scss': defaults(`$body-bg: ${BLUE};`) },
  },
  'website, partial in .sass (indented) syntax': {
    files: { '_quarto.yml': yml('[theme.scss]'), 'theme.scss': viaImport, '_colors.sass': `$repro-bg: ${RED}\n`, 'index.qmd': doc },
  },
};

function write(root, files) {
  for (const [rel, text] of Object.entries(files)) {
    mkdirSync(dirname(join(root, rel)), { recursive: true });
    writeFileSync(join(root, rel), text);
  }
}

function serve(target) {
  const args = ['preview', target, '--no-browser', '--color', 'never'];
  if (previewDir) args.push('--preview-dir', resolve(previewDir));
  const child = spawn(q2, args, { stdio: ['ignore', 'pipe', 'pipe'] });
  const url = new Promise((ok, fail) => {
    let out = '';
    const onData = (b) => {
      out += b;
      const m = out.match(/https?:\/\/[^\s]+/);
      if (m) ok(m[0]);
    };
    child.stdout.on('data', onData);
    child.stderr.on('data', onData);
    child.on('exit', (c) => fail(new Error(`q2 exited ${c}: ${out}`)));
    setTimeout(() => fail(new Error(`no URL after 30s: ${out}`)), 30_000).unref();
  });
  return { child, url };
}

// The URL is printed before the server accepts connections.
async function open(page, url) {
  for (let tries = 50; ; tries--) {
    try { return await page.goto(url); } catch (e) {
      if (!tries || !/ERR_CONNECTION_REFUSED/.test(e.message)) throw e;
      await new Promise((r) => setTimeout(r, 100));
    }
  }
}

async function backgrounds(page) {
  const seen = [];
  for (const frame of page.frames()) {
    try { seen.push(await frame.evaluate(() => getComputedStyle(document.body).backgroundColor)); } catch {}
  }
  return seen;
}

async function waitFor(page, want, ms) {
  const start = Date.now();
  let last = [];
  while (Date.now() - start < ms) {
    last = await backgrounds(page);
    if (last.includes(want)) return { ok: true, ms: Date.now() - start };
    await new Promise((r) => setTimeout(r, 100));
  }
  return { ok: false, last };
}

// `q2 render` of the same files: tells a preview gap from a bad fixture.
function renderOk(target) {
  return new Promise((ok) => {
    const c = spawn(q2, ['render', target], { stdio: 'ignore' });
    c.on('exit', (code) => ok(code === 0));
  });
}

async function run(browser, name, c) {
  const root = mkdtempSync(join(tmpdir(), 'cmefgkq8-'));
  const twin = mkdtempSync(join(tmpdir(), 'cmefgkq8-render-'));
  let server;
  const lines = [];
  try {
    write(root, c.files);
    write(twin, c.files);
    const rel = c.open ?? '.';
    lines.push(`  q2 render: ${(await renderOk(join(twin, rel))) ? 'ok' : 'FAILED'}`);
    server = serve(join(root, rel));
    const page = await (await browser.newContext()).newPage();
    const errors = [];
    page.on('console', (m) => { if (/Q-14-\d|Pass 2 failed/.test(m.text())) errors.push(m.text().slice(0, 300)); });
    await open(page, await server.url);
    const first = await waitFor(page, rgb(RED), 25_000);
    lines.push(`  preview theme: ${first.ok ? `ok (${first.ms} ms)` : `FAILED, saw ${JSON.stringify(first.last)}`}`);
    if (first.ok && c.edit) {
      write(root, c.edit);
      const second = await waitFor(page, rgb(BLUE), 15_000);
      lines.push(`  edit ${Object.keys(c.edit)}: ${second.ok ? `ok (${second.ms} ms)` : `FAILED, saw ${JSON.stringify(second.last)}`}`);
    }
    for (const e of new Set(errors)) lines.push(`  console: ${e}`);
  } catch (e) {
    lines.push(`  ERROR ${e.message}`);
  } finally {
    server?.child.kill('SIGINT');
    rmSync(root, { recursive: true, force: true });
    rmSync(twin, { recursive: true, force: true });
  }
  console.log(`${name}\n${lines.join('\n')}`);
}

const browser = await chromium.launch(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {});
await Promise.all(Object.entries(cases).map(([n, c]) => run(browser, n, c)));
await browser.close();
