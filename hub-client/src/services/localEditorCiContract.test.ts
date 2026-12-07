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
    push: { branches: string[]; paths: string[] };
    pull_request: { paths: string[] };
  };
  jobs: Record<string, { steps: Array<Record<string, unknown>> }>;
};

describe('local-editor CI contract', () => {
  it('keeps the test command Playwright-only against the prebuilt artifact', () => {
    expect(packageJson.scripts['test:e2e:local-editor']).toBe(
      'playwright test --config playwright.local-editor.config.ts',
    );
  });

  it('builds on main and pull requests for every source and build input', () => {
    expect(workflow.on.push.branches).toEqual(['main']);
    const requiredPaths = [
      'hub-client/**',
      'ts-packages/**',
      'crates/**',
      'resources/**',
      'scripts/**',
      'package.json',
      'package-lock.json',
      'Cargo.toml',
      'Cargo.lock',
      'rust-toolchain.toml',
      '.cargo/**',
      '.github/workflows/build-local-editor.yml',
    ];
    for (const trigger of [workflow.on.push, workflow.on.pull_request]) {
      for (const required of requiredPaths) expect(trigger.paths).toContain(required);
    }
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
    const buildIndex = steps.indexOf(build!);
    const testIndex = steps.findIndex(
      (step) =>
        step.run === 'npm run test:e2e:local-editor' &&
        step['working-directory'] === 'hub-client',
    );
    expect(testIndex).toBeGreaterThan(buildIndex);
  });

  it('retains tested and production artifacts for 90 days, including hidden Pages files', () => {
    const productionBuild = workflow.jobs.build.steps.find(
      (step) => step.run === 'npm run build:local-editor',
    );
    expect(productionBuild).toMatchObject({
      'working-directory': 'hub-client',
      env: { Q2_LOCAL_EDITOR_SANDBOX_URL: 'https://quarto-dev.github.io/q2-sandbox/' },
    });
    const uploads = workflow.jobs.build.steps.filter((step) =>
      String(step.uses).startsWith('actions/upload-artifact@'),
    );
    expect(uploads.map((upload) => upload.with?.path)).toEqual([
      'hub-client/dist-local-editor-e2e/',
      'hub-client/dist-local-editor/',
    ]);
    for (const upload of uploads) {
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
