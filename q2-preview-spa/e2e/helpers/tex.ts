/**
 * TeX tooling for the preview TeX specs (plan 8.8): a probe that follows the gate's order (PATH, then
 * TINYTEX_DIR, then a TinyTeX in its standard directory) and the PATH entry a spawned `q2 preview` needs.
 */

import { execFileSync } from 'node:child_process';
import { existsSync, readdirSync } from 'node:fs';
import { homedir } from 'node:os';
import path from 'node:path';

function runsOnPath(tool: string): boolean {
  try {
    execFileSync(tool, ['--version'], { stdio: 'ignore' });
    return true;
  } catch {
    return false;
  }
}

export const pandocAvailable = (): boolean => runsOnPath('pandoc');

/** The `bin/<platform>` directory of a TinyTeX tree under `root` that holds a `pdflatex`, if any. */
function tinyTexBinDir(root: string | undefined): string | undefined {
  if (!root) return undefined;
  const bin = path.join(root, 'bin');
  if (!existsSync(bin)) return undefined;
  const exe = process.platform === 'win32' ? 'pdflatex.exe' : 'pdflatex';
  const platform = readdirSync(bin).find((p) => existsSync(path.join(bin, p, exe)));
  return platform ? path.join(bin, platform) : undefined;
}

/**
 * Where the TeX engine lives: `null` when it is on PATH already, a directory to prepend otherwise, and
 * `undefined` when there is none (the spec skips).
 */
export function texEngineDir(): string | null | undefined {
  if (runsOnPath('pdflatex')) return null;
  for (const root of [
    process.env.TINYTEX_DIR,
    path.join(homedir(), 'Library', 'TinyTeX'),
    path.join(homedir(), '.TinyTeX'),
    process.env.APPDATA ? path.join(process.env.APPDATA, 'TinyTeX') : undefined,
  ]) {
    const dir = tinyTexBinDir(root);
    if (dir) return dir;
  }
  return undefined;
}

/** `extraEnv` for `startPreviewServer`: the engine directory first on PATH when it is not already there. */
export function texEnv(): Record<string, string> {
  const dir = texEngineDir();
  return dir ? { PATH: `${dir}${path.delimiter}${process.env.PATH ?? ''}` } : {};
}

/** A one-paragraph LaTeX document whose body is `body`. */
export const texDoc = (heading: string, body = 'Some body text.') =>
  `---\ntitle: Fixture\nformat: pdf\n---\n\n# ${heading}\n\n${body}\n`;

/** A raw LaTeX block with a stray closing brace: a build error that never makes the crate search for a package (so no tlmgr runs against the machine's TinyTeX). */
export const BROKEN_TEX = '```{=latex}\n}\n```';

/**
 * A raw LaTeX block that keeps TeX busy for a few seconds (a counting loop), so a second build can be
 * observed waiting for the compile lock.
 */
export const SLOW_TEX = '```{=latex}\n\\newcount\\slowc \\slowc=0\n\\loop\\advance\\slowc by 1 \\ifnum\\slowc<' + '6000000 \\repeat\n```';
