#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import { rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const PRODUCTION_SANDBOX_URL = 'https://quarto-dev.github.io/q2-sandbox/';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repositoryRoot = path.resolve(scriptDir, '..');
const hubClientDir = path.join(repositoryRoot, 'hub-client');
const npm = process.platform === 'win32' ? 'npm.cmd' : 'npm';
const profiles = new Set(['local-editor', 'preview-embed']);

function command(name, args, options = {}) {
  return {
    name,
    kind: 'command',
    command: npm,
    args,
    cwd: hubClientDir,
    ...options,
  };
}

function nodeCommand(name, args) {
  return { ...command(name, args), command: process.execPath };
}

function profileEnvironment(profile, inheritedEnv, sandboxUrl) {
  const env = Object.fromEntries(
    Object.entries(inheritedEnv).filter(
      ([key]) =>
        !key.startsWith('VITE_') &&
        key !== 'QUARTO_BUILD_PROFILE' &&
        key !== 'QUARTO_HTML_ENTRIES' &&
        key !== 'NODE_OPTIONS',
    ),
  );
  const shared = {
    NODE_OPTIONS: '--max-old-space-size=4096',
    VITE_GOOGLE_CLIENT_ID: '',
    VITE_E2E: '',
  };
  if (profile === 'local-editor') {
    return {
      ...env,
      ...shared,
      VITE_LOCAL_EDITOR: '1',
      VITE_PREVIEW_EMBED: '0',
      VITE_EPHEMERAL_STORAGE: '0',
      VITE_DISABLE_PWA: '',
      VITE_PANDOC_WASM: '1',
      VITE_DEFAULT_SYNC_SERVER: 'local://browser',
      VITE_Q2_SANDBOXED_PREVIEW_URL: sandboxUrl,
      QUARTO_BUILD_PROFILE: profile,
      QUARTO_HTML_ENTRIES: 'main',
    };
  }
  return {
    ...env,
    ...shared,
    VITE_LOCAL_EDITOR: '0',
    VITE_PREVIEW_EMBED: '1',
    VITE_EPHEMERAL_STORAGE: '1',
    VITE_DISABLE_PWA: '1',
    VITE_PANDOC_WASM: '0',
    VITE_DEFAULT_SYNC_SERVER: '/ws',
    QUARTO_BUILD_PROFILE: profile,
    QUARTO_HTML_ENTRIES: 'main,debug,q2-debug,q2-preview',
  };
}

export function planHubClientProfileBuild(requestedProfiles, options = {}) {
  if (!Array.isArray(requestedProfiles) || requestedProfiles.length === 0) {
    throw new Error('Select at least one hub-client build profile');
  }
  for (const profile of requestedProfiles) {
    if (!profiles.has(profile)) throw new Error(`Unknown hub-client build profile: ${profile}`);
  }
  if (new Set(requestedProfiles).size !== requestedProfiles.length) {
    throw new Error('Each hub-client build profile may be selected only once');
  }

  const inheritedEnv = options.inheritedEnv ?? process.env;
  if (inheritedEnv.VITE_HUB_BASE_PATH) {
    throw new Error('VITE_HUB_BASE_PATH must be empty for standalone editor profile builds');
  }
  const sandboxUrl =
    options.sandboxUrl ?? inheritedEnv.Q2_LOCAL_EDITOR_SANDBOX_URL ?? PRODUCTION_SANDBOX_URL;
  const parsedSandboxUrl = new URL(sandboxUrl);
  if (!['http:', 'https:'].includes(parsedSandboxUrl.protocol)) {
    throw new Error('The local-editor sandbox URL must use HTTP or HTTPS');
  }

  const selected = new Set(requestedProfiles);
  const steps = [];
  if (selected.has('local-editor')) steps.push(command('pandoc', ['run', 'fetch:pandoc']));
  steps.push(
    command('wasm', ['run', 'build:wasm']),
    command('sandbox', ['run', 'build:sandboxed']),
    command('tsc', ['exec', '--', 'tsc', '-b']),
  );

  for (const profile of requestedProfiles) {
    const local = profile === 'local-editor';
    const outDir = local ? 'dist-local-editor' : 'dist-preview-embed';
    steps.push(
      command(
        `vite:${profile}`,
        ['exec', '--', 'vite', 'build', '--outDir', outDir, '--base', './'],
        { env: profileEnvironment(profile, inheritedEnv, sandboxUrl) },
      ),
    );
    if (local) {
      steps.push(
        {
          name: 'postprocess:local-editor',
          kind: 'postprocess',
          distDir: path.join(hubClientDir, outDir),
          repositoryRoot,
          sandboxUrl,
        },
        nodeCommand('check-sw:local-editor', [
          '../scripts/check-sw-precache.mjs',
          outDir,
        ]),
        nodeCommand('artifact:local-editor', [
          '../scripts/check-hub-client-artifact.mjs',
          profile,
          outDir,
        ]),
      );
    } else {
      steps.push(
        nodeCommand('prune:preview-embed', ['../scripts/prune-embed-dist.mjs', outDir]),
        nodeCommand('precompress:preview-embed', ['../scripts/precompress-dist.mjs', outDir]),
        nodeCommand('artifact:preview-embed', [
          '../scripts/check-hub-client-artifact.mjs',
          profile,
          outDir,
        ]),
      );
    }
  }
  return steps;
}

export function profileSpawnOptions(step, platform = process.platform) {
  return {
    cwd: step.cwd,
    env: step.env ?? process.env,
    stdio: 'inherit',
    ...(platform === 'win32' && step.command === 'npm.cmd' ? { shell: true } : {}),
  };
}

function executeCommand(step) {
  const result = spawnSync(step.command, step.args, profileSpawnOptions(step));
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`${step.name} failed with exit code ${result.status}`);
}

function gitRevision(repositoryRoot) {
  const result = spawnSync('git', ['rev-parse', 'HEAD'], {
    cwd: repositoryRoot,
    encoding: 'utf8',
  });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error('Unable to determine the full q2 source revision');
  return result.stdout.trim();
}

export function finalizeLocalEditorDist({
  distDir,
  repositoryRoot: root,
  sandboxUrl,
  buildTime = new Date().toISOString(),
}) {
  for (const entry of [
    'debug.html',
    'q2-debug.html',
    'q2-preview.html',
    'q2-raw.html',
    'q2-sandboxed-preview',
  ]) {
    rmSync(path.join(distDir, entry), { recursive: true, force: true });
  }
  const q2Sha = gitRevision(root);
  writeFileSync(path.join(distDir, '.nojekyll'), '');
  writeFileSync(path.join(distDir, 'CNAME'), 'try.quarto.org\n');
  writeFileSync(
    path.join(distDir, 'q2-source.json'),
    `${JSON.stringify({ q2Sha, buildTime, sandboxUrl, sandboxSha: q2Sha }, null, 2)}\n`,
  );
}

function postprocess(step) {
  if (step.name === 'postprocess:local-editor') finalizeLocalEditorDist(step);
}

export async function runHubClientProfileBuild(requestedProfiles, options = {}) {
  const execute = options.execute ?? executeCommand;
  const afterBuild = options.postprocess ?? postprocess;
  const steps = planHubClientProfileBuild(requestedProfiles, options);
  for (const step of steps) {
    if (step.kind === 'postprocess') await afterBuild(step);
    else await execute(step);
  }
}

const invokedDirectly =
  process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (invokedDirectly) {
  try {
    await runHubClientProfileBuild(process.argv.slice(2));
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  }
}
