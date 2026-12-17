import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { parse } from 'yaml';

const packageJson = JSON.parse(
  readFileSync(path.resolve(__dirname, '../../package.json'), 'utf8'),
) as { scripts: Record<string, string> };
const workflowPath = path.resolve(
  __dirname,
  '../../../.github/workflows/build-local-editor.yml',
);
const workflowText = readFileSync(workflowPath, 'utf8');
const workflow = parse(workflowText) as {
  on: {
    workflow_dispatch: Record<string, never>;
    push: { branches: string[]; paths: string[] };
    pull_request: { paths: string[] };
  };
  concurrency: { group: string; 'cancel-in-progress': boolean };
  jobs: Record<string, { steps: Array<Record<string, unknown>> }>;
};
const nonPullRequest = "github.event_name != 'pull_request'";

describe('local-editor CI contract', () => {
  it('keeps the test command Playwright-only against the prebuilt artifact', () => {
    expect(packageJson.scripts['test:e2e:local-editor']).toBe(
      'playwright test --config playwright.local-editor.config.ts',
    );
  });

  it('builds on main and relevant pull requests, with manual full runs', () => {
    expect(workflow.on.workflow_dispatch).toEqual({});
    expect(workflow.on.push.branches).toEqual(['main']);
    const requiredPaths = [
      'hub-client/**',
      'ts-packages/**',
      'crates/**',
      'resources/**',
      'scripts/build-hub-client-profiles.mjs',
      'scripts/check-hub-client-artifact.mjs',
      'scripts/check-sw-precache.mjs',
      'scripts/fetch-pandoc-wasm.mjs',
      'scripts/precompress-dist.mjs',
      'scripts/prune-embed-dist.mjs',
      'scripts/static-file-server.mjs',
      'package.json',
      'package-lock.json',
      'Cargo.toml',
      'rust-toolchain.toml',
      '.cargo/**',
      '.github/workflows/build-local-editor.yml',
    ];
    for (const trigger of [workflow.on.push, workflow.on.pull_request]) {
      for (const required of requiredPaths) expect(trigger.paths).toContain(required);
      expect(trigger.paths).not.toContain('scripts/**');
      expect(trigger.paths).not.toContain('Cargo.lock');
    }
  });

  it('cancels superseded pull request runs without cancelling main runs', () => {
    expect(workflow.concurrency).toEqual({
      group:
        "${{ github.workflow }}-${{ github.ref == 'refs/heads/main' && github.run_id || github.event.pull_request.number || github.ref }}",
      'cancel-in-progress': true,
    });
  });

  it('uses Node 24 and npm ci, builds both profiles, then runs only static E2E', () => {
    const steps = workflow.jobs.build.steps;
    const setupNode = steps.find((step) =>
      String(step.uses).startsWith('actions/setup-node@'),
    );
    expect(setupNode?.with).toMatchObject({ 'node-version': '24' });
    expect(steps.some((step) => step.run === 'npm ci')).toBe(true);

    const build = steps.find((step) => step.run === 'npm run build:editor-profiles');
    expect(build).toMatchObject({ 'working-directory': 'hub-client' });
    expect(build?.env).toMatchObject({
      Q2_LOCAL_EDITOR_SANDBOX_URL: 'http://127.0.0.1:5181/',
    });
    expect(build?.if).toBeUndefined();
    const testStep = steps.find(
      (step) =>
        step.run === 'npm run test:e2e:local-editor' &&
        step['working-directory'] === 'hub-client',
    );
    expect(steps.indexOf(testStep!)).toBeGreaterThan(steps.indexOf(build!));
    expect(testStep?.if).toBeUndefined();
  });

  it('builds and retains release artifacts only for main and manual runs', () => {
    const steps = workflow.jobs.build.steps;
    const preserveTested = steps.find((step) =>
      String(step.run).includes('dist-local-editor-e2e'),
    );
    expect(preserveTested?.if).toBe(nonPullRequest);
    const productionBuild = steps.find((step) => step.run === 'npm run build:local-editor');
    expect(productionBuild).toMatchObject({
      if: nonPullRequest,
      'working-directory': 'hub-client',
      env: { Q2_LOCAL_EDITOR_SANDBOX_URL: 'https://quarto-dev.github.io/q2-sandbox/' },
    });
    const uploads = steps.filter((step) =>
      String(step.uses).startsWith('actions/upload-artifact@'),
    );
    expect(uploads.map((upload) => upload.with?.path)).toEqual([
      'hub-client/dist-local-editor-e2e/',
      'hub-client/dist-local-editor/',
    ]);
    for (const upload of uploads) {
      expect(upload.if).toBe(nonPullRequest);
      expect(upload.with).toMatchObject({
        'retention-days': 90,
        'include-hidden-files': true,
        'if-no-files-found': 'error',
      });
    }
  });

  it('contains no deployment job, credential reference, or publication action', () => {
    expect(Object.keys(workflow.jobs)).toEqual(['build']);
    expect(workflowText).not.toMatch(
      /secrets\.|DEPLOY_KEY|deploy-pages|github-pages|gh-pages|try\.quarto\.org\//i,
    );
  });
});
