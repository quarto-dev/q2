import { describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import {
  PRODUCTION_SANDBOX_URL,
  planHubClientProfileBuild,
  profileSpawnOptions,
  runHubClientProfileBuild,
} from '../../../scripts/build-hub-client-profiles.mjs';

const packageJson = JSON.parse(
  readFileSync(path.resolve(__dirname, '../../package.json'), 'utf8'),
) as { scripts: Record<string, string> };

function commandNames(profiles: string[]) {
  return planHubClientProfileBuild(profiles).map((step) => step.name);
}

describe('hub-client build profiles', () => {
  it('keeps ordinary builds unchanged and routes both profiles through the helper', () => {
    expect(packageJson.scripts.build).toBe(
      'tsc -b && cross-env NODE_OPTIONS=--max-old-space-size=4096 vite build',
    );
    expect(packageJson.scripts['build:all']).toBe(
      'npm run fetch:pandoc && npm run build:wasm && npm run build:sandboxed && npm run build && npm run check:sw-precache',
    );
    expect(packageJson.scripts['build:local-editor']).toBe(
      'node ../scripts/build-hub-client-profiles.mjs local-editor',
    );
    expect(packageJson.scripts['build:preview-embed']).toBe(
      'node ../scripts/build-hub-client-profiles.mjs preview-embed',
    );
    expect(packageJson.scripts['build:editor-profiles']).toBe(
      'node ../scripts/build-hub-client-profiles.mjs local-editor preview-embed',
    );
  });

  it('runs every standalone prerequisite and only the required Pandoc fetch', () => {
    expect(commandNames(['local-editor'])).toEqual([
      'pandoc',
      'wasm',
      'sandbox',
      'tsc',
      'vite:local-editor',
      'postprocess:local-editor',
      'check-sw:local-editor',
      'artifact:local-editor',
    ]);
    expect(commandNames(['preview-embed'])).toEqual([
      'wasm',
      'sandbox',
      'tsc',
      'vite:preview-embed',
      'prune:preview-embed',
      'precompress:preview-embed',
      'artifact:preview-embed',
    ]);
  });

  it('shares prerequisites once across the aggregate build', () => {
    const names = commandNames(['local-editor', 'preview-embed']);
    for (const name of ['pandoc', 'wasm', 'sandbox', 'tsc']) {
      expect(names.filter((candidate) => candidate === name)).toHaveLength(1);
    }
    expect(names.indexOf('tsc')).toBeLessThan(names.indexOf('vite:local-editor'));
    expect(names.indexOf('tsc')).toBeLessThan(names.indexOf('vite:preview-embed'));
  });

  it('sanitizes inherited runtime configuration and pins each output and HTML entry set', () => {
    const inherited = {
      PATH: '/test/bin',
      NODE_OPTIONS: '--max-old-space-size=128',
      VITE_GOOGLE_CLIENT_ID: 'inherited-client',
      VITE_E2E: '1',
      VITE_PREVIEW_EMBED: '1',
      VITE_LOCAL_EDITOR: '1',
      VITE_EPHEMERAL_STORAGE: '1',
      VITE_PANDOC_WASM: '0',
      VITE_DEFAULT_SYNC_SERVER: 'wss://sync.automerge.org',
      VITE_Q2_SANDBOXED_PREVIEW_URL: 'q2-sandboxed-preview/index.html',
      VITE_HUB_BASE_PATH: '',
    };
    const steps = planHubClientProfileBuild(['local-editor', 'preview-embed'], {
      inheritedEnv: inherited,
    });
    const local = steps.find((step) => step.name === 'vite:local-editor');
    const preview = steps.find((step) => step.name === 'vite:preview-embed');

    expect(local?.args).toEqual([
      'exec',
      '--',
      'vite',
      'build',
      '--outDir',
      'dist-local-editor',
      '--base',
      './',
    ]);
    expect(local?.env).toEqual({
      PATH: '/test/bin',
      NODE_OPTIONS: '--max-old-space-size=4096',
      VITE_LOCAL_EDITOR: '1',
      VITE_PREVIEW_EMBED: '0',
      VITE_EPHEMERAL_STORAGE: '0',
      VITE_GOOGLE_CLIENT_ID: '',
      VITE_E2E: '',
      VITE_DISABLE_PWA: '',
      VITE_PANDOC_WASM: '1',
      VITE_DEFAULT_SYNC_SERVER: 'local://browser',
      VITE_Q2_SANDBOXED_PREVIEW_URL: PRODUCTION_SANDBOX_URL,
      QUARTO_BUILD_PROFILE: 'local-editor',
      QUARTO_HTML_ENTRIES: 'main',
    });
    expect(preview?.args).toEqual([
      'exec',
      '--',
      'vite',
      'build',
      '--outDir',
      'dist-preview-embed',
      '--base',
      './',
    ]);
    expect(preview?.env).toEqual({
      PATH: '/test/bin',
      NODE_OPTIONS: '--max-old-space-size=4096',
      VITE_LOCAL_EDITOR: '0',
      VITE_PREVIEW_EMBED: '1',
      VITE_EPHEMERAL_STORAGE: '1',
      VITE_GOOGLE_CLIENT_ID: '',
      VITE_E2E: '',
      VITE_DISABLE_PWA: '1',
      VITE_PANDOC_WASM: '0',
      VITE_DEFAULT_SYNC_SERVER: '/ws',
      QUARTO_BUILD_PROFILE: 'preview-embed',
      QUARTO_HTML_ENTRIES: 'main,debug,q2-debug,q2-preview',
    });
  });

  it('rejects inherited base-path overrides instead of building an ambiguous profile', () => {
    expect(() =>
      planHubClientProfileBuild(['local-editor'], {
        inheritedEnv: { VITE_HUB_BASE_PATH: '/nested' },
      }),
    ).toThrow('VITE_HUB_BASE_PATH');
  });

  it('uses a shell for Windows npm shims without shelling out for other commands', () => {
    const step = { command: 'npm.cmd', cwd: '/work', env: { PATH: '/test/bin' } };
    expect(profileSpawnOptions(step, 'win32')).toMatchObject({ shell: true });
    expect(profileSpawnOptions(step, 'linux').shell).toBeUndefined();
    expect(
      profileSpawnOptions({ ...step, command: process.execPath }, 'win32').shell,
    ).toBeUndefined();
  });

  it('executes planned steps in order and never writes the preview stamp directly', async () => {
    const calls: string[] = [];
    const execute = vi.fn((step: { name: string }) => {
      calls.push(step.name);
    });
    const postprocess = vi.fn((step: { name: string }) => {
      calls.push(step.name);
    });

    await runHubClientProfileBuild(['preview-embed'], { execute, postprocess });

    expect(calls).toEqual(commandNames(['preview-embed']));
    expect(calls.join('\n')).not.toContain('build-info.json');
    expect(commandNames(['preview-embed'])).not.toContain('metadata:preview-embed');
    expect(commandNames(['local-editor'])).toContain('postprocess:local-editor');
  });
});
