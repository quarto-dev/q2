/**
 * `q2 render --to pdf` through the CLI, with a real TeX (plan 6.11).
 *
 * Needs no browser: it spawns the pre-built `target/debug/q2` (the binary globalSetup requires) on a
 * one-paragraph fixture and checks that a PDF appears. Preview TeX specs are plan 8.8's. Like the
 * typst specs it skips when no TeX engine is found; the workflow step "Check TeX tooling" and
 * `cargo xtask verify --e2e` fail instead when the install is broken, so the skip cannot hide that.
 * The probe follows the gate's order: PATH, then TINYTEX_DIR, then a TinyTeX in its standard directory.
 */

import { test, expect } from '@playwright/test';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, readdirSync } from 'node:fs';
import { mkdtemp, readFile, rm, stat, writeFile } from 'node:fs/promises';
import { homedir, tmpdir } from 'node:os';
import path from 'node:path';

const REPO_ROOT = path.resolve(import.meta.dirname, '..', '..');
const Q2_BINARY = path.join(REPO_ROOT, 'target', 'debug', process.platform === 'win32' ? 'q2.exe' : 'q2');

function runsOnPath(tool: string): boolean {
  try {
    execFileSync(tool, ['--version'], { stdio: 'ignore' });
    return true;
  } catch {
    return false;
  }
}

/** True when a TinyTeX tree under `root` holds a `pdflatex`. */
function tinyTexHasEngine(root: string | undefined): boolean {
  if (!root) return false;
  const bin = path.join(root, 'bin');
  if (!existsSync(bin)) return false;
  const exe = process.platform === 'win32' ? 'pdflatex.exe' : 'pdflatex';
  return readdirSync(bin).some((platform) => existsSync(path.join(bin, platform, exe)));
}

function texEngineAvailable(): boolean {
  if (runsOnPath('pdflatex')) return true;
  return [
    process.env.TINYTEX_DIR,
    path.join(homedir(), 'Library', 'TinyTeX'),
    path.join(homedir(), '.TinyTeX'),
    process.env.APPDATA ? path.join(process.env.APPDATA, 'TinyTeX') : undefined,
  ].some(tinyTexHasEngine);
}

// A cold compile builds the font cache on the first run.
test.setTimeout(120_000);

test.beforeEach(() => {
  test.skip(!texEngineAvailable(), 'no TeX engine found (PATH, TINYTEX_DIR, TinyTeX directories)');
});

test('q2 render --to pdf produces a PDF through the CLI', async () => {
  const dir = await mkdtemp(path.join(tmpdir(), 'q2-latex-cli-'));
  try {
    await writeFile(
      path.join(dir, 'doc.qmd'),
      '---\ntitle: CLI PDF\n---\n\nOne paragraph of body text for the TeX e2e.\n',
    );
    const result = spawnSync(Q2_BINARY, ['render', 'doc.qmd', '--to', 'pdf'], {
      cwd: dir,
      encoding: 'utf8',
      timeout: 100_000,
    });
    expect(result.status, `q2 render failed:\n${result.stdout}\n${result.stderr}`).toBe(0);

    const pdf = path.join(dir, 'doc.pdf');
    expect((await stat(pdf)).size).toBeGreaterThan(1000);
    const bytes = await readFile(pdf);
    expect(bytes.subarray(0, 5).toString('latin1')).toBe('%PDF-');
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
